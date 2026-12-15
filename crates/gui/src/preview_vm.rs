use fm27_tuner_core::vocab::PlayerTrait;
use fm27_tuner_core::{
    ENGINE_MAX_RAW, HeroConfig, HeroPreviewMode, HeroSaltLockMode, LeverConfig, LiveFlairSkip,
    PlayerPreview, PreviewInput, PreviewRejected, RemapPreview, STAR_ATTR_IDX_FLAIR,
    STAR_ATTR_IDX_TECHNIQUE, StarFlairConfig, StarTier, preview_player, preview_star_stages,
};

/// A named player trait with its source and availability in the comparison.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TraitTag {
    pub t: PlayerTrait,
    pub added: bool,
    pub conditional: bool,
    pub inherited: bool,
}

/// A comparison value, ready for localization without recalculating engine results.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CompareValue {
    Num(i32),
    Band(i32, i32),
    Pct(u8),
    VanillaRareCap,
    Traits(Vec<TraitTag>),
    HeroTakesOver,
    RemapApplied,
    RemapSkippedScope,
    Off,
}

/// Comparison rows in display order.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CompareRowKind {
    Technique,
    BaseFlair,
    Traits,
    LiveTarget,
    FlairBand,
    ClutchBand,
    RareRate,
    AttrTuning,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RowSource {
    Unchanged,
    Levers,
    Star,
    Both,
    Hero,
}

/// Vanilla values and final projected values after all applicable adjustments.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CompareRow {
    pub kind: CompareRowKind,
    pub before: CompareValue,
    pub after: CompareValue,
    pub source: RowSource,
}

impl CompareRow {
    /// Returns `true` ONLY when FM 27.2.0 caps `Technique` (`#38`) above raw `100` on a fresh
    /// player. `BaseFlair` (`#41`) is intentionally excluded because `#41`'s inline formula
    /// (`raw/2 + 2.5*CF`, clamped `<= 100`) delivers a real fresh boost up to `127` whenever
    /// tactical creative freedom `CF <= 15`.
    pub fn is_fresh_engine_capped(&self) -> bool {
        matches!(
            (self.kind, &self.after),
            (CompareRowKind::Technique, CompareValue::Num(v)) if *v > ENGINE_MAX_RAW
        )
    }
}

/// A projection, a rejected vanilla block or a paused preview due to invalid settings.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CompareResult {
    Rows(Vec<CompareRow>),
    AllZero,
    Rejected { slot: usize, value: i32, max: i32 },
    Paused,
}

/// Evaluates the pre-match tier using the sample's original ability and attributes.
pub fn sample_tier(input: &PreviewInput, sf: &StarFlairConfig) -> Option<StarTier> {
    let stages = preview_star_stages(
        sf,
        &input.raw_attrs,
        input.raw_attrs[STAR_ATTR_IDX_FLAIR] as i8,
        input.ppm_mask,
        input.ca,
        input.pa,
        input.current_rep,
    );
    match stages.prematch {
        Ok(stage) => Some(stage.tier),
        Err(_) => None,
    }
}

/// Converts the core's on-ball lock probability to the displayed target percentage.
pub fn rare_rate_target_pct(p_lock: f64) -> u8 {
    ((2.0 * p_lock + 1.0) * 100.0 / 3.0).round() as u8
}

/// Applies the clutch bonus to a percentage without lowering a target above 95.
pub fn clutch_rare_pct(r: u8) -> u8 {
    r.max(r.saturating_add(15).min(95))
}

impl CompareResult {
    /// Returns the additional percentage for the rare-rate row only during an enabled clutch boost.
    pub fn clutch_rare_rate(&self) -> Option<u8> {
        let Self::Rows(rows) = self else { return None };
        let clutch = rows.iter().any(|row| {
            matches!(
                (row.kind, &row.after),
                (CompareRowKind::ClutchBand, CompareValue::Band(..))
            )
        });
        rows.iter().find_map(|row| match (row.kind, &row.after) {
            (CompareRowKind::RareRate, CompareValue::Pct(rate)) if clutch => {
                Some(clutch_rare_pct(*rate))
            }
            _ => None,
        })
    }
}

fn traits(owned: u64, granted: u64) -> CompareValue {
    let tags = PlayerTrait::ALL
        .into_iter()
        .filter(|t| (owned | granted) & t.bit() != 0)
        .map(|t| TraitTag {
            t,
            added: granted & t.bit() != 0,
            conditional: false,
            inherited: false,
        })
        .collect();
    CompareValue::Traits(tags)
}

fn hero_values(preview: &PlayerPreview) -> (CompareValue, CompareValue, CompareValue) {
    use CompareValue::{Band, Off, Pct, VanillaRareCap};
    match &preview.hero {
        Ok(hero) if hero.mode == HeroPreviewMode::On => {
            let (lo, hi) = hero.flair_band;
            let clutch = hero
                .zone
                .map_or(Off, |zone| Band(zone.flair_band.0, zone.flair_band.1));
            let rare = match hero.resolved.spec.salt_lock {
                HeroSaltLockMode::OnBallMod3 => {
                    Pct(rare_rate_target_pct(hero.salt_lock_probability))
                }
                HeroSaltLockMode::Off => VanillaRareCap,
            };
            (Band(lo, hi), clutch, rare)
        }
        _ => (Off, Off, VanillaRareCap),
    }
}

fn flair_source(tuned: bool, floored: bool) -> RowSource {
    match (tuned, floored) {
        (true, true) => RowSource::Both,
        (true, false) => RowSource::Levers,
        (false, true) => RowSource::Star,
        (false, false) => RowSource::Unchanged,
    }
}

fn comparison_rows(input: &PreviewInput, p: &PlayerPreview) -> Vec<CompareRow> {
    use CompareRowKind::*;
    use CompareValue as V;
    use RowSource::{Hero, Levers, Star};
    let technique = p.slots[STAR_ATTR_IDX_TECHNIQUE];
    let flair = p.slots[STAR_ATTR_IDX_FLAIR];
    let (after, granted, floored) = match p.prematch {
        Ok(stage) => (stage.flair_after, stage.ppm_granted(), stage.flair_after != stage.flair_before),
        Err(_) => (flair.after, 0, false),
    };
    let tuned = i32::from(flair.after) != i32::from(flair.before);
    let target = match p.live {
        Ok(stage) => V::Num(stage.eff_flair_target),
        Err(LiveFlairSkip::HeroTakesPrecedence) => V::HeroTakesOver,
        Err(LiveFlairSkip::Star(_)) => V::Off,
    };
    let target_source = if target == V::HeroTakesOver { Hero } else { Star };
    let (band, clutch, rare) = hero_values(p);
    let remap = match p.remap {
        RemapPreview::Applied => V::RemapApplied,
        RemapPreview::SkippedByScope => V::RemapSkippedScope,
    };
    let row = |kind, before: V, after: V, source| CompareRow {
        kind,
        source: if before == after { RowSource::Unchanged } else { source },
        before,
        after,
    };
    vec![
        row(
            Technique,
            V::Num(technique.before.into()),
            V::Num(technique.after.into()),
            Levers,
        ),
        row(BaseFlair, V::Num(flair.before.into()), V::Num(after.into()), flair_source(tuned, floored)),
        row(
            Traits,
            traits(input.ppm_mask, 0),
            traits(input.ppm_mask, granted),
            Star,
        ),
        row(LiveTarget, V::Off, target, target_source),
        row(FlairBand, V::Off, band, Hero),
        row(ClutchBand, V::Off, clutch, Hero),
        row(RareRate, V::VanillaRareCap, rare, Hero),
        row(AttrTuning, V::Off, remap, Levers),
    ]
}

/// Projects the eight rows through the core, retaining zero-based slot indices on rejection.
pub fn compare(
    input: &PreviewInput,
    cfg: &LeverConfig,
    hero: Option<&HeroConfig>,
    paused: bool,
) -> CompareResult {
    if paused {
        return CompareResult::Paused;
    }
    match preview_player(input, cfg, hero) {
        Ok(preview) => CompareResult::Rows(comparison_rows(input, &preview)),
        Err(PreviewRejected::AllZeroBlock) => CompareResult::AllZero,
        Err(PreviewRejected::AttrOutOfRange {
            index,
            value,
            max_expected,
        }) => CompareResult::Rejected {
            slot: index,
            value: value.into(),
            max: max_expected.into(),
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::preview_samples::{SAMPLES, SampleId, sample_defaults, sample_input};
    use CompareRowKind::*;
    use CompareValue as V;
    use fm27_tuner_core::{
        HeroMode, HeroPlayerEntry, HeroPresetKind, HeroSaltLockMode, MatchScope, PreviewMatchKind,
        StarFlairMode,
    };

    fn sample(id: SampleId) -> PreviewInput {
        sample_input(id, &sample_defaults(id), PreviewMatchKind::Watched)
    }

    fn row(result: &CompareResult, kind: CompareRowKind) -> &CompareRow {
        let CompareResult::Rows(rows) = result else {
            panic!("{result:?}")
        };
        rows.iter()
            .find(|r| r.kind == kind)
            .unwrap_or_else(|| panic!("missing {kind:?} in {rows:?}"))
    }

    fn heroes() -> HeroConfig {
        HeroConfig {
            mode: HeroMode::On,
            players: vec![HeroPlayerEntry::new(1234, HeroPresetKind::Overload)],
            ..HeroConfig::default()
        }
    }

    #[test]
    fn four_samples_and_overrides_use_the_current_ladder() {
        let mut sf = StarFlairConfig::with_mode(StarFlairMode::BeyondCap);
        assert_eq!(
            SAMPLES.map(|id| sample_tier(&sample(id), &sf)),
            [
                None,
                Some(StarTier::T1),
                Some(StarTier::T2),
                Some(StarTier::T3)
            ]
        );
        let id = SampleId::Regular;
        let mut ov = sample_defaults(id);
        ov.ca = 170;
        ov.pa = 192;
        ov.rep = 8200;
        ov.flair = 88;
        ov.tech = 85;
        ov.uid = Some(314);
        let input = sample_input(id, &ov, PreviewMatchKind::NotWatched);
        assert_eq!(
            (input.ca, input.pa, input.current_rep, input.uid),
            (170, 192, 8200, Some(314))
        );
        assert_eq!((input.raw_attrs[41], input.raw_attrs[38]), (88, 85));
        assert_eq!(input.match_kind, PreviewMatchKind::NotWatched);
        assert_eq!(sample_tier(&input, &sf), Some(StarTier::T3));
        sf.t3.min_technique_raw = 86;
        assert_eq!(sample_tier(&input, &sf), Some(StarTier::T2));
        sf.mode = StarFlairMode::Off;
        assert_eq!(sample_tier(&input, &sf), None);
    }

    #[test]
    fn all_out_hero_takes_over_live_target_and_shows_both_rates_and_bands() {
        let mut input = sample(SampleId::ThreeStar);
        input.uid = Some(1234);
        let cfg = LeverConfig::parse_strict("star_flair_mode beyond_cap").unwrap();
        let mut hero = heroes();
        let result = compare(&input, &cfg, Some(&hero), false);
        assert_eq!(row(&result, RareRate).before, V::VanillaRareCap);
        assert_eq!(row(&result, RareRate).after, V::Pct(75));
        assert_eq!(row(&result, FlairBand).after, V::Band(95, 105));
        assert_eq!(row(&result, ClutchBand).after, V::Band(100, 105));
        assert_eq!(result.clutch_rare_rate(), Some(90));
        assert_eq!(row(&result, LiveTarget).after, V::HeroTakesOver);
        hero.mode = HeroMode::Observe;
        let observed = compare(&input, &cfg, Some(&hero), false);
        assert_eq!(row(&observed, LiveTarget).after, V::Num(90));
        assert_eq!(row(&observed, FlairBand).after, V::Off);
        assert_eq!(row(&observed, RareRate).after, V::VanillaRareCap);
        assert_eq!(observed.clutch_rare_rate(), None);
    }

    #[test]
    fn inactive_clutch_or_rare_boost_never_implies_an_extra_rate() {
        let mut input = sample(SampleId::Regular);
        input.uid = Some(1234);
        let cfg = LeverConfig::balanced();
        let mut hero = heroes();
        hero.players[0].zone_mask_override = Some(0);
        let plain = compare(&input, &cfg, Some(&hero), false);
        assert_eq!(row(&plain, ClutchBand).after, V::Off);
        assert_eq!(row(&plain, RareRate).after, V::Pct(75));
        assert_eq!(plain.clutch_rare_rate(), None);
        hero.players[0].zone_mask_override = None;
        hero.players[0].salt_lock_override = Some(HeroSaltLockMode::Off);
        let inactive = compare(&input, &cfg, Some(&hero), false);
        assert_eq!(row(&inactive, RareRate).after, V::VanillaRareCap);
        assert_eq!(inactive.clutch_rare_rate(), None);
    }

    #[test]
    fn rare_percentages_round_to_targets_and_never_reduce_high_rates() {
        assert_eq!(rare_rate_target_pct(0.625), 75);
        assert_eq!(rare_rate_target_pct(0.85), 90);
        assert_eq!(rare_rate_target_pct(0.0), 33);
        assert_eq!(rare_rate_target_pct(1.0), 100);
        assert_eq!(clutch_rare_pct(75), 90);
        assert_eq!(clutch_rare_pct(85), 95);
        assert_eq!(clutch_rare_pct(98), 98);
    }

    #[test]
    fn clutch_bonus_handles_the_full_byte_range() {
        assert_eq!(clutch_rare_pct(u8::MAX), u8::MAX);
    }

    #[test]
    fn scope_skips_only_attribute_tuning_and_highlights_only_new_traits() {
        let mut input = sample(SampleId::TwoStar);
        input.match_kind = PreviewMatchKind::NotWatched;
        input.ppm_mask = PlayerTrait::TriesTricks.bit();
        let mut cfg = LeverConfig::balanced();
        cfg.scope = MatchScope::WatchedOnly;
        cfg.star_flair.mode = StarFlairMode::BeyondCap;
        let result = compare(&input, &cfg, None, false);
        assert_eq!(row(&result, AttrTuning).after, V::RemapSkippedScope);
        assert_eq!(
            row(&result, Technique).before,
            V::Num(input.raw_attrs[38].into())
        );
        assert_eq!(
            row(&result, Technique).after,
            row(&result, Technique).before
        );
        assert_eq!(
            row(&result, BaseFlair).before,
            V::Num(input.raw_attrs[41].into())
        );
        assert_eq!(row(&result, BaseFlair).after, V::Num(88));
        assert_eq!(row(&result, LiveTarget).after, V::Num(65));
        let owned = TraitTag {
            t: PlayerTrait::TriesTricks,
            added: false,
            conditional: false,
            inherited: false,
        };
        let granted = TraitTag {
            t: PlayerTrait::UsesOutsideOfFoot,
            added: true,
            ..owned
        };
        assert_eq!(row(&result, Traits).before, V::Traits(vec![owned]));
        assert_eq!(row(&result, Traits).after, V::Traits(vec![owned, granted]));
    }

    #[test]
    fn signed_remap_and_star_floor_keep_the_vanilla_flair_in_the_before_column() {
        let cfg = LeverConfig::parse_strict(
            "remap 38 1.0 -100.0 -100 100\nremap 41 1.0 -10.0 0 100\nstar_flair_mode vanilla_cap",
        )
        .unwrap();
        let input = sample(SampleId::ThreeStar);
        let result = compare(&input, &cfg, None, false);
        assert_eq!(
            row(&result, Technique).after,
            V::Num(i32::from(input.raw_attrs[38]) - 100)
        );
        assert_eq!(
            row(&result, BaseFlair).before,
            V::Num(i32::from(input.raw_attrs[41]))
        );
        assert_eq!(row(&result, BaseFlair).after, V::Num(98));
        assert_eq!(row(&result, LiveTarget).after, V::Off);
        assert_eq!(row(&result, AttrTuning).after, V::RemapApplied);
        let regular = sample(SampleId::Regular);
        let result = compare(&regular, &cfg, None, false);
        assert_eq!(
            row(&result, BaseFlair).before,
            V::Num(regular.raw_attrs[41].into())
        );
        assert_eq!(
            row(&result, BaseFlair).after,
            V::Num(i32::from(regular.raw_attrs[41]) - 10)
        );
        assert_eq!(row(&result, Traits).after, V::Traits(vec![]));
    }

    #[test]
    fn base_flair_source_comes_from_the_applied_floor_not_the_selected_tier() {
        let source = |id, cfg: &LeverConfig| row(&compare(&sample(id), cfg, None, false), BaseFlair).source;
        let parse = |text| LeverConfig::parse_strict(text).unwrap();
        let raised = parse("remap 41 1.0 10.0 1 100\nstar_flair_mode vanilla_cap");
        let three = sample(SampleId::ThreeStar);
        assert_eq!(sample_tier(&three, &raised.star_flair), Some(StarTier::T3));
        assert_eq!(row(&compare(&three, &raised, None, false), BaseFlair).after, V::Num(100));
        assert_eq!(source(SampleId::ThreeStar, &raised), RowSource::Levers);
        assert_eq!(source(SampleId::ThreeStar, &parse("star_flair_mode vanilla_cap")), RowSource::Star);
        let lowered = parse("remap 41 1.0 -10.0 0 100\nstar_flair_mode vanilla_cap");
        assert_eq!(source(SampleId::ThreeStar, &lowered), RowSource::Both);
        assert_eq!(source(SampleId::Regular, &lowered), RowSource::Levers);
        assert_eq!(source(SampleId::Regular, &parse("star_flair_mode vanilla_cap")), RowSource::Unchanged);
        let mut restored = lowered.clone();
        restored.star_flair.t3.flair_floor = 92;
        assert_eq!(source(SampleId::ThreeStar, &restored), RowSource::Unchanged);
    }

    #[test]
    fn paused_precedes_rejection_and_rejected_blocks_keep_slot_details() {
        let mut input = sample(SampleId::Regular);
        let cfg = LeverConfig::balanced();
        input.raw_attrs = [0; 69];
        assert_eq!(compare(&input, &cfg, None, true), CompareResult::Paused);
        assert_eq!(compare(&input, &cfg, None, true).clutch_rare_rate(), None);
        assert_eq!(compare(&input, &cfg, None, false).clutch_rare_rate(), None);
        assert_eq!(compare(&input, &cfg, None, false), CompareResult::AllZero);
        input.raw_attrs[6] = 21;
        assert_eq!(
            compare(&input, &cfg, None, false),
            CompareResult::Rejected {
                slot: 6,
                value: 21,
                max: 20
            }
        );
        input.raw_attrs[6] = 20;
        input.raw_attrs[38] = 111;
        assert_eq!(
            compare(&input, &cfg, None, false),
            CompareResult::Rejected {
                slot: 38,
                value: 111,
                max: 100
            }
        );
    }

    #[test]
    fn fresh_engine_cap_flags_only_technique_over_100_and_never_base_flair() {
        let cfg = LeverConfig::parse_strict(
            "remap 38 1.675 -40.5 -27 127\nremap 41 1.675 -40.5 -27 127\n",
        )
        .unwrap();
        let mut input = sample(SampleId::ThreeStar);
        input.raw_attrs[38] = 95;
        input.raw_attrs[41] = 95;
        let result = compare(&input, &cfg, None, false);
        let tech = row(&result, Technique);
        let flair = row(&result, BaseFlair);
        assert_eq!(tech.after, V::Num(119));
        assert_eq!(flair.after, V::Num(119));
        assert!(tech.is_fresh_engine_capped(), "Technique #38 > 100 must flag fresh cap");
        assert!(
            !flair.is_fresh_engine_capped(),
            "BaseFlair #41 > 100 must NOT flag fresh cap (CF <= 15 delivers real fresh boost)"
        );

        let tech_100 = CompareRow {
            kind: Technique,
            before: V::Num(100),
            after: V::Num(100),
            source: RowSource::Unchanged,
        };
        assert!(!tech_100.is_fresh_engine_capped());

        let live_105 = CompareRow {
            kind: LiveTarget,
            before: V::Off,
            after: V::Num(105),
            source: RowSource::Star,
        };
        assert!(!live_105.is_fresh_engine_capped());
    }
}
