use crate::hero_text::{HeroText, fill, pack_name, text};
use fm27_tuner_core::{
    HeroArchetype, HeroConfig, HeroPlayerEntry, HeroPresetSpec, HeroSaltLockMode, Lang, MAX_SAFE_HERO_DRIB_FLOOR,
    MAX_SAFE_HERO_FLAIR_ROLLED, MAX_SAFE_HERO_FT_FLOOR, MAX_SAFE_HERO_RAW_FLAIR, ResolvedHeroSpec,
    vocab::{self, GameTerm, Mechanic, PlayerTrait},
};
use std::collections::BTreeMap;

pub fn clutch_rare_pct(resolved: &ResolvedHeroSpec) -> Option<u8> {
    let spec = &resolved.spec;
    (spec.zone_mask != 0 && spec.salt_lock == HeroSaltLockMode::OnBallMod3)
        .then(|| crate::preview_vm::rare_rate_target_pct(spec.salt_lock_probability(true)))
}

pub fn preset_card_lines(spec: &HeroPresetSpec, lang: Lang) -> Vec<String> {
    use TuneField::*;
    let off = vocab::hero_mode_name(fm27_tuner_core::HeroMode::Off, lang);
    let band = format!("{} {}–{}", Flair.label(lang), spec.flair_rolled_min, spec.flair_rolled_max);
    let drib = format!("{} {}", Drib.label(lang), spec.drib_rolled_floor);
    let base = format!("{} {}", RawFlair.label(lang), spec.raw_flair_floor);
    let touch = format!("{} {}", Ft.label(lang), spec.ft_rolled_floor);
    let mut boosts = match spec.salt_lock {
        HeroSaltLockMode::Off => format!("{} {off}", Salt.label(lang)),
        HeroSaltLockMode::OnBallMod3 => format!("{} {}%", Rare.label(lang), spec.rare_prob_pct),
    };
    if spec.zone_mask != 0 {
        boosts.push_str(" · ");
        boosts.push_str(Zone.label(lang));
    }
    let traits = if spec.ppm_mask == 0 {
        format!("{} {off}", Ppm.label(lang))
    } else {
        PlayerTrait::ALL
            .into_iter()
            .filter(|t| spec.ppm_mask & t.bit() != 0)
            .map(|t| vocab::player_trait_name(t, lang))
            .collect::<Vec<_>>()
            .join(text(HeroText::FieldSeparator, lang))
    };
    vec![format!("{band} · {drib}"), format!("{base} · {touch}"), boosts, traits]
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum TuneField {
    Archetype,
    Carry,
    AllowGk,
    RawFlair,
    Flair,
    Drib,
    Ft,
    Salt,
    Rare,
    Zone,
    Ppm,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TuneValue {
    Archetype(HeroArchetype),
    Carry(bool),
    AllowGk(bool),
    RawFlair(i32),
    Flair(i32, i32),
    Drib(i32),
    Ft(i32),
    Salt(HeroSaltLockMode),
    Rare(i32),
    Zone(u8),
    Ppm(u64),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TuneSource {
    Preset,
    Custom,
    Pack(HeroArchetype),
}

pub struct TuneRow {
    pub value: TuneValue,
    pub source: TuneSource,
    pub changed: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Change {
    Reset,
    Custom(TuneValue),
    Invalid(TuneValue),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TuneDraft {
    uid: u32,
    changes: BTreeMap<TuneField, Change>,
    refreshed: Option<usize>,
}

pub struct TuneView<'a> {
    draft: &'a TuneDraft,
    player: HeroPlayerEntry,
    preset_traits: u64,
    pub resolved: ResolvedHeroSpec,
}

impl TuneField {
    pub const ALL: [Self; 11] = [
        Self::Archetype,
        Self::Carry,
        Self::AllowGk,
        Self::RawFlair,
        Self::Flair,
        Self::Drib,
        Self::Ft,
        Self::Salt,
        Self::Rare,
        Self::Zone,
        Self::Ppm,
    ];

    pub fn label(self, lang: Lang) -> &'static str {
        match self {
            Self::Archetype => text(HeroText::TraitPack, lang),
            Self::Carry => vocab::player_trait_name(PlayerTrait::RunsWithBallOften, lang),
            Self::AllowGk => text(HeroText::ApplyKeeper, lang),
            Self::RawFlair => vocab::mechanic_name(Mechanic::BaseFlairFloor, lang),
            Self::Flair => text(HeroText::FlairBand, lang),
            Self::Drib => text(HeroText::DribFloor, lang),
            Self::Ft => text(HeroText::TouchFloor, lang),
            Self::Salt => vocab::mechanic_name(Mechanic::RareBoost, lang),
            Self::Rare => vocab::mechanic_name(Mechanic::RareRate, lang),
            Self::Zone => vocab::mechanic_name(Mechanic::ClutchBoost, lang),
            Self::Ppm => vocab::game_term(GameTerm::PlayerTraits, lang),
        }
    }

    pub(crate) fn stored(self, p: &HeroPlayerEntry) -> Option<TuneValue> {
        use TuneValue::*;
        match self {
            Self::Archetype => Archetype(p.archetype).custom(),
            Self::Carry => Carry(p.carry).custom(),
            Self::AllowGk => AllowGk(p.allow_gk).custom(),
            Self::RawFlair => p.raw_flair_override.map(|v| RawFlair(v.into())),
            Self::Flair => p.flair_band_override.map(|(lo, hi)| Flair(lo, hi)),
            Self::Drib => p.drib_floor_override.map(Drib),
            Self::Ft => p.ft_floor_override.map(Ft),
            Self::Salt => p.salt_lock_override.map(Salt),
            Self::Rare => p.rare_prob_override.map(|v| Rare(v.into())),
            Self::Zone => p.zone_mask_override.map(Zone),
            Self::Ppm => p.ppm_override.map(Ppm),
        }
    }

    fn reset(self, p: &mut HeroPlayerEntry) {
        match self {
            Self::Archetype => p.archetype = HeroArchetype::Default,
            Self::Carry => p.carry = false,
            Self::AllowGk => p.allow_gk = false,
            Self::RawFlair => p.raw_flair_override = None,
            Self::Flair => p.flair_band_override = None,
            Self::Drib => p.drib_floor_override = None,
            Self::Ft => p.ft_floor_override = None,
            Self::Salt => p.salt_lock_override = None,
            Self::Rare => p.rare_prob_override = None,
            Self::Zone => p.zone_mask_override = None,
            Self::Ppm => p.ppm_override = None,
        }
    }

    fn error(self, lang: Lang) -> String {
        let field = ("field", self.label(lang));
        let (key, max) = match self {
            Self::RawFlair => (HeroText::TuneRange, i32::from(MAX_SAFE_HERO_RAW_FLAIR)),
            Self::Flair => (HeroText::TuneInvalidBand, MAX_SAFE_HERO_FLAIR_ROLLED),
            Self::Drib => (HeroText::TuneRange, MAX_SAFE_HERO_DRIB_FLOOR),
            Self::Ft => (HeroText::TuneRange, MAX_SAFE_HERO_FT_FLOOR),
            _ => return fill(HeroText::TuneInvalid, lang, &[field]),
        };
        fill(key, lang, &[field, ("max", &max.to_string())])
    }
}

impl TuneSource {
    pub fn label(self, lang: Lang) -> String {
        match self {
            Self::Preset => text(HeroText::Inherit, lang).into(),
            Self::Custom => text(HeroText::Custom, lang).into(),
            Self::Pack(style) => fill(HeroText::FromPack, lang, &[("style", pack_name(style, lang))]),
        }
    }
}

impl TuneValue {
    pub fn field(self) -> TuneField {
        match self {
            Self::Archetype(_) => TuneField::Archetype,
            Self::Carry(_) => TuneField::Carry,
            Self::AllowGk(_) => TuneField::AllowGk,
            Self::RawFlair(_) => TuneField::RawFlair,
            Self::Flair(..) => TuneField::Flair,
            Self::Drib(_) => TuneField::Drib,
            Self::Ft(_) => TuneField::Ft,
            Self::Salt(_) => TuneField::Salt,
            Self::Rare(_) => TuneField::Rare,
            Self::Zone(_) => TuneField::Zone,
            Self::Ppm(_) => TuneField::Ppm,
        }
    }

    fn custom(self) -> Option<Self> {
        match self {
            Self::Archetype(HeroArchetype::Default) | Self::Carry(false) | Self::AllowGk(false) => None,
            _ => Some(self),
        }
    }

    fn valid(self) -> bool {
        let mut cfg = HeroConfig::default();
        let spec = &mut cfg.steady;
        match self {
            Self::RawFlair(v) | Self::Rare(v) if u8::try_from(v).is_err() => return false,
            Self::RawFlair(v) => spec.raw_flair_floor = v as u8,
            Self::Flair(lo, hi) => (spec.flair_rolled_min, spec.flair_rolled_max) = (lo, hi),
            Self::Drib(v) => spec.drib_rolled_floor = v,
            Self::Ft(v) => spec.ft_rolled_floor = v,
            Self::Rare(v) => spec.rare_prob_pct = v as u8,
            Self::Zone(v) => spec.zone_mask = v,
            Self::Ppm(v) => spec.ppm_mask = v,
            Self::Archetype(_) | Self::Carry(_) | Self::AllowGk(_) | Self::Salt(_) => return true,
        }
        !cfg.validate().has_errors()
    }

    fn apply(self, p: &mut HeroPlayerEntry) {
        match self {
            Self::Archetype(v) => p.archetype = v,
            Self::Carry(v) => p.carry = v,
            Self::AllowGk(v) => p.allow_gk = v,
            Self::RawFlair(v) => p.raw_flair_override = Some(v as u8),
            Self::Flair(lo, hi) => p.flair_band_override = Some((lo, hi)),
            Self::Drib(v) => p.drib_floor_override = Some(v),
            Self::Ft(v) => p.ft_floor_override = Some(v),
            Self::Salt(v) => p.salt_lock_override = Some(v),
            Self::Rare(v) => p.rare_prob_override = Some(v as u8),
            Self::Zone(v) => p.zone_mask_override = Some(v),
            Self::Ppm(v) => p.ppm_override = Some(v),
        }
    }
}

impl TuneDraft {
    pub(crate) fn new(uid: u32) -> Self {
        Self {
            uid,
            changes: BTreeMap::new(),
            refreshed: None,
        }
    }

    pub fn uid(&self) -> u32 {
        self.uid
    }

    pub fn is_dirty(&self) -> bool {
        !self.changes.is_empty()
    }

    pub fn changed_fields(&self) -> Vec<TuneField> {
        self.changes.keys().copied().collect()
    }

    pub fn refreshed_note(&self, lang: Lang) -> Option<String> {
        self.refreshed
            .map(|n| fill(HeroText::TuneRefreshed, lang, &[("n", &n.to_string())]))
    }

    pub fn errors(&self, lang: Lang) -> Vec<(TuneField, String)> {
        self.invalid_fields()
            .map(|field| (field, field.error(lang)))
            .collect()
    }

    fn invalid_fields(&self) -> impl Iterator<Item = TuneField> + '_ {
        self.changes
            .iter()
            .filter_map(|(&field, value)| matches!(value, Change::Invalid(_)).then_some(field))
    }

    pub(crate) fn edit(&mut self, stored: Option<TuneValue>, field: TuneField, value: Option<TuneValue>) {
        self.refreshed = None;
        let desired = value.and_then(TuneValue::custom);
        if stored == desired {
            self.changes.remove(&field);
            return;
        }
        let change = match desired {
            None => Change::Reset,
            Some(v) if v.valid() => Change::Custom(v),
            Some(v) => Change::Invalid(v),
        };
        self.changes.insert(field, change);
    }

    pub(crate) fn discard(&mut self) {
        self.refreshed = None;
        self.changes.clear();
    }

    pub(crate) fn rebase(&mut self, player: &HeroPlayerEntry, saved: bool) {
        self.changes.retain(|field, change| {
            let desired = match *change {
                Change::Reset => None,
                Change::Custom(value) | Change::Invalid(value) => Some(value),
            };
            field.stored(player) != desired
        });
        self.refreshed = (saved && self.is_dirty()).then_some(self.changes.len());
    }

    pub fn can_save(&self) -> bool {
        self.is_dirty() && self.invalid_fields().next().is_none()
    }

    pub(crate) fn apply(&self, cfg: &mut HeroConfig) {
        let p = cfg.players.iter_mut().find(|p| p.uid == self.uid).unwrap();
        for (&field, &change) in &self.changes {
            match change {
                Change::Reset => field.reset(p),
                Change::Custom(value) => value.apply(p),
                Change::Invalid(_) => continue,
            }
        }
    }

    pub(crate) fn view<'a>(&'a self, cfg: &HeroConfig) -> TuneView<'a> {
        let mut cfg = cfg.clone();
        self.apply(&mut cfg);
        let resolved = cfg.resolve_player(self.uid).unwrap();
        let preset_traits = cfg.preset_spec(resolved.preset).ppm_mask;
        let player = cfg.players.into_iter().find(|p| p.uid == self.uid).unwrap();
        TuneView {
            draft: self,
            preset_traits,
            player,
            resolved,
        }
    }
}

impl TuneView<'_> {
    pub fn pack_replaced(&self) -> bool {
        self.player.ppm_override.is_some()
    }

    pub fn row(&self, field: TuneField) -> TuneRow {
        let stored = match self.draft.changes.get(&field) {
            Some(Change::Invalid(value)) => Some(*value),
            _ => field.stored(&self.player),
        };
        let source = match stored {
            Some(_) => TuneSource::Custom,
            None if field == TuneField::Ppm && self.player.archetype != HeroArchetype::Default => {
                TuneSource::Pack(self.player.archetype)
            }
            None => TuneSource::Preset,
        };
        let spec = self.resolved.spec;
        let value = stored.unwrap_or_else(|| match field {
            TuneField::Archetype => TuneValue::Archetype(self.player.archetype),
            TuneField::Carry => TuneValue::Carry(self.player.carry),
            TuneField::AllowGk => TuneValue::AllowGk(self.resolved.allow_gk),
            TuneField::RawFlair => TuneValue::RawFlair(spec.raw_flair_floor.into()),
            TuneField::Flair => TuneValue::Flair(spec.flair_rolled_min, spec.flair_rolled_max),
            TuneField::Drib => TuneValue::Drib(spec.drib_rolled_floor),
            TuneField::Ft => TuneValue::Ft(spec.ft_rolled_floor),
            TuneField::Salt => TuneValue::Salt(spec.salt_lock),
            TuneField::Rare => TuneValue::Rare(spec.rare_prob_pct.into()),
            TuneField::Zone => TuneValue::Zone(spec.zone_mask),
            TuneField::Ppm if source == TuneSource::Preset => TuneValue::Ppm(self.preset_traits),
            TuneField::Ppm => TuneValue::Ppm(spec.ppm_mask),
        });
        TuneRow {
            value,
            source,
            changed: self.draft.changes.contains_key(&field),
        }
    }
}
