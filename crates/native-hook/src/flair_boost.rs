//! Plan B — Stateless Dual-Vtable `eff_flair` (>50) Breakthrough Booster.
//!
//! Works seamlessly across BOTH watched matches and headless background full-sim matches,
//! surviving `0x180e33140` `.pkm` destroy/deserialize rebuilds and `DEFAULT_BALANCED_CFG`
//! `Technique` remaps without caching a single raw `playing_data*` pointer!
//!
//! Verified binary offsets on FM27 (`27.2.0+2531741`) `game_plugin.dll`:
//! - `MATCH + 0x20` (`u32`): `match_seed`
//! - `MATCH + 0x15390` / `+ 0x15398` (`*mut u8`): Home / Away `MATCH_TEAM*`
//! - `MATCH + 0x15510` (`u8`, bit 2 `& 4`): match finished flag
//! - `MATCH_TEAM + 0x138` (`[*mut u8; 26]`): active + bench `MATCH_PLAYER*` array
//! - `MATCH_TEAM + 0x736` (`i8`, clamped `0..=26`): player count (verified `0x1849d0b60`)
//! - `MATCH_PLAYER + 0x480` (`u8`): GK position (`< 15` excludes goalkeepers)
//! - `MATCH_PLAYER + 0x4A9` (`i8`): SIGNED live Flair (`playing_data + 0x1C9`)
//! - `MATCH_PLAYER + 0x1168` (`u64`): 64-bit PPM bitmask (`playing_data + 0xE88`)
//! - `MATCH_PLAYER + 0x122C` (`u16`): PA (`playing_data + 0xF4C`)
//! - `MATCH_PLAYER + 0x1246` (`u16`): Current Reputation (`playing_data + 0xF66`)
//! - `MATCH_PLAYER + 0x1248` (`u16`): REAL CA (`playing_data + 0xF68`, `1 <= ca <= pa <= 200`)
//! - `MATCH_PLAYER + 0x1E68` (`i32`): `Flair_rolled` (hard-capped `<= 105`, NEVER `>= 120`!)
//! - `MATCH_PLAYER + 0x2280` (`i32`): `eff_flair` (vanilla `<= 50`, Plan B `<= 100`)
//! - `MATCH_PLAYER + 0x237C` (`i32`): `last_refresh_tick`
//! - `MATCH_PLAYER + 0x23D2` (`u8`): status (`matches!(status, 1 | 4 | 7)`, mask `0x92` from `0x180033810`)

use std::sync::atomic::{AtomicU64, Ordering};

use fm27_tuner_core::{
    MAX_SAFE_STAR_EFF_FLAIR, MAX_SAFE_STAR_FLAIR_ROLLED, PPM_BIT_PMTT, StarFlairConfig,
    StarTierRule,
};

use crate::logger::{self, Logger};
use crate::star_gate::StarTier;
#[cfg(windows)]
use crate::win32;

pub const MATCH_SEED_OFFSET: usize = 0x20;
pub const MATCH_HOME_TEAM_OFFSET: usize = 0x15390;
pub const MATCH_AWAY_TEAM_OFFSET: usize = 0x15398;
pub const MATCH_FINISHED_OFFSET: usize = 0x15510;
pub const MATCH_FINISHED_MASK: u8 = 0x04;

pub const TEAM_PLAYERS_OFFSET: usize = 0x138;
pub const TEAM_COUNT_OFFSET: usize = 0x736; // i8 clamped 0..=26
pub const TEAM_MAX_SLOTS: usize = 26;

pub const MP_GK_POS_OFFSET: usize = 0x480; // u8 (< 15)
pub const MP_FLAIR_SIGNED_OFFSET: usize = 0x4A9; // i8 (NEVER read +0x4A6 Technique!)
pub const MP_PPM_OFFSET: usize = 0x1168; // u64
pub const MP_PA_OFFSET: usize = 0x122C; // u16
pub const MP_CURRENT_REP_OFFSET: usize = 0x1246; // u16
pub const MP_CA_OFFSET: usize = 0x1248; // u16
pub const MP_FLAIR_ROLLED_OFFSET: usize = 0x1E68; // i32
pub const MP_EFF_FLAIR_OFFSET: usize = 0x2280; // i32
pub const MP_LAST_REFRESH_TICK_OFFSET: usize = 0x237C; // i32
pub const MP_STATUS_OFFSET: usize = 0x23D2; // u8 (1 | 4 | 7)

/// Offset of `MATCH*` inside `MATCH_PRESSING_MANAGER_DEFENDER` (`this + 0x08`).
pub const PRESSING_MANAGER_MATCH_PTR_OFFSET: usize = 0x08;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PlanBSource {
    /// Primary universal hook: `MATCH_PRESSING_MANAGER_DEFENDER::vtable[1]` (`0x184838fc0`).
    B2Pressing,
    /// Watched-match fallback hook: `COMMENTARY_SYSTEM::vtable[4]` (`0x1845cbaf0`).
    B1Commentary,
}

impl PlanBSource {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::B2Pressing => "B-2(pressing)",
            Self::B1Commentary => "B-1(commentary)",
        }
    }
}

static B2_CALLS: AtomicU64 = AtomicU64::new(0);
static B2_BOOSTS: AtomicU64 = AtomicU64::new(0);
static B1_CALLS: AtomicU64 = AtomicU64::new(0);
static B1_FALLBACK_BOOSTS: AtomicU64 = AtomicU64::new(0);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PlanBStats {
    pub b2_calls: u64,
    pub b2_boosts: u64,
    pub b1_calls: u64,
    pub b1_fallback_boosts: u64,
}

pub fn plan_b_stats() -> PlanBStats {
    PlanBStats {
        b2_calls: B2_CALLS.load(Ordering::Relaxed),
        b2_boosts: B2_BOOSTS.load(Ordering::Relaxed),
        b1_calls: B1_CALLS.load(Ordering::Relaxed),
        b1_fallback_boosts: B1_FALLBACK_BOOSTS.load(Ordering::Relaxed),
    }
}

#[inline]
pub fn splitmix64(mut x: u64) -> u64 {
    x = x.wrapping_add(0x9E37_79B9_7F4A_7C15);
    x = (x ^ (x >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    x = (x ^ (x >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    x ^ (x >> 31)
}

#[inline]
fn stateless_tier_matches(
    rule: &StarTierRule,
    ca: u16,
    current_rep: u16,
    flair_signed: i8,
    ppm: u64,
) -> bool {
    if rule.plan_b_eff_flair <= 0 {
        return false;
    }
    // Compare against the smaller of `min_flair_raw` and `flair_floor` (when floor > 0)
    // so Plan A's `.pkm`-preserved Flair byte always satisfies Plan B statelessly without
    // ever reading `+0x4A6` (Technique).
    let req_flair = if rule.flair_floor > 0 {
        rule.min_flair_raw.min(rule.flair_floor)
    } else {
        rule.min_flair_raw
    }
    .min(100) as i8;
    if flair_signed < req_flair {
        return false;
    }
    if (rule.ppm_mask & PPM_BIT_PMTT) != 0 && (ppm & PPM_BIT_PMTT) == 0 {
        return false;
    }
    if rule.require_both_ca_rep {
        ca >= rule.min_ca && current_rep >= rule.min_reputation
    } else {
        ca >= rule.min_ca || current_rep >= rule.min_reputation
    }
}

/// Pure, stateless, event-driven Plan B evaluator for a single `MATCH_PLAYER`.
///
/// - Fires ONLY when `eff_cur` was freshly computed by vanilla `0x1800351b0` (`1..=50`)
///   and is strictly below `target_eff` (`<= 100`).
/// - Subsequent ticks see `eff_cur == target_eff` (or `> 50`) and return `None` in O(1),
///   guaranteeing zero double-scaling even when both B-2 and B-1 hooks are installed!
/// - Rescales `Flair_rolled` using `old_max = eff_cur.max(1) + 2` (preserving vanilla's
///   training-bonus ceiling) + deterministic `splitmix64` jitter, hard-clamped to `<= 105`.
#[allow(clippy::too_many_arguments)]
pub fn compute_plan_b_boost(
    cfg: &StarFlairConfig,
    status: u8,
    gk_pos: u8,
    flair_signed: i8,
    ppm: u64,
    ca: u16,
    pa: u16,
    current_rep: u16,
    eff_cur: i32,
    rolled_cur: i32,
    match_seed: u32,
    last_refresh_tick: i32,
    team_idx: usize,
    slot_idx: usize,
) -> Option<(StarTier, i32, i32)> {
    if !cfg.mode.uses_plan_b() {
        return None;
    }
    // Exact 0x180033810 active player status bitmask 0x92: 1 (on-pitch), 4 (treatment), 7 (active).
    if !matches!(status, 1 | 4 | 7) {
        return None;
    }
    // Exclude goalkeepers and validate CA/PA/CurrentRep bounds.
    if gk_pos >= 15 || ca == 0 || pa == 0 || ca > pa || pa > 200 || current_rep > 10_000 {
        return None;
    }

    let (tier, raw_target) = if stateless_tier_matches(&cfg.t3, ca, current_rep, flair_signed, ppm) {
        (StarTier::T3, cfg.t3.plan_b_eff_flair)
    } else if stateless_tier_matches(&cfg.t2, ca, current_rep, flair_signed, ppm) {
        (StarTier::T2, cfg.t2.plan_b_eff_flair)
    } else if stateless_tier_matches(&cfg.t1, ca, current_rep, flair_signed, ppm) {
        (StarTier::T1, cfg.t1.plan_b_eff_flair)
    } else {
        return None;
    };

    let target_eff = raw_target.clamp(1, MAX_SAFE_STAR_EFF_FLAIR);
    // Idempotent refresh guard: vanilla 0x1800351b0 caps eff_flair at 50.
    if eff_cur <= 0 || eff_cur > 50 || eff_cur >= target_eff {
        return None;
    }

    let old_max = (eff_cur.max(1) + 2) as i64;
    let new_max = (target_eff + 1).min(MAX_SAFE_STAR_FLAIR_ROLLED) as i64;
    let clamped_rolled = rolled_cur.clamp(0, old_max as i32) as i64;
    let base_scaled = (clamped_rolled * new_max) / old_max;

    // Zero interference with FM27's PCG32 stream: deterministic splitmix64 jitter in [-1, +1].
    let h = splitmix64(
        ((match_seed as u64) << 32)
            ^ (((last_refresh_tick as u32) as u64) << 8)
            ^ (((team_idx as u64) & 1) << 5)
            ^ ((slot_idx as u64) & 0x1F),
    );
    let jitter = ((h % 3) as i64) - 1;
    let new_rolled = (base_scaled + jitter).clamp(0, new_max) as i32;

    Some((tier, target_eff, new_rolled))
}

#[inline]
fn ptr_plausible(p: *const u8) -> bool {
    !p.is_null() && (p as usize) >= 0x10000
}

#[inline]
fn range_readable(addr: usize, len: usize) -> bool {
    #[cfg(windows)]
    {
        win32::is_range_readable(addr, len)
    }
    #[cfg(not(windows))]
    {
        addr >= 0x10000 && len > 0
    }
}

#[inline]
fn range_writable(addr: usize, len: usize) -> bool {
    #[cfg(windows)]
    {
        win32::is_range_writable(addr, len)
    }
    #[cfg(not(windows))]
    {
        addr >= 0x10000 && len > 0
    }
}

/// Scans Home and Away active players inside `MATCH` and statelessly lifts qualifying stars'
/// `eff_flair (+0x2280)` and `Flair_rolled (+0x1E68)` immediately after a vanilla refresh.
///
/// # Safety
/// `match_ptr` must be a live `MATCH*` obtained from `MATCH_PRESSING_MANAGER_DEFENDER + 0x08`
/// (Plan B-2) or `COMMENTARY_SYSTEM::vtable[4]` arg1 (Plan B-1). Every pointer and field range
/// is checked via `VirtualQuery` (`is_range_readable` / `is_range_writable`) before dereference.
pub unsafe fn apply_plan_b_to_match(
    match_ptr: *mut u8,
    cfg: &StarFlairConfig,
    source: PlanBSource,
    custom_logger: Option<&Logger>,
) -> usize {
    unsafe { apply_plan_b_to_match_excluding(match_ptr, cfg, source, &[], custom_logger) }
}

/// Same as [`apply_plan_b_to_match`], skipping any `MATCH_PLAYER*` address listed in
/// `excluded_player_ptrs` (used so active Hero Mode players never collide with Star Tiers).
///
/// # Safety
/// Same safety preconditions as [`apply_plan_b_to_match`].
pub unsafe fn apply_plan_b_to_match_excluding(
    match_ptr: *mut u8,
    cfg: &StarFlairConfig,
    source: PlanBSource,
    excluded_player_ptrs: &[usize],
    custom_logger: Option<&Logger>,
) -> usize {
    let source_enabled = match source {
        PlanBSource::B2Pressing => cfg.mode.uses_plan_b2(),
        PlanBSource::B1Commentary => cfg.mode.uses_plan_b1(),
    };
    if !source_enabled || !ptr_plausible(match_ptr) {
        return 0;
    }

    match source {
        PlanBSource::B2Pressing => {
            B2_CALLS.fetch_add(1, Ordering::Relaxed);
        }
        PlanBSource::B1Commentary => {
            B1_CALLS.fetch_add(1, Ordering::Relaxed);
        }
    }

    let base = match_ptr as usize;
    if !range_readable(base + MATCH_SEED_OFFSET, 4)
        || !range_readable(base + MATCH_HOME_TEAM_OFFSET, 16)
        || !range_readable(base + MATCH_FINISHED_OFFSET, 1)
    {
        return 0;
    }

    let finished_flags = unsafe { *match_ptr.add(MATCH_FINISHED_OFFSET) };
    if (finished_flags & MATCH_FINISHED_MASK) != 0 {
        return 0;
    }

    let match_seed = unsafe { std::ptr::read_unaligned(match_ptr.add(MATCH_SEED_OFFSET) as *const u32) };
    let team_ptrs = [
        unsafe { std::ptr::read_unaligned(match_ptr.add(MATCH_HOME_TEAM_OFFSET) as *const usize) as *mut u8 },
        unsafe { std::ptr::read_unaligned(match_ptr.add(MATCH_AWAY_TEAM_OFFSET) as *const usize) as *mut u8 },
    ];

    let mut boosted_here = 0usize;
    let mut sample_log: Option<(StarTier, u16, i32, i32, i32)> = None;

    for (team_idx, team_ptr) in team_ptrs.into_iter().enumerate() {
        if !ptr_plausible(team_ptr) {
            continue;
        }
        let tbase = team_ptr as usize;
        if !range_readable(tbase + TEAM_COUNT_OFFSET, 1) {
            continue;
        }
        let raw_count = unsafe { *(team_ptr.add(TEAM_COUNT_OFFSET) as *const i8) };
        let count = (raw_count.clamp(0, TEAM_MAX_SLOTS as i8)) as usize;
        if count == 0 || !range_readable(tbase + TEAM_PLAYERS_OFFSET, count * std::mem::size_of::<usize>()) {
            continue;
        }

        for slot_idx in 0..count {
            let p_addr = unsafe {
                std::ptr::read_unaligned(
                    team_ptr.add(TEAM_PLAYERS_OFFSET + slot_idx * std::mem::size_of::<usize>())
                        as *const usize,
                )
            };
            let player_ptr = p_addr as *mut u8;
            if !ptr_plausible(player_ptr) || excluded_player_ptrs.contains(&p_addr) {
                continue;
            }

            // Fast O(1) check on status & eff_flair before reading extended fields.
            if !range_readable(p_addr + MP_STATUS_OFFSET, 1)
                || !range_readable(p_addr + MP_EFF_FLAIR_OFFSET, 4)
            {
                continue;
            }
            let status = unsafe { *player_ptr.add(MP_STATUS_OFFSET) };
            if !matches!(status, 1 | 4 | 7) {
                continue;
            }
            let eff_cur = unsafe {
                std::ptr::read_unaligned(player_ptr.add(MP_EFF_FLAIR_OFFSET) as *const i32)
            };
            if eff_cur <= 0 || eff_cur > 50 {
                continue;
            }

            if !range_readable(p_addr + MP_GK_POS_OFFSET, 1)
                || !range_readable(p_addr + MP_FLAIR_SIGNED_OFFSET, 1)
                || !range_readable(p_addr + MP_PPM_OFFSET, 8)
                || !range_readable(p_addr + MP_PA_OFFSET, 2)
                || !range_readable(p_addr + MP_CURRENT_REP_OFFSET, 4)
                || !range_readable(p_addr + MP_FLAIR_ROLLED_OFFSET, 4)
                || !range_readable(p_addr + MP_LAST_REFRESH_TICK_OFFSET, 4)
                || !range_writable(p_addr + MP_FLAIR_ROLLED_OFFSET, 4)
                || !range_writable(p_addr + MP_EFF_FLAIR_OFFSET, 4)
            {
                continue;
            }

            let gk_pos = unsafe { *player_ptr.add(MP_GK_POS_OFFSET) };
            let flair_signed = unsafe { *(player_ptr.add(MP_FLAIR_SIGNED_OFFSET) as *const i8) };
            let ppm = unsafe { std::ptr::read_unaligned(player_ptr.add(MP_PPM_OFFSET) as *const u64) };
            let pa = unsafe { std::ptr::read_unaligned(player_ptr.add(MP_PA_OFFSET) as *const u16) };
            let current_rep = unsafe {
                std::ptr::read_unaligned(player_ptr.add(MP_CURRENT_REP_OFFSET) as *const u16)
            };
            let ca = unsafe { std::ptr::read_unaligned(player_ptr.add(MP_CA_OFFSET) as *const u16) };
            let rolled_cur = unsafe {
                std::ptr::read_unaligned(player_ptr.add(MP_FLAIR_ROLLED_OFFSET) as *const i32)
            };
            let last_refresh_tick = unsafe {
                std::ptr::read_unaligned(player_ptr.add(MP_LAST_REFRESH_TICK_OFFSET) as *const i32)
            };

            if let Some((tier, new_eff, new_rolled)) = compute_plan_b_boost(
                cfg,
                status,
                gk_pos,
                flair_signed,
                ppm,
                ca,
                pa,
                current_rep,
                eff_cur,
                rolled_cur,
                match_seed,
                last_refresh_tick,
                team_idx,
                slot_idx,
            ) {
                unsafe {
                    std::ptr::write_unaligned(
                        player_ptr.add(MP_EFF_FLAIR_OFFSET) as *mut i32,
                        new_eff,
                    );
                    std::ptr::write_unaligned(
                        player_ptr.add(MP_FLAIR_ROLLED_OFFSET) as *mut i32,
                        new_rolled,
                    );
                }
                boosted_here += 1;
                if sample_log.is_none() {
                    sample_log = Some((tier, ca, eff_cur, new_eff, new_rolled));
                }
            }
        }
    }

    if boosted_here > 0 {
        let total = match source {
            PlanBSource::B2Pressing => {
                B2_BOOSTS.fetch_add(boosted_here as u64, Ordering::Relaxed) + boosted_here as u64
            }
            PlanBSource::B1Commentary => {
                B1_FALLBACK_BOOSTS.fetch_add(boosted_here as u64, Ordering::Relaxed)
                    + boosted_here as u64
            }
        };
        let prev = total - boosted_here as u64;
        if prev == 0 || (prev / 100) < (total / 100) {
            if let Some((tier, ca, old_e, new_e, new_r)) = sample_log {
                let st = plan_b_stats();
                let msg = format!(
                    "Plan B {} boosted +{boosted_here} player(s) (sample: tier={} CA={ca} eff {old_e}->{new_e} rolled={new_r} | totals: b2_boosts={}, b1_fallback={})",
                    source.as_str(),
                    tier.as_str(),
                    st.b2_boosts,
                    st.b1_fallback_boosts
                );
                if let Some(l) = custom_logger {
                    l.info(&msg);
                } else {
                    logger::info(&msg);
                }
            }
        }
    }

    boosted_here
}

#[cfg(test)]
mod tests {
    use super::*;
    use fm27_tuner_core::StarFlairMode;

    fn make_player(
        status: u8,
        gk_pos: u8,
        flair_signed: i8,
        ppm: u64,
        ca: u16,
        pa: u16,
        rep: u16,
        eff: i32,
        rolled: i32,
    ) -> Vec<u8> {
        let mut p = vec![0u8; 0x2400];
        p[MP_GK_POS_OFFSET] = gk_pos;
        p[MP_FLAIR_SIGNED_OFFSET] = flair_signed as u8;
        p[MP_PPM_OFFSET..MP_PPM_OFFSET + 8].copy_from_slice(&ppm.to_le_bytes());
        p[MP_PA_OFFSET..MP_PA_OFFSET + 2].copy_from_slice(&pa.to_le_bytes());
        p[MP_CURRENT_REP_OFFSET..MP_CURRENT_REP_OFFSET + 2].copy_from_slice(&rep.to_le_bytes());
        p[MP_CA_OFFSET..MP_CA_OFFSET + 2].copy_from_slice(&ca.to_le_bytes());
        p[MP_FLAIR_ROLLED_OFFSET..MP_FLAIR_ROLLED_OFFSET + 4].copy_from_slice(&rolled.to_le_bytes());
        p[MP_EFF_FLAIR_OFFSET..MP_EFF_FLAIR_OFFSET + 4].copy_from_slice(&eff.to_le_bytes());
        p[MP_LAST_REFRESH_TICK_OFFSET..MP_LAST_REFRESH_TICK_OFFSET + 4]
            .copy_from_slice(&480i32.to_le_bytes());
        p[MP_STATUS_OFFSET] = status;
        p
    }

    fn read_i32(buf: &[u8], off: usize) -> i32 {
        i32::from_le_bytes(buf[off..off + 4].try_into().unwrap())
    }

    #[test]
    fn synthetic_match_b2_boosts_tiered_stars_and_b1_is_idempotent_noop() {
        let cfg = StarFlairConfig::with_mode(StarFlairMode::PlanBAuto);

        // 5 players on home team: T3 superstar, T2 elite, T1 good winger, GK, bench sub (status=2)
        let mut p_t3 = make_player(1, 1, 98, PPM_BIT_PMTT, 188, 192, 9200, 50, 52); // training bonus 52!
        let mut p_t2 = make_player(4, 1, 88, PPM_BIT_PMTT, 162, 175, 7600, 50, 40); // status 4 active!
        let mut p_t1 = make_player(7, 1, 80, 0, 148, 160, 6800, 38, 30); // status 7 active!
        let mut p_gk = make_player(1, 20, 98, PPM_BIT_PMTT, 190, 195, 9200, 50, 45);
        let mut p_bench = make_player(2, 1, 98, PPM_BIT_PMTT, 188, 192, 9200, 50, 45);
        let mut p_avg = make_player(1, 1, 50, 0, 110, 120, 4500, 26, 20);

        let mut home_team = vec![0u8; 0x800];
        let ptrs: [usize; 6] = [
            p_t3.as_mut_ptr() as usize,
            p_t2.as_mut_ptr() as usize,
            p_t1.as_mut_ptr() as usize,
            p_gk.as_mut_ptr() as usize,
            p_bench.as_mut_ptr() as usize,
            p_avg.as_mut_ptr() as usize,
        ];
        home_team[TEAM_COUNT_OFFSET] = ptrs.len() as u8;
        for (i, ptr) in ptrs.iter().enumerate() {
            let off = TEAM_PLAYERS_OFFSET + i * std::mem::size_of::<usize>();
            home_team[off..off + std::mem::size_of::<usize>()].copy_from_slice(&ptr.to_ne_bytes());
        }

        let mut match_buf = vec![0u8; 0x15600];
        match_buf[MATCH_SEED_OFFSET..MATCH_SEED_OFFSET + 4]
            .copy_from_slice(&0x1234_5678u32.to_le_bytes());
        let home_ptr = home_team.as_mut_ptr() as usize;
        match_buf[MATCH_HOME_TEAM_OFFSET..MATCH_HOME_TEAM_OFFSET + std::mem::size_of::<usize>()]
            .copy_from_slice(&home_ptr.to_ne_bytes());

        // 1. Plan B-2 runs first -> boosts T3 (50->90), T2 (50->65), T1 (38->45), skips GK/bench/avg!
        let n1 = unsafe {
            apply_plan_b_to_match(match_buf.as_mut_ptr(), &cfg, PlanBSource::B2Pressing, None)
        };
        assert_eq!(n1, 3);
        assert_eq!(read_i32(&p_t3, MP_EFF_FLAIR_OFFSET), 90);
        assert!(read_i32(&p_t3, MP_FLAIR_ROLLED_OFFSET) <= MAX_SAFE_STAR_FLAIR_ROLLED);
        assert!(read_i32(&p_t3, MP_FLAIR_ROLLED_OFFSET) >= 85);
        assert_eq!(read_i32(&p_t2, MP_EFF_FLAIR_OFFSET), 65);
        assert_eq!(read_i32(&p_t1, MP_EFF_FLAIR_OFFSET), 45);
        assert_eq!(read_i32(&p_gk, MP_EFF_FLAIR_OFFSET), 50);
        assert_eq!(read_i32(&p_bench, MP_EFF_FLAIR_OFFSET), 50);
        assert_eq!(read_i32(&p_avg, MP_EFF_FLAIR_OFFSET), 26);

        // 2. Plan B-1 runs on same tick -> ZERO double scaling (T3/T2 > 50, T1 already == 45)!
        let n2 = unsafe {
            apply_plan_b_to_match(match_buf.as_mut_ptr(), &cfg, PlanBSource::B1Commentary, None)
        };
        assert_eq!(n2, 0);

        // 3. Simulate vanilla 480-tick refresh resetting T3 back to eff=50, rolled=42 -> re-boosts cleanly!
        p_t3[MP_EFF_FLAIR_OFFSET..MP_EFF_FLAIR_OFFSET + 4].copy_from_slice(&50i32.to_le_bytes());
        p_t3[MP_FLAIR_ROLLED_OFFSET..MP_FLAIR_ROLLED_OFFSET + 4]
            .copy_from_slice(&42i32.to_le_bytes());
        let n3 = unsafe {
            apply_plan_b_to_match(match_buf.as_mut_ptr(), &cfg, PlanBSource::B2Pressing, None)
        };
        assert_eq!(n3, 1);
        assert_eq!(read_i32(&p_t3, MP_EFF_FLAIR_OFFSET), 90);

        // 4. Finished match (flag bit 2) -> skipped cleanly!
        p_t3[MP_EFF_FLAIR_OFFSET..MP_EFF_FLAIR_OFFSET + 4].copy_from_slice(&50i32.to_le_bytes());
        match_buf[MATCH_FINISHED_OFFSET] = MATCH_FINISHED_MASK;
        let n4 = unsafe {
            apply_plan_b_to_match(match_buf.as_mut_ptr(), &cfg, PlanBSource::B2Pressing, None)
        };
        assert_eq!(n4, 0);
        assert_eq!(read_i32(&p_t3, MP_EFF_FLAIR_OFFSET), 50);
    }

    #[test]
    fn plan_a_mode_never_triggers_plan_b_and_rolled_stays_strictly_below_120() {
        let cfg_a = StarFlairConfig::with_mode(StarFlairMode::PlanA);
        assert_eq!(
            compute_plan_b_boost(&cfg_a, 1, 1, 98, PPM_BIT_PMTT, 190, 195, 9500, 50, 50, 1, 0, 0, 0),
            None
        );

        let mut cfg_max = StarFlairConfig::with_mode(StarFlairMode::PlanB2Pressing);
        cfg_max.t3.plan_b_eff_flair = 150; // hostile override clamped to 100
        let (_, eff, rolled) = compute_plan_b_boost(
            &cfg_max,
            1,
            1,
            100,
            PPM_BIT_PMTT,
            195,
            200,
            9900,
            50,
            52,
            0xCAFE_BABE,
            960,
            1,
            9,
        )
        .expect("max config must clamp safely");
        assert_eq!(eff, MAX_SAFE_STAR_EFF_FLAIR);
        assert!(rolled <= MAX_SAFE_STAR_FLAIR_ROLLED);
    }
}
