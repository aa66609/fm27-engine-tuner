use crate::hero_text::{HeroText, fill, text};
use crate::hero_tune::{TuneDraft, TuneField};
use fm27_tuner_core::{
    HeroConfig, HeroFileError, HeroFileOp, HeroMode, HeroPlayerEntry, HeroPresetKind, Lang,
    MAX_HERO_NOTE_CHARS, apply_to_config, is_reserved_hero_uid,
};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Instant;

#[derive(Debug, PartialEq, Eq)]
pub enum UidCheck {
    Empty,
    NotNumber,
    Reserved(u32),
    Duplicate(u32),
    Full,
    Ok(u32),
}

impl UidCheck {
    pub fn message(&self, lang: Lang) -> Option<String> {
        match self {
            Self::Empty | Self::Ok(_) => None,
            Self::NotNumber => Some(fill(HeroText::UidInvalid, lang, &[])),
            Self::Duplicate(_) => Some(text(HeroText::UidDuplicate, lang).into()),
            Self::Reserved(uid) => Some(HeroFileError::ReservedUid(*uid).message(lang)),
            Self::Full => Some(HeroFileError::Full.message(lang)),
        }
    }
}

pub fn note_fits(note: &str) -> bool {
    note.chars().count() <= MAX_HERO_NOTE_CHARS
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RemovedInfo {
    pub uid: u32,
    pub preset: HeroPresetKind,
    pub note: String,
    pub lost_overrides: usize,
    unsaved_tuning: usize,
}

impl From<&HeroPlayerEntry> for RemovedInfo {
    fn from(p: &HeroPlayerEntry) -> Self {
        Self {
            uid: p.uid,
            preset: p.preset,
            note: p.note.as_deref().unwrap_or("").to_owned(),
            lost_overrides: TuneField::ALL
                .iter()
                .filter(|field| field.stored(p).is_some())
                .count(),
            unsaved_tuning: 0,
        }
    }
}

impl RemovedInfo {
    pub fn with_tune(mut self, draft: Option<&TuneDraft>) -> Self {
        self.unsaved_tuning = draft
            .filter(|draft| draft.uid() == self.uid)
            .map_or(0, |draft| draft.changed_fields().len());
        self
    }

    pub fn warnings(&self, lang: Lang) -> Vec<String> {
        let reserved = is_reserved_hero_uid(self.uid);
        let key = match (reserved, self.lost_overrides) {
            (true, 0) => HeroText::ReservedNoOverrides,
            (false, 0) => HeroText::ReaddAtEnd,
            (true, _) => HeroText::ReservedRemoval,
            (false, _) => HeroText::LosesOverrides,
        };
        let mut lines = vec![fill(key, lang, &[("n", &self.lost_overrides.to_string())])];
        if self.unsaved_tuning > 0 {
            lines.push(fill(
                HeroText::LosesUnsavedTuning,
                lang,
                &[("n", &self.unsaved_tuning.to_string())],
            ));
        }
        if !reserved && !note_fits(&self.note) {
            lines.push(fill(
                HeroText::NoteTruncated,
                lang,
                &[("max", &MAX_HERO_NOTE_CHARS.to_string())],
            ));
        }
        lines
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Edit {
    Add {
        uid: u32,
        preset: HeroPresetKind,
        note: String,
    },
    SetPreset(u32, HeroPresetKind),
    SetNote(u32, HeroPresetKind, String),
    SetMode(HeroMode),
    Remove(RemovedInfo),
    Readd(RemovedInfo),
    Tune(TuneDraft),
}

impl Edit {
    pub fn summary(&self, lang: Lang) -> String {
        use fm27_tuner_core::vocab;

        let player = |uid: u32| format!("{} {uid}", vocab::player_id_label(lang));
        let label = |key| text(key, lang);
        let preset_name = |preset| vocab::hero_preset_name(preset, lang);
        match self {
            Self::Add { uid, preset, .. } => {
                format!("{} {} · {}", label(HeroText::Add), player(*uid), preset_name(*preset))
            }
            Self::SetPreset(uid, preset) => format!("{} · {}", player(*uid), preset_name(*preset)),
            Self::SetNote(uid, ..) => format!("{} · {}", player(*uid), label(HeroText::NoteHeader)),
            Self::SetMode(mode) => format!("{} · {}", label(HeroText::Title), vocab::hero_mode_name(*mode, lang)),
            Self::Remove(p) => format!("{} {}", label(HeroText::Remove), player(p.uid)),
            Self::Readd(p) => format!("{} {}", label(HeroText::Readd), player(p.uid)),
            Self::Tune(draft) => {
                let fields = draft.changed_fields().iter().map(|f| f.label(lang)).collect::<Vec<_>>();
                let fields = fields.join(label(HeroText::FieldSeparator));
                format!("{} · {} · {fields}", label(HeroText::Tune), player(draft.uid()))
            }
        }
    }

    pub fn apply(&self, config: &mut HeroConfig, lang: Lang) -> Result<(), HeroFileError> {
        let op = match self {
            Self::Tune(draft) => {
                draft.apply(config);
                return Ok(());
            }
            Self::SetMode(mode) => HeroFileOp::SetMode(*mode),
            Self::Remove(p) => HeroFileOp::Remove { uid: p.uid },
            Self::SetPreset(uid, preset) => HeroFileOp::SetPreset {
                uid: *uid,
                preset: *preset,
                note: None,
            },
            Self::Add { uid, preset, note }
            | Self::SetNote(uid, preset, note)
            | Self::Readd(RemovedInfo {
                uid, preset, note, ..
            }) => HeroFileOp::SetPreset {
                uid: *uid,
                preset: *preset,
                note: Some(note.clone()),
            },
        };
        apply_to_config(config, &op, lang)?;
        Ok(())
    }
}

#[derive(Debug, PartialEq, Eq)]
pub struct ArmedRemoval {
    pub player: RemovedInfo,
    pub at: Instant,
}

#[derive(Debug, PartialEq, Eq)]
pub struct PresetMenu {
    pub uid: Option<u32>,
    pub highlighted: HeroPresetKind,
}

impl PresetMenu {
    pub fn open(uid: Option<u32>, current: HeroPresetKind) -> Self {
        Self {
            uid,
            highlighted: current,
        }
    }

    pub fn move_up(&mut self) {
        use HeroPresetKind::*;
        self.highlighted = match self.highlighted {
            Overload => Showman,
            Showman | Steady => Steady,
        };
    }

    pub fn move_down(&mut self) {
        use HeroPresetKind::*;
        self.highlighted = match self.highlighted {
            Steady => Showman,
            Showman | Overload => Overload,
        };
    }
}

#[derive(Default, Debug, PartialEq, Eq)]
pub struct RosterUi {
    pub uid_input: String,
    pub note_input: String,
    pub row_note: Option<(u32, String)>,
    pub add_preset: HeroPresetKind,
    pub selected: Option<u32>,
    pub armed: Option<ArmedRemoval>,
    pub last_removed: Option<RemovedInfo>,
    pub menu: Option<PresetMenu>,
    pub(crate) tune: Option<TuneDraft>,
    removal_id: u64,
}

impl RosterUi {
    pub fn removal_id(&self) -> u64 {
        self.removal_id
    }

    pub fn disarm(&mut self) {
        self.armed = None;
    }

    pub fn has_pending_input(&self) -> bool {
        self.armed.is_some()
            || !self.uid_input.is_empty()
            || !self.note_input.is_empty()
            || self.row_note.is_some()
            || self.tune.as_ref().is_some_and(TuneDraft::is_dirty)
    }

    pub fn saved(&mut self, edit: &Edit) {
        match edit {
            Edit::Add { .. } => {
                self.uid_input.clear();
                self.note_input.clear();
            }
            Edit::SetNote(uid, ..) => {
                self.row_note.take_if(|(id, _)| id == uid);
            }
            Edit::Tune(_) => self.tune.iter_mut().for_each(TuneDraft::discard),
            Edit::Remove(player) => {
                static NEXT_REMOVAL_ID: AtomicU64 = AtomicU64::new(1);
                self.row_note.take_if(|(id, _)| *id == player.uid);
                self.removal_id = NEXT_REMOVAL_ID.fetch_add(1, Ordering::Relaxed);
                self.last_removed = (!is_reserved_hero_uid(player.uid)).then(|| player.clone());
            }
            Edit::Readd(_) | Edit::SetPreset(..) | Edit::SetMode(_) => {}
        }
    }
}
