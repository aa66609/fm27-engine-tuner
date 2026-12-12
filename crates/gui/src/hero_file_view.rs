use crate::hero_roster::Edit;
use crate::hero_text::{HeroText, fill, text};
use crate::packager::PLUGIN_DIR_NAME;
use fm27_tuner_core::{
    HEROES_CFG_FILE_NAME, HeroConfig, HeroFileError, HeroFileFingerprint, HeroFileInvalid, HeroFileIoError,
    HeroFileOutcome, HeroFileState, HeroMode, Lang, apply_to_config, read_snapshot, replace_if_unchanged,
    vocab,
};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, SystemTime};

pub const CREATE_MODE: HeroMode = HeroMode::Observe;
pub const HERO_WRITE_TIMEOUT: Duration = Duration::from_secs(5);

pub fn heroes_path(game_dir: &Path) -> PathBuf {
    game_dir
        .join("BepInEx")
        .join("plugins")
        .join(PLUGIN_DIR_NAME)
        .join(HEROES_CFG_FILE_NAME)
}

#[derive(Debug, PartialEq, Eq)]
pub enum DeskFile {
    NoFolder,
    Pending,
    NoPluginDir,
    ReadError(HeroFileError),
    SavedReadError(HeroFileIoError),
    SavedInvalid(HeroFileInvalid),
    Missing,
    Valid(HeroConfig),
    Invalid(HeroFileInvalid),
}

impl DeskFile {
    pub fn message(&self, lang: Lang) -> Option<String> {
        let key = match self {
            Self::NoFolder => HeroText::NeedFolder,
            Self::NoPluginDir => HeroText::NeedPlugin,
            Self::Pending => return Some(text(HeroText::Pending, lang).into()),
            Self::SavedReadError(io) => return Some(Self::saved_read_error(io, lang)),
            Self::SavedInvalid(invalid) => {
                let details = match invalid {
                    HeroFileInvalid::NotUtf8 => text(HeroText::NotUtf8, lang).to_owned(),
                    HeroFileInvalid::LoneCarriageReturn => text(HeroText::LoneCr, lang).to_owned(),
                    HeroFileInvalid::Parse(errors) => errors
                        .iter()
                        .map(|e| {
                            let line = e.line.to_string();
                            let args = [("line", line.as_str()), ("message", e.message.as_str())];
                            fill(HeroText::InvalidLine, lang, &args)
                        })
                        .collect::<Vec<_>>()
                        .join("\n"),
                };
                return Some(format!("{}\n{details}", text(HeroText::SavedInvalid, lang)));
            }
            Self::ReadError(error) => {
                return Some(format!(
                    "{}\n{}",
                    text(HeroText::Pending, lang),
                    error.message(lang)
                ));
            }
            Self::Invalid(invalid) => return Some(invalid.message(lang)),
            Self::Valid(_) => return None,
            Self::Missing => HeroText::Empty,
        };
        Some(fill(
            key,
            lang,
            &[
                ("apply", vocab::deploy_action(lang)),
                ("mode", vocab::hero_mode_name(CREATE_MODE, lang)),
            ],
        ))
    }

    pub fn saved_read_error(io: &HeroFileIoError, lang: Lang) -> String {
        let cause = match io.os_code {
            Some(code) => format!("{:?}, os error {code}", io.kind),
            None => format!("{:?}", io.kind),
        };
        format!(
            "{} ({cause})\n{}",
            text(HeroText::SavedReadError, lang),
            text(HeroText::Pending, lang),
        )
    }
}

pub enum Load<F> {
    Snapshot(HeroFileState, F),
    NoPluginDir,
    Error(HeroFileError),
}

pub struct HeroFileView<F> {
    pub state: DeskFile,
    pub version: Option<(F, SystemTime)>,
}

impl<F> HeroFileView<F> {
    pub fn unread(state: DeskFile) -> Self {
        Self { state, version: None }
    }

    pub fn refresh_diagnostics(&mut self, load: Load<F>)
    where
        F: PartialEq,
    {
        if let Load::Snapshot(HeroFileState::Invalid(reason), fp) = load
            && let DeskFile::Invalid(old) | DeskFile::SavedInvalid(old) = &mut self.state
            && self.version.as_ref().is_none_or(|(previous, _)| *previous == fp)
        {
            *old = reason;
        }
    }

    pub fn from_read(load: Load<F>, at: SystemTime, reason: &ReadReason) -> Self {
        let saved = matches!(reason, ReadReason::Saved { changed: true, .. });
        match load {
            Load::NoPluginDir => Self::unread(DeskFile::NoPluginDir),
            Load::Error(HeroFileError::Io(io)) if saved => Self::unread(DeskFile::SavedReadError(io)),
            Load::Error(error) => Self::unread(DeskFile::ReadError(error)),
            Load::Snapshot(state, fingerprint) => Self {
                state: match state {
                    HeroFileState::Missing => DeskFile::Missing,
                    HeroFileState::Valid(cfg) => DeskFile::Valid(cfg),
                    HeroFileState::Invalid(reason) if saved => DeskFile::SavedInvalid(reason),
                    HeroFileState::Invalid(reason) => DeskFile::Invalid(reason),
                },
                version: Some((fingerprint, at)),
            },
        }
    }
}

pub enum Request {
    Read(ReadJob),
    Write(Arc<WriteRequest>),
}

pub enum Completion {
    Ignored,
    Done,
    Read(ReadJob),
}

pub struct WriteRequest {
    pub path: PathBuf,
    pub edit: Edit,
}

pub enum ReadReason {
    Reload,
    Language,
    Saved { write: Arc<WriteRequest>, changed: bool },
    Conflict(Arc<WriteRequest>),
}

pub struct ReadRequest {
    pub path: PathBuf,
    pub reason: ReadReason,
}

pub type ReadJob = Arc<ReadRequest>;

impl ReadRequest {
    pub fn run(&self, lang: Lang) -> Load<HeroFileFingerprint> {
        let path = &self.path;
        match read_snapshot(path, lang) {
            Ok(snap) if snap.state == HeroFileState::Missing && !path.parent().unwrap().is_dir() => {
                Load::NoPluginDir
            }
            Ok(snap) => Load::Snapshot(snap.state, snap.fingerprint),
            Err(error) => Load::Error(error),
        }
    }
}

pub struct WriteJob<F = HeroFileFingerprint> {
    pub request: Arc<WriteRequest>,
    pub base: HeroConfig,
    pub expected: F,
}

impl<F> WriteJob<F> {
    pub fn prepare(&self, lang: Lang) -> Result<HeroConfig, HeroFileError> {
        let mut config = self.base.clone();
        apply_to_config(&mut config, &self.request.edit.op(), lang)?;
        Ok(config)
    }
}

impl WriteJob {
    pub fn run(&self, lang: Lang) -> Result<HeroFileOutcome, HeroFileError> {
        let config = self.prepare(lang)?;
        replace_if_unchanged(
            &self.request.path,
            &self.expected,
            &config,
            lang,
            HERO_WRITE_TIMEOUT,
        )
    }
}
