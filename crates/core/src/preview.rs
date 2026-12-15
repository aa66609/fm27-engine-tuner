//! Pure per-player "before / after tuning" preview.
//!
//! Chains the same stages, in the same order, as the native hook does for one player:
//!
//! 1. `levers.cfg` remap of the 69-byte attribute block ([`LeverConfig::simulate_player`]),
//!    unless `scope watched_only` keeps it off the match the player is in ([`RemapPreview`]);
//! 2. Pre-match Star Gate: tier matched on the PRE-remap attributes, signed `i8` Flair floor and
//!    match-scoped PPM grant applied on top of the POST-remap live Flair;
//! 3. In-match live boost: tier matched on the signed Flair and PPM mask left after pre-match
//!    setup (it never reads Technique, so its tier can differ or hit independently);
//! 4. Hero Mode: the resolved spec of a designated UID (`observe` = dry-run, `on` = applied; an
//!    applied Hero takes precedence over the in-match Star Boost).
//!
//! The tier predicates live in [`crate::star_flair`] and are the very functions the hook calls,
//! so the preview cannot drift from the runtime. A stage that does not apply reports why
//! instead of returning default values.

use crate::{LeverConfig, MatchScope};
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
    /// The kind of match build the player is previewed in (decides only whether
    /// `scope watched_only` skips the `levers.cfg` remap).
    pub match_kind: PreviewMatchKind,
}

/// Whether the match build passes the hook's `scope watched_only` check
/// (`a10 == 0 && GAME_MATCH_BUILDER::vtable[1](this) == 1`).
///
/// This is the hook's verdict, not the effect: the remap is skipped only when `levers.cfg`
/// says `scope watched_only` AND has at least one active mix/remap rule AND the build is
/// [`Self::NotWatched`]; [`preview_player`] derives that itself and reports it as
/// [`PlayerPreview::remap`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum PreviewMatchKind {
    /// A match the user watches (live / spectated match, mid-match Instant Result).
    #[default]
    Watched,
    /// Everything else the hook sees: background Full Detail AI vs AI, pre-kickoff Instant
    /// Result, Holiday and non-match builds. (The hook also takes this path, failing safe, when
    /// the `vtable[1]` getter is unavailable.)
    NotWatched,
}

/// What happened to the `levers.cfg` mix/remap stage for the previewed player.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RemapPreview {
    /// The mix/remap ran (it may still have left every slot unchanged, e.g. without any rule).
    Applied,
    /// `scope watched_only` kept the mix/remap off this match: every slot keeps its vanilla
    /// value. Star Boost (pre-match and in-match) and Hero Mode are not gated by `scope` and are still reported.
    SkippedByScope,
}

/// Before / after values of one attribute slot.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SlotPreview {
    /// Vanilla raw value.
    pub before: u8,
    /// Signed `i8` value written by `levers.cfg` ([`LeverConfig::simulate_player`]); equal to
    /// `before` when the remap is [`RemapPreview::SkippedByScope`]. The pre-match Flair floor is NOT
    /// folded in here; see [`PreMatchStarPreview::flair_after`].
    pub after: i8,
}

impl SlotPreview {
    /// `after - before`.
    pub fn delta(&self) -> i16 {
        self.after as i16 - self.before as i16
    }
}

/// Pre-match Star Gate outcome for a player who matched a tier.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PreMatchStarPreview {
    /// Matched tier (never [`StarTier::None`]).
    pub tier: StarTier,
    /// Signed live Flair entering the pre-match Star Gate: the `levers.cfg` result, or the vanilla Flair when
    /// the remap is [`RemapPreview::SkippedByScope`].
    pub flair_before: i8,
    /// Signed live Flair after the tier's `flair_floor`.
    pub flair_after: i8,
    /// PPM mask entering the pre-match Star Gate.
    pub ppm_before: u64,
    /// PPM mask for this match after the tier's grant.
    pub ppm_after: u64,
}

impl PreMatchStarPreview {
    /// PPM bits granted for this match only: inside `ALLOWED_STAR_PPM_MASK` and not already owned.
    pub fn ppm_granted(&self) -> u64 {
        self.ppm_after & !self.ppm_before
    }

    /// `true` when the pre-match Star Gate changes at least one byte / bit for this player.
    pub fn mutated(&self) -> bool {
        self.flair_after != self.flair_before || self.ppm_after != self.ppm_before
    }
}

/// In-match live Flair boost outcome for a player who matched a tier.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LiveFlairPreview {
    /// Matched tier (never [`StarTier::None`]).
    pub tier: StarTier,
    /// `eff_flair` ceiling (`1..=100`) the player is lifted to whenever the vanilla refresh
    /// leaves it lower. A vanilla value already at or above the target is left alone.
    pub eff_flair_target: i32,
}

/// Why the in-match live Flair boost does not apply to the previewed player.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LiveFlairSkip {
    /// In-match Star Boost selection rejected the player.
    Star(StarSkip),
    /// A tier matched, but the player is an applied Hero (`hero_mode on`), which takes
    /// precedence over the in-match Star Boost.
    HeroTakesPrecedence,
}

/// Pre-match and in-match outcomes of the Star Boost stages for one player.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct StarStagesPreview {
    pub prematch: Result<PreMatchStarPreview, StarSkip>,
    pub live: Result<LiveFlairPreview, StarSkip>,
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
    /// Whether the `levers.cfg` mix/remap ran or was skipped by `scope watched_only`.
    pub remap: RemapPreview,
    pub prematch: Result<PreMatchStarPreview, StarSkip>,
    pub live: Result<LiveFlairPreview, LiveFlairSkip>,
    pub hero: Result<HeroPreview, HeroSkip>,
}

/// Star Boost stages (pre-match gate, then in-match boost on its result) for one player whose
/// attribute block already passed the layout check.
///
/// `vanilla_attrs` is the PRE-remap block; `live_flair` and `ppm` are the signed Flair byte and
/// PPM mask as they stand when the pre-match gate runs (after `levers.cfg`).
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
    let prematch = cfg
        .select_prematch(
            gk_pos,
            vanilla_attrs[STAR_ATTR_IDX_FLAIR],
            vanilla_attrs[STAR_ATTR_IDX_TECHNIQUE],
            ca,
            pa,
            current_rep,
        )
        .map(|(tier, rule)| {
            let (flair_after, ppm_after) = rule.prematch_effect(live_flair, ppm);
            PreMatchStarPreview {
                tier,
                flair_before: live_flair,
                flair_after,
                ppm_before: ppm,
                ppm_after,
            }
        });

    let (flair_signed, ppm_now) = prematch
        .as_ref()
        .map_or((live_flair, ppm), |a| (a.flair_after, a.ppm_after));
    let live = cfg
        .select_live(gk_pos, flair_signed, ppm_now, ca, pa, current_rep)
        .map(|(tier, eff_flair_target)| LiveFlairPreview {
            tier,
            eff_flair_target,
        });

    StarStagesPreview { prematch, live }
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

/// Previews everything the tuner does to one player: `levers.cfg` remap, pre-match Star Gate,
/// in-match live Flair boost, and Hero Mode, chained exactly as the native hook chains them.
///
/// `scope watched_only` gates the remap only. In a [`PreviewMatchKind::NotWatched`] build the
/// slots keep their vanilla values, the pre-match gate puts its floor on the vanilla signed Flair,
/// and the in-match boost / Hero Mode are evaluated as in any other match.
///
/// Not modelled: with `star_flair_mode commentary` the in-match boost comes only from the commentary
/// hook, which is documented as a watched-match hook. Whether it fires in a not-watched match
/// has not been verified in the running game, so `live` reports the tier the player qualifies
/// for, not a promise that the boost is delivered there.
///
/// A block that fails the layout check is always [`PreviewRejected`], also where the hook would
/// not even read it (remap skipped, Star ladder off, Hero Mode not active): nothing is applied
/// to it either way.
pub fn preview_player(
    player: &PreviewInput,
    levers: &LeverConfig,
    hero: Option<&HeroConfig>,
) -> Result<PlayerPreview, PreviewRejected> {
    check_attr_block(&player.raw_attrs)?;

    let remap = if levers.scope == MatchScope::WatchedOnly
        && levers.active_channel_count() > 0
        && player.match_kind == PreviewMatchKind::NotWatched
    {
        RemapPreview::SkippedByScope
    } else {
        RemapPreview::Applied
    };
    let after: [i8; 69] = match remap {
        RemapPreview::Applied => levers.simulate_player(&player.raw_attrs),
        RemapPreview::SkippedByScope => player.raw_attrs.map(|raw| raw as i8),
    };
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

    let hero_applied = matches!(&hero, Ok(h) if h.mode == HeroPreviewMode::On);
    let live = match star.live {
        Ok(_) if hero_applied => Err(LiveFlairSkip::HeroTakesPrecedence),
        other => other.map_err(LiveFlairSkip::Star),
    };

    Ok(PlayerPreview {
        slots,
        remap,
        prematch: star.prematch,
        live,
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
            match_kind: PreviewMatchKind::Watched,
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

        assert_eq!(out.slots[0], SlotPreview { before: 1, after: 1 });
        assert_eq!(out.slots[12], SlotPreview { before: 20, after: 20 });
        assert_eq!(out.slots[22], SlotPreview { before: 80, after: 59 });
        assert_eq!(out.slots[22].delta(), -21);
        assert_eq!(out.slots[25], SlotPreview { before: 60, after: 51 });
        assert_eq!(out.slots[25].delta(), -9);
        assert_eq!(out.slots[38], SlotPreview { before: 60, after: 34 });
        assert_eq!(out.slots[38].delta(), -26);
        assert_eq!(out.slots[41], SlotPreview { before: 60, after: 60 });
        assert_eq!(out.slots[43], SlotPreview { before: 60, after: 60 });
        assert_eq!(out.slots[49], SlotPreview { before: 60, after: 60 });
        assert_eq!(out.slots[49].delta(), 0);

        assert_eq!(out.prematch, Err(StarSkip::ModeDisabled));
        assert_eq!(out.live, Err(LiveFlairSkip::Star(StarSkip::ModeDisabled)));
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
            balanced_with_star(StarFlairMode::BeyondCap),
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
        let moved = preview_player(&player(players[0], 150, 160, 7000), &configs[0], None).unwrap();
        assert_eq!(moved.slots[38].after, 34);
    }

    #[test]
    fn superstar_golden_vector_chains_levers_prematch_and_live() {
        let mut p = superstar();
        p.ppm_mask = PPM_BIT_PMOO;
        let out = preview_player(&p, &balanced_with_star(StarFlairMode::BeyondCap), None)
            .expect("valid block");

        assert_eq!(out.slots[38], SlotPreview { before: 91, after: 85 });
        assert_eq!(out.slots[41], SlotPreview { before: 92, after: 92 });

        let a = out.prematch.expect("T3 superstar");
        assert_eq!(a.tier, StarTier::T3);
        assert_eq!((a.flair_before, a.flair_after), (92, 98));
        assert_eq!(a.ppm_before, PPM_BIT_PMOO);
        assert_eq!(a.ppm_after, PPM_BIT_PMOO | PPM_BIT_PMTT | PPM_BIT_PMOK);
        assert_eq!(a.ppm_granted(), PPM_BIT_PMTT | PPM_BIT_PMOK);
        assert!(a.mutated());

        assert_eq!(
            out.live,
            Ok(LiveFlairPreview {
                tier: StarTier::T3,
                eff_flair_target: 90
            })
        );

        let prematch_only = preview_player(&p, &balanced_with_star(StarFlairMode::VanillaCap), None).unwrap();
        assert_eq!(prematch_only.prematch, Ok(a));
        assert_eq!(prematch_only.live, Err(LiveFlairSkip::Star(StarSkip::ModeDisabled)));
    }

    #[test]
    fn prematch_uses_vanilla_attrs_for_the_tier_and_signed_post_lever_flair_for_the_floor() {
        let mut levers = LeverConfig::parse("remap 41 1.0 -122.0 -128 100\n");
        levers.star_flair = StarFlairConfig::with_mode(StarFlairMode::BeyondCap);
        let out = preview_player(&superstar(), &levers, None).unwrap();
        assert_eq!(out.slots[41], SlotPreview { before: 92, after: -30 });
        let a = out.prematch.expect("tier judged on vanilla Flair");
        assert_eq!(a.tier, StarTier::T3);
        assert_eq!((a.flair_before, a.flair_after), (-30, 98));
        assert_eq!(out.live.map(|b| (b.tier, b.eff_flair_target)), Ok((StarTier::T3, 90)));

        levers.star_flair.t3.flair_floor = 0;
        let out = preview_player(&superstar(), &levers, None).unwrap();
        let a = out.prematch.expect("still T3");
        assert_eq!((a.flair_before, a.flair_after), (-30, -30));
        assert_eq!(a.ppm_granted(), PPM_BIT_PMTT | PPM_BIT_PMOK | PPM_BIT_PMOO);
        assert!(a.mutated());
        assert_eq!(out.live, Err(LiveFlairSkip::Star(StarSkip::NoTierMatched)));
    }

    #[test]
    fn live_tier_is_selected_independently_of_prematch() {
        let levers = balanced_with_star(StarFlairMode::PressingOnly);

        let mut raw = outfield_block(60);
        raw[STAR_ATTR_IDX_FLAIR] = 84;
        raw[STAR_ATTR_IDX_TECHNIQUE] = 82;
        let out = preview_player(&player(raw, 162, 175, 7600), &levers, None).unwrap();
        let a = out.prematch.expect("T2");
        assert_eq!((a.tier, a.flair_after), (StarTier::T2, 88));
        assert_eq!(a.ppm_granted(), PPM_BIT_PMTT | PPM_BIT_PMOO);
        assert_eq!(out.live.map(|b| (b.tier, b.eff_flair_target)), Ok((StarTier::T2, 65)));

        raw[STAR_ATTR_IDX_FLAIR] = 80;
        raw[STAR_ATTR_IDX_TECHNIQUE] = 50;
        let out = preview_player(&player(raw, 148, 160, 6800), &levers, None).unwrap();
        assert_eq!(out.prematch, Err(StarSkip::NoTierMatched));
        assert_eq!(out.live.map(|b| (b.tier, b.eff_flair_target)), Ok((StarTier::T1, 45)));
    }

    #[test]
    fn prematch_grants_only_allowed_bits_the_player_lacks() {
        let mut levers = balanced_with_star(StarFlairMode::VanillaCap);
        levers.star_flair.t3.ppm_mask = PPM_BIT_PMTT | PPM_BIT_PMRO | (1 << 3);
        let mut p = superstar();
        p.ppm_mask = PPM_BIT_PMTT | (1 << 60);
        let a = preview_player(&p, &levers, None).unwrap().prematch.expect("T3");
        assert_eq!(a.ppm_granted(), PPM_BIT_PMRO);
        assert_eq!(a.ppm_after, PPM_BIT_PMTT | PPM_BIT_PMRO | (1 << 60));
    }

    #[test]
    fn goalkeeper_and_insane_ability_report_the_reason_instead_of_defaults() {
        let levers = balanced_with_star(StarFlairMode::BeyondCap);
        let star = superstar();
        let ok = preview_player(&star, &levers, None).unwrap();
        assert_eq!(ok.prematch.map(|a| a.tier), Ok(StarTier::T3));
        assert_eq!(ok.live.map(|b| b.tier), Ok(StarTier::T3));

        let mut almost_gk = star.clone();
        almost_gk.raw_attrs[STAR_ATTR_IDX_GK_POS] = 14;
        assert_eq!(
            preview_player(&almost_gk, &levers, None).unwrap().prematch.map(|a| a.tier),
            Ok(StarTier::T3)
        );
        let mut gk = star.clone();
        gk.raw_attrs[STAR_ATTR_IDX_GK_POS] = 15;
        let out = preview_player(&gk, &levers, None).unwrap();
        assert_eq!(out.prematch, Err(StarSkip::Goalkeeper));
        assert_eq!(out.live, Err(LiveFlairSkip::Star(StarSkip::Goalkeeper)));
        assert_eq!(out.slots[38], SlotPreview { before: 91, after: 85 });

        for (ca, pa, rep) in [(191, 190, 8800), (182, 201, 8800), (182, 190, 10_001), (0, 190, 8800)] {
            let mut bad = star.clone();
            (bad.ca, bad.pa, bad.current_rep) = (ca, pa, rep);
            let out = preview_player(&bad, &levers, None).unwrap();
            assert_eq!(out.prematch, Err(StarSkip::AbilityOutOfRange), "ca={ca} pa={pa} rep={rep}");
            assert_eq!(
                out.live,
                Err(LiveFlairSkip::Star(StarSkip::AbilityOutOfRange)),
                "ca={ca} pa={pa} rep={rep}"
            );
        }

        let avg = player(outfield_block(50), 110, 120, 4500);
        let out = preview_player(&avg, &levers, None).unwrap();
        assert_eq!(out.prematch, Err(StarSkip::NoTierMatched));
        assert_eq!(out.live, Err(LiveFlairSkip::Star(StarSkip::NoTierMatched)));
    }

    #[test]
    fn blocks_the_hook_refuses_are_rejected_as_a_whole() {
        let levers = balanced_with_star(StarFlairMode::BeyondCap);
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

        let mut edge = superstar();
        edge.raw_attrs[3] = 20;
        edge.raw_attrs[41] = 100;
        assert!(preview_player(&edge, &levers, None).is_ok());
    }

    #[test]
    fn hero_reports_resolved_spec_and_whether_it_is_observe_or_on() {
        let levers = balanced_with_star(StarFlairMode::BeyondCap);
        let mut p = superstar();
        p.uid = Some(1234);
        let entry = HeroPlayerEntry::new(1234, HeroPresetKind::Overload);

        let observe = hero_cfg(HeroMode::Observe, entry.clone());
        let out = preview_player(&p, &levers, Some(&observe)).unwrap();
        let h = out.hero.expect("designated UID");
        assert_eq!(h.mode, HeroPreviewMode::Observe);
        assert_eq!(Some(h.resolved), observe.resolve_player(1234));
        assert_eq!(h.resolved.spec, HeroPresetSpec::DEFAULT_OVERLOAD);
        assert_eq!(h.flair_band, (95, 105));
        let zone = h.zone.expect("Overload enables Zone triggers");
        assert_eq!(zone.flair_band, (100, 105));
        assert!((h.salt_lock_probability - 0.625).abs() < 1e-12);
        assert!((zone.salt_lock_probability - 0.85).abs() < 1e-12);
        assert_eq!(out.live.map(|b| b.tier), Ok(StarTier::T3));

        let on = hero_cfg(HeroMode::On, entry.clone());
        let out = preview_player(&p, &levers, Some(&on)).unwrap();
        let h_on = out.hero.expect("designated UID");
        assert_eq!(h_on.mode, HeroPreviewMode::On);
        assert_eq!(h_on.resolved, h.resolved);
        assert_eq!(out.prematch.map(|a| a.tier), Ok(StarTier::T3));
        assert_eq!(out.live, Err(LiveFlairSkip::HeroTakesPrecedence));

        let mut steady = HeroPlayerEntry::new(1234, HeroPresetKind::Steady);
        steady.flair_band_override = Some((70, 90));
        let out = preview_player(&p, &levers, Some(&hero_cfg(HeroMode::On, steady))).unwrap();
        let h = out.hero.unwrap();
        assert_eq!(h.resolved.preset, HeroPresetKind::Steady);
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

        entry.zone_mask_override = Some(HERO_ZONE_CLUTCH75);
        let out = preview_player(&p, &levers, Some(&hero_cfg(HeroMode::On, entry))).unwrap();
        assert_eq!(out.hero.unwrap().zone.map(|z| z.flair_band), Some((100, 105)));
    }

    #[test]
    fn hero_skip_reasons_are_explicit() {
        let levers = balanced_with_star(StarFlairMode::BeyondCap);
        let mut p = superstar();
        p.uid = Some(1234);
        let entry = HeroPlayerEntry::new(1234, HeroPresetKind::Showman);
        let on = hero_cfg(HeroMode::On, entry.clone());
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

        let out = preview_player(&other, &levers, Some(&on)).unwrap();
        assert_eq!(out.live.map(|b| b.tier), Ok(StarTier::T3));

        let mut gk = p.clone();
        gk.raw_attrs[STAR_ATTR_IDX_GK_POS] = 20;
        assert_eq!(hero_of(&gk, Some(&on)), Err(HeroSkip::GoalkeeperNotAllowed));
        let mut gk_entry = entry.clone();
        gk_entry.allow_gk = true;
        let gk_on = hero_cfg(HeroMode::On, gk_entry);
        let out = preview_player(&gk, &levers, Some(&gk_on)).unwrap();
        assert_eq!(out.hero.map(|h| h.mode), Ok(HeroPreviewMode::On));
        assert_eq!(out.live, Err(LiveFlairSkip::Star(StarSkip::Goalkeeper)));
    }

    #[test]
    fn hero_flair_band_never_exceeds_the_safe_rolled_ceiling() {
        let levers = LeverConfig::balanced();
        let mut p = superstar();
        p.uid = Some(7);
        let mut entry = HeroPlayerEntry::new(7, HeroPresetKind::Overload);
        entry.flair_band_override = Some((110, 130));
        let out = preview_player(&p, &levers, Some(&hero_cfg(HeroMode::On, entry))).unwrap();
        let h = out.hero.expect("designated UID");
        assert_eq!(h.flair_band, (105, 105));
        assert_eq!(h.zone.map(|z| z.flair_band), Some((105, 105)));
        assert_eq!(MAX_SAFE_HERO_FLAIR_ROLLED, 105);
    }

    /// T2 star of the hook's own scope test: Flair 84 / Technique 82, CA 162 / PA 175 / Rep 7600.
    fn t2_star(match_kind: PreviewMatchKind) -> PreviewInput {
        let mut raw = outfield_block(55);
        raw[STAR_ATTR_IDX_FLAIR] = 84;
        raw[STAR_ATTR_IDX_TECHNIQUE] = 82;
        PreviewInput {
            match_kind,
            ..player(raw, 162, 175, 7600)
        }
    }

    const SCOPED_CFG: &str = "scope watched_only\nremap 22 2.25 -75.0 -55 127\nremap 41 1.0 10.0 1 100\nstar_flair_mode prematch\n";

    #[test]
    fn scope_skipped_remap_leaves_every_slot_vanilla_and_prematch_floors_the_raw_flair() {
        let levers = LeverConfig::parse_strict(SCOPED_CFG).expect("scope + remap + star_flair parse");
        assert_eq!(levers.scope, MatchScope::WatchedOnly);

        let watched = preview_player(&t2_star(PreviewMatchKind::Watched), &levers, None).unwrap();
        assert_eq!(watched.remap, RemapPreview::Applied);
        assert_eq!(watched.slots[22], SlotPreview { before: 55, after: 49 });
        assert_eq!(watched.slots[41], SlotPreview { before: 84, after: 94 });
        let a = watched.prematch.expect("T2");
        assert_eq!((a.tier, a.flair_before, a.flair_after), (StarTier::T2, 94, 94));

        let p = t2_star(PreviewMatchKind::NotWatched);
        let skipped = preview_player(&p, &levers, None).unwrap();
        assert_eq!(skipped.remap, RemapPreview::SkippedByScope);
        for (i, slot) in skipped.slots.iter().enumerate() {
            assert_eq!(slot.before, p.raw_attrs[i], "slot {i} before");
            assert_eq!(slot.after as i16, slot.before as i16, "slot {i} after");
            assert_eq!(slot.delta(), 0, "slot {i} delta");
        }
        let prematch_skipped = skipped.prematch.expect("T2 on the raw attributes");
        assert_eq!(
            (prematch_skipped.tier, prematch_skipped.flair_before, prematch_skipped.flair_after),
            (StarTier::T2, 84, 88)
        );
        assert_eq!(prematch_skipped.ppm_granted(), PPM_BIT_PMTT | PPM_BIT_PMOO);
        assert_eq!(prematch_skipped.ppm_after, a.ppm_after);
        assert!(prematch_skipped.mutated());
    }

    #[test]
    fn remap_is_skipped_only_for_watched_only_scope_with_rules_in_a_not_watched_match() {
        let not_watched = t2_star(PreviewMatchKind::NotWatched);
        let watched = t2_star(PreviewMatchKind::Watched);
        assert_eq!(PreviewMatchKind::default(), PreviewMatchKind::Watched);

        let all = LeverConfig::parse_strict(&SCOPED_CFG.replace("scope watched_only\n", "")).unwrap();
        assert_eq!(all.scope, MatchScope::All);
        let out = preview_player(&not_watched, &all, None).unwrap();
        assert_eq!(out.remap, RemapPreview::Applied);
        assert_eq!(out.slots[41], SlotPreview { before: 84, after: 94 });
        assert_eq!(Ok(out), preview_player(&watched, &all, None));

        let star_only = LeverConfig::parse_strict("scope watched_only\nstar_flair_mode prematch\n").unwrap();
        assert_eq!(star_only.active_channel_count(), 0);
        let out = preview_player(&not_watched, &star_only, None).unwrap();
        assert_eq!(out.remap, RemapPreview::Applied);
        assert_eq!(out.prematch.map(|a| (a.flair_before, a.flair_after)), Ok((84, 88)));

        let no_star = LeverConfig::parse_strict("scope watched_only\nremap 22 2.25 -75.0 -55 127\n").unwrap();
        let out = preview_player(&not_watched, &no_star, None).unwrap();
        assert_eq!(out.remap, RemapPreview::SkippedByScope);
        assert_eq!(out.slots[22], SlotPreview { before: 55, after: 55 });
        assert_eq!(out.prematch, Err(StarSkip::ModeDisabled));
        let out = preview_player(&watched, &no_star, None).unwrap();
        assert_eq!(out.remap, RemapPreview::Applied);
        assert_eq!(out.slots[22], SlotPreview { before: 55, after: 49 });
    }

    #[test]
    fn scope_skip_gates_neither_live_nor_hero_nor_the_layout_check() {
        let mut levers = LeverConfig::parse_strict("scope watched_only\nremap 41 1.0 -122.0 -128 100\n").unwrap();
        levers.star_flair = StarFlairConfig::with_mode(StarFlairMode::PressingOnly);
        let mut p = t2_star(PreviewMatchKind::NotWatched);
        p.uid = Some(1234);
        let hero = hero_cfg(HeroMode::Observe, HeroPlayerEntry::new(1234, HeroPresetKind::Showman));

        let skipped = preview_player(&p, &levers, Some(&hero)).unwrap();
        assert_eq!(skipped.remap, RemapPreview::SkippedByScope);
        assert_eq!(skipped.slots[41], SlotPreview { before: 84, after: 84 });
        assert_eq!(skipped.prematch.map(|a| (a.flair_before, a.flair_after)), Ok((84, 88)));
        assert_eq!(skipped.live.map(|b| (b.tier, b.eff_flair_target)), Ok((StarTier::T2, 65)));
        assert_eq!(skipped.hero.map(|h| h.mode), Ok(HeroPreviewMode::Observe));

        p.match_kind = PreviewMatchKind::Watched;
        let watched = preview_player(&p, &levers, Some(&hero)).unwrap();
        assert_eq!(watched.remap, RemapPreview::Applied);
        assert_eq!(watched.slots[41], SlotPreview { before: 84, after: -38 });
        assert_eq!(watched.prematch.map(|a| (a.flair_before, a.flair_after)), Ok((-38, 88)));
        assert_eq!(watched.live, skipped.live);
        assert_eq!(watched.hero, skipped.hero);

        p.match_kind = PreviewMatchKind::NotWatched;
        let on = hero_cfg(HeroMode::On, HeroPlayerEntry::new(1234, HeroPresetKind::Showman));
        let out = preview_player(&p, &levers, Some(&on)).unwrap();
        assert_eq!(out.live, Err(LiveFlairSkip::HeroTakesPrecedence));

        p.raw_attrs[41] = 101;
        assert_eq!(
            preview_player(&p, &levers, None),
            Err(PreviewRejected::AttrOutOfRange {
                index: 41,
                value: 101,
                max_expected: 100
            })
        );
    }
}
