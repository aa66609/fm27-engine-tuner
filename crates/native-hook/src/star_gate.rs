//! Pre-match tiered Star Gate (`GAME_MATCH_BUILDER::vtable[20]`, `0x184596750`).
//!
//! Operates strictly on `playing_data` (`MATCH_PLAYER + 0x2E0`) immediately after
//! `process_attr_block` finishes inside `post_vtable20_return`, using the pre-remap
//! `vanilla_attrs` snapshot for every eligibility gate so `levers.cfg` remaps (such as
//! `DEFAULT_BALANCED_CFG` remapping `Technique` to signed `[-60, 100]`) never corrupt
//! star matching.
//!
//! Verified offsets on FM27 (`27.2.0+2531741`) `game_plugin.dll`:
//! - `+0x1A0` (69 B): `ATTR_BLOCK` (`buf[0]` = GK pos `1..=20`, never remapped; `buf[38]` = Tech; `buf[41]` = Flair)
//! - `+0xE88` (`u64`): 64-bit PPM bitmask (`MATCH_PLAYER + 0x1168`)
//! - `+0xF4C` (`u16`): Potential Ability `PA` (`1..=200`, written at `0x184598126`)
//! - `+0xF66` (`u16`): Current Reputation (`0..=10000`, `MATCH_PLAYER + 0x1246`)
//! - `+0xF68` (`u16`): REAL Current Ability `CA = min(CA, PA)` (`1..=200`, written at `0x184597d83`)

use std::sync::atomic::{AtomicU64, Ordering};

/// Star tier enum, defined next to the tier predicates in the core crate.
pub use fm27_tuner_core::StarTier;
use fm27_tuner_core::{
    STAR_ATTR_IDX_FLAIR, STAR_ATTR_IDX_GK_POS, STAR_ATTR_IDX_TECHNIQUE, StarFlairConfig,
};

use crate::hook::{ATTR_BLOCK_LEN, ATTR_BLOCK_OFFSET, LayoutCheck, check_attr_block_layout};
use crate::logger::{self, Logger};
#[cfg(any(windows, target_os = "macos"))]
use crate::memory;

/// Attribute indices inside the 69-byte block at `playing_data + 0x1A0`.
pub const ATTR_IDX_GK_POS: usize = STAR_ATTR_IDX_GK_POS;
pub const ATTR_IDX_TECHNIQUE: usize = STAR_ATTR_IDX_TECHNIQUE;
pub const ATTR_IDX_FLAIR: usize = STAR_ATTR_IDX_FLAIR;

/// FM27 27.2.0 baseline offsets inside `playing_data`; live access uses the active layout.
pub const PPM_BITMASK_OFFSET: usize = 0xE88;
pub const PA_OFFSET: usize = 0xF4C;
pub const CURRENT_REPUTATION_OFFSET: usize = 0xF66;
pub const CA_OFFSET: usize = 0xF68;

static STAR_PLAYERS_GATED: AtomicU64 = AtomicU64::new(0);

pub fn star_players_gated() -> u64 {
    STAR_PLAYERS_GATED.load(Ordering::Relaxed)
}

/// Evaluates T3 -> T2 -> T1 strictly on pre-remap `vanilla_attrs`, excludes GKs (`buf[0] >= 15`),
/// enforces `1 <= ca <= pa <= 200` and `current_rep <= 10_000`, and applies match-scoped PPM bits
/// + signed `i8` live Flair floor (`<= 100`).
///
/// Returns `(matched_tier, mutated)` where `mutated == true` iff at least one byte/bit changed.
///
/// Mode, goalkeeper, sanity and tier selection, plus the floor / PPM arithmetic, are the pure
/// functions in `fm27_tuner_core::star_flair` (shared with the GUI preview).
pub fn apply_prematch_star_gate_live(
    cfg: &StarFlairConfig,
    vanilla_attrs: &[u8; ATTR_BLOCK_LEN],
    live_flair: &mut u8,
    ppm_mask: &mut u64,
    ca: u16,
    pa: u16,
    current_rep: u16,
) -> (StarTier, bool) {
    if check_attr_block_layout(vanilla_attrs) != LayoutCheck::Valid {
        return (StarTier::None, false);
    }
    let Ok((tier, rule)) = cfg.select_prematch(
        vanilla_attrs[ATTR_IDX_GK_POS],
        vanilla_attrs[ATTR_IDX_FLAIR],
        vanilla_attrs[ATTR_IDX_TECHNIQUE],
        ca,
        pa,
        current_rep,
    ) else {
        return (StarTier::None, false);
    };

    let (new_flair, new_ppm) = rule.prematch_effect(*live_flair as i8, *ppm_mask);
    let mutated = new_flair as u8 != *live_flair || new_ppm != *ppm_mask;
    *live_flair = new_flair as u8;
    *ppm_mask = new_ppm;

    (tier, mutated)
}

fn attrs_can_match_any_tier(cfg: &StarFlairConfig, vanilla_attrs: &[u8; ATTR_BLOCK_LEN]) -> bool {
    if check_attr_block_layout(vanilla_attrs) != LayoutCheck::Valid {
        return false;
    }
    if vanilla_attrs[ATTR_IDX_GK_POS] >= 15 {
        return false;
    }
    let vflair = vanilla_attrs[ATTR_IDX_FLAIR];
    let vtech = vanilla_attrs[ATTR_IDX_TECHNIQUE];
    [&cfg.t3, &cfg.t2, &cfg.t1]
        .iter()
        .any(|r| vflair >= r.min_flair_raw && vtech >= r.min_technique_raw)
}

/// Safely reads extended offsets from `playing_data` (guarded by `is_range_readable` and
/// `is_range_writable`) and applies pre-match Star Gate updates in place.
///
/// # Safety
/// `playing_data` must be the `rdx` pointer from `GAME_MATCH_BUILDER::vtable[20]`.
pub unsafe fn apply_prematch_star_gate_to_playing_data(
    playing_data: *mut u8,
    vanilla_attrs: &[u8; ATTR_BLOCK_LEN],
    cfg: &StarFlairConfig,
    custom_logger: Option<&Logger>,
) -> (StarTier, bool) {
    let Some(ext) = crate::match_cache::layout::active_extended_offsets() else {
        return (StarTier::None, false);
    };
    if !cfg.is_enabled() || playing_data.is_null() || (playing_data as usize) < 0x10000 {
        return (StarTier::None, false);
    }
    if !attrs_can_match_any_tier(cfg, vanilla_attrs) {
        return (StarTier::None, false);
    }

    let pa_ptr = unsafe { playing_data.add(ext.pd_pa) };
    let rep_ptr = unsafe { playing_data.add(ext.pd_current_rep) };
    let ca_ptr = unsafe { playing_data.add(ext.pd_ca) };

    #[cfg(any(windows, target_os = "macos"))]
    {
        let meta_span = ext.pd_ca + std::mem::size_of::<u16>() - ext.pd_pa;
        if !memory::is_range_readable(pa_ptr as usize, meta_span) {
            return (StarTier::None, false);
        }
    }

    let pa = unsafe { std::ptr::read_unaligned(pa_ptr as *const u16) };
    let current_rep = unsafe { std::ptr::read_unaligned(rep_ptr as *const u16) };
    let ca = unsafe { std::ptr::read_unaligned(ca_ptr as *const u16) };

    if cfg
        .select_prematch(
            vanilla_attrs[ATTR_IDX_GK_POS],
            vanilla_attrs[ATTR_IDX_FLAIR],
            vanilla_attrs[ATTR_IDX_TECHNIQUE],
            ca,
            pa,
            current_rep,
        )
        .is_err()
    {
        return (StarTier::None, false);
    }

    let flair_ptr = unsafe { playing_data.add(ATTR_BLOCK_OFFSET + ATTR_IDX_FLAIR) };
    let ppm_ptr = unsafe { playing_data.add(ext.pd_ppm) };

    #[cfg(any(windows, target_os = "macos"))]
    {
        if !memory::is_range_writable(flair_ptr as usize, 1)
            || !memory::is_range_writable(ppm_ptr as usize, std::mem::size_of::<u64>())
        {
            return (StarTier::None, false);
        }
    }

    let mut live_flair = unsafe { *flair_ptr };
    let mut ppm = unsafe { std::ptr::read_unaligned(ppm_ptr as *const u64) };

    let (tier, mutated) =
        apply_prematch_star_gate_live(cfg, vanilla_attrs, &mut live_flair, &mut ppm, ca, pa, current_rep);

    if mutated {
        unsafe {
            *flair_ptr = live_flair;
            std::ptr::write_unaligned(ppm_ptr as *mut u64, ppm);
        }
        let total = STAR_PLAYERS_GATED.fetch_add(1, Ordering::Relaxed) + 1;
        if total == 1 || total.is_multiple_of(24) {
            let msg = format!(
                "Pre-match Star Gate applied ({total} total): tier={} mode={} CA={ca} PA={pa} CurRep={current_rep} liveFlair={live_flair} ppm={ppm:#x}",
                tier.as_str(),
                cfg.mode.as_str()
            );
            if let Some(l) = custom_logger {
                l.info(&msg);
            } else {
                logger::info(&msg);
            }
        }
    }

    (tier, mutated)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::match_cache::layout::{ExtendedLayoutVersion, ScopedExtendedLayout};
    use fm27_tuner_core::{PPM_BIT_PMOK, PPM_BIT_PMOO, PPM_BIT_PMTT, StarFlairMode};

    fn outfield_block(flair_raw: u8, tech_raw: u8) -> [u8; ATTR_BLOCK_LEN] {
        let mut buf = [55u8; ATTR_BLOCK_LEN];
        for b in &mut buf[..15] {
            *b = 1;
        }
        buf[12] = 20;
        buf[ATTR_IDX_FLAIR] = flair_raw;
        buf[ATTR_IDX_TECHNIQUE] = tech_raw;
        buf
    }

    #[test]
    fn non_star_and_goalkeeper_are_never_mutated() {
        let cfg = StarFlairConfig::with_mode(StarFlairMode::VanillaCap);

        let avg = outfield_block(50, 50);
        let mut lf = 50u8;
        let mut ppm = 0u64;
        assert_eq!(
            apply_prematch_star_gate_live(&cfg, &avg, &mut lf, &mut ppm, 110, 120, 4500),
            (StarTier::None, false)
        );
        assert_eq!(lf, 50);
        assert_eq!(ppm, 0);

        let mut gk = outfield_block(95, 95);
        gk[ATTR_IDX_GK_POS] = 20;
        let mut gk_lf = 95u8;
        let mut gk_ppm = 0u64;
        assert_eq!(
            apply_prematch_star_gate_live(&cfg, &gk, &mut gk_lf, &mut gk_ppm, 190, 195, 9200),
            (StarTier::None, false)
        );
        assert_eq!(gk_lf, 95);
        assert_eq!(gk_ppm, 0);
    }

    #[test]
    fn rejects_low_ca_high_pa_wonderkid_and_corrupt_ca_gt_pa() {
        let cfg = StarFlairConfig::with_mode(StarFlairMode::VanillaCap);
        let kid = outfield_block(92, 90);
        let mut lf = 92u8;
        let mut ppm = 0u64;
        assert_eq!(
            apply_prematch_star_gate_live(&cfg, &kid, &mut lf, &mut ppm, 120, 190, 4000),
            (StarTier::None, false)
        );
        assert_eq!(
            apply_prematch_star_gate_live(&cfg, &kid, &mut lf, &mut ppm, 195, 180, 9000),
            (StarTier::None, false)
        );
    }

    #[test]
    fn signed_negative_live_flair_from_levers_cfg_is_lifted_to_floor() {
        let cfg = StarFlairConfig::with_mode(StarFlairMode::BeyondCap);
        let vanilla = outfield_block(92, 90);
        let mut live_flair = (-30i8) as u8;
        let mut ppm = 0u64;
        let (tier, mutated) =
            apply_prematch_star_gate_live(&cfg, &vanilla, &mut live_flair, &mut ppm, 182, 190, 8800);
        assert_eq!(tier, StarTier::T3);
        assert!(mutated);
        assert_eq!(live_flair, 98);
        assert_eq!(ppm, PPM_BIT_PMTT | PPM_BIT_PMOK | PPM_BIT_PMOO);
    }

    #[test]
    fn star_gate_applies_at_27_2_1_shifted_offsets_without_touching_27_2_0_slots() {
        let _layout = ScopedExtendedLayout::new(ExtendedLayoutVersion::Fm27_2_1);
        let cfg = StarFlairConfig::with_mode(StarFlairMode::BeyondCap);
        let vanilla = outfield_block(92, 90);
        // Leave every 27.2.0 metadata slot filled with the sentinel.
        let mut pd = vec![0xA5; 0x1000];
        pd[ATTR_BLOCK_OFFSET..ATTR_BLOCK_OFFSET + ATTR_BLOCK_LEN].copy_from_slice(&vanilla);
        pd[0xE68..0xE70].copy_from_slice(&1u64.to_le_bytes());
        pd[0xF2C..0xF2E].copy_from_slice(&190u16.to_le_bytes());
        pd[0xF46..0xF48].copy_from_slice(&8800u16.to_le_bytes());
        pd[0xF48..0xF4A].copy_from_slice(&182u16.to_le_bytes());

        let mut expected = pd.clone();
        expected[0x1C9] = 98;
        let ppm = 1 | PPM_BIT_PMTT | PPM_BIT_PMOK | PPM_BIT_PMOO;
        expected[0xE68..0xE70].copy_from_slice(&ppm.to_le_bytes());
        let result = unsafe {
            apply_prematch_star_gate_to_playing_data(pd.as_mut_ptr(), &vanilla, &cfg, None)
        };
        assert_eq!(result, (StarTier::T3, true));
        assert_eq!(pd, expected);
    }

    #[test]
    fn star_gate_fails_closed_when_extended_layout_is_unsupported() {
        let _layout = ScopedExtendedLayout::new(ExtendedLayoutVersion::Unsupported);
        let cfg = StarFlairConfig::with_mode(StarFlairMode::BeyondCap);
        let vanilla = outfield_block(92, 90);
        let mut pd = vec![0u8; 0x1000];
        pd[ATTR_BLOCK_OFFSET..ATTR_BLOCK_OFFSET + ATTR_BLOCK_LEN].copy_from_slice(&vanilla);
        // Either supported layout would grant a boost if used as a fallback.
        for shift in [0, 0x20] {
            pd[PA_OFFSET - shift..PA_OFFSET - shift + 2].copy_from_slice(&190u16.to_le_bytes());
            pd[CURRENT_REPUTATION_OFFSET - shift..CURRENT_REPUTATION_OFFSET - shift + 2]
                .copy_from_slice(&8800u16.to_le_bytes());
            pd[CA_OFFSET - shift..CA_OFFSET - shift + 2].copy_from_slice(&182u16.to_le_bytes());
        }
        let before = pd.clone();
        let result = unsafe {
            apply_prematch_star_gate_to_playing_data(pd.as_mut_ptr(), &vanilla, &cfg, None)
        };
        assert_eq!(result, (StarTier::None, false));
        assert_eq!(pd, before);
    }

    #[test]
    fn t1_t2_t3_ladder_and_synthetic_playing_data_memory_write() {
        let cfg = StarFlairConfig::with_mode(StarFlairMode::VanillaCap);
        let mut playing_data = vec![0u8; 0x1000];
        let vanilla = outfield_block(84, 82);
        playing_data[ATTR_BLOCK_OFFSET..ATTR_BLOCK_OFFSET + ATTR_BLOCK_LEN].copy_from_slice(&vanilla);
        playing_data[ATTR_BLOCK_OFFSET + ATTR_IDX_TECHNIQUE] = (-15i8) as u8;
        playing_data[PA_OFFSET..PA_OFFSET + 2].copy_from_slice(&175u16.to_le_bytes());
        playing_data[CURRENT_REPUTATION_OFFSET..CURRENT_REPUTATION_OFFSET + 2]
            .copy_from_slice(&7600u16.to_le_bytes());
        playing_data[CA_OFFSET..CA_OFFSET + 2].copy_from_slice(&162u16.to_le_bytes());

        let (tier, mutated) = unsafe {
            apply_prematch_star_gate_to_playing_data(playing_data.as_mut_ptr(), &vanilla, &cfg, None)
        };
        assert_eq!(tier, StarTier::T2);
        assert!(mutated);
        assert_eq!(playing_data[ATTR_BLOCK_OFFSET + ATTR_IDX_FLAIR], 88);
        let ppm_after = u64::from_le_bytes(
            playing_data[PPM_BITMASK_OFFSET..PPM_BITMASK_OFFSET + 8]
                .try_into()
                .unwrap(),
        );
        assert_eq!(ppm_after, PPM_BIT_PMTT | PPM_BIT_PMOO);
        assert_eq!(
            playing_data[ATTR_BLOCK_OFFSET + ATTR_IDX_TECHNIQUE],
            (-15i8) as u8
        );
    }
}

/// Nails the pure core preview (`fm27_tuner_core::preview`) to the functions the hooks really
/// run, so the GUI preview can never drift from the runtime.
#[cfg(test)]
mod preview_equivalence_tests {
    use super::*;
    use crate::flair_boost::compute_live_flair_boost;
    use fm27_tuner_core::{
        ALLOWED_STAR_PPM_MASK, LeverConfig, PPM_BIT_PMOO, PPM_BIT_PMRO, PPM_BIT_PMTT,
        PreviewInput, PreviewMatchKind, PreviewRejected, RemapPreview, StarFlairMode,
        preview_player, preview_star_stages,
    };

    fn block(gk_pos: u8, flair_raw: u8, tech_raw: u8) -> [u8; ATTR_BLOCK_LEN] {
        let mut buf = [55u8; ATTR_BLOCK_LEN];
        for b in &mut buf[..15] {
            *b = 1;
        }
        buf[12] = 20;
        buf[ATTR_IDX_GK_POS] = gk_pos;
        buf[ATTR_IDX_FLAIR] = flair_raw;
        buf[ATTR_IDX_TECHNIQUE] = tech_raw;
        buf
    }

    /// Every mode on the default ladder, plus ladders with edge-case and hostile rule values.
    fn configs() -> Vec<StarFlairConfig> {
        let mut out: Vec<StarFlairConfig> = [
            StarFlairMode::Off,
            StarFlairMode::VanillaCap,
            StarFlairMode::BeyondCap,
            StarFlairMode::PressingOnly,
            StarFlairMode::CommentaryOnly,
        ]
        .into_iter()
        .map(StarFlairConfig::with_mode)
        .collect();

        let mut edge = StarFlairConfig::with_mode(StarFlairMode::BeyondCap);
        edge.t1.flair_floor = 0;
        edge.t1.require_both_ca_rep = true;
        edge.t2.require_both_ca_rep = false;
        edge.t2.ppm_mask = PPM_BIT_PMRO;
        edge.t3.flair_floor = 200;
        edge.t3.live_eff_flair = 150;
        edge.t3.ppm_mask = ALLOWED_STAR_PPM_MASK | (1 << 3) | (1 << 63);
        out.push(edge);

        let mut low = StarFlairConfig::with_mode(StarFlairMode::PressingOnly);
        low.t1.live_eff_flair = 1;
        low.t2.live_eff_flair = 0;
        low.t3.flair_floor = 60;
        low.t3.ppm_mask = 0;
        out.push(low);
        out
    }

    const GK_POS: [u8; 4] = [1, 14, 15, 20];
    const VANILLA_FLAIR: [u8; 8] = [0, 74, 75, 81, 82, 87, 88, 100];
    const VANILLA_TECH: [u8; 7] = [74, 75, 79, 80, 84, 85, 100];
    const LIVE_FLAIR: [i8; 19] = [
        -128, -30, -1, 0, 59, 60, 74, 75, 79, 80, 81, 82, 87, 88, 97, 98, 99, 100, 127,
    ];
    const PPM: [u64; 5] = [
        0,
        PPM_BIT_PMTT,
        ALLOWED_STAR_PPM_MASK,
        u64::MAX,
        PPM_BIT_PMOO | (1 << 60),
    ];

    /// `(ca, pa, current_rep)`: every tier threshold and its off-by-one, then the sanity edges.
    fn abilities() -> Vec<(u16, u16, u16)> {
        let mut out = Vec::new();
        for ca in [144, 145, 157, 158, 169, 170] {
            for rep in [6499, 6500, 7199, 7200, 8199, 8200] {
                out.push((ca, 200, rep));
            }
        }
        out.extend([
            (0, 200, 9000),
            (150, 0, 9000),
            (195, 195, 9000),
            (196, 195, 9000),
            (200, 200, 9000),
            (200, 201, 9000),
            (190, 195, 10_000),
            (190, 195, 10_001),
        ]);
        out
    }

    #[test]
    fn core_preview_star_stages_equal_live_prematch_and_in_match_hooks_over_boundary_grid() {
        let mut prematch_hits = [0u64; 4];
        let mut live_hits = [0u64; 4];
        let mut live_target_one = 0u64;
        let mut live_hit_without_prematch = 0u64;

        for cfg in &configs() {
            for gk_pos in GK_POS {
                for vflair in VANILLA_FLAIR {
                    for vtech in VANILLA_TECH {
                        let vanilla = block(gk_pos, vflair, vtech);
                        for &(ca, pa, rep) in &abilities() {
                            for live in LIVE_FLAIR {
                                for ppm0 in PPM {
                                    let ctx = || {
                                        format!(
                                            "mode={} gk={gk_pos} vflair={vflair} vtech={vtech} ca={ca} pa={pa} rep={rep} live={live} ppm={ppm0:#x} cfg={cfg:?}",
                                            cfg.mode.as_str()
                                        )
                                    };

                                    let mut hook_flair = live as u8;
                                    let mut hook_ppm = ppm0;
                                    let (hook_tier, hook_mutated) = apply_prematch_star_gate_live(
                                        cfg,
                                        &vanilla,
                                        &mut hook_flair,
                                        &mut hook_ppm,
                                        ca,
                                        pa,
                                        rep,
                                    );

                                    let stages =
                                        preview_star_stages(cfg, &vanilla, live, ppm0, ca, pa, rep);
                                    match stages.prematch {
                                        Ok(a) => {
                                            assert_ne!(a.tier, StarTier::None, "{}", ctx());
                                            assert_eq!(
                                                (a.tier, a.mutated(), a.flair_after as u8, a.ppm_after),
                                                (hook_tier, hook_mutated, hook_flair, hook_ppm),
                                                "pre-match Star Gate: {}",
                                                ctx()
                                            );
                                            assert_eq!(a.ppm_granted(), hook_ppm & !ppm0, "{}", ctx());
                                            assert_eq!((a.flair_before, a.ppm_before), (live, ppm0));
                                        }
                                        Err(_) => assert_eq!(
                                            (hook_tier, hook_mutated, hook_flair, hook_ppm),
                                            (StarTier::None, false, live as u8, ppm0),
                                            "pre-match Star Gate skip: {}",
                                            ctx()
                                        ),
                                    }
                                    prematch_hits[hook_tier as usize] += 1;

                                    let hook_live = compute_live_flair_boost(
                                        cfg,
                                        1,
                                        gk_pos,
                                        hook_flair as i8,
                                        hook_ppm,
                                        ca,
                                        pa,
                                        rep,
                                        1,
                                        1,
                                        0x1234_5678,
                                        480,
                                        0,
                                        3,
                                    )
                                    .map(|(tier, eff, _rolled)| (tier, eff));
                                    match stages.live {
                                        Ok(b) if b.eff_flair_target > 1 => {
                                            assert_eq!(
                                                hook_live,
                                                Some((b.tier, b.eff_flair_target)),
                                                "in-match Star Boost: {}",
                                                ctx()
                                            );
                                            live_hits[b.tier as usize] += 1;
                                            if stages.prematch.is_err() {
                                                live_hit_without_prematch += 1;
                                            }
                                        }
                                        Ok(b) => {
                                            assert_eq!(b.eff_flair_target, 1, "{}", ctx());
                                            assert_eq!(hook_live, None, "in-match Star Boost target 1: {}", ctx());
                                            live_target_one += 1;
                                        }
                                        Err(_) => {
                                            assert_eq!(hook_live, None, "in-match Star Boost skip: {}", ctx());
                                            live_hits[StarTier::None as usize] += 1;
                                        }
                                    }
                                }
                            }
                        }
                    }
                }
            }
        }

        for tier in [StarTier::None, StarTier::T1, StarTier::T2, StarTier::T3] {
            assert!(prematch_hits[tier as usize] > 0, "pre-match Star Gate never produced {}", tier.as_str());
            assert!(live_hits[tier as usize] > 0, "in-match Star Boost never produced {}", tier.as_str());
        }
        assert!(live_target_one > 0, "in-match Star Boost target-1 edge never reached");
        assert!(live_hit_without_prematch > 0, "in-match Star Boost never hit without pre-match Star Gate");
    }

    #[test]
    fn core_preview_player_equals_prematch_hook_through_levers_cfg_and_layout_guard() {
        let star = |levers: &str, mode| {
            let mut cfg = LeverConfig::parse(levers);
            cfg.star_flair = StarFlairConfig::with_mode(mode);
            cfg
        };
        let lever_cfgs = [
            {
                let mut cfg = LeverConfig::balanced();
                cfg.star_flair = StarFlairConfig::with_mode(StarFlairMode::BeyondCap);
                cfg
            },
            star("remap 41 1.0 -122.0 -128 100\n", StarFlairMode::BeyondCap),
            star("remap 41 0.5 0.0 1 100\n", StarFlairMode::VanillaCap),
            star("remap 41 2.0 0.0 1 127\n", StarFlairMode::CommentaryOnly),
            LeverConfig::balanced(),
        ];

        let mut blocks = Vec::new();
        for gk_pos in [1, 14, 15] {
            for vflair in [74, 75, 82, 88, 92, 100] {
                for vtech in [74, 75, 80, 85, 91] {
                    blocks.push(block(gk_pos, vflair, vtech));
                }
            }
        }
        blocks.push([0u8; ATTR_BLOCK_LEN]);
        let mut bad_pos = block(1, 92, 91);
        bad_pos[3] = 21;
        blocks.push(bad_pos);
        let mut bad_attr = block(1, 92, 91);
        bad_attr[ATTR_IDX_FLAIR] = 101;
        blocks.push(bad_attr);
        let mut bad_last = block(1, 92, 91);
        bad_last[ATTR_BLOCK_LEN - 1] = 255;
        blocks.push(bad_last);

        let mut matched = 0u64;
        let mut rejected = 0u64;
        for levers in &lever_cfgs {
            for raw in &blocks {
                for (ca, pa, rep) in [(182, 190, 8800), (162, 175, 7600), (148, 160, 6800), (195, 180, 9000)] {
                    for ppm0 in [0, PPM_BIT_PMTT] {
                        let layout = check_attr_block_layout(raw);
                        let mut hook_flair = levers.simulate_player(raw)[ATTR_IDX_FLAIR] as u8;
                        let mut hook_ppm = ppm0;
                        let (hook_tier, hook_mutated) = apply_prematch_star_gate_live(
                            &levers.star_flair,
                            raw,
                            &mut hook_flair,
                            &mut hook_ppm,
                            ca,
                            pa,
                            rep,
                        );

                        let player = PreviewInput {
                            raw_attrs: *raw,
                            ca,
                            pa,
                            current_rep: rep,
                            ppm_mask: ppm0,
                            uid: None,
                            match_kind: PreviewMatchKind::Watched,
                        };
                        match preview_player(&player, levers, None) {
                            Err(reason) => {
                                let expected = match layout {
                                    LayoutCheck::AllZeroSkip => PreviewRejected::AllZeroBlock,
                                    LayoutCheck::Mismatch {
                                        index,
                                        value,
                                        max_expected,
                                    } => PreviewRejected::AttrOutOfRange {
                                        index,
                                        value,
                                        max_expected,
                                    },
                                    LayoutCheck::Valid => {
                                        panic!("preview rejected a block the hook accepts: {raw:?}")
                                    }
                                };
                                assert_eq!(reason, expected);
                                assert_eq!((hook_tier, hook_mutated), (StarTier::None, false));
                                rejected += 1;
                            }
                            Ok(preview) => {
                                assert_eq!(layout, LayoutCheck::Valid, "{raw:?}");
                                match preview.prematch {
                                    Ok(a) => {
                                        assert_eq!(
                                            (a.tier, a.mutated(), a.flair_after as u8, a.ppm_after),
                                            (hook_tier, hook_mutated, hook_flair, hook_ppm),
                                            "raw={raw:?} ca={ca} pa={pa} rep={rep}"
                                        );
                                        matched += 1;
                                    }
                                    Err(_) => assert_eq!(
                                        (hook_tier, hook_mutated, hook_ppm),
                                        (StarTier::None, false, ppm0),
                                        "raw={raw:?} ca={ca} pa={pa} rep={rep}"
                                    ),
                                }
                            }
                        }
                    }
                }
            }
        }
        assert!(matched > 0, "no player ever matched a tier");
        assert_eq!(rejected, 4 * lever_cfgs.len() as u64 * 4 * 2);
    }

    /// The scope case of the preview, pinned against the real `vtable[20]` post-call body
    /// ([`apply_vtable20_post_call`]) on synthetic `playing_data`: for every `scope` x rules x
    /// watched-check verdict, the bytes the hook leaves in memory are the bytes the preview
    /// reports (remap applied or skipped, then pre-match Star Gate on whatever Flair the remap left).
    #[test]
    fn core_preview_player_equals_vtable20_hook_when_scope_skips_the_remap() {
        use crate::hook::{ProcessOutcome, Vtable20State, apply_vtable20_post_call};
        use std::sync::atomic::AtomicBool;

        let lever_cfgs = [
            "scope watched_only\nremap 22 2.25 -75.0 -55 127\nremap 41 1.0 10.0 1 100\nstar_flair_mode prematch\n",
            "scope watched_only\nremap 41 1.0 -122.0 -128 100\nstar_flair_mode beyond_cap\n",
            "scope watched_only\nremap 22 2.25 -75.0 -55 127\n",
            "scope watched_only\nstar_flair_mode prematch\n",
            "scope all\nremap 41 1.0 10.0 1 100\nstar_flair_mode prematch\n",
        ]
        .map(|text| LeverConfig::parse_strict(text).expect("levers.cfg parses"));

        let verdicts = [
            (PreviewMatchKind::Watched, 0u8, Some(1u8)),
            (PreviewMatchKind::NotWatched, 0, Some(0)),
            (PreviewMatchKind::NotWatched, 1, Some(1)),
            (PreviewMatchKind::NotWatched, 0, None),
            (PreviewMatchKind::NotWatched, 0, Some(7)),
        ];

        let mut blocks = Vec::new();
        for gk_pos in [1, 15] {
            for (vflair, vtech) in [(74, 74), (75, 75), (84, 82), (92, 91), (100, 85)] {
                blocks.push(block(gk_pos, vflair, vtech));
            }
        }
        blocks.push([0u8; ATTR_BLOCK_LEN]);
        let mut bad_attr = block(1, 92, 91);
        bad_attr[ATTR_IDX_FLAIR] = 101;
        blocks.push(bad_attr);

        let logger = Logger::new();
        let (mut skipped, mut applied, mut rejected) = (0u64, 0u64, 0u64);
        let (mut floor_on_raw, mut skipped_untouched) = (0u64, 0u64);
        for levers in &lever_cfgs {
            for (match_kind, a10, vt1) in verdicts {
                for raw in &blocks {
                    for (ca, pa, rep) in [(182u16, 190u16, 8800u16), (162, 175, 7600), (110, 120, 4500)] {
                        for ppm0 in [0u64, PPM_BIT_PMTT] {
                            let ctx = || format!("scope={:?} star={:?} {match_kind:?} a10={a10} vt1={vt1:?} raw={raw:?} ca={ca} pa={pa} rep={rep} ppm0={ppm0:#x}", levers.scope, levers.star_flair.mode);

                            let mut vanilla = vec![0u8; 0x1000];
                            vanilla[ATTR_BLOCK_OFFSET..ATTR_BLOCK_OFFSET + ATTR_BLOCK_LEN].copy_from_slice(raw);
                            vanilla[PPM_BITMASK_OFFSET..PPM_BITMASK_OFFSET + 8].copy_from_slice(&ppm0.to_le_bytes());
                            vanilla[PA_OFFSET..PA_OFFSET + 2].copy_from_slice(&pa.to_le_bytes());
                            vanilla[CURRENT_REPUTATION_OFFSET..CURRENT_REPUTATION_OFFSET + 2].copy_from_slice(&rep.to_le_bytes());
                            vanilla[CA_OFFSET..CA_OFFSET + 2].copy_from_slice(&ca.to_le_bytes());

                            let (disabled, warned_missing, warned_invalid) =
                                (AtomicBool::new(false), AtomicBool::new(false), AtomicBool::new(false));
                            let (remapped, skipped_scope) = (AtomicU64::new(0), AtomicU64::new(0));
                            let state = Vtable20State {
                                disabled: &disabled,
                                remapped: &remapped,
                                skipped_scope: &skipped_scope,
                                warned_missing_vt1: &warned_missing,
                                warned_invalid_vt1: &warned_invalid,
                            };
                            let mut pd = vanilla.clone();
                            let outcome = unsafe {
                                apply_vtable20_post_call(pd.as_mut_ptr(), a10, || vt1, levers, || false, &state, Some(&logger))
                            }
                            .expect("synthetic playing_data is readable");
                            let hook_skipped = matches!(outcome, ProcessOutcome::SkippedByScope { .. });

                            let player = PreviewInput {
                                raw_attrs: *raw,
                                ca,
                                pa,
                                current_rep: rep,
                                ppm_mask: ppm0,
                                uid: None,
                                match_kind,
                            };
                            match preview_player(&player, levers, None) {
                                Err(_) => {
                                    assert_ne!(check_attr_block_layout(raw), LayoutCheck::Valid, "{}", ctx());
                                    assert_eq!(pd, vanilla, "{}", ctx());
                                    rejected += 1;
                                }
                                Ok(preview) => {
                                    assert_eq!(
                                        preview.remap == RemapPreview::SkippedByScope,
                                        hook_skipped,
                                        "hook outcome {outcome:?}: {}",
                                        ctx()
                                    );
                                    let mut expected = vanilla.clone();
                                    for (i, slot) in preview.slots.iter().enumerate() {
                                        expected[ATTR_BLOCK_OFFSET + i] = slot.after as u8;
                                    }
                                    if let Ok(a) = preview.prematch {
                                        assert_eq!(a.flair_before, preview.slots[ATTR_IDX_FLAIR].after, "{}", ctx());
                                        expected[ATTR_BLOCK_OFFSET + ATTR_IDX_FLAIR] = a.flair_after as u8;
                                        expected[PPM_BITMASK_OFFSET..PPM_BITMASK_OFFSET + 8]
                                            .copy_from_slice(&a.ppm_after.to_le_bytes());
                                    }
                                    assert_eq!(pd, expected, "{}", ctx());

                                    if hook_skipped {
                                        skipped += 1;
                                        for (i, slot) in preview.slots.iter().enumerate() {
                                            assert_eq!(slot.after as i16, raw[i] as i16, "slot {i}: {}", ctx());
                                        }
                                        match preview.prematch {
                                            Ok(a) if a.flair_after != a.flair_before => {
                                                assert_eq!(a.flair_before, raw[ATTR_IDX_FLAIR] as i8, "{}", ctx());
                                                floor_on_raw += 1;
                                            }
                                            Ok(_) => {}
                                            Err(_) => {
                                                assert_eq!(pd, vanilla, "{}", ctx());
                                                skipped_untouched += 1;
                                            }
                                        }
                                    } else {
                                        applied += 1;
                                    }
                                }
                            }
                        }
                    }
                }
            }
        }
        assert!(skipped > 0, "no cell was skipped by scope");
        assert!(applied > 0, "no cell was remapped");
        assert!(rejected > 0, "no block was rejected");
        assert!(floor_on_raw > 0, "pre-match Star Gate never floored the raw Flair of a scope-skipped player");
        assert!(skipped_untouched > 0, "no scope-skipped player was left entirely untouched");
        let valid_blocks = blocks.iter().filter(|b| check_attr_block_layout(b) == LayoutCheck::Valid).count() as u64;
        assert_eq!(skipped, 3 * 4 * valid_blocks * 3 * 2);
    }
}
