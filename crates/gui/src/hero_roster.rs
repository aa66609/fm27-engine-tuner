use crate::hero_text::{HeroText, fill, text};
use fm27_tuner_core::{
    HeroArchetype, HeroFileError, HeroFileOp, HeroMode, HeroPlayerEntry, HeroPresetKind, Lang,
    MAX_HERO_NOTE_CHARS, is_reserved_hero_uid,
};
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
}

impl From<&HeroPlayerEntry> for RemovedInfo {
    fn from(p: &HeroPlayerEntry) -> Self {
        let overrides = [
            p.archetype != HeroArchetype::Default,
            p.carry,
            p.allow_gk,
            p.raw_flair_override.is_some(),
            p.flair_band_override.is_some(),
            p.drib_floor_override.is_some(),
            p.ft_floor_override.is_some(),
            p.salt_lock_override.is_some(),
            p.rare_prob_override.is_some(),
            p.zone_mask_override.is_some(),
            p.ppm_override.is_some(),
        ];
        Self {
            uid: p.uid,
            preset: p.preset,
            note: p.note.as_deref().unwrap_or("").to_owned(),
            lost_overrides: overrides.into_iter().filter(|&set| set).count(),
        }
    }
}

impl RemovedInfo {
    pub fn warnings(&self, lang: Lang) -> Vec<String> {
        let reserved = is_reserved_hero_uid(self.uid);
        let key = match (reserved, self.lost_overrides) {
            (true, 0) => HeroText::ReservedNoOverrides,
            (false, 0) => HeroText::ReaddAtEnd,
            (true, _) => HeroText::ReservedRemoval,
            (false, _) => HeroText::LosesOverrides,
        };
        let mut lines = vec![fill(key, lang, &[("n", &self.lost_overrides.to_string())])];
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
}

impl Edit {
    pub fn op(&self) -> HeroFileOp {
        match self {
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
        }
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
}

impl RosterUi {
    pub fn disarm(&mut self) {
        self.armed = None;
    }

    pub fn has_pending_input(&self) -> bool {
        self.armed.is_some()
            || !self.uid_input.is_empty()
            || !self.note_input.is_empty()
            || self.row_note.is_some()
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
            Edit::Remove(player) => {
                self.row_note.take_if(|(id, _)| *id == player.uid);
                self.last_removed = (!is_reserved_hero_uid(player.uid)).then(|| player.clone());
            }
            Edit::Readd(_) | Edit::SetPreset(..) | Edit::SetMode(_) => {}
        }
    }
}
