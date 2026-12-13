use fm27_tuner_core::star_flair::{MAX_STAR_ABILITY, MAX_STAR_REPUTATION};
use fm27_tuner_core::vocab::{PlayerTrait, STAR_FLAIR_UI_MODES};
use fm27_tuner_core::{
    ALLOWED_STAR_PPM_MASK, ENGINE_MAX_RAW, MAX_SAFE_STAR_EFF_FLAIR, StarFlairConfig,
    StarFlairMode,
};
use std::collections::BTreeMap;

/// Rows of the star tier editor, in table order.
#[derive(Clone, Copy, PartialEq, Eq, Ord, PartialOrd, Debug)]
pub enum StarField {
    MinCa,
    MinRep,
    CaRepRule,
    MinFlair,
    MinTech,
    FlairFloor,
    LiveTarget,
    Traits,
}

/// The eight fields, including the rule and trait selectors.
pub const STAR_FIELDS: [StarField; 8] = [
    StarField::MinCa,
    StarField::MinRep,
    StarField::CaRepRule,
    StarField::MinFlair,
    StarField::MinTech,
    StarField::FlairFloor,
    StarField::LiveTarget,
    StarField::Traits,
];

/// The four player traits available on a star tier.
pub const STAR_TRAITS: [PlayerTrait; 4] = [
    PlayerTrait::TriesTricks,
    PlayerTrait::AttemptsOverheadKicks,
    PlayerTrait::UsesOutsideOfFoot,
    PlayerTrait::RunsWithBallOften,
];

/// Inclusive limits and keyboard increments for a tier field.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct FieldSpec {
    pub min: i64,
    pub max: i64,
    pub step: i64,
    pub page: i64,
    pub zero_is_off: bool,
}

/// Editable tiers in ascending order, excluding the unmatched player state.
#[derive(Clone, Copy, PartialEq, Eq, Ord, PartialOrd, Debug)]
pub enum CellTier {
    One,
    Two,
    Three,
}

impl CellTier {
    pub(crate) fn select<T>(self, [one, two, three]: [T; 3]) -> T {
        match self {
            Self::One => one,
            Self::Two => two,
            Self::Three => three,
        }
    }
}

/// A cell on the star ladder.
#[derive(Clone, Copy, PartialEq, Eq, Ord, PartialOrd, Debug)]
pub struct CellRef {
    pub tier: CellTier,
    pub field: StarField,
}

/// Arrow and page actions for a numeric cell.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum StepKind {
    Up,
    Down,
    PageUp,
    PageDown,
}

/// Whether a draft was accepted, remains invalid or was already dismissed.
#[derive(Clone, PartialEq, Eq, Debug)]
pub enum DraftCommit {
    Committed { changed: bool },
    Invalid(DraftError),
    NoDraft,
}

/// Normalized entry and the value that remains in the configuration.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct DraftError {
    pub cell: CellRef,
    pub entered: String,
    pub max: i64,
    pub kept: i64,
}

/// An explicit UI choice or a variant only available in configuration files.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum ModeSelection {
    Ui(StarFlairMode),
    ConfigOnly,
}

/// Per-cell input is separate from the last committed settings.
#[derive(Default)]
pub struct StarDesk {
    selected: Option<CellRef>,
    drafts: BTreeMap<CellRef, String>,
}

impl StarDesk {
    /// Selects a cell for the field guide and keyboard input.
    pub fn select(&mut self, cell: CellRef) {
        self.selected = Some(cell);
    }

    /// Returns the current selection, if any.
    pub fn selected(&self) -> Option<CellRef> {
        self.selected
    }

    /// Starts editing with the committed value or resumes a retained draft.
    pub fn begin_draft(&mut self, cell: CellRef, sf: &StarFlairConfig) {
        self.select(cell);
        self.drafts
            .entry(cell)
            .or_insert_with(|| cell_value(sf, cell).to_string());
    }

    /// Replaces the editable text without changing the configuration.
    pub fn edit_draft(&mut self, cell: CellRef, text: &str) {
        self.drafts.insert(cell, text.to_owned());
    }

    /// Applies a valid value on Enter or blur. Invalid text stays editable.
    pub fn commit_draft(&mut self, cell: CellRef, sf: &mut StarFlairConfig) -> DraftCommit {
        let Some(text) = self.drafts.get_mut(&cell) else {
            return DraftCommit::NoDraft;
        };
        match parse_draft(sf, cell, text) {
            Ok(value) => {
                self.drafts.remove(&cell);
                DraftCommit::Committed {
                    changed: write_cell(sf, cell, value),
                }
            }
            Err(error) => {
                text.clone_from(&error.entered);
                DraftCommit::Invalid(error)
            }
        }
    }

    /// Commits all valid edits and returns diagnostics for the retained drafts.
    pub fn commit_valid_drafts(&mut self, sf: &mut StarFlairConfig) -> Vec<DraftError> {
        let mut errors = Vec::new();
        self.drafts.retain(|&cell, text| match parse_draft(sf, cell, text) {
            Ok(value) => {
                write_cell(sf, cell, value);
                false
            }
            Err(error) => {
                errors.push(error);
                true
            }
        });
        errors
    }

    /// Discards pending edits after the configuration is replaced.
    pub fn clear_drafts(&mut self) {
        self.drafts.clear();
    }

    /// Restores tier defaults and drops edits to the previous values.
    pub fn reset_tiers(&mut self, sf: &mut StarFlairConfig) -> bool {
        let before = sf.clone();
        reset_tiers(sf);
        self.clear_drafts();
        *sf != before
    }

    /// Discards just this cell's draft on Escape.
    pub fn cancel_draft(&mut self, cell: CellRef) {
        self.drafts.remove(&cell);
    }

    /// Returns the pending text instead of the committed numeric value.
    pub fn draft_text(&self, cell: CellRef) -> Option<&str> {
        self.drafts.get(&cell).map(String::as_str)
    }

    /// Reports invalid drafts in tier and field order, using current committed values.
    pub fn draft_errors(&self, sf: &StarFlairConfig) -> Vec<DraftError> {
        self.drafts
            .iter()
            .filter_map(|(&cell, text)| parse_draft(sf, cell, text).err())
            .collect()
    }

    /// Tells the preview whether a pending input would prevent export.
    pub fn has_invalid_drafts(&self, sf: &StarFlairConfig) -> bool {
        self.drafts
            .iter()
            .any(|(&cell, text)| parse_draft(sf, cell, text).is_err())
    }
}

/// Converts fullwidth decimal digits and the fullwidth minus sign for integer parsing.
pub fn normalize_fullwidth_digits(s: &str) -> String {
    s.chars()
        .map(|c| match c {
            '０'..='９' => (b'0' + (c as u32 - '０' as u32) as u8) as char,
            '－' => '-',
            _ => c,
        })
        .collect()
}

fn parse_draft(sf: &StarFlairConfig, cell: CellRef, text: &str) -> Result<i64, DraftError> {
    let entered = normalize_fullwidth_digits(text.trim());
    match entered.parse::<i64>() {
        Ok(value) if accepts(cell.field, value) => Ok(value),
        _ => Err(DraftError {
            cell,
            entered,
            max: field_spec(cell.field).max,
            kept: cell_value(sf, cell),
        }),
    }
}

/// Returns numeric limits and increments. Selectors have no step or page action.
pub fn field_spec(f: StarField) -> FieldSpec {
    use StarField::*;
    let (max, step) = match f {
        MinCa => (i64::from(MAX_STAR_ABILITY), 1),
        MinRep => (i64::from(MAX_STAR_REPUTATION), 100),
        CaRepRule => (1, 0),
        Traits => (ALLOWED_STAR_PPM_MASK as i64, 0),
        MinFlair | MinTech | FlairFloor => (i64::from(ENGINE_MAX_RAW), 1),
        LiveTarget => (i64::from(MAX_SAFE_STAR_EFF_FLAIR), 1),
    };
    FieldSpec {
        min: 0,
        max,
        step,
        page: step * 10,
        zero_is_off: matches!(f, FlairFloor | LiveTarget),
    }
}

/// Maps the four keyboard step commands, leaving other keys unhandled.
pub fn step_kind_for_key(key: &str) -> Option<StepKind> {
    match key {
        "up" => Some(StepKind::Up),
        "down" => Some(StepKind::Down),
        "pageup" => Some(StepKind::PageUp),
        "pagedown" => Some(StepKind::PageDown),
        _ => None,
    }
}

/// Returns the next bounded value, or None if the action cannot move this cell.
pub fn stepped(sf: &StarFlairConfig, cell: CellRef, kind: StepKind) -> Option<i64> {
    let spec = field_spec(cell.field);
    let delta = match kind {
        StepKind::Up => spec.step,
        StepKind::Down => -spec.step,
        StepKind::PageUp => spec.page,
        StepKind::PageDown => -spec.page,
    };
    let current = cell_value(sf, cell);
    let next = (current + delta).clamp(spec.min, spec.max);
    (current != next).then_some(next)
}

/// Reads a committed value. The rule is 0 for either and 1 for both, traits use their mask.
pub fn cell_value(sf: &StarFlairConfig, cell: CellRef) -> i64 {
    let tier = cell.tier.select([&sf.t1, &sf.t2, &sf.t3]);
    match cell.field {
        StarField::MinCa => tier.min_ca.into(),
        StarField::MinRep => tier.min_reputation.into(),
        StarField::CaRepRule => tier.require_both_ca_rep.into(),
        StarField::MinFlair => tier.min_flair_raw.into(),
        StarField::MinTech => tier.min_technique_raw.into(),
        StarField::FlairFloor => tier.flair_floor.into(),
        StarField::LiveTarget => tier.live_eff_flair.into(),
        StarField::Traits => tier.ppm_mask as i64,
    }
}

fn accepts(field: StarField, value: i64) -> bool {
    let spec = field_spec(field);
    (spec.min..=spec.max).contains(&value)
        && (field != StarField::Traits || value as u64 & !ALLOWED_STAR_PPM_MASK == 0)
}

fn write_cell(sf: &mut StarFlairConfig, cell: CellRef, value: i64) -> bool {
    let changed = cell_value(sf, cell) != value;
    let tier = cell.tier.select([&mut sf.t1, &mut sf.t2, &mut sf.t3]);
    match cell.field {
        StarField::MinCa => tier.min_ca = value as u16,
        StarField::MinRep => tier.min_reputation = value as u16,
        StarField::CaRepRule => tier.require_both_ca_rep = value != 0,
        StarField::MinFlair => tier.min_flair_raw = value as u8,
        StarField::MinTech => tier.min_technique_raw = value as u8,
        StarField::FlairFloor => tier.flair_floor = value as u8,
        StarField::LiveTarget => tier.live_eff_flair = value as i32,
        StarField::Traits => tier.ppm_mask = value as u64,
    }
    changed
}

/// Applies an in-range value and returns whether it changed the configuration.
pub fn set_cell(sf: &mut StarFlairConfig, cell: CellRef, value: i64) -> bool {
    accepts(cell.field, value) && write_cell(sf, cell, value)
}

/// Toggles a supported trait without changing other tiers or the selected mode.
pub fn toggle_trait(sf: &mut StarFlairConfig, tier: CellTier, t: PlayerTrait) {
    let cell = CellRef {
        tier,
        field: StarField::Traits,
    };
    set_cell(sf, cell, cell_value(sf, cell) ^ t.bit() as i64);
}

fn reset_tiers(sf: &mut StarFlairConfig) {
    *sf = StarFlairConfig::with_mode(sf.mode);
}

/// Compares just one cell to the current profile baseline.
pub fn cell_changed(cur: &StarFlairConfig, baseline: &StarFlairConfig, cell: CellRef) -> bool {
    cell_value(cur, cell) != cell_value(baseline, cell)
}

/// Keeps configuration-only modes distinct from the three selectable choices.
pub fn mode_selection(mode: StarFlairMode) -> ModeSelection {
    if STAR_FLAIR_UI_MODES.contains(&mode) {
        ModeSelection::Ui(mode)
    } else {
        ModeSelection::ConfigOnly
    }
}

/// Changes the mode only on an explicit selection, leaving tier edits intact.
pub fn set_mode(sf: &mut StarFlairConfig, mode: StarFlairMode) {
    sf.mode = mode;
}

/// The live target has no effect without the in-match boost.
pub fn live_target_dimmed(mode: StarFlairMode) -> bool {
    !mode.uses_live_boost()
}

/// Highlights the optional carry trait on the selected tier.
pub fn carry_warned(sf: &StarFlairConfig, tier: CellTier) -> bool {
    let cell = CellRef {
        tier,
        field: StarField::Traits,
    };
    cell_value(sf, cell) as u64 & PlayerTrait::RunsWithBallOften.bit() != 0
}

#[cfg(test)]
mod tests {
    use super::*;
    use StarField::*;
    use StepKind::*;
    use fm27_tuner_core::LeverConfig;

    const CA: CellRef = CellRef {
        tier: CellTier::Two,
        field: MinCa,
    };
    const REP: CellRef = CellRef {
        tier: CellTier::Two,
        field: MinRep,
    };

    #[test]
    fn tier_and_sample_limits_match_strict_import_boundaries() {
        use crate::compare_desk::{CompareDesk, SampleField};
        use fm27_tuner_core::star_flair::{MAX_STAR_ABILITY, MAX_STAR_REPUTATION};

        assert_eq!((MAX_STAR_ABILITY, MAX_STAR_REPUTATION), (200, 10_000));
        let parse = |ca, rep| {
            LeverConfig::parse_strict(&format!("star_flair_tier 1 {ca} {rep} or 75 75 80 45 none"))
        };
        assert!(parse(0, 0).is_ok());
        let cfg = parse(MAX_STAR_ABILITY, MAX_STAR_REPUTATION).unwrap();
        assert_eq!(cfg.star_flair.t1.min_ca, MAX_STAR_ABILITY);
        assert_eq!(cfg.star_flair.t1.min_reputation, MAX_STAR_REPUTATION);
        assert!(!cfg.validate().has_errors());
        assert!(parse(MAX_STAR_ABILITY + 1, 0).is_err());
        assert!(parse(0, MAX_STAR_REPUTATION + 1).is_err());

        let mut sample = CompareDesk::default();
        for (field, tier_field, limit) in [
            (SampleField::Pa, MinCa, MAX_STAR_ABILITY),
            (SampleField::Ca, MinCa, MAX_STAR_ABILITY),
            (SampleField::Rep, MinRep, MAX_STAR_REPUTATION),
        ] {
            for _ in 0..20 {
                sample.step(field, PageUp);
            }
            assert_eq!(sample.value(field), i64::from(limit));
            assert_eq!(field_spec(tier_field).max, i64::from(limit));
        }
    }

    #[test]
    fn resetting_tiers_discards_uncommitted_values_and_errors() {
        let mut desk = StarDesk::default();
        let mut sf = StarFlairConfig::with_mode(StarFlairMode::VanillaCap);
        sf.t2.min_ca = 170;
        desk.edit_draft(CA, "160");
        desk.edit_draft(REP, "10001");
        desk.reset_tiers(&mut sf);
        assert_eq!(sf, StarFlairConfig::with_mode(StarFlairMode::VanillaCap));
        assert_eq!(desk.draft_text(CA), None);
        assert_eq!(desk.draft_text(REP), None);
    }

    #[test]
    fn resetting_default_tiers_reports_no_change_but_still_drops_drafts() {
        let mut desk = StarDesk::default();
        let mut sf = StarFlairConfig::with_mode(StarFlairMode::VanillaCap);
        desk.edit_draft(CA, "160");
        assert!(!desk.reset_tiers(&mut sf));
        assert_eq!(sf, StarFlairConfig::with_mode(StarFlairMode::VanillaCap));
        assert_eq!(desk.draft_text(CA), None);
        sf.t2.min_ca = 170;
        assert!(desk.reset_tiers(&mut sf));
        assert_eq!(sf, StarFlairConfig::with_mode(StarFlairMode::VanillaCap));
    }

    #[test]
    fn step_sizes_endpoints_and_zero_switches() {
        let mut sf = StarFlairConfig::default();
        for (cell, value, step, page, max) in [(CA, 158, 1, 10, 200), (REP, 7200, 100, 1000, 10000)]
        {
            for (key, kind, delta) in [
                ("up", Up, step),
                ("down", Down, -step),
                ("pageup", PageUp, page),
                ("pagedown", PageDown, -page),
            ] {
                assert_eq!(step_kind_for_key(key), Some(kind));
                assert_eq!(stepped(&sf, cell, kind), Some(value + delta));
            }
            assert!(set_cell(&mut sf, cell, max - 1));
            assert_eq!(stepped(&sf, cell, PageUp), Some(max));
            assert!(set_cell(&mut sf, cell, max));
            assert_eq!(stepped(&sf, cell, Up), None);
            assert!(!set_cell(&mut sf, cell, max + 1));
            assert_eq!(cell_value(&sf, cell), max);
        }
        assert_eq!(step_kind_for_key("enter"), None);
        for field in [MinFlair, MinTech, FlairFloor, LiveTarget] {
            let cell = CellRef { tier: CellTier::One, field };
            assert_eq!(
                field_spec(field).zero_is_off,
                matches!(field, FlairFloor | LiveTarget)
            );
            assert!(set_cell(&mut sf, cell, 1));
            assert_eq!(stepped(&sf, cell, Down), Some(0));
            assert!(set_cell(&mut sf, cell, 0));
            assert_eq!(stepped(&sf, cell, PageDown), None);
            assert!(!set_cell(&mut sf, cell, -1));
            assert!(!set_cell(&mut sf, cell, 101));
            assert_eq!(cell_value(&sf, cell), 0);
        }
        for field in [CaRepRule, Traits] {
            assert_eq!(stepped(&sf, CellRef { tier: CellTier::One, field }, Up), None);
        }
    }

    #[test]
    fn fullwidth_draft_is_reported_and_escape_keeps_the_last_value() {
        let mut sf = StarFlairConfig::default();
        let mut desk = StarDesk::default();
        desk.begin_draft(CA, &sf);
        assert_eq!(desk.draft_text(CA), Some("158"));
        desk.edit_draft(CA, "２１０");
        let error = DraftError {
            cell: CA,
            entered: "210".into(),
            max: 200,
            kept: 158,
        };
        assert_eq!(desk.draft_errors(&sf), std::slice::from_ref(&error));
        assert!(desk.has_invalid_drafts(&sf));
        desk.begin_draft(CA, &sf);
        assert_eq!(desk.draft_text(CA), Some("２１０"));
        assert_eq!(desk.commit_draft(CA, &mut sf), DraftCommit::Invalid(error));
        assert_eq!(desk.draft_text(CA), Some("210"));
        assert_eq!(sf, StarFlairConfig::default());
        desk.cancel_draft(CA);
        assert_eq!(desk.draft_text(CA), None);
        assert_eq!(desk.commit_draft(CA, &mut sf), DraftCommit::NoDraft);
        assert!(!desk.has_invalid_drafts(&sf));
        assert_eq!(sf.t2.min_ca, 158);
    }

    #[test]
    fn invalid_integer_drafts_never_write_and_valid_commits_clear_only_one_cell() {
        let mut sf = StarFlairConfig::default();
        let mut desk = StarDesk::default();
        assert_eq!(normalize_fullwidth_digits("－３"), "-3");
        for entered in ["abc", "1.5", "-3", "", "9999999999999999999999999"] {
            desk.edit_draft(CA, entered);
            assert!(
                matches!(desk.commit_draft(CA,&mut sf),DraftCommit::Invalid(e) if e.entered==entered && e.kept==158)
            );
            assert_eq!(sf, StarFlairConfig::default());
        }
        desk.edit_draft(REP, "10001");
        desk.edit_draft(CA, "１６０");
        assert_eq!(desk.draft_errors(&sf).len(), 1);
        assert_eq!(
            desk.commit_draft(CA, &mut sf),
            DraftCommit::Committed { changed: true }
        );
        assert_eq!(desk.draft_text(CA), None);
        assert_eq!(sf.t2.min_ca, 160);
        assert_eq!(desk.draft_text(REP), Some("10001"));
        desk.begin_draft(CA, &sf);
        assert_eq!(
            desk.commit_draft(CA, &mut sf),
            DraftCommit::Committed { changed: false }
        );
        desk.edit_draft(REP, "7500");
        assert!(!desk.has_invalid_drafts(&sf));
    }

    #[test]
    fn draft_trims_outer_whitespace_and_accepts_a_leading_plus() {
        let mut sf = StarFlairConfig::default();
        let mut desk = StarDesk::default();
        for (text, expected) in [(" 　１６０　 ", 160), ("+5", 5)] {
            desk.edit_draft(CA, text);
            assert!(!desk.has_invalid_drafts(&sf));
            assert_eq!(desk.commit_draft(CA, &mut sf), DraftCommit::Committed { changed: true });
            assert_eq!(sf.t2.min_ca, expected);
        }
        desk.edit_draft(CA, "　２１０ ");
        assert_eq!(desk.draft_errors(&sf)[0].entered, "210");
    }

    #[test]
    fn config_only_modes_survive_an_edit_and_save_until_explicit_selection() {
        for keyword in ["commentary", "pressing"] {
            let mut cfg =
                LeverConfig::parse_strict(&format!("star_flair_mode {keyword}\n")).unwrap();
            assert_eq!(
                mode_selection(cfg.star_flair.mode),
                ModeSelection::ConfigOnly
            );
            assert!(!live_target_dimmed(cfg.star_flair.mode));
            assert!(set_cell(&mut cfg.star_flair, CA, 160));
            assert!(
                cfg.serialize()
                    .lines()
                    .any(|line| line == format!("star_flair_mode {keyword}"))
            );
            assert_eq!(
                LeverConfig::parse_strict(&cfg.serialize())
                    .unwrap()
                    .star_flair,
                cfg.star_flair
            );
            set_mode(&mut cfg.star_flair, StarFlairMode::VanillaCap);
            assert!(
                cfg.serialize()
                    .lines()
                    .any(|line| line == "star_flair_mode vanilla_cap")
            );
            assert_eq!(cfg.star_flair.t2.min_ca, 160);
        }
        for mode in fm27_tuner_core::vocab::STAR_FLAIR_UI_MODES {
            assert_eq!(mode_selection(mode), ModeSelection::Ui(mode));
            assert_eq!(live_target_dimmed(mode), mode != StarFlairMode::BeyondCap);
        }
    }

    #[test]
    fn reset_restores_all_tiers_without_changing_config_variants() {
        let mut sf = StarFlairConfig::with_mode(StarFlairMode::PressingOnly);
        sf.t1.min_ca = 0;
        sf.t2.flair_floor = 0;
        sf.t3.live_eff_flair = 0;
        reset_tiers(&mut sf);
        assert_eq!(
            sf,
            StarFlairConfig::with_mode(StarFlairMode::PressingOnly)
        );
    }

    #[test]
    fn rule_and_trait_edits_highlight_only_their_cell_and_reset_preserves_mode() {
        let base = StarFlairConfig::with_mode(StarFlairMode::BeyondCap);
        let mut sf = base.clone();
        let rule = CellRef {
            tier: CellTier::One,
            field: CaRepRule,
        };
        assert!(set_cell(&mut sf, rule, 1));
        assert!(sf.t1.require_both_ca_rep);
        assert!(!set_cell(&mut sf, rule, 2));
        assert!(cell_changed(&sf, &base, rule));
        assert!(!cell_changed(&sf, &base, CA));
        toggle_trait(&mut sf, CellTier::One, PlayerTrait::KnocksBallPastOpponent);
        assert_eq!(sf.t1.ppm_mask, 0);
        for t in STAR_TRAITS {
            toggle_trait(&mut sf, CellTier::One, t);
        }
        assert_eq!(sf.t1.ppm_mask, ALLOWED_STAR_PPM_MASK);
        assert!(cell_changed(
            &sf,
            &base,
            CellRef {
                tier: CellTier::One,
                field: Traits
            }
        ));
        assert!(carry_warned(&sf, CellTier::One));
        toggle_trait(&mut sf, CellTier::One, PlayerTrait::RunsWithBallOften);
        assert!(!carry_warned(&sf, CellTier::One));
        set_cell(&mut sf, CA, 112);
        set_cell(
            &mut sf,
            CellRef {
                tier: CellTier::Three,
                field: LiveTarget,
            },
            38,
        );
        reset_tiers(&mut sf);
        assert_eq!(sf, base);
    }
}
