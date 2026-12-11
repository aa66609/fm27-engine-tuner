//! Pure per-player "before / after tuning" preview.
//!
//! Chains the same stages, in the same order, as the native hook does for one player:
//!
//! 1. `levers.cfg` remap of the 69-byte attribute block ([`LeverConfig::simulate_player`]);
//! 2. Plan A Star Gate: tier matched on the PRE-remap attributes, signed `i8` Flair floor and
//!    match-scoped PPM grant applied on top of the POST-remap live Flair;
//! 3. Plan B: tier matched on the signed Flair and PPM mask left by Plan A (it never reads
//!    Technique, so its tier can differ from Plan A's, or hit when Plan A missed);
//! 4. Hero Mode: the resolved spec of a designated UID (`observe` = dry-run, `on` = applied; an
//!    applied Hero takes precedence over Plan B).
//!
//! The tier predicates live in [`crate::star_flair`] and are the very functions the hook calls,
//! so the preview cannot drift from the runtime. A stage that does not apply reports why
//! instead of returning default values.

use crate::LeverConfig;
use crate::hero_mode::{
    ALLOWED_HERO_ZONE_MASK, HeroConfig, HeroMode, MAX_SAFE_HERO_FLAIR_ROLLED, ResolvedHeroSpec,
};
use crate::star_flair::{
    GOALKEEPER_POS_MIN, STAR_ATTR_IDX_FLAIR, STAR_ATTR_IDX_GK_POS, STAR_ATTR_IDX_TECHNIQUE,
    StarFlairConfig, StarSkip, StarTier,
};

/// One player as read from the game before any tuning.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PreviewInput {
    /// Vanilla 69-byte attribute block (`[0..15]` position ratings `0..=20`, `[15..69]`
    /// attributes `0..=100`).
    pub raw_attrs: [u8; 69],
    /// REAL Current Ability (`1..=200`, `<= pa`).
    pub ca: u16,
    /// Potential Ability (`1..=200`).
    pub pa: u16,
    /// Current Reputation (`0..=10000`).
    pub current_rep: u16,
    /// 64-bit PPM mask the player owns before the match.
    pub ppm_mask: u64,
    /// Database UID, when known (only Hero Mode needs it).
    pub uid: Option<u32>,
}

/// Before / after values of one attribute slot.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SlotPreview {
    /// Vanilla raw value.
    pub before: u8,
    /// Signed `i8` value written by `levers.cfg` ([`LeverConfig::simulate_player`]). Plan A's
    /// Flair floor is NOT folded in here; see [`PlanAPreview::flair_after`].
    pub after: i8,
}

impl SlotPreview {
    /// `after - before`.
    pub fn delta(&self) -> i16 {
        self.after as i16 - self.before as i16
    }
}

/// Plan A outcome for a player who matched a tier.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PlanAPreview {
    /// Matched tier (never [`StarTier::None`]).
    pub tier: StarTier,
    /// Signed live Flair entering Plan A (after `levers.cfg`).
    pub flair_before: i8,
    /// Signed live Flair after the tier's `flair_floor`.
    pub flair_after: i8,
    /// PPM mask entering Plan A.
    pub ppm_before: u64,
    /// PPM mask for this match after the tier's grant.
    pub ppm_after: u64,
}

impl PlanAPreview {
    /// PPM bits granted for this match only: inside `ALLOWED_STAR_PPM_MASK` and not already owned.
    pub fn ppm_granted(&self) -> u64 {
        self.ppm_after & !self.ppm_before
    }

    /// `true` when Plan A changes at least one byte / bit for this player.
    pub fn mutated(&self) -> bool {
        self.flair_after != self.flair_before || self.ppm_after != self.ppm_before
    }
}

/// Plan B outcome for a player who matched a tier.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PlanBPreview {
    /// Matched tier (never [`StarTier::None`]).
    pub tier: StarTier,
    /// `eff_flair` ceiling (`1..=100`) the player is lifted to whenever the vanilla refresh
    /// leaves it lower. A vanilla value already at or above the target is left alone.
    pub eff_flair_target: i32,
}

/// Why Plan B does not apply to the previewed player.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PlanBSkip {
    /// Plan B's own selection rejected the player.
    Star(StarSkip),
    /// A tier matched, but the player is an applied Hero (`hero_mode on`), which takes
    /// precedence over Plan B.
    HeroTakesPrecedence,
}

/// Plan A and Plan B outcomes of the Star stages for one player.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct StarStagesPreview {
    pub plan_a: Result<PlanAPreview, StarSkip>,
    pub plan_b: Result<PlanBPreview, StarSkip>,
}

/// Whether a designated Hero is only observed or really modified.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HeroPreviewMode {
    /// `hero_mode observe`: telemetry only, zero bytes written.
    Observe,
    /// `hero_mode on`: the resolved spec is applied during the match.
    On,
}

/// Resolved Hero Mode spec of a designated player.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct HeroPreview {
    pub mode: HeroPreviewMode,
    /// Preset + per-player overrides, as resolved by [`HeroConfig::resolve_player`].
    pub resolved: ResolvedHeroSpec,
    /// `Flair_rolled` band `(lo, hi)` outside Zone awakening (`hi <= 105`).
    pub flair_band: (i32, i32),
    /// On-ball Mod-3 salt lock probability (`0.0..=1.0`) outside Zone awakening.
    pub salt_lock_probability: f64,
    /// Values while a Zone condition is active. `None` when the resolved `zone_mask` enables
    /// no Zone trigger, because the runtime can then never enter Zone awakening.
    pub zone: Option<HeroZonePreview>,
}

/// Hero values while a Zone awakening condition is active.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct HeroZonePreview {
    /// `Flair_rolled` band `(lo, hi)` (`hi <= 105`).
    pub flair_band: (i32, i32),
    /// On-ball Mod-3 salt lock probability (`0.0..=1.0`).
    pub salt_lock_probability: f64,
}

/// Why Hero Mode does not apply to the previewed player.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HeroSkip {
    /// No `heroes.cfg` configuration was supplied.
    NoConfig,
    /// `hero_mode off`.
    ModeOff,
    /// The player's UID is unknown.
    NoUid,
    /// The UID is not designated in `heroes.cfg`.
    NotListed,
    /// The player is a goalkeeper and the entry does not opt in with `allow_gk`.
    GoalkeeperNotAllowed,
}

/// The attribute block is one the hook refuses to touch at all: no remap, no Star stage.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PreviewRejected {
    /// All 69 bytes are zero (missing player record).
    AllZeroBlock,
    /// A slot is outside the expected layout range (`[0..15] <= 20`, `[15..69] <= 100`).
    AttrOutOfRange {
        index: usize,
        value: u8,
        max_expected: u8,
    },
}

/// Full before / after comparison for one player.
#[derive(Debug, Clone, PartialEq)]
pub struct PlayerPreview {
    /// Per-slot vanilla value and `levers.cfg` result.
    pub slots: [SlotPreview; 69],
    pub plan_a: Result<PlanAPreview, StarSkip>,
    pub plan_b: Result<PlanBPreview, PlanBSkip>,
    pub hero: Result<HeroPreview, HeroSkip>,
}

/// Star stages (Plan A, then Plan B on Plan A's result) for one player whose attribute block
/// already passed the layout check.
///
/// `vanilla_attrs` is the PRE-remap block; `live_flair` and `ppm` are the signed Flair byte and
/// PPM mask as they stand when Plan A runs (after `levers.cfg`).
pub fn preview_star_stages(
    cfg: &StarFlairConfig,
    vanilla_attrs: &[u8; 69],
    live_flair: i8,
    ppm: u64,
    ca: u16,
    pa: u16,
    current_rep: u16,
) -> StarStagesPreview {
    let gk_pos = vanilla_attrs[STAR_ATTR_IDX_GK_POS];
    let plan_a = cfg
        .select_plan_a(
            gk_pos,
            vanilla_attrs[STAR_ATTR_IDX_FLAIR],
            vanilla_attrs[STAR_ATTR_IDX_TECHNIQUE],
            ca,
            pa,
            current_rep,
        )
        .map(|(tier, rule)| {
            let (flair_after, ppm_after) = rule.plan_a_effect(live_flair, ppm);
            PlanAPreview {
                tier,
                flair_before: live_flair,
                flair_after,
                ppm_before: ppm,
                ppm_after,
            }
        });

    // Plan B reads whatever Plan A left on the player (untouched values when Plan A skipped).
    let (flair_signed, ppm_now) = plan_a
        .as_ref()
        .map_or((live_flair, ppm), |a| (a.flair_after, a.ppm_after));
    let plan_b = cfg
        .select_plan_b(gk_pos, flair_signed, ppm_now, ca, pa, current_rep)
        .map(|(tier, eff_flair_target)| PlanBPreview {
            tier,
            eff_flair_target,
        });

    StarStagesPreview { plan_a, plan_b }
}

/// Layout guard: the same ranges the hook checks before it touches a block.
fn check_attr_block(raw_attrs: &[u8; 69]) -> Result<(), PreviewRejected> {
    if raw_attrs.iter().all(|&b| b == 0) {
        return Err(PreviewRejected::AllZeroBlock);
    }
    for (index, &value) in raw_attrs.iter().enumerate() {
        let max_expected = if index < 15 { 20 } else { 100 };
        if value > max_expected {
            return Err(PreviewRejected::AttrOutOfRange {
                index,
                value,
                max_expected,
            });
        }
    }
    Ok(())
}

fn preview_hero(
    hero: Option<&HeroConfig>,
    uid: Option<u32>,
    gk_pos: u8,
) -> Result<HeroPreview, HeroSkip> {
    let cfg = hero.ok_or(HeroSkip::NoConfig)?;
    let mode = match cfg.mode {
        HeroMode::Off => return Err(HeroSkip::ModeOff),
        HeroMode::Observe => HeroPreviewMode::Observe,
        HeroMode::On => HeroPreviewMode::On,
    };
    let uid = uid.ok_or(HeroSkip::NoUid)?;
    let resolved = cfg.resolve_player(uid).ok_or(HeroSkip::NotListed)?;
    if gk_pos >= GOALKEEPER_POS_MIN && !resolved.allow_gk {
        return Err(HeroSkip::GoalkeeperNotAllowed);
    }

    // Same final clamp the runtime applies to the band: `hi <= 105`, `0 <= lo <= hi`.
    let band = |zone_active: bool| {
        let (lo, hi) = resolved.spec.effective_flair_band(zone_active);
        let hi = hi.clamp(0, MAX_SAFE_HERO_FLAIR_ROLLED);
        (lo.clamp(0, hi), hi)
    };
    Ok(HeroPreview {
        mode,
        resolved,
        flair_band: band(false),
        salt_lock_probability: resolved.spec.salt_lock_probability(false),
        zone: ((resolved.spec.zone_mask & ALLOWED_HERO_ZONE_MASK) != 0).then(|| HeroZonePreview {
            flair_band: band(true),
            salt_lock_probability: resolved.spec.salt_lock_probability(true),
        }),
    })
}

/// Previews everything the tuner does to one player: `levers.cfg` remap, Plan A, Plan B and
/// Hero Mode, chained exactly as the native hook chains them.
pub fn preview_player(
    player: &PreviewInput,
    levers: &LeverConfig,
    hero: Option<&HeroConfig>,
) -> Result<PlayerPreview, PreviewRejected> {
    check_attr_block(&player.raw_attrs)?;

    let after = levers.simulate_player(&player.raw_attrs);
    let slots = std::array::from_fn(|i| SlotPreview {
        before: player.raw_attrs[i],
        after: after[i],
    });

    let star = preview_star_stages(
        &levers.star_flair,
        &player.raw_attrs,
        after[STAR_ATTR_IDX_FLAIR],
        player.ppm_mask,
        player.ca,
        player.pa,
        player.current_rep,
    );
    let hero = preview_hero(hero, player.uid, player.raw_attrs[STAR_ATTR_IDX_GK_POS]);

    // An applied Hero (`on`) is handled before the Star ladder and excluded from Plan B;
    // `observe` writes nothing, so Plan B still runs.
    let hero_applied = matches!(&hero, Ok(h) if h.mode == HeroPreviewMode::On);
    let plan_b = match star.plan_b {
        Ok(_) if hero_applied => Err(PlanBSkip::HeroTakesPrecedence),
        other => other.map_err(PlanBSkip::Star),
    };

    Ok(PlayerPreview {
        slots,
        plan_a: star.plan_a,
        plan_b,
        hero,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::hero_mode::{HERO_ZONE_CLUTCH75, HeroPlayerEntry, HeroPresetKind, HeroPresetSpec};
    use crate::star_flair::{
        PPM_BIT_PMOK, PPM_BIT_PMOO, PPM_BIT_PMRO, PPM_BIT_PMTT, StarFlairMode,
    };
    use crate::{BuiltinPreset, LeverConfig};

    /// Valid outfield block: position ratings 1 (one natural position at 20), attributes `fill`.
    fn outfield_block(fill: u8) -> [u8; 69] {
        let mut buf = [fill; 69];
        for b in &mut buf[..15] {
            *b = 1;
        }
        buf[12] = 20;
        buf
    }

    fn player(raw_attrs: [u8; 69], ca: u16, pa: u16, current_rep: u16) -> PreviewInput {
        PreviewInput {
            raw_attrs,
            ca,
            pa,
            current_rep,
            ppm_mask: 0,
            uid: None,
        }
    }

    /// Flair 92 / Technique 91, CA 182 / PA 190 / Rep 8800: a default-ladder T3 superstar.
    fn superstar() -> PreviewInput {
        let mut raw = outfield_block(70);
        raw[STAR_ATTR_IDX_FLAIR] = 92;
        raw[STAR_ATTR_IDX_TECHNIQUE] = 91;
        player(raw, 182, 190, 8800)
    }

    fn balanced_with_star(mode: StarFlairMode) -> LeverConfig {
        let mut levers = LeverConfig::balanced();
        levers.star_flair = StarFlairConfig::with_mode(mode);
        levers
    }

    fn hero_cfg(mode: HeroMode, entry: HeroPlayerEntry) -> HeroConfig {
        HeroConfig {
            mode,
            players: vec![entry],
            ..HeroConfig::default()
        }
    }

    #[test]
    fn balanced_default_golden_vector_for_an_ordinary_player() {
        let mut raw = outfield_block(60);
        raw[22] = 80;
        let p = player(raw, 110, 120, 4500);
        let out = preview_player(&p, &LeverConfig::balanced(), None).expect("valid block");

        // Locked position slots are never remapped.
        assert_eq!(out.slots[0], SlotPreview { before: 1, after: 1 });
        assert_eq!(out.slots[12], SlotPreview { before: 20, after: 20 });
        // Passing (#22): mix 0.75*80 + 0.15*60 + 0.10*60 = 75.0; remap 1.65*75 - 65 = 58.75 -> 59
        assert_eq!(out.slots[22], SlotPreview { before: 80, after: 59 });
        assert_eq!(out.slots[22].delta(), -21);
        // Vision (#25): mix 0.55*60 + 0.30*80 + 0.10*60 + 0.05*60 = 66.0; remap 1.45*66 - 45 = 50.7 -> 51
        assert_eq!(out.slots[25], SlotPreview { before: 60, after: 51 });
        assert_eq!(out.slots[25].delta(), -9);
        // Technique (#38): remap 1.65*60 - 65 = 34
        assert_eq!(out.slots[38], SlotPreview { before: 60, after: 34 });
        assert_eq!(out.slots[38].delta(), -26);
        // Flair (#41): no rule in Balanced
        assert_eq!(out.slots[41], SlotPreview { before: 60, after: 60 });
        // Teamwork (#43): mix-only 0.65*60 + 0.20*60 + 0.15*60 = 60
        assert_eq!(out.slots[43], SlotPreview { before: 60, after: 60 });
        // Acceleration (#49): remap 0.85*60 + 9 = 60
        assert_eq!(out.slots[49], SlotPreview { before: 60, after: 60 });
        assert_eq!(out.slots[49].delta(), 0);

        // Balanced ships with the Star ladder off and no heroes.cfg was supplied.
        assert_eq!(out.plan_a, Err(StarSkip::ModeDisabled));
        assert_eq!(out.plan_b, Err(PlanBSkip::Star(StarSkip::ModeDisabled)));
        assert_eq!(out.hero, Err(HeroSkip::NoConfig));
    }

    #[test]
    fn every_slot_after_value_equals_simulate_player() {
        let mut ramp = outfield_block(1);
        for (i, b) in ramp.iter_mut().enumerate().skip(15) {
            *b = ((i * 7) % 100 + 1) as u8;
        }
        let players = [outfield_block(60), outfield_block(100), outfield_block(5), ramp];
        let configs = [
            LeverConfig::balanced(),
            LeverConfig::from_preset(BuiltinPreset::Gentle50),
            balanced_with_star(StarFlairMode::PlanBAuto),
            LeverConfig::parse("remap 41 1.0 -122.0 -128 100\nremap 39 1.3 0.0 1 127\n"),
        ];
        for levers in &configs {
            for raw in &players {
                let sim = levers.simulate_player(raw);
                let out = preview_player(&player(*raw, 150, 160, 7000), levers, None)
                    .expect("valid block");
                for i in 0..69 {
                    assert_eq!(out.slots[i].before, raw[i], "slot {i} before");
                    assert_eq!(out.slots[i].after, sim[i], "slot {i} after");
                    assert_eq!(out.slots[i].delta(), sim[i] as i16 - raw[i] as i16, "slot {i} delta");
                }
            }
        }
        // The loop above must have exercised a real remap, not only identity slots.
        let moved = preview_player(&player(players[0], 150, 160, 7000), &configs[0], None).unwrap();
        assert_eq!(moved.slots[38].after, 34);
    }

    #[test]
    fn superstar_golden_vector_chains_levers_plan_a_and_plan_b() {
        let mut p = superstar();
        p.ppm_mask = PPM_BIT_PMOO; // already owns "Uses Outside Of Foot"
        let out = preview_player(&p, &balanced_with_star(StarFlairMode::PlanBAuto), None)
            .expect("valid block");

        // levers.cfg: Technique 1.65*91 - 65 = 85.15 -> 85; Flair has no rule.
        assert_eq!(out.slots[38], SlotPreview { before: 91, after: 85 });
        assert_eq!(out.slots[41], SlotPreview { before: 92, after: 92 });

        // Plan A: T3 (CA 182 >= 170 and Rep 8800 >= 8200, vanilla Flair 92 >= 88, Tech 91 >= 85)
        // -> Flair floor 98, grants PMtt | PMok | PMoo of which PMoo is already owned.
        let a = out.plan_a.expect("T3 superstar");
        assert_eq!(a.tier, StarTier::T3);
        assert_eq!((a.flair_before, a.flair_after), (92, 98));
        assert_eq!(a.ppm_before, PPM_BIT_PMOO);
        assert_eq!(a.ppm_after, PPM_BIT_PMOO | PPM_BIT_PMTT | PPM_BIT_PMOK);
        assert_eq!(a.ppm_granted(), PPM_BIT_PMTT | PPM_BIT_PMOK);
        assert!(a.mutated());

        // Plan B: T3 on Plan A's Flair 98 (>= min(88, 98)) and granted PMtt -> eff_flair 90.
        assert_eq!(
            out.plan_b,
            Ok(PlanBPreview {
                tier: StarTier::T3,
                eff_flair_target: 90
            })
        );

        // Plan A only: same Plan A result, Plan B stage is not part of the mode.
        let only_a = preview_player(&p, &balanced_with_star(StarFlairMode::PlanA), None).unwrap();
        assert_eq!(only_a.plan_a, Ok(a));
        assert_eq!(only_a.plan_b, Err(PlanBSkip::Star(StarSkip::ModeDisabled)));
    }

    #[test]
    fn plan_a_uses_vanilla_attrs_for_the_tier_and_signed_post_lever_flair_for_the_floor() {
        // levers.cfg drags live Flair to 92 - 122 = -30 (signed); eligibility still reads vanilla 92.
        let mut levers = LeverConfig::parse("remap 41 1.0 -122.0 -128 100\n");
        levers.star_flair = StarFlairConfig::with_mode(StarFlairMode::PlanBAuto);
        let out = preview_player(&superstar(), &levers, None).unwrap();
        assert_eq!(out.slots[41], SlotPreview { before: 92, after: -30 });
        let a = out.plan_a.expect("tier judged on vanilla Flair");
        assert_eq!(a.tier, StarTier::T3);
        assert_eq!((a.flair_before, a.flair_after), (-30, 98));
        assert_eq!(out.plan_b.map(|b| (b.tier, b.eff_flair_target)), Ok((StarTier::T3, 90)));

        // flair_floor = 0 disables the floor: Flair stays -30, PPM is still granted, and Plan B
        // (which reads the signed live Flair) no longer matches any tier.
        levers.star_flair.t3.flair_floor = 0;
        let out = preview_player(&superstar(), &levers, None).unwrap();
        let a = out.plan_a.expect("still T3");
        assert_eq!((a.flair_before, a.flair_after), (-30, -30));
        assert_eq!(a.ppm_granted(), PPM_BIT_PMTT | PPM_BIT_PMOK | PPM_BIT_PMOO);
        assert!(a.mutated());
        assert_eq!(out.plan_b, Err(PlanBSkip::Star(StarSkip::NoTierMatched)));
    }

    #[test]
    fn plan_b_tier_is_selected_independently_of_plan_a() {
        let levers = balanced_with_star(StarFlairMode::PlanB2Pressing);

        // Flair 84 / Tech 82, CA 162 / Rep 7600: Plan A T2 (floor 88, PMtt | PMoo); Plan B T2 (65).
        let mut raw = outfield_block(60);
        raw[STAR_ATTR_IDX_FLAIR] = 84;
        raw[STAR_ATTR_IDX_TECHNIQUE] = 82;
        let out = preview_player(&player(raw, 162, 175, 7600), &levers, None).unwrap();
        let a = out.plan_a.expect("T2");
        assert_eq!((a.tier, a.flair_after), (StarTier::T2, 88));
        assert_eq!(a.ppm_granted(), PPM_BIT_PMTT | PPM_BIT_PMOO);
        assert_eq!(out.plan_b.map(|b| (b.tier, b.eff_flair_target)), Ok((StarTier::T2, 65)));

        // Technique 50 fails every Plan A tier, but Plan B never reads Technique: Flair 80 >= 75
        // and CA 148 >= 145 still hit T1 (target 45) with the player's own, untouched values.
        raw[STAR_ATTR_IDX_FLAIR] = 80;
        raw[STAR_ATTR_IDX_TECHNIQUE] = 50;
        let out = preview_player(&player(raw, 148, 160, 6800), &levers, None).unwrap();
        assert_eq!(out.plan_a, Err(StarSkip::NoTierMatched));
        assert_eq!(out.plan_b.map(|b| (b.tier, b.eff_flair_target)), Ok((StarTier::T1, 45)));
    }

    #[test]
    fn plan_a_grants_only_allowed_bits_the_player_lacks() {
        let mut levers = balanced_with_star(StarFlairMode::PlanA);
        levers.star_flair.t3.ppm_mask = PPM_BIT_PMTT | PPM_BIT_PMRO | (1 << 3); // bit 3 is not allowed
        let mut p = superstar();
        p.ppm_mask = PPM_BIT_PMTT | (1 << 60);
        let a = preview_player(&p, &levers, None).unwrap().plan_a.expect("T3");
        assert_eq!(a.ppm_granted(), PPM_BIT_PMRO);
        assert_eq!(a.ppm_after, PPM_BIT_PMTT | PPM_BIT_PMRO | (1 << 60));
    }

    #[test]
    fn goalkeeper_and_insane_ability_report_the_reason_instead_of_defaults() {
        let levers = balanced_with_star(StarFlairMode::PlanBAuto);
        let star = superstar();
        // Positive twin: the untouched superstar is T3 in both stages.
        let ok = preview_player(&star, &levers, None).unwrap();
        assert_eq!(ok.plan_a.map(|a| a.tier), Ok(StarTier::T3));
        assert_eq!(ok.plan_b.map(|b| b.tier), Ok(StarTier::T3));

        // GK rating 14 is still an outfield player; 15 is a goalkeeper.
        let mut almost_gk = star.clone();
        almost_gk.raw_attrs[STAR_ATTR_IDX_GK_POS] = 14;
        assert_eq!(
            preview_player(&almost_gk, &levers, None).unwrap().plan_a.map(|a| a.tier),
            Ok(StarTier::T3)
        );
        let mut gk = star.clone();
        gk.raw_attrs[STAR_ATTR_IDX_GK_POS] = 15;
        let out = preview_player(&gk, &levers, None).unwrap();
        assert_eq!(out.plan_a, Err(StarSkip::Goalkeeper));
        assert_eq!(out.plan_b, Err(PlanBSkip::Star(StarSkip::Goalkeeper)));
        // The lever remap itself still applies to goalkeepers.
        assert_eq!(out.slots[38], SlotPreview { before: 91, after: 85 });

        // CA > PA, PA > 200 and Rep > 10000 are struct-sanity failures, not "no tier".
        for (ca, pa, rep) in [(191, 190, 8800), (182, 201, 8800), (182, 190, 10_001), (0, 190, 8800)] {
            let mut bad = star.clone();
            (bad.ca, bad.pa, bad.current_rep) = (ca, pa, rep);
            let out = preview_player(&bad, &levers, None).unwrap();
            assert_eq!(out.plan_a, Err(StarSkip::AbilityOutOfRange), "ca={ca} pa={pa} rep={rep}");
            assert_eq!(
                out.plan_b,
                Err(PlanBSkip::Star(StarSkip::AbilityOutOfRange)),
                "ca={ca} pa={pa} rep={rep}"
            );
        }

        // A sane but ordinary player is a different reason again.
        let avg = player(outfield_block(50), 110, 120, 4500);
        let out = preview_player(&avg, &levers, None).unwrap();
        assert_eq!(out.plan_a, Err(StarSkip::NoTierMatched));
        assert_eq!(out.plan_b, Err(PlanBSkip::Star(StarSkip::NoTierMatched)));
    }

    #[test]
    fn blocks_the_hook_refuses_are_rejected_as_a_whole() {
        let levers = balanced_with_star(StarFlairMode::PlanBAuto);
        assert!(preview_player(&superstar(), &levers, None).is_ok());

        let mut zero = superstar();
        zero.raw_attrs = [0; 69];
        assert_eq!(preview_player(&zero, &levers, None), Err(PreviewRejected::AllZeroBlock));

        let mut bad_pos = superstar();
        bad_pos.raw_attrs[3] = 21;
        assert_eq!(
            preview_player(&bad_pos, &levers, None),
            Err(PreviewRejected::AttrOutOfRange {
                index: 3,
                value: 21,
                max_expected: 20
            })
        );

        let mut bad_attr = superstar();
        bad_attr.raw_attrs[41] = 101;
        assert_eq!(
            preview_player(&bad_attr, &levers, None),
            Err(PreviewRejected::AttrOutOfRange {
                index: 41,
                value: 101,
                max_expected: 100
            })
        );

        // Boundary values 20 and 100 are valid.
        let mut edge = superstar();
        edge.raw_attrs[3] = 20;
        edge.raw_attrs[41] = 100;
        assert!(preview_player(&edge, &levers, None).is_ok());
    }

    #[test]
    fn hero_reports_resolved_spec_and_whether_it_is_observe_or_on() {
        let levers = balanced_with_star(StarFlairMode::PlanBAuto);
        let mut p = superstar();
        p.uid = Some(1234);
        let entry = HeroPlayerEntry::new(1234, HeroPresetKind::Overload);

        // Observe: dry-run, so Plan B still runs for the player.
        let observe = hero_cfg(HeroMode::Observe, entry.clone());
        let out = preview_player(&p, &levers, Some(&observe)).unwrap();
        let h = out.hero.expect("designated UID");
        assert_eq!(h.mode, HeroPreviewMode::Observe);
        assert_eq!(Some(h.resolved), observe.resolve_player(1234));
        assert_eq!(h.resolved.spec, HeroPresetSpec::DEFAULT_OVERLOAD);
        // Overload band 95..=105; Zone uplift +5 capped at 105.
        assert_eq!(h.flair_band, (95, 105));
        let zone = h.zone.expect("Overload enables Zone triggers");
        assert_eq!(zone.flair_band, (100, 105));
        // rare 75% -> p_lock = (3*0.75 - 1) / 2 = 0.625; Zone 90% -> (3*0.90 - 1) / 2 = 0.85
        assert!((h.salt_lock_probability - 0.625).abs() < 1e-12);
        assert!((zone.salt_lock_probability - 0.85).abs() < 1e-12);
        assert_eq!(out.plan_b.map(|b| b.tier), Ok(StarTier::T3));

        // On: same spec, applied, and it takes precedence over Plan B (Plan A still runs).
        let on = hero_cfg(HeroMode::On, entry.clone());
        let out = preview_player(&p, &levers, Some(&on)).unwrap();
        let h_on = out.hero.expect("designated UID");
        assert_eq!(h_on.mode, HeroPreviewMode::On);
        assert_eq!(h_on.resolved, h.resolved);
        assert_eq!(out.plan_a.map(|a| a.tier), Ok(StarTier::T3));
        assert_eq!(out.plan_b, Err(PlanBSkip::HeroTakesPrecedence));

        // Per-player overrides flow through resolve_player.
        let mut steady = HeroPlayerEntry::new(1234, HeroPresetKind::Steady);
        steady.flair_band_override = Some((70, 90));
        let out = preview_player(&p, &levers, Some(&hero_cfg(HeroMode::On, steady))).unwrap();
        let h = out.hero.unwrap();
        assert_eq!(h.resolved.preset, HeroPresetKind::Steady);
        // Steady enables no Zone trigger by default, so there are no Zone values to show.
        assert_eq!(h.resolved.spec.zone_mask, 0);
        assert_eq!((h.flair_band, h.zone), ((70, 90), None));
        assert_eq!(h.salt_lock_probability, 0.0);
    }

    #[test]
    fn hero_zone_values_are_absent_when_no_zone_trigger_is_enabled() {
        let levers = LeverConfig::balanced();
        let mut p = superstar();
        p.uid = Some(1234);
        let mut entry = HeroPlayerEntry::new(1234, HeroPresetKind::Overload);
        entry.zone_mask_override = Some(0);
        let out = preview_player(&p, &levers, Some(&hero_cfg(HeroMode::On, entry.clone()))).unwrap();
        let h = out.hero.expect("designated UID");
        assert_eq!(h.resolved.spec.zone_mask, 0);
        assert_eq!(h.flair_band, (95, 105));
        assert_eq!(h.zone, None);

        // A single enabled trigger is enough to report Zone values.
        entry.zone_mask_override = Some(HERO_ZONE_CLUTCH75);
        let out = preview_player(&p, &levers, Some(&hero_cfg(HeroMode::On, entry))).unwrap();
        assert_eq!(out.hero.unwrap().zone.map(|z| z.flair_band), Some((100, 105)));
    }

    #[test]
    fn hero_skip_reasons_are_explicit() {
        let levers = balanced_with_star(StarFlairMode::PlanBAuto);
        let mut p = superstar();
        p.uid = Some(1234);
        let entry = HeroPlayerEntry::new(1234, HeroPresetKind::Showman);
        let on = hero_cfg(HeroMode::On, entry.clone());
        // Positive twin.
        assert!(preview_player(&p, &levers, Some(&on)).unwrap().hero.is_ok());

        let hero_of = |p: &PreviewInput, cfg: Option<&HeroConfig>| {
            preview_player(p, &levers, cfg).unwrap().hero
        };
        assert_eq!(hero_of(&p, None), Err(HeroSkip::NoConfig));
        assert_eq!(
            hero_of(&p, Some(&hero_cfg(HeroMode::Off, entry.clone()))),
            Err(HeroSkip::ModeOff)
        );
        let mut anon = p.clone();
        anon.uid = None;
        assert_eq!(hero_of(&anon, Some(&on)), Err(HeroSkip::NoUid));
        let mut other = p.clone();
        other.uid = Some(999);
        assert_eq!(hero_of(&other, Some(&on)), Err(HeroSkip::NotListed));

        // A Hero that does not apply leaves Plan B to the Star ladder.
        let out = preview_player(&other, &levers, Some(&on)).unwrap();
        assert_eq!(out.plan_b.map(|b| b.tier), Ok(StarTier::T3));

        // Goalkeepers need the entry's allow_gk opt-in (and are never Star players either way).
        let mut gk = p.clone();
        gk.raw_attrs[STAR_ATTR_IDX_GK_POS] = 20;
        assert_eq!(hero_of(&gk, Some(&on)), Err(HeroSkip::GoalkeeperNotAllowed));
        let mut gk_entry = entry.clone();
        gk_entry.allow_gk = true;
        let gk_on = hero_cfg(HeroMode::On, gk_entry);
        let out = preview_player(&gk, &levers, Some(&gk_on)).unwrap();
        assert_eq!(out.hero.map(|h| h.mode), Ok(HeroPreviewMode::On));
        assert_eq!(out.plan_b, Err(PlanBSkip::Star(StarSkip::Goalkeeper)));
    }

    #[test]
    fn hero_flair_band_never_exceeds_the_safe_rolled_ceiling() {
        let levers = LeverConfig::balanced();
        let mut p = superstar();
        p.uid = Some(7);
        let mut entry = HeroPlayerEntry::new(7, HeroPresetKind::Overload);
        entry.flair_band_override = Some((110, 130)); // hostile, bypassing the parser
        let out = preview_player(&p, &levers, Some(&hero_cfg(HeroMode::On, entry))).unwrap();
        let h = out.hero.expect("designated UID");
        assert_eq!(h.flair_band, (105, 105));
        assert_eq!(h.zone.map(|z| z.flair_band), Some((105, 105)));
        assert_eq!(MAX_SAFE_HERO_FLAIR_ROLLED, 105);
    }
}
