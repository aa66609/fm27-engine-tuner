use crate::app::export_selected_cfg;
use crate::deploy_text::{DeployText, text};
use crate::hero_bundle::{
    DeployHeroesRow, HeroActivity, HookHeroSupport, REL_HEROES_IMPORT, ZipHeroes,
};
use crate::hero_desk::HeroDesk;
use crate::hero_file_view::{Completion, DeskFile, heroes_path};
use crate::i18n::HookRefusal;
use crate::packager::*;
use crate::pe_exports::synthetic_pe;
use crate::profiles::import_from_file_lang;
use fm27_tuner_core::{
    HeroConfig, HeroFileError, HeroMode, HeroPresetKind, Lang, LeverConfig, vocab,
};
use std::fs::{self, File};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime, UNIX_EPOCH};
use zip::write::SimpleFileOptions;
use zip::{ZipArchive, ZipWriter};

pub struct Fixture {
    pub root: PathBuf,
    game: PathBuf,
    pub heroes: PathBuf,
    origin: ModAssetOrigin,
    out: PathBuf,
}

impl Fixture {
    pub fn new() -> Self {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let root = std::env::temp_dir().join(format!(
            "fm27-p6-{}-{:?}-{nanos}",
            std::process::id(),
            std::thread::current().id()
        ));
        fs::create_dir(&root).unwrap();
        let game = root.join("game");
        fs::create_dir(&game).unwrap();
        fs::write(game.join("fm.exe"), b"").unwrap();
        let heroes = heroes_path(&game);
        let source = root.join("source");
        fs::create_dir_all(source.join(REL_NATIVE_DLL).parent().unwrap()).unwrap();
        for name in [REL_CSHARP_DLL, REL_NATIVE_DLL, REL_README_MD, REL_LICENSE] {
            fs::write(source.join(name), name).unwrap();
        }
        let origin = ModAssetOrigin::External(source);
        let out = root.join("mod.zip");
        Self {
            root,
            game,
            heroes,
            origin,
            out,
        }
    }

    pub fn install(&self, bytes: &[u8]) {
        fs::create_dir_all(self.heroes.parent().unwrap()).unwrap();
        fs::write(&self.heroes, bytes).unwrap();
        File::options()
            .write(true)
            .open(&self.heroes)
            .unwrap()
            .set_modified(UNIX_EPOCH + Duration::from_secs(1_600_000_000))
            .unwrap();
    }

    fn assert_untouched(&self, before: &[u8], modified: SystemTime) {
        assert_eq!(fs::read(&self.heroes).unwrap(), before);
        assert_eq!(
            fs::metadata(&self.heroes).unwrap().modified().unwrap(),
            modified
        );
        assert!(!self.heroes.with_extension("cfg.bak").exists());
    }
}

impl Drop for Fixture {
    fn drop(&mut self) {
        fs::remove_dir_all(&self.root).unwrap();
    }
}

#[test]
fn deploy_and_zip_preserve_all_four_hero_files_or_their_absence() {
    let f = Fixture::new();
    let files = ["cfg", "cfg.tmp", "cfg.bak", "cfg.lock"].map(|ext| f.heroes.with_extension(ext));
    let snapshot = || files.each_ref().map(|path| {
        path.try_exists().unwrap().then(|| (
            fs::read(path).unwrap(),
            fs::metadata(path).unwrap().modified().unwrap(),
        ))
    });
    for present in [false, true] {
        if present {
            for (path, content) in files.iter().zip(["hero_player 7 steady", "temp", "backup", "lock"]) {
                fs::write(path, content).unwrap();
                File::options().write(true).open(path).unwrap()
                    .set_modified(UNIX_EPOCH + Duration::from_secs(1_600_000_000)).unwrap();
            }
        }
        let before = snapshot();
        assert!(before.iter().all(|file| file.is_some() == present));
        deploy_to_fm27_folder(&f.origin, &LeverConfig::balanced().serialize(), &f.game).unwrap();
        assert_eq!(snapshot(), before);
        f.export(&f.out, Lang::En).unwrap();
        assert_eq!(snapshot(), before);
    }
}

#[test]
fn deploy_preserves_on_off_invalid_and_absent_hero_files() {
    let f = Fixture::new();
    let cfg = LeverConfig::balanced().serialize();
    for text in [
        "hero_mode on\nhero_player 7 steady",
        "hero_mode off\nhero_player 8 overload",
        "unknown 7",
    ] {
        assert_eq!(
            HeroConfig::parse_strict(text).is_ok(),
            text.starts_with("hero_mode")
        );
        f.install(text.as_bytes());
        let modified = fs::metadata(&f.heroes).unwrap().modified().unwrap();
        let out = deploy_to_fm27_folder(&f.origin, &cfg, &f.game).unwrap();
        assert_eq!(
            fs::read_to_string(out.plugin_dir.join(FILE_LEVERS_CFG)).unwrap(),
            cfg
        );
        f.assert_untouched(text.as_bytes(), modified);
    }
    fs::remove_file(&f.heroes).unwrap();
    deploy_to_fm27_folder(&f.origin, &cfg, &f.game).unwrap();
    assert!(!f.heroes.exists());
    assert!(!f.heroes.with_extension("cfg.bak").exists());
}

#[cfg(windows)]
#[test]
fn unreadable_readme_leaves_existing_or_absent_zip_untouched() {
    use std::os::windows::fs::OpenOptionsExt;
    let f = Fixture::new();
    let _lock = File::options()
        .read(true)
        .share_mode(0)
        .open(f.root.join("source/README.md"))
        .unwrap();
    for old in [true, false] {
        if old {
            fs::write(&f.out, b"previous").unwrap();
        }
        let err = package_mod_zip(&f.origin, "", &f.out, None, Lang::En).unwrap_err();
        assert!(err.to_string().contains("README.md"), "{err}");
        if old {
            assert_eq!(fs::metadata(&f.out).unwrap().len(), 8);
            assert_eq!(fs::read(&f.out).unwrap(), b"previous");
            fs::remove_file(&f.out).unwrap();
        } else {
            assert!(!f.out.exists());
        }
    }
}

fn make_zip(out: &Path, entries: &[(&str, &str)]) {
    let mut zip = ZipWriter::new(File::create(out).unwrap());
    for &(name, value) in entries {
        zip.start_file(name, SimpleFileOptions::default()).unwrap();
        zip.write_all(value.as_bytes()).unwrap();
    }
    zip.finish().unwrap();
}

#[test]
fn zip_fallback_excludes_only_reserved_hero_names() {
    let f = Fixture::new();
    let legacy = "remap 38 2.25 -75.0 -55 100\n";
    let read = || import_from_file_lang(&f.out, Lang::En);
    for name in [
        "heroes.import.cfg",
        "nested/HEROES.CFG",
        "HeRoEs.ImPoRt.CfG",
        "nested\\heroes.import.cfg",
    ] {
        make_zip(&f.out, &[(name, legacy)]);
        let err = read().unwrap_err();
        assert!(err.lines[0].contains("no levers.cfg"), "{err:?}");
    }
    let expected = LeverConfig::parse_strict(legacy).unwrap().serialize();
    for name in [
        "levers.cfg",
        "heroes-custom.cfg",
        "heroes.cfg.bak.cfg",
        "my/heroes.import.custom.cfg",
    ] {
        make_zip(&f.out, &[(name, legacy)]);
        assert_eq!(read().unwrap().config.serialize(), expected);
        make_zip(
            &f.out,
            &[("heroes.import.cfg", "hero_mode on"), (name, legacy)],
        );
        assert_eq!(read().unwrap().config.serialize(), expected);
    }
}

impl Fixture {
    fn open(&self) -> HeroDesk {
        let mut desk = HeroDesk::for_game_dir(Some(&self.game));
        let read = desk.begin_reload().unwrap();
        desk.finish_read(&read, read.run(Lang::En), SystemTime::now());
        desk
    }

    fn export(&self, out: &Path, lang: Lang) -> anyhow::Result<ZipHeroes> {
        let (_, decision) = package_mod_zip(
            &self.origin,
            "remap 38 2 -65 -50 100\n",
            out,
            Some(&self.heroes),
            lang,
        )?;
        Ok(decision)
    }

    fn archive(&self) -> ZipArchive<File> {
        ZipArchive::new(File::open(&self.out).unwrap()).unwrap()
    }
}

#[test]
fn all_four_exports_reject_reserved_targets_before_any_writes() {
    let f = Fixture::new();
    let dir = f.root.join("target");
    for lang in Lang::ALL {
        for name in [
            "heroes.cfg",
            "HEROES.CFG",
            "heroes.cfg.tmp",
            "heroes.cfg.bak",
            "heroes.cfg.lock",
            "Heroes.CfG.LoCk",
        ] {
            for parent in [dir.clone(), dir.join("never-created/..")] {
                let path = parent.join(name);
                let destination = dir.join(name);
                let denied = || {
                    let expected = text(DeployText::ProtectedTarget, lang);
                    for kind in [HookRefusal::ExportLevers, HookRefusal::ExportProfileCfg] {
                        let err = export_selected_cfg(&path, "cfg", lang, kind).unwrap_err();
                        assert_eq!(err.0, expected);
                    }
                    assert_eq!(
                        export_share_json(&path, "{}", lang)
                            .unwrap_err()
                            .to_string(),
                        expected
                    );
                    assert_eq!(f.export(&path, lang).unwrap_err().to_string(), expected);
                    assert!(!dir.join("never-created").exists());
                };
                denied();
                assert!(!dir.exists());
                fs::create_dir(&dir).unwrap();
                fs::write(&destination, b"keep").unwrap();
                let modified = fs::metadata(&destination).unwrap().modified().unwrap();
                denied();
                assert_eq!(fs::read(&destination).unwrap(), b"keep");
                assert_eq!(
                    fs::metadata(destination).unwrap().modified().unwrap(),
                    modified
                );
                assert_eq!(fs::read_dir(&dir).unwrap().count(), 1);
                fs::remove_dir_all(&dir).unwrap();
            }
        }
    }
}

const REPLAY_FILES: [&str; 3] = [
    "FM27EngineTuner.optc_cache.bin",
    "FM27EngineTuner.optc_cache.bin.tmp",
    "FM27EngineTuner.optc_cache.bin.lock",
];

fn seed_replay_cache(dir: &Path) {
    fs::create_dir_all(dir).unwrap();
    for name in REPLAY_FILES {
        let path = dir.join(name);
        fs::write(&path, name).unwrap();
        File::options()
            .write(true)
            .open(path)
            .unwrap()
            .set_modified(UNIX_EPOCH + Duration::from_secs(1_600_000_000))
            .unwrap();
    }
}

fn replay_snapshot(dir: &Path) -> [Option<(Vec<u8>, SystemTime)>; 3] {
    REPLAY_FILES.map(|name| {
        let path = dir.join(name);
        path.try_exists().unwrap().then(|| {
            (
                fs::read(&path).unwrap(),
                fs::metadata(path).unwrap().modified().unwrap(),
            )
        })
    })
}

fn assert_cfg_protected(path: &Path, lang: Lang) {
    let expected = text(DeployText::ProtectedTarget, lang);
    for action in [HookRefusal::ExportLevers, HookRefusal::ExportProfileCfg] {
        let err = export_selected_cfg(path, "cfg", lang, action).unwrap_err();
        assert_eq!(err.0, expected, "{path:?}");
    }
    let err = crate::levers_file::publish_levers_protected(path, "cfg", lang).unwrap_err();
    assert_eq!(err.to_string(), expected, "{path:?}");
    let err = export_levers_to_path(path, "cfg").unwrap_err();
    assert_eq!(err.to_string(), text(DeployText::ProtectedTarget, Lang::En));
}

fn assert_replay_protected(f: &Fixture, path: &Path, lang: Lang) {
    assert_cfg_protected(path, lang);
    let expected = text(DeployText::ProtectedTarget, lang);
    let err = export_share_json(path, "{}", lang).unwrap_err();
    assert_eq!(err.to_string(), expected, "{path:?}");
    assert_eq!(f.export(path, lang).unwrap_err().to_string(), expected, "{path:?}");
}

#[test]
fn replay_cache_exports_are_rejected_before_creating_directories_or_staging_files() {
    let f = Fixture::new();
    let dir = f.root.join("exports");
    for present in [false, true] {
        if present {
            seed_replay_cache(&dir);
        }
        let before = replay_snapshot(&dir);
        for (lang, term) in [
            (Lang::ZhTw, "重播快取"),
            (Lang::ZhCn, "回放缓存"),
            (Lang::En, "replay cache"),
            (Lang::Ko, "리플레이 캐시"),
            (Lang::Ja, "リプレイキャッシュ"),
        ] {
            assert!(text(DeployText::ProtectedTarget, lang).contains(term));
            for name in REPLAY_FILES {
                let mixed = name.replace("optc_cache.bin", "OpTc_CaChE.BiN");
                for path in [dir.join(name), dir.join(&mixed), dir.join("missing/..").join(name)] {
                    assert_replay_protected(&f, &path, lang);
                }
            }
        }
        assert_eq!(replay_snapshot(&dir), before);
        if present {
            assert_eq!(fs::read_dir(&dir).unwrap().count(), REPLAY_FILES.len());
        } else {
            assert!(!dir.try_exists().unwrap());
        }
    }
}

#[cfg(windows)]
#[test]
fn windows_replay_cache_aliases_are_protected() {
    use crate::export_gate::{ExportKind, check_export_target};

    let f = Fixture::new();
    let dir = f.root.join("exports");
    seed_replay_cache(&dir);
    let before = replay_snapshot(&dir);
    let verbatim = dir.canonicalize().unwrap();
    for name in REPLAY_FILES {
        for path in [dir.join(format!("{name}.")), dir.join(format!("{name}  ")), verbatim.join(name)] {
            assert_replay_protected(&f, &path, Lang::En);
        }
        // Exercise UNC parsing without ever opening a network path.
        for prefix in [r"\\server\share", r"\\?\UNC\SERVER\share"] {
            let path = Path::new(prefix).join(name);
            for kind in [ExportKind::Config, ExportKind::Share, ExportKind::Zip(None)] {
                let err = check_export_target(&path, kind, Lang::En).unwrap_err();
                assert_eq!(err.to_string(), text(DeployText::ProtectedTarget, Lang::En));
            }
        }
    }
    assert_eq!(replay_snapshot(&dir), before);
    assert_eq!(fs::read_dir(dir).unwrap().count(), REPLAY_FILES.len());
}

#[test]
fn similar_bin_exports_succeed_but_cfg_helpers_still_protect_heroes_temp() {
    let f = Fixture::new();
    let path = f.root.join("FM27EngineTuner.optc_cache_copy.bin");
    export_levers_to_path(&path, "cfg").unwrap();
    assert_eq!(fs::read(&path).unwrap(), b"cfg");
    export_share_json(&path, "{}", Lang::En).unwrap();
    assert_eq!(fs::read(&path).unwrap(), b"{}");
    f.export(&path, Lang::En).unwrap();
    let mut zip = ZipArchive::new(File::open(path).unwrap()).unwrap();
    assert!(zip.by_name(REL_LEVERS_CFG).is_ok());

    let tmp = f.root.join("heroes.cfg.tmp");
    fs::write(&tmp, b"editing").unwrap();
    assert_cfg_protected(&f.root.join("heroes.txt"), Lang::En);
    assert_eq!(fs::read(tmp).unwrap(), b"editing");
}

#[test]
fn deploy_preserves_replay_cache_or_absence_and_zip_omits_runtime_files() {
    for prefix in [
        "",
        #[cfg(target_os = "macos")]
        "FM27-BepInEx",
    ] {
        let mut f = Fixture::new();
        let base = f.game.join(prefix);
        fs::create_dir_all(&base).unwrap();
        f.heroes = heroes_path(&f.game);
        let plugin = base.join(REL_LEVERS_CFG).parent().unwrap().to_path_buf();
        assert_eq!(f.heroes.parent(), Some(plugin.as_path()));
        for present in [false, true] {
            if present {
                seed_replay_cache(&plugin);
                // A local mod source can also contain runtime files.
                seed_replay_cache(f.root.join("source").join(REL_LEVERS_CFG).parent().unwrap());
            }
            let before = replay_snapshot(&plugin);
            assert!(before.iter().all(|file| file.is_some() == present));
            let cfg = LeverConfig::balanced().serialize();
            let out = deploy_to_fm27_folder(&f.origin, &cfg, &f.game).unwrap();
            assert!(out.plugin_installed);
            assert_eq!(out.plugin_dir, plugin);
            assert_eq!(fs::read_to_string(plugin.join(FILE_LEVERS_CFG)).unwrap(), cfg);
            assert_eq!(replay_snapshot(&plugin), before);

            f.export(&f.out, Lang::En).unwrap();
            let mut zip = f.archive();
            assert!(zip.by_name(REL_LEVERS_CFG).is_ok());
            for i in 0..zip.len() {
                let entry = zip.by_index(i).unwrap();
                let name = entry.name().to_ascii_lowercase();
                for suffix in [".bin", ".bin.tmp", ".bin.lock"] {
                    assert!(!name.ends_with(suffix), "{name}");
                }
            }
            assert_eq!(replay_snapshot(&plugin), before);
        }
    }
}

#[test]
fn config_commit_failure_rolls_back_dlls_without_touching_replay_cache() {
    use crate::deploy_commit::{CommitFault, DeployTarget, DllRole, DllSpec, commit_coordinated_deploy};

    let f = Fixture::new();
    let plugin = f.heroes.parent().unwrap();
    seed_replay_cache(plugin);
    let before = replay_snapshot(plugin);
    let cfg = plugin.join(FILE_LEVERS_CFG);
    fs::write(&cfg, "# original\n").unwrap();
    fs::write(plugin.join(FILE_NATIVE_DLL), b"old hook").unwrap();
    let specs = [
        DllSpec { file_name: FILE_NATIVE_DLL, bytes: b"new hook", role: DllRole::NativeHook },
        DllSpec { file_name: FILE_CSHARP_DLL, bytes: b"new loader", role: DllRole::RequiredLoader },
    ];
    let target = DeployTarget {
        dest_dir: plugin,
        dest_cfg: &cfg,
        native_hook_name: FILE_NATIVE_DLL,
        cfg_text: "# replacement\n",
        lang: Lang::En,
    };
    let err = commit_coordinated_deploy::<HookFeature>(
        &target, Some(&specs), &[], |_| Vec::new(), CommitFault::CommitCfg,
    )
    .unwrap_err();
    assert_eq!(err.root_cause().to_string(), "injected config commit failure");
    assert_eq!(fs::read(cfg).unwrap(), b"# original\n");
    assert_eq!(fs::read(plugin.join(FILE_NATIVE_DLL)).unwrap(), b"old hook");
    assert!(!plugin.join(FILE_CSHARP_DLL).try_exists().unwrap());
    assert_eq!(replay_snapshot(plugin), before);
}

#[test]
fn zip_without_game_folder_rejects_plugin_components_but_exports_elsewhere() {
    let f = Fixture::new();
    let plugin = f.game.join("bEpInEX/PLUGINS/fM27EngineTUNER");
    let out = plugin.join("x.zip");
    let export = |path: &Path| package_mod_zip(&f.origin, "", path, None, Lang::En);
    let (_, decision) = export(&f.out).unwrap();
    assert_eq!(decision, ZipHeroes::SkipNoFolder);
    assert!(f.archive().by_name(REL_HEROES_IMPORT).is_err());
    assert_eq!(export(&out).unwrap_err().to_string(), text(DeployText::PluginTarget, Lang::En));
    assert!(!plugin.exists());
    fs::create_dir_all(&plugin).unwrap();
    fs::write(&out, b"original").unwrap();
    assert!(export(&out).is_err());
    assert_eq!(fs::read(&out).unwrap(), b"original");
    let other = f.root.join("other/BePINEx/skip/../plugins/FM27EngineTuner/sub/x.zip");
    assert!(f.export(&other, Lang::En).is_err());
    assert!(!f.root.join("other").exists());
}

#[test]
fn share_rejection_matches_both_cfg_messages_and_io_errors_keep_their_prefix() {
    let f = Fixture::new();
    for lang in Lang::ALL {
        let share = export_share_json(&f.heroes, "{}", lang).unwrap_err().to_string();
        for at in [HookRefusal::ExportLevers, HookRefusal::ExportProfileCfg] {
            let (message, _) = export_selected_cfg(&f.heroes, "", lang, at).unwrap_err();
            assert_eq!(share, message);
        }
    }
    let error = export_share_json(&f.root, "{}", Lang::En).unwrap_err();
    assert!(error.to_string().starts_with("Write failed: "));
}

#[test]
fn zip_attribute_warning_starts_its_own_line_after_hero_notice() {
    let heroes = ZipHeroes::Include("hero_player 7 steady".into());
    for lang in Lang::ALL {
        let msg = heroes.completion(lang, 6, 70, HeroDesk::default().edit_status(), Some("warning".into()));
        let note = heroes.notice(lang).unwrap();
        assert!(msg.ends_with(&format!("\n{note}\nwarning")), "{msg}");
    }
}

#[test]
fn zip_rejects_plugin_tree_even_before_installation_and_cfg_protects_derived_temp() {
    let f = Fixture::new();
    let plugin = f.heroes.parent().unwrap();
    let out = plugin.join("mod.zip");
    for path in [
        &out,
        &plugin.join("child/another.zip"),
        &f.game
            .join("BepInEx/plugins/other/../FM27ENGINETUNER/test.zip"),
    ] {
        let err = f.export(path, Lang::En).unwrap_err();
        assert_eq!(err.to_string(), text(DeployText::PluginTarget, Lang::En));
        assert!(!plugin.exists());
    }
    f.install(b"hero_mode off");
    fs::write(&out, b"original").unwrap();
    assert!(f.export(&out, Lang::En).is_err());
    assert_eq!(fs::read(&out).unwrap(), b"original");
    let temp = f.heroes.with_extension("cfg.tmp");
    fs::write(&temp, b"editing").unwrap();
    for at in [HookRefusal::ExportLevers, HookRefusal::ExportProfileCfg] {
        assert!(export_selected_cfg(&plugin.join("heroes.txt"), "bad", Lang::En, at).is_err());
        assert_eq!(fs::read(&temp).unwrap(), b"editing");
        let safe = plugin.join("heroes-custom.cfg");
        export_selected_cfg(&safe, "cfg", Lang::En, at).unwrap();
        assert_eq!(fs::read(safe).unwrap(), b"cfg");
    }
    let json = plugin.join("heroes.json");
    export_share_json(&json, "{}", Lang::En).unwrap();
    assert_eq!(fs::read(json).unwrap(), b"{}");
    let near = plugin
        .with_file_name("FM27EngineTuner-copy")
        .join("heroes.cfg.zip");
    f.export(&near, Lang::En).unwrap();
    assert!(near.is_file());
}

#[test]
fn zip_uses_only_a_canonical_copy_including_when_off_and_localizes_its_comment() {
    let f = Fixture::new();
    for mode in ["on", "off"] {
        let original =
            format!("# preface\nhero_mode {mode}\nhero_player 7 steady drib=30 # my notes\n");
        f.install(original.as_bytes());
        let modified = fs::metadata(&f.heroes).unwrap().modified().unwrap();
        let canonical = HeroConfig::parse_strict(&original).unwrap().serialize();
        for lang in Lang::ALL {
            let result = f.export(&f.out, lang).unwrap();
            assert_eq!(result, ZipHeroes::Include(canonical.clone()));
            assert!(
                result
                    .notice(lang)
                    .unwrap()
                    .contains(vocab::player_id_label(lang))
            );
            let mut zip = f.archive();
            assert_eq!(zip.len(), 6);
            assert_eq!(
                zip.comment(),
                text(DeployText::ZipHeroesImportNote, lang).as_bytes()
            );
            let mut read = |path| {
                let mut s = String::new();
                zip.by_name(path).unwrap().read_to_string(&mut s).unwrap();
                s
            };
            assert_eq!(
                read("BepInEx/plugins/FM27EngineTuner/heroes.import.cfg"),
                canonical
            );
            assert_eq!(read(REL_LEVERS_CFG), "remap 38 2 -65 -50 100\n");
            for path in [REL_CSHARP_DLL, REL_NATIVE_DLL, REL_README_MD, REL_LICENSE] {
                assert_eq!(read(path), path);
            }
            f.assert_untouched(original.as_bytes(), modified);
        }
    }
}

#[test]
fn zip_omits_empty_missing_invalid_and_unreadable_without_using_backups() {
    let f = Fixture::new();
    let check = |expected: ZipHeroes, notice| {
        let got = f.export(&f.out, Lang::En).unwrap();
        assert_eq!(got, expected);
        assert_eq!(got.notice(Lang::En), notice);
        let mut zip = f.archive();
        assert!(zip.comment().is_empty());
        assert!(zip.by_name(REL_HEROES_IMPORT).is_err());
        assert_eq!(zip.len(), 5);
    };
    let (_, no_folder) = package_mod_zip(&f.origin, "", &f.out, None, Lang::En).unwrap();
    assert_eq!(no_folder, ZipHeroes::SkipNoFolder);
    assert!(no_folder.notice(Lang::En).is_none());
    assert_eq!(f.archive().len(), 5);
    check(ZipHeroes::SkipEmpty, None);
    assert!(!f.heroes.parent().unwrap().exists());
    f.install(b"hero_mode on\nhero_preset showman 98 70 70 25 6 off 33 none PMtt\n");
    check(ZipHeroes::SkipEmpty, None);
    let backup = f.heroes.with_extension("cfg.bak");
    fs::write(&backup, b"hero_player 9 steady").unwrap();
    for bytes in [b"unknown 7".as_slice(), b"\xff\xfe"] {
        f.install(bytes);
        check(
            ZipHeroes::SkipInvalid,
            Some(text(DeployText::ZipHeroesSkippedInvalid, Lang::En).into()),
        );
        assert_eq!(fs::read(&f.heroes).unwrap(), bytes);
    }
    fs::remove_file(&f.heroes).unwrap();
    check(ZipHeroes::SkipEmpty, None);
    assert!(!f.heroes.exists());
    fs::create_dir(&f.heroes).unwrap();
    check(
        ZipHeroes::SkipReadFailed,
        Some(text(DeployText::ZipHeroesReadFailed, Lang::En).into()),
    );
    assert!(f.heroes.is_dir());
    assert_eq!(fs::read(backup).unwrap(), b"hero_player 9 steady");
}

#[test]
fn one_fresh_snapshot_drives_summary_and_export_but_does_not_rebase_edits() {
    let f = Fixture::new();
    f.install(b"hero_mode off\nhero_player 7 steady # original\n");
    let cfg = LeverConfig::balanced();
    let mut desk = f.open();
    let a = desk.fingerprint().unwrap().clone();
    desk.refresh_deploy(Lang::En);
    assert_eq!(
        desk.deploy.as_ref().unwrap().row,
        DeployHeroesRow::Kept {
            players: 1,
            mode: HeroMode::Off
        }
    );
    let mut b = String::from("hero_mode on\n");
    for id in 11..17 {
        b.push_str(&format!("hero_player {id} steady carry=1 # changed\n"));
    }
    f.install(b.as_bytes());
    let current = HeroConfig::parse_strict(&b).unwrap();
    desk.refresh_deploy(Lang::En);
    let summary = desk.deploy.as_ref().unwrap();
    assert!(
        matches!(&summary.row, DeployHeroesRow::ChangedSinceRead {read_at} if !read_at.is_empty())
    );
    assert_eq!(
        summary.match_change_note,
        crate::hero_text::fill(crate::hero_text::HeroText::MatchChangeNote, Lang::En, &[])
    );
    assert_eq!(
        summary.not_limited(&cfg).unwrap().hero,
        Some((HeroMode::On, 6))
    );
    assert_eq!(
        summary.warnings,
        current.validate_lang(Lang::En).warnings[..4]
    );
    assert_eq!(
        f.export(&f.out, Lang::En).unwrap(),
        ZipHeroes::Include(current.serialize())
    );
    let mut copy = String::new();
    f.archive()
        .by_name(REL_HEROES_IMPORT)
        .unwrap()
        .read_to_string(&mut copy)
        .unwrap();
    assert_eq!(copy, current.serialize());
    assert_eq!(desk.fingerprint(), Some(&a));
    assert_eq!(desk.config().unwrap().players[0].uid, 7);
    let edit = desk.plan_set_note(7, "based on A").unwrap();
    assert_eq!(edit.run(Lang::En).unwrap_err(), HeroFileError::Conflict);
    assert_eq!(fs::read_to_string(&f.heroes).unwrap(), b);
}

#[test]
fn zip_reports_drafts_and_background_work_at_snapshot_time() {
    let f = Fixture::new();
    f.install(b"hero_mode on\nhero_player 7 steady # saved");
    let mut desk = f.open();
    let export = |desk: &HeroDesk| {
        let edits = desk.edit_status();
        let (summary, heroes) = package_mod_zip(&f.origin, "", &f.out, desk.path(), Lang::En).unwrap();
        let msg = heroes.completion(Lang::En, summary.entry_count, 1, edits, None);
        let mut copy = String::new();
        f.archive().by_name(REL_HEROES_IMPORT).unwrap().read_to_string(&mut copy).unwrap();
        assert!(copy.contains("saved") && !copy.contains("draft"));
        msg
    };
    assert_eq!(export(&desk).lines().count(), 2);
    desk.roster.row_note = Some((7, "draft".into()));
    let draft = export(&desk);
    assert!(draft.contains("unsaved") && draft.contains("only saved"), "{draft}");
    assert_eq!(desk.note_seed(7), "draft");
    assert_eq!(fs::read(&f.heroes).unwrap(), b"hero_mode on\nhero_player 7 steady # saved");
    let read = desk.begin_reload().unwrap();
    let both = export(&desk);
    let line = both.lines().nth(2).unwrap();
    assert!(line.contains("being read") && line.contains("unsaved") && line.contains("only saved"));
    desk.finish_read(&read, read.run(Lang::En), SystemTime::now());
    desk.roster.row_note = None;
    let read = desk.begin_reload().unwrap();
    let reading = export(&desk);
    assert!(reading.contains("being read") && reading.contains("only saved"), "{reading}");
    desk.finish_read(&read, read.run(Lang::En), SystemTime::now());
    let _write = desk.plan_set_mode(HeroMode::Observe).unwrap();
    let writing = export(&desk);
    assert!(writing.contains("being saved") && writing.contains("only saved"), "{writing}");
}

#[test]
fn open_deploy_tracks_write_and_followup_read_without_refresh() {
    let f = Fixture::new();
    f.install(b"hero_mode on\nhero_player 7 steady");
    let mut desk = f.open();
    desk.refresh_deploy(Lang::En);
    let job = desk.plan_set_mode(HeroMode::Observe).unwrap();
    assert_eq!(desk.edit_status().activity, Some(HeroActivity::Writing));
    let Completion::Read(read) = desk.finish_write(&job, job.run(Lang::En)) else { panic!() };
    assert_eq!(desk.edit_status().activity, Some(HeroActivity::Reading));
    assert_eq!(desk.deploy.as_ref().unwrap().row, DeployHeroesRow::Kept {
        players: 1,
        mode: HeroMode::On,
    });
    desk.finish_read(&read, read.run(Lang::En), SystemTime::now());
    assert_eq!(desk.edit_status().activity, None);
}

#[test]
fn open_deploy_tracks_star_undo_redo_without_rereading_heroes() {
    use fm27_tuner_core::StarFlairMode;
    let f = Fixture::new();
    f.install(b"hero_mode on\nhero_player 7 steady");
    let mut desk = f.open();
    let mut cfg = LeverConfig::balanced();
    cfg.star_flair.mode = StarFlairMode::VanillaCap;
    desk.refresh_deploy(Lang::En);
    f.install(b"hero_mode off");
    for (mode, expected) in [
        (StarFlairMode::Off, None),
        (StarFlairMode::VanillaCap, Some(StarFlairMode::VanillaCap)),
    ] {
        cfg.star_flair.mode = mode;
        let scope = desk.deploy.as_ref().unwrap().not_limited(&cfg).unwrap();
        assert_eq!(scope.star, expected);
        assert_eq!(scope.hero, Some((HeroMode::On, 1)));
    }
}

#[test]
fn summary_separates_missing_invalid_read_error_drafts_and_pending_jobs() {
    let f = Fixture::new();
    let cfg = LeverConfig::balanced();
    let mut desk = HeroDesk::default();
    desk.refresh_deploy(Lang::En);
    assert_eq!(desk.deploy.as_ref().unwrap().row, DeployHeroesRow::NoFolder);
    f.install(b"hero_mode on\nhero_player 7 steady carry=1");
    assert!(desk.change_folder(&f.game, false));
    let read = desk.begin_reload().unwrap();
    desk.refresh_deploy(Lang::En);
    assert_eq!(
        desk.edit_status().activity,
        Some(HeroActivity::Reading)
    );
    desk.finish_read(&read, read.run(Lang::En), SystemTime::now());
    desk.roster.row_note = Some((7, "draft".into()));
    let job = desk.plan_set_mode(HeroMode::Observe).unwrap();
    desk.refresh_deploy(Lang::En);
    let pending = desk.deploy.as_ref().unwrap();
    assert_eq!(desk.edit_status().activity, Some(HeroActivity::Writing));
    assert!(desk.edit_status().has_draft);
    assert_eq!(pending.warnings.len(), 1);
    let Completion::Read(read) = desk.finish_write(&job, job.run(Lang::En)) else {
        panic!()
    };
    desk.refresh_deploy(Lang::En);
    assert_eq!(
        desk.edit_status().activity,
        Some(HeroActivity::Reading)
    );
    desk.finish_read(&read, read.run(Lang::En), SystemTime::now());
    desk.refresh_deploy(Lang::En);
    let summary = desk.deploy.as_ref().unwrap();
    assert_eq!(
        summary.row,
        DeployHeroesRow::Kept {
            players: 1,
            mode: HeroMode::Observe
        }
    );
    assert_eq!(desk.edit_status().activity, None);
    assert!(desk.edit_status().has_draft);
    f.install(b"unknown directive");
    desk.refresh_deploy(Lang::En);
    let invalid = desk.deploy.as_ref().unwrap();
    assert_eq!(invalid.row, DeployHeroesRow::Invalid);
    assert!(invalid.warnings.is_empty());
    assert!(invalid.not_limited(&cfg).is_none());
    fs::remove_file(&f.heroes).unwrap();
    desk.refresh_deploy(Lang::En);
    assert_eq!(desk.deploy.as_ref().unwrap().row, DeployHeroesRow::NoFile);
    fs::create_dir(&f.heroes).unwrap();
    desk.refresh_deploy(Lang::En);
    assert_eq!(
        desk.deploy.as_ref().unwrap().row,
        DeployHeroesRow::ReadFailed
    );
}

#[test]
fn first_deploy_requests_a_read_and_only_adding_a_player_creates_the_file() {
    let f = Fixture::new();
    let mut desk = f.open();
    assert_eq!(desk.file(), &DeskFile::NoPluginDir);
    let cfg = LeverConfig::balanced();
    deploy_to_fm27_folder(&f.origin, &cfg.serialize(), &f.game).unwrap();
    let job = desk.after_deploy(Lang::En).unwrap();
    desk.finish_read(&job, job.run(Lang::En), SystemTime::now());
    assert_eq!(desk.file(), &DeskFile::Missing);
    assert!(desk.after_deploy(Lang::En).is_none());
    assert!(!f.heroes.exists());
    let add = desk
        .plan_add("21", "first", HeroPresetKind::Steady)
        .unwrap();
    assert!(add.run(Lang::En).unwrap().created);
    assert!(
        fs::read_to_string(&f.heroes)
            .unwrap()
            .contains("hero_player 21")
    );
}

#[test]
fn old_hook_accepts_legacy_cfg_and_the_post_deploy_check_reads_the_actual_dll() {
    let f = Fixture::new();
    let original = b"hero_mode on\nhero_player 7 steady\n";
    f.install(original);
    let dll = f.game.join(REL_NATIVE_DLL);
    fs::write(f.game.join(REL_CSHARP_DLL), b"MZ_OLD_LOADER").unwrap();
    fs::write(
        &dll,
        synthetic_pe(&["fm27_hook_start", "fm27_hook_players_skipped_scope"]),
    )
    .unwrap();
    let mut desk = f.open();
    let cfg = LeverConfig::balanced();
    let legacy = cfg.serialize();
    let old = ModAssetOrigin::External(f.root.join("empty"));
    let outcome = deploy_to_fm27_folder(&old, &legacy, &f.game).unwrap();
    assert!(outcome.hook_missing_features.is_empty());
    assert_eq!(
        fs::read_to_string(f.game.join(REL_LEVERS_CFG)).unwrap(),
        legacy
    );
    assert!(desk.after_deploy(Lang::En).is_none());
    assert_eq!(desk.deploy.as_ref().unwrap().hook, HookHeroSupport::Missing);
    fs::write(
        f.root.join("source").join(REL_NATIVE_DLL),
        synthetic_pe(&["fm27_hook_hero_boosts"]),
    )
    .unwrap();
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        let _lock = File::options().read(true).share_mode(1).open(&dll).unwrap();
        let outcome = deploy_to_fm27_folder(&f.origin, &legacy, &f.game).unwrap();
        assert!(outcome.skipped_locked_dlls);
        assert!(desk.after_deploy(Lang::En).is_none());
        assert_eq!(desk.deploy.as_ref().unwrap().hook, HookHeroSupport::Missing);
    }
    deploy_to_fm27_folder(&f.origin, &legacy, &f.game).unwrap();
    assert!(desk.after_deploy(Lang::En).is_none());
    assert_eq!(
        desk.deploy.as_ref().unwrap().hook,
        HookHeroSupport::Supported
    );
    assert_eq!(fs::read(&f.heroes).unwrap(), original);
}

#[test]
fn initial_read_from_before_install_cannot_undo_the_post_install_read() {
    let f = Fixture::new();
    let cfg = LeverConfig::balanced();
    let mut desk = HeroDesk::for_game_dir(Some(&f.game));
    let old = desk.begin_reload().unwrap();
    let load = old.run(Lang::En);
    deploy_to_fm27_folder(&f.origin, &cfg.serialize(), &f.game).unwrap();
    let new = desk.after_deploy(Lang::En).unwrap();
    assert!(matches!(
        desk.finish_read(&old, load, SystemTime::now()),
        Completion::Ignored
    ));
    desk.finish_read(&new, new.run(Lang::En), SystemTime::now());
    assert_eq!(desk.file(), &DeskFile::Missing);
    assert!(!f.heroes.exists());
}

#[test]
fn selected_cfg_still_respects_existing_star_guard_in_both_actions() {
    let f = Fixture::new();
    let dll = f.root.join(FILE_NATIVE_DLL);
    fs::write(dll, synthetic_pe(&["fm27_hook_start"])).unwrap();
    let mut cfg = LeverConfig::balanced();
    cfg.star_flair.mode = fm27_tuner_core::StarFlairMode::VanillaCap;
    let path = f.root.join(FILE_LEVERS_CFG);
    for at in [HookRefusal::ExportLevers, HookRefusal::ExportProfileCfg] {
        let (message, reveal) =
            export_selected_cfg(&path, &cfg.serialize(), Lang::En, at).unwrap_err();
        assert!(message.contains(vocab::star_flair_feature_name(Lang::En)));
        assert_eq!(reveal.as_ref(), Some(&f.root));
        assert!(!path.exists());
    }
}

#[cfg(windows)]
#[test]
fn windows_paths_for_the_same_plugin_or_hero_file_are_protected() {
    let f = Fixture::new();
    f.install(b"hero_mode off");
    let plugin = f.heroes.parent().unwrap();
    let verbatim = plugin.canonicalize().unwrap();
    let network = Path::new(r"\\server\share\plugins");
    let network_out = Path::new(r"\\?\UNC\SERVER\share\plugins\mod.zip");
    let kind = crate::export_gate::ExportKind::Zip(Some(network));
    assert!(crate::export_gate::check_export_target(network_out, kind, Lang::En).is_err());
    let target = verbatim.join("mod.zip");
    assert!(f.export(&target, Lang::En).is_err());
    assert!(!target.exists());
    let dotted = plugin.join("heroes.cfg.");
    assert_eq!(fs::read(&dotted).unwrap(), b"hero_mode off");
    assert!(export_share_json(&dotted, "{}", Lang::En).is_err());
    assert_eq!(fs::read(&f.heroes).unwrap(), b"hero_mode off");
}

#[cfg(windows)]
#[test]
fn post_deploy_read_depends_on_folder_creation_even_on_dll_failure() {
    use std::os::windows::fs::OpenOptionsExt;
    let f = Fixture::new();
    let mut desk = f.open();
    let cfg = LeverConfig::balanced();
    let deploy = || deploy_to_fm27_folder(&f.origin, &cfg.serialize(), &f.game);
    let blocked = f.game.join("BepInEx");
    fs::write(&blocked, b"occupied").unwrap();
    assert!(deploy().is_err());
    assert!(desk.after_deploy(Lang::En).is_none());
    assert!(!f.heroes.exists());
    fs::remove_file(blocked).unwrap();
    let _lock = File::options()
        .read(true)
        .share_mode(0)
        .open(f.root.join("source").join(REL_NATIVE_DLL))
        .unwrap();
    assert!(deploy().is_err());
    assert!(f.heroes.parent().unwrap().is_dir());
    let read = desk.after_deploy(Lang::En).unwrap();
    desk.finish_read(&read, read.run(Lang::En), SystemTime::now());
    assert_eq!(desk.file(), &DeskFile::Missing);
    assert!(!f.heroes.exists());
}

#[test]
fn deploy_and_zip_include_optional_panel_dll_without_touching_heroes() {
    let f = Fixture::new();
    f.install(b"hero_mode on\nhero_player 77 showman\n");
    let panel_src = f.root.join("source").join(REL_PANEL_DLL);
    let cfg = LeverConfig::balanced().serialize();
    let status_without_panel = inspect_external_mod_source(&f.root.join("source"));
    assert!(!status_without_panel.has_panel_dll(), "has_panel_dll must be false when REL_PANEL_DLL is absent");
    fs::write(&panel_src, b"").unwrap();
    let status_empty_panel = inspect_external_mod_source(&f.root.join("source"));
    assert!(!status_empty_panel.has_panel_dll(), "has_panel_dll must be false when REL_PANEL_DLL is 0 bytes");
    fs::write(&panel_src, b"MZ-panel-dll-payload").unwrap();

    let status_with_panel = inspect_external_mod_source(&f.root.join("source"));
    assert!(status_with_panel.has_panel_dll(), "has_panel_dll must be true when REL_PANEL_DLL is present");
    let out = deploy_to_fm27_folder(&f.origin, &cfg, &f.game).unwrap();
    assert!(out.wrote_dlls);
    assert!(out.plugin_installed);
    assert_eq!(
        fs::read(out.plugin_dir.join(FILE_PANEL_DLL)).unwrap(),
        b"MZ-panel-dll-payload"
    );
    assert_eq!(
        fs::read(&f.heroes).unwrap(),
        b"hero_mode on\nhero_player 77 showman\n"
    );

    let (summary, _) = package_mod_zip(&f.origin, &cfg, &f.out, Some(&f.heroes), Lang::En).unwrap();
    assert_eq!(summary.entry_count, 7);
    let mut zip = ZipArchive::new(File::open(&f.out).unwrap()).unwrap();
    let mut names = Vec::new();
    for i in 0..zip.len() {
        names.push(zip.by_index(i).unwrap().name().to_string());
    }
    assert!(names.iter().any(|n| n == REL_PANEL_DLL));
    assert!(names.iter().any(|n| n == REL_HEROES_IMPORT));
    assert!(names.iter().any(|n| n == REL_CSHARP_DLL));
    assert!(names.iter().any(|n| n == REL_NATIVE_DLL));
}

#[cfg(windows)]
#[test]
fn locked_existing_two_dll_install_hot_reloads_levers_with_optional_panel_source() {
    use std::os::windows::fs::OpenOptionsExt;

    let f = Fixture::new();
    let plugin = f.game.join("BepInEx").join("plugins").join("FM27EngineTuner");
    fs::create_dir_all(&plugin).unwrap();
    fs::write(plugin.join(FILE_CSHARP_DLL), b"OLD_LOADER").unwrap();
    fs::write(plugin.join(FILE_NATIVE_DLL), b"OLD_HOOK").unwrap();
    fs::write(plugin.join(FILE_LEVERS_CFG), LeverConfig::balanced().serialize()).unwrap();
    f.install(b"hero_mode on\nhero_player 77 showman\n");

    let panel_src = f.root.join("source").join(REL_PANEL_DLL);
    fs::write(&panel_src, b"MZ-panel-dll-payload").unwrap();

    let _lock = fs::OpenOptions::new()
        .read(true)
        .share_mode(0x1)
        .open(plugin.join(FILE_NATIVE_DLL))
        .unwrap();

    let next_cfg = LeverConfig::from_preset(fm27_tuner_core::BuiltinPreset::Gentle50).serialize();
    let out = deploy_to_fm27_folder(&f.origin, &next_cfg, &f.game).unwrap();
    assert!(out.skipped_locked_dlls);
    assert!(!out.wrote_dlls);
    assert!(out.plugin_installed);
    assert!(!plugin.join(FILE_PANEL_DLL).exists());
    assert_eq!(fs::read_to_string(plugin.join(FILE_LEVERS_CFG)).unwrap(), next_cfg);
    assert_eq!(fs::read(&f.heroes).unwrap(), b"hero_mode on\nhero_player 77 showman\n");
}
