//! Plan A — Tiered Star-Only Flair Gate (`GAME_MATCH_BUILDER::vtable[20]`, `0x184596750`).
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

use fm27_tuner_core::{ALLOWED_STAR_PPM_MASK, StarFlairConfig, StarTierRule};

use crate::hook::{ATTR_BLOCK_LEN, ATTR_BLOCK_OFFSET, LayoutCheck, check_attr_block_layout};
use crate::logger::{self, Logger};
#[cfg(windows)]
use crate::win32;

/// Attribute indices inside the 69-byte block at `playing_data + 0x1A0`.
pub const ATTR_IDX_GK_POS: usize = 0; // playing_data + 0x1A0 (1..=20, never remapped)
pub const ATTR_IDX_TECHNIQUE: usize = 38; // playing_data + 0x1C6 (1..=100 vanilla)
pub const ATTR_IDX_FLAIR: usize = 41; // playing_data + 0x1C9 (1..=100 vanilla; signed i8 live)

/// Verified extended offsets inside `playing_data` (`MATCH_PLAYER + 0x2E0`).
pub const PPM_BITMASK_OFFSET: usize = 0xE88; // u64 -> MATCH_PLAYER + 0x1168
pub const PA_OFFSET: usize = 0xF4C; // u16 (1..=200) -> MATCH_PLAYER + 0x122C
pub const CURRENT_REPUTATION_OFFSET: usize = 0xF66; // u16 (0..=10000) -> MATCH_PLAYER + 0x1246
pub const CA_OFFSET: usize = 0xF68; // u16 (1..=200) -> MATCH_PLAYER + 0x1248

static STAR_PLAYERS_GATED: AtomicU64 = AtomicU64::new(0);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StarTier {
    None = 0,
    T1 = 1,
    T2 = 2,
    T3 = 3,
}

impl StarTier {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::None => "none",
            Self::T1 => "T1",
            Self::T2 => "T2",
            Self::T3 => "T3",
        }
    }
}

pub fn star_players_gated() -> u64 {
    STAR_PLAYERS_GATED.load(Ordering::Relaxed)
}

#[inline]
fn tier_matches(spec: &StarTierRule, vflair: u8, vtech: u8, ca: u16, current_rep: u16) -> bool {
    if vflair < spec.min_flair_raw || vtech < spec.min_technique_raw {
        return false;
    }
    if spec.require_both_ca_rep {
        ca >= spec.min_ca && current_rep >= spec.min_reputation
    } else {
        ca >= spec.min_ca || current_rep >= spec.min_reputation
    }
}

/// Evaluates T3 -> T2 -> T1 strictly on pre-remap `vanilla_attrs`, excludes GKs (`buf[0] >= 15`),
/// enforces `1 <= ca <= pa <= 200` and `current_rep <= 10_000`, and applies match-scoped PPM bits
/// + signed `i8` live Flair floor (`<= 100`).
///
/// Returns `(matched_tier, mutated)` where `mutated == true` iff at least one byte/bit changed.
pub fn apply_plan_a_star_gate_live(
    cfg: &StarFlairConfig,
    vanilla_attrs: &[u8; ATTR_BLOCK_LEN],
    live_flair: &mut u8,
    ppm_mask: &mut u64,
    ca: u16,
    pa: u16,
    current_rep: u16,
) -> (StarTier, bool) {
    if !cfg.is_enabled() || check_attr_block_layout(vanilla_attrs) != LayoutCheck::Valid {
        return (StarTier::None, false);
    }
    // Hard Goalkeeper exclusion: position byte 0 is NEVER remapped by levers.cfg.
    if vanilla_attrs[ATTR_IDX_GK_POS] >= 15 {
        return (StarTier::None, false);
    }
    // Sanity-check REAL CA (+0xF68), PA (+0xF4C), and Current Reputation (+0xF66).
    if ca == 0 || pa == 0 || ca > pa || pa > 200 || current_rep > 10_000 {
        return (StarTier::None, false);
    }

    let vflair = vanilla_attrs[ATTR_IDX_FLAIR];
    let vtech = vanilla_attrs[ATTR_IDX_TECHNIQUE];
    let (tier, spec) = if tier_matches(&cfg.t3, vflair, vtech, ca, current_rep) {
        (StarTier::T3, &cfg.t3)
    } else if tier_matches(&cfg.t2, vflair, vtech, ca, current_rep) {
        (StarTier::T2, &cfg.t2)
    } else if tier_matches(&cfg.t1, vflair, vtech, ca, current_rep) {
        (StarTier::T1, &cfg.t1)
    } else {
        return (StarTier::None, false);
    };

    let mut mutated = false;
    let grant_bits = spec.ppm_mask & ALLOWED_STAR_PPM_MASK;
    if grant_bits != 0 && (*ppm_mask & grant_bits) != grant_bits {
        *ppm_mask |= grant_bits;
        mutated = true;
    }

    // Signed i8 comparison: handles negative live_flair produced by levers.cfg remaps!
    let flair_floor = spec.flair_floor.min(100);
    if flair_floor > 0 && (*live_flair as i8) < (flair_floor as i8) {
        *live_flair = flair_floor;
        mutated = true;
    }

    (tier, mutated)
}

/// Safely reads extended offsets from `playing_data` (guarded by both `is_range_readable` and
/// `is_range_writable`) and applies Plan A Star Flair Gate updates in place.
///
/// # Safety
/// `playing_data` must be the `rdx` pointer from `GAME_MATCH_BUILDER::vtable[20]`.
pub unsafe fn apply_plan_a_star_gate_to_playing_data(
    playing_data: *mut u8,
    vanilla_attrs: &[u8; ATTR_BLOCK_LEN],
    cfg: &StarFlairConfig,
    custom_logger: Option<&Logger>,
) -> (StarTier, bool) {
    if !cfg.is_enabled() || playing_data.is_null() || (playing_data as usize) < 0x10000 {
        return (StarTier::None, false);
    }

    let flair_ptr = unsafe { playing_data.add(ATTR_BLOCK_OFFSET + ATTR_IDX_FLAIR) };
    let ppm_ptr = unsafe { playing_data.add(PPM_BITMASK_OFFSET) };
    let pa_ptr = unsafe { playing_data.add(PA_OFFSET) };
    let rep_ptr = unsafe { playing_data.add(CURRENT_REPUTATION_OFFSET) };
    let ca_ptr = unsafe { playing_data.add(CA_OFFSET) };

    #[cfg(windows)]
    {
        if !win32::is_range_readable(flair_ptr as usize, 1)
            || !win32::is_range_writable(flair_ptr as usize, 1)
            || !win32::is_range_readable(ppm_ptr as usize, std::mem::size_of::<u64>())
            || !win32::is_range_writable(ppm_ptr as usize, std::mem::size_of::<u64>())
            || !win32::is_range_readable(pa_ptr as usize, std::mem::size_of::<u16>())
            || !win32::is_range_readable(rep_ptr as usize, std::mem::size_of::<u16>() * 2)
        {
            return (StarTier::None, false);
        }
    }

    let mut live_flair = unsafe { *flair_ptr };
    let mut ppm = unsafe { std::ptr::read_unaligned(ppm_ptr as *const u64) };
    let pa = unsafe { std::ptr::read_unaligned(pa_ptr as *const u16) };
    let current_rep = unsafe { std::ptr::read_unaligned(rep_ptr as *const u16) };
    let ca = unsafe { std::ptr::read_unaligned(ca_ptr as *const u16) };

    let (tier, mutated) =
        apply_plan_a_star_gate_live(cfg, vanilla_attrs, &mut live_flair, &mut ppm, ca, pa, current_rep);

    if mutated {
        unsafe {
            *flair_ptr = live_flair;
            std::ptr::write_unaligned(ppm_ptr as *mut u64, ppm);
        }
        let total = STAR_PLAYERS_GATED.fetch_add(1, Ordering::Relaxed) + 1;
        if total == 1 || total % 24 == 0 {
            let msg = format!(
                "Plan A Star Flair Gate applied ({total} total): tier={} mode={} CA={ca} PA={pa} CurRep={current_rep} liveFlair={live_flair} ppm={ppm:#x}",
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
        let cfg = StarFlairConfig::with_mode(StarFlairMode::PlanA);

        // Ordinary player
        let avg = outfield_block(50, 50);
        let mut lf = 50u8;
        let mut ppm = 0u64;
        assert_eq!(
            apply_plan_a_star_gate_live(&cfg, &avg, &mut lf, &mut ppm, 110, 120, 4500),
            (StarTier::None, false)
        );
        assert_eq!(lf, 50);
        assert_eq!(ppm, 0);

        // Elite GK (buf[0] = 20 >= 15) must NEVER be boosted even with Flair 95 / CA 190
        let mut gk = outfield_block(95, 95);
        gk[ATTR_IDX_GK_POS] = 20;
        let mut gk_lf = 95u8;
        let mut gk_ppm = 0u64;
        assert_eq!(
            apply_plan_a_star_gate_live(&cfg, &gk, &mut gk_lf, &mut gk_ppm, 190, 195, 9200),
            (StarTier::None, false)
        );
        assert_eq!(gk_lf, 95);
        assert_eq!(gk_ppm, 0);
    }

    #[test]
    fn rejects_low_ca_high_pa_wonderkid_and_corrupt_ca_gt_pa() {
        let cfg = StarFlairConfig::with_mode(StarFlairMode::PlanA);
        let kid = outfield_block(92, 90);
        let mut lf = 92u8;
        let mut ppm = 0u64;
        // CA=120, PA=190, CurRep=4000 -> must NOT match any tier!
        assert_eq!(
            apply_plan_a_star_gate_live(&cfg, &kid, &mut lf, &mut ppm, 120, 190, 4000),
            (StarTier::None, false)
        );
        // Invalid CA > PA -> rejected as struct sanity failure
        assert_eq!(
            apply_plan_a_star_gate_live(&cfg, &kid, &mut lf, &mut ppm, 195, 180, 9000),
            (StarTier::None, false)
        );
    }

    #[test]
    fn signed_negative_live_flair_from_levers_cfg_is_lifted_to_floor() {
        let cfg = StarFlairConfig::with_mode(StarFlairMode::PlanBAuto);
        let vanilla = outfield_block(92, 90);
        // Simulate a negative signed i8 live flair (-30 == 0xE2 == 226u8)
        let mut live_flair = (-30i8) as u8;
        let mut ppm = 0u64;
        let (tier, mutated) =
            apply_plan_a_star_gate_live(&cfg, &vanilla, &mut live_flair, &mut ppm, 182, 190, 8800);
        assert_eq!(tier, StarTier::T3);
        assert!(mutated);
        assert_eq!(live_flair, 98);
        assert_eq!(ppm, PPM_BIT_PMTT | PPM_BIT_PMOK | PPM_BIT_PMOO);
    }

    #[test]
    fn t1_t2_t3_ladder_and_synthetic_playing_data_memory_write() {
        let cfg = StarFlairConfig::with_mode(StarFlairMode::PlanA);
        let mut playing_data = vec![0u8; 0x1000];
        let vanilla = outfield_block(84, 82); // T2 candidate
        playing_data[ATTR_BLOCK_OFFSET..ATTR_BLOCK_OFFSET + ATTR_BLOCK_LEN].copy_from_slice(&vanilla);
        // Simulate DEFAULT_BALANCED_CFG overwriting live Tech (+0x1C6) to a negative signed byte
        playing_data[ATTR_BLOCK_OFFSET + ATTR_IDX_TECHNIQUE] = (-15i8) as u8;
        // Write PA (+0xF4C = 175), CurRep (+0xF66 = 7600), CA (+0xF68 = 162)
        playing_data[PA_OFFSET..PA_OFFSET + 2].copy_from_slice(&175u16.to_le_bytes());
        playing_data[CURRENT_REPUTATION_OFFSET..CURRENT_REPUTATION_OFFSET + 2]
            .copy_from_slice(&7600u16.to_le_bytes());
        playing_data[CA_OFFSET..CA_OFFSET + 2].copy_from_slice(&162u16.to_le_bytes());

        let (tier, mutated) = unsafe {
            apply_plan_a_star_gate_to_playing_data(playing_data.as_mut_ptr(), &vanilla, &cfg, None)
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
        // Live Tech remap byte was NOT disturbed!
        assert_eq!(
            playing_data[ATTR_BLOCK_OFFSET + ATTR_IDX_TECHNIQUE],
            (-15i8) as u8
        );
    }
}
