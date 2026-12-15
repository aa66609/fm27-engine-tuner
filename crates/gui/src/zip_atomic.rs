use anyhow::{Context, Result, bail, ensure};
use std::fs::{self, File};
use std::hash::{BuildHasher, RandomState};
use std::io::Write;
use std::path::{Path, PathBuf};
use zip::write::SimpleFileOptions;
use zip::{CompressionMethod, ZipArchive, ZipWriter};

pub struct ZipEntry {
    pub path: &'static str,
    pub bytes: Vec<u8>,
}

#[derive(Debug, Clone)]
pub struct PackageSummary {
    pub output_path: PathBuf,
    pub entry_count: usize,
    pub total_bytes: u64,
}

#[derive(Debug, PartialEq, Eq)]
enum Stage {
    Write,
    Finish,
    Verify,
    Rename,
}

pub fn write_zip_atomically(
    out: &Path,
    entries: &[ZipEntry],
    comment: Option<&str>,
) -> Result<PackageSummary> {
    if let Some(dir) = out.parent() {
        fs::create_dir_all(dir)?;
    }
    let nonce = RandomState::new().hash_one(out);
    let temp = out.with_file_name(format!("zip.{nonce:016x}.tmp"));
    publish(out, &temp, entries, comment, |_| Ok(()))
}

fn publish(
    out: &Path,
    temp: &Path,
    entries: &[ZipEntry],
    comment: Option<&str>,
    checkpoint: impl Fn(Stage) -> Result<()>,
) -> Result<PackageSummary> {
    let file = File::options()
        .read(true)
        .write(true)
        .create_new(true)
        .open(temp)
        .with_context(|| format!("Failed to create temporary ZIP {}", temp.display()))?;
    let result = (|| {
        let mut zip = ZipWriter::new(file);
        let opts = SimpleFileOptions::default().compression_method(CompressionMethod::Deflated);
        if let Some(note) = comment {
            zip.set_comment(note);
        }
        for entry in entries {
            zip.start_file(entry.path, opts)?;
            zip.write_all(&entry.bytes)?;
            checkpoint(Stage::Write)?;
        }
        checkpoint(Stage::Finish)?;
        let file = zip.finish()?;
        checkpoint(Stage::Verify)?;
        let total_bytes = verify(file, entries.len())?;
        checkpoint(Stage::Rename)?;
        fs::rename(temp, out)?;
        Ok(PackageSummary {
            output_path: out.to_owned(),
            entry_count: entries.len(),
            total_bytes,
        })
    })();
    if let Err(error) = &result {
        fs::remove_file(temp)
            .with_context(|| format!("{error}. Failed to remove {}", temp.display()))?;
    }
    result
}

fn verify(file: File, expected: usize) -> Result<u64> {
    let size = file.metadata()?.len();
    let mut archive = ZipArchive::new(file)?;
    ensure!(
        archive.len() == expected,
        "Verification failed: incorrect ZIP entry count"
    );
    for i in 0..archive.len() {
        let entry = archive.by_index(i)?;
        if entry.size() == 0 && [".dll", ".dylib", ".so"].iter().any(|ext| entry.name().ends_with(ext)) {
            bail!("Verification failed: packaged {} is 0 bytes", entry.name());
        }
    }
    Ok(size)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::bundle_tests::Fixture;

    fn payload() -> Vec<ZipEntry> {
        vec![
            ZipEntry {
                path: "mod.dll",
                bytes: b"first".to_vec(),
            },
            ZipEntry {
                path: "levers.cfg",
                bytes: b"second".to_vec(),
            },
        ]
    }

    #[test]
    fn long_valid_zip_name_can_be_published() {
        let f = Fixture::new();
        let out = f.root.join(format!("{}.zip", "a".repeat(240)));
        write_zip_atomically(&out, &payload(), Some("complete")).unwrap();
        let archive = ZipArchive::new(File::open(&out).unwrap()).unwrap();
        assert_eq!(archive.comment(), b"complete");
        assert_eq!(archive.len(), 2);
    }

    #[test]
    fn each_stage_failure_cleans_only_this_attempt_and_preserves_destination() {
        let f = Fixture::new();
        let dir = f.root.join("export");
        fs::create_dir(&dir).unwrap();
        let out = dir.join("old.zip");
        let foreign = dir.join("old.zip.tmp");
        let temp = dir.join("this.tmp");
        fs::write(&foreign, b"another export").unwrap();
        for old in [false, true] {
            if old {
                fs::write(&out, b"previous").unwrap();
            }
            for stage in [Stage::Write, Stage::Finish, Stage::Verify, Stage::Rename] {
                let err = publish(&out, &temp, &payload(), None, |at| {
                    if at == stage {
                        assert!(temp.exists());
                        bail!("injected {at:?}");
                    }
                    Ok(())
                })
                .unwrap_err();
                assert_eq!(err.to_string(), format!("injected {stage:?}"));
                assert_eq!(out.exists(), old, "{stage:?}");
                if old {
                    assert_eq!(fs::read(&out).unwrap(), b"previous");
                }
                assert!(!temp.exists());
                assert_eq!(fs::read(&foreign).unwrap(), b"another export");
                assert_eq!(fs::read_dir(&dir).unwrap().count(), 1 + usize::from(old));
            }
        }
        assert!(publish(&out, &foreign, &payload(), None, |_| Ok(())).is_err());
        assert_eq!(fs::read(foreign).unwrap(), b"another export");
        assert_eq!(fs::read(out).unwrap(), b"previous");
    }

    #[test]
    fn invalid_archive_cannot_replace_a_zip_but_valid_output_can() {
        let f = Fixture::new();
        let out = f.root.join("new/sub/mod.zip");
        let mut entries = payload();
        let summary = write_zip_atomically(&out, &entries, Some("first")).unwrap();
        let saved = fs::read(&out).unwrap();
        assert_eq!(summary.output_path, out);
        assert_eq!(summary.total_bytes, saved.len() as u64);
        assert_eq!(summary.entry_count, 2);
        entries[0].bytes.clear();
        let err = write_zip_atomically(&out, &entries, None).unwrap_err();
        assert!(err.to_string().contains("0 bytes"), "{err}");
        assert_eq!(fs::read(&out).unwrap(), saved);
        let file = File::open(&out).unwrap();
        assert!(verify(file, 1).is_err());
        write_zip_atomically(&out, &payload(), Some("replaced")).unwrap();
        let zip = ZipArchive::new(File::open(&out).unwrap()).unwrap();
        assert_eq!(zip.comment(), b"replaced");
        assert_eq!(fs::read_dir(out.parent().unwrap()).unwrap().count(), 1);
    }

    #[cfg(windows)]
    #[test]
    fn denied_rename_does_not_fall_back_to_copy() {
        use std::os::windows::fs::OpenOptionsExt;
        let f = Fixture::new();
        let dir = f.root.join("export");
        fs::create_dir(&dir).unwrap();
        let out = dir.join("locked.zip");
        fs::write(&out, b"old").unwrap();
        let _lock = File::options().read(true).share_mode(3).open(&out).unwrap();
        assert!(write_zip_atomically(&out, &payload(), None).is_err());
        assert_eq!(fs::read(out).unwrap(), b"old");
        assert_eq!(fs::read_dir(dir).unwrap().count(), 1);
    }
}
