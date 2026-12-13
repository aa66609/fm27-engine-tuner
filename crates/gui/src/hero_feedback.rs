use crate::hero_file_view::DeskFile;
use crate::hero_roster::{Edit, RemovedInfo};
use crate::hero_text::{HeroText, fill, text};
use crate::hero_tune::TuneField;
use fm27_tuner_core::{
    HeroBackup, HeroFileError, HeroFileIoError, HeroFileOutcome, HeroMode, HeroPresetKind, Lang, vocab,
};

#[derive(Debug, PartialEq, Eq)]
pub struct HeroDialog {
    pub edit: Edit,
    pub error: HeroFileError,
}

impl HeroDialog {
    pub fn message(&self, lang: Lang, file: &DeskFile) -> String {
        if self.error == HeroFileError::Conflict {
            file.message(lang)
                .unwrap_or_else(|| text(HeroText::ConflictReloaded, lang).into())
        } else {
            self.error.message(lang)
        }
    }
}

#[derive(Debug, PartialEq, Eq)]
pub enum HeroToast {
    Created(HeroMode),
    Added(u32, HeroPresetKind),
    Removed(RemovedInfo),
    TuneSkipped(u32, Vec<TuneField>),
    KeptExisting,
    SavedReadError(HeroFileIoError),
    PresetBusy { folder_pending: bool },
    Error(HeroFileError),
}

impl HeroToast {
    pub fn message(&self, lang: Lang) -> String {
        match self {
            Self::Created(mode) => fill(
                HeroText::Created,
                lang,
                &[("mode", vocab::hero_mode_name(*mode, lang))],
            ),
            Self::Added(uid, preset) => fill(
                HeroText::Added,
                lang,
                &[
                    ("uid", &uid.to_string()),
                    ("preset", vocab::hero_preset_name(*preset, lang)),
                ],
            ),
            Self::Removed(player) if player.note.is_empty() => fill(
                HeroText::RemovedUnnamed,
                lang,
                &[("uid", &player.uid.to_string())],
            ),
            Self::Removed(player) => fill(
                HeroText::Removed,
                lang,
                &[("name", &player.note), ("uid", &player.uid.to_string())],
            ),
            Self::TuneSkipped(uid, fields) => {
                let names = fields
                    .iter()
                    .map(|f| f.label(lang))
                    .collect::<Vec<_>>()
                    .join(text(HeroText::FieldSeparator, lang));
                fill(
                    HeroText::TuneSkipped,
                    lang,
                    &[("uid", &uid.to_string()), ("fields", &names)],
                )
            }
            Self::KeptExisting => text(HeroText::KeptExisting, lang).into(),
            Self::SavedReadError(io) => DeskFile::saved_read_error(io, lang),
            Self::PresetBusy { folder_pending: true } => text(HeroText::PresetFolder, lang).into(),
            Self::PresetBusy {
                folder_pending: false,
            } => text(HeroText::PresetBusy, lang).into(),
            Self::Error(HeroFileError::Rejected(messages)) => messages[0].clone(),
            Self::Error(error) => error.message(lang),
        }
    }
}

#[derive(Debug, Default, PartialEq, Eq)]
pub struct Feedback {
    pub toasts: Vec<HeroToast>,
    pub dialog: Option<HeroDialog>,
}

impl Feedback {
    pub fn clear_wait(&mut self) {
        self.toasts.retain(|t| !matches!(t, HeroToast::PresetBusy { .. }));
    }

    pub fn saved(&mut self, edit: &Edit, outcome: &HeroFileOutcome) {
        if !outcome.changed {
            return;
        }
        if outcome.created {
            self.toasts.push(HeroToast::Created(outcome.config.mode));
        } else if let Edit::Add { uid, preset, .. } | Edit::Readd(RemovedInfo { uid, preset, .. }) = edit {
            self.toasts.push(HeroToast::Added(*uid, *preset));
        } else if let Edit::Remove(player) = edit {
            self.toasts.push(HeroToast::Removed(player.clone()));
        }
        if outcome.backup == HeroBackup::KeptExisting {
            self.toasts.push(HeroToast::KeptExisting);
        }
    }

    pub fn failed(&mut self, edit: Edit, error: HeroFileError) {
        match error {
            HeroFileError::Busy
            | HeroFileError::ExistingInvalid(_)
            | HeroFileError::Conflict
            | HeroFileError::ChangedDuringWrite => {
                self.dialog = Some(HeroDialog { edit, error });
            }
            HeroFileError::ReservedUid(_)
            | HeroFileError::Full
            | HeroFileError::Rejected(_)
            | HeroFileError::Io(_) => self.toasts.push(HeroToast::Error(error)),
        }
    }
}

pub fn is_transient_hero_toast(toast: &HeroToast) -> bool {
    matches!(
        toast,
        HeroToast::Created(_) | HeroToast::Added(..) | HeroToast::TuneSkipped(..)
    )
}

pub fn bump_hero_toast_gen_if_idle(gen_id: &mut u64, toasts: &[HeroToast]) {
    if !toasts.iter().any(is_transient_hero_toast) {
        *gen_id = gen_id.wrapping_add(1);
    }
}

pub fn expire_transient_hero_toasts_if_visible(
    toasts: &mut Vec<HeroToast>,
    current_gen: u64,
    scheduled_gen: u64,
    dimmed_modal: bool,
) -> Option<bool> {
    if current_gen != scheduled_gen {
        return Some(false);
    }
    if dimmed_modal {
        return None;
    }
    let before = toasts.len();
    toasts.retain(|t| !is_transient_hero_toast(t));
    Some(toasts.len() != before)
}
