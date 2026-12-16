//! In-match live flair boost — Stateless Dual-Vtable `eff_flair` (>50) Breakthrough Booster.
//!
//! Covers watched matches, background full simulations and replays. Like Hero Mode,
//! Star Boost excludes throwaway shadow simulations, including finished preview clones.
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
//! - `MATCH_PLAYER + 0x2280` (`i32`): `eff_flair` (vanilla `<= 50`, In-match live flair boost `<= 100`)
//! - `MATCH_PLAYER + 0x237C` (`i32`): `last_refresh_tick`
//! - `MATCH_PLAYER + 0x23D2` (`u8`): status (`matches!(status, 1 | 4 | 7)`, mask `0x92` from `0x180033810`)

use std::sync::atomic::{AtomicU64, Ordering};

use fm27_tuner_core::StarFlairConfig;
#[cfg(test)]
use fm27_tuner_core::{MAX_SAFE_STAR_EFF_FLAIR, MAX_SAFE_STAR_FLAIR_ROLLED, PPM_BIT_PMTT};

use crate::logger::{self, Logger};
use crate::match_cache::{self, ptr_plausible};
use crate::star_gate::StarTier;

pub(crate) mod match_layout;
pub(crate) mod math;
mod scan;
pub use match_layout::*;
pub use math::splitmix64;

static PRESSING_CALLS: AtomicU64 = AtomicU64::new(0);
static PRESSING_BOOSTS: AtomicU64 = AtomicU64::new(0);
static COMMENTARY_CALLS: AtomicU64 = AtomicU64::new(0);
static COMMENTARY_FALLBACK_BOOSTS: AtomicU64 = AtomicU64::new(0);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LiveFlairStats {
    pub pressing_calls: u64,
    pub pressing_boosts: u64,
    pub commentary_calls: u64,
    pub commentary_fallback_boosts: u64,
}

pub fn live_flair_stats() -> LiveFlairStats {
    LiveFlairStats {
        pressing_calls: PRESSING_CALLS.load(Ordering::Relaxed),
        pressing_boosts: PRESSING_BOOSTS.load(Ordering::Relaxed),
        commentary_calls: COMMENTARY_CALLS.load(Ordering::Relaxed),
        commentary_fallback_boosts: COMMENTARY_FALLBACK_BOOSTS.load(Ordering::Relaxed),
    }
}

#[allow(clippy::too_many_arguments)]
pub fn compute_live_flair_boost(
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
    math::eval_live_flair_boost(
        cfg,
        math::StarLiveInput {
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
        },
    )
}

fn record_star_boost_log(
    source: MatchTickSource,
    boosted_here: usize,
    sample_log: Option<scan::BoostSample>,
    custom_logger: Option<&Logger>,
) {
    if boosted_here == 0 {
        return;
    }
    let total = match source {
        MatchTickSource::Pressing => {
            PRESSING_BOOSTS.fetch_add(boosted_here as u64, Ordering::Relaxed) + boosted_here as u64
        }
        MatchTickSource::Commentary => {
            COMMENTARY_FALLBACK_BOOSTS.fetch_add(boosted_here as u64, Ordering::Relaxed)
                + boosted_here as u64
        }
    };
    let prev = total - boosted_here as u64;
    if (prev == 0 || (prev / 100) < (total / 100))
        && let Some((tier, ca, old_e, new_e, new_r)) = sample_log
    {
        let st = live_flair_stats();
        let msg = format!(
            "In-match Star Boost [{}] boosted +{boosted_here} player(s) (sample: tier={} CA={ca} eff {old_e}->{new_e} rolled={new_r} | totals: pressing={}, commentary_fallback={})",
            source.as_str(),
            tier.as_str(),
            st.pressing_boosts,
            st.commentary_fallback_boosts
        );
        if let Some(l) = custom_logger {
            l.info(&msg);
        } else {
            logger::info(&msg);
        }
    }
}

/// Scans Home and Away active players inside `MATCH` and statelessly lifts qualifying stars'
/// `eff_flair` and `Flair_rolled` in the active layout immediately after a vanilla refresh.
/// Eligible shadow callbacks count as calls but never scan teams, boost or publish candidates.
///
/// # Safety
/// `match_ptr` must be a live `MATCH*` obtained from `MATCH_PRESSING_MANAGER_DEFENDER + 0x08`
/// (in-match pressing hook) or `COMMENTARY_SYSTEM::vtable[4]` arg1 (in-match commentary hook).
/// The match and its objects must stay live throughout the callback.
pub unsafe fn apply_live_flair_to_match(
    match_ptr: *mut u8,
    cfg: &StarFlairConfig,
    source: MatchTickSource,
    custom_logger: Option<&Logger>,
) -> usize {
    unsafe { apply_live_flair_to_match_cached(match_ptr, cfg, 0, source, &[], custom_logger) }
}

/// Same as [`apply_live_flair_to_match`], skipping any `MATCH_PLAYER*` address listed in
/// `excluded_player_ptrs` (used so active Hero Mode players never collide with Star Tiers).
///
/// # Safety
/// Same safety preconditions as [`apply_live_flair_to_match`].
pub unsafe fn apply_live_flair_to_match_excluding(
    match_ptr: *mut u8,
    cfg: &StarFlairConfig,
    source: MatchTickSource,
    excluded_player_ptrs: &[usize],
    custom_logger: Option<&Logger>,
) -> usize {
    unsafe {
        apply_live_flair_to_match_cached(
            match_ptr,
            cfg,
            0,
            source,
            excluded_player_ptrs,
            custom_logger,
        )
    }
}

pub(crate) unsafe fn apply_live_flair_to_match_cached(
    match_ptr: *mut u8,
    cfg: &StarFlairConfig,
    levers_gen: u64,
    source: MatchTickSource,
    excluded_player_ptrs: &[usize],
    custom_logger: Option<&Logger>,
) -> usize {
    // Check mode capability only. The hook dispatcher arbitrates BeyondCap's fallback
    // before entering this function, so extra replay callbacks never touch the cache or stats.
    let source_enabled = match source {
        MatchTickSource::Pressing => cfg.mode.uses_pressing_hook(),
        MatchTickSource::Commentary => cfg.mode.uses_commentary_hook(),
    };
    if !source_enabled || !ptr_plausible(match_ptr) {
        return 0;
    }
    let Some(ext) = crate::match_cache::layout::active_extended_offsets() else {
        return 0;
    };
    match source {
        MatchTickSource::Pressing => {
            PRESSING_CALLS.fetch_add(1, Ordering::Relaxed);
        }
        MatchTickSource::Commentary => {
            COMMENTARY_CALLS.fetch_add(1, Ordering::Relaxed);
        }
    }

    if let Some((boosted, sample)) = unsafe {
        match_cache::lookup_star_with(match_ptr, levers_gen, |match_seed, cands| {
            let mut count = 0usize;
            let mut sample_log = None;
            for c in cands {
                if excluded_player_ptrs.contains(&c.player_ptr) {
                    continue;
                }
                if let Some(s) = scan::apply_star_to_verified_player(
                    c.player_ptr as *mut u8,
                    cfg,
                    match_seed,
                    c.team_idx as usize,
                    c.slot_idx as usize,
                    ext,
                ) {
                    count += 1;
                    sample_log.get_or_insert(s);
                }
            }
            (count, sample_log)
        })
    } {
        record_star_boost_log(source, boosted, sample, custom_logger);
        return boosted;
    }

    let (boosted, sample) = unsafe {
        scan::scan_and_apply_live_flair(match_ptr, cfg, levers_gen, excluded_player_ptrs, ext)
    };
    record_star_boost_log(source, boosted, sample, custom_logger);
    boosted
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::match_cache::layout::{ExtendedLayoutVersion, ScopedExtendedLayout};
    use fm27_tuner_core::StarFlairMode;

    fn make_player(
        status: u8,
        gk_pos: u8,
        flair_signed: i8,
        ppm: u64,
        (ca, pa, rep): (u16, u16, u16),
        (eff, rolled): (i32, i32),
        shift: usize,
    ) -> Vec<u8> {
        let mut p = vec![0u8; 0x2400];
        p[MP_GK_POS_OFFSET] = gk_pos;
        p[MP_FLAIR_SIGNED_OFFSET] = flair_signed as u8;
        // Build fixtures from the platform baseline, independent of the active layout table.
        let mut put = |offset: usize, bytes: &[u8]| {
            let start = offset - shift;
            p[start..start + bytes.len()].copy_from_slice(bytes);
        };
        put(MP_PPM_OFFSET, &ppm.to_le_bytes());
        put(MP_PA_OFFSET, &pa.to_le_bytes());
        put(MP_CURRENT_REP_OFFSET, &rep.to_le_bytes());
        put(MP_CA_OFFSET, &ca.to_le_bytes());
        put(MP_FLAIR_ROLLED_OFFSET, &rolled.to_le_bytes());
        put(MP_EFF_FLAIR_OFFSET, &eff.to_le_bytes());
        put(MP_LAST_REFRESH_TICK_OFFSET, &480i32.to_le_bytes());
        put(MP_STATUS_OFFSET, &[status]);
        p
    }

    fn read_i32(buf: &[u8], off: usize) -> i32 {
        i32::from_le_bytes(buf[off..off + 4].try_into().unwrap())
    }

    fn press_single_player(player: &mut [u8]) -> usize {
        let cfg = StarFlairConfig::with_mode(StarFlairMode::BeyondCap);
        let mut team = vec![0u8; 0x800];
        team[TEAM_COUNT_OFFSET] = 1;
        let player_ptr = (player.as_mut_ptr() as usize).to_ne_bytes();
        team[TEAM_PLAYERS_OFFSET..TEAM_PLAYERS_OFFSET + player_ptr.len()]
            .copy_from_slice(&player_ptr);
        let mut match_buf = vec![0u8; 0x15600];
        match_buf[MATCH_SEED_OFFSET..MATCH_SEED_OFFSET + 4]
            .copy_from_slice(&0x1234_5678u32.to_le_bytes());
        let team_ptr = (team.as_mut_ptr() as usize).to_ne_bytes();
        match_buf[MATCH_HOME_TEAM_OFFSET..MATCH_HOME_TEAM_OFFSET + team_ptr.len()]
            .copy_from_slice(&team_ptr);
        unsafe {
            apply_live_flair_to_match(match_buf.as_mut_ptr(), &cfg, MatchTickSource::Pressing, None)
        }
    }

    #[test]
    fn synthetic_match_pressing_boosts_stars_at_27_2_1_offsets_without_touching_27_2_0_slots() {
        let _layout = ScopedExtendedLayout::new(ExtendedLayoutVersion::Fm27_2_1);
        let mut player = make_player(1, 1, 98, PPM_BIT_PMTT, (188, 192, 9200), (50, 52), 0x20);
        player[MP_EFF_FLAIR_OFFSET..MP_EFF_FLAIR_OFFSET + 4].fill(0xA5);
        player[MP_FLAIR_ROLLED_OFFSET..MP_FLAIR_ROLLED_OFFSET + 4].fill(0x5A);
        let mut expected = player.clone();

        assert_eq!(press_single_player(&mut player), 1);
        let rolled = read_i32(&player, 0x1E48);
        assert!((90..=91).contains(&rolled));
        expected[0x2260..0x2264].copy_from_slice(&90i32.to_le_bytes());
        expected[0x1E48..0x1E4C].copy_from_slice(&rolled.to_le_bytes());
        assert_eq!(player, expected);
    }

    #[test]
    fn unsupported_extended_layout_fails_closed_with_zero_writes() {
        let _layout = ScopedExtendedLayout::new(ExtendedLayoutVersion::Unsupported);
        for shift in [0, 0x20] {
            let mut player = make_player(1, 1, 98, PPM_BIT_PMTT, (188, 192, 9200), (50, 52), shift);
            let before = player.clone();
            assert_eq!(press_single_player(&mut player), 0);
            assert_eq!(player, before);
        }
    }

    #[test]
    fn synthetic_match_pressing_boosts_tiered_stars_and_commentary_is_idempotent_noop() {
        let cfg = StarFlairConfig::with_mode(StarFlairMode::BeyondCap);

        let mut p_t3 = make_player(1, 1, 98, PPM_BIT_PMTT, (188, 192, 9200), (50, 52), 0);
        let mut p_t2 = make_player(4, 1, 88, PPM_BIT_PMTT, (162, 175, 7600), (50, 40), 0);
        let mut p_t1 = make_player(7, 1, 80, 0, (148, 160, 6800), (38, 30), 0);
        let mut p_gk = make_player(1, 20, 98, PPM_BIT_PMTT, (190, 195, 9200), (50, 45), 0);
        let mut p_bench = make_player(2, 1, 98, PPM_BIT_PMTT, (188, 192, 9200), (50, 45), 0);
        let mut p_avg = make_player(1, 1, 50, 0, (110, 120, 4500), (26, 20), 0);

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

        let n1 = unsafe {
            apply_live_flair_to_match(match_buf.as_mut_ptr(), &cfg, MatchTickSource::Pressing, None)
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

        let n2 = unsafe {
            apply_live_flair_to_match(match_buf.as_mut_ptr(), &cfg, MatchTickSource::Commentary, None)
        };
        assert_eq!(n2, 0);

        p_t3[MP_EFF_FLAIR_OFFSET..MP_EFF_FLAIR_OFFSET + 4].copy_from_slice(&50i32.to_le_bytes());
        p_t3[MP_FLAIR_ROLLED_OFFSET..MP_FLAIR_ROLLED_OFFSET + 4]
            .copy_from_slice(&42i32.to_le_bytes());
        let n3 = unsafe {
            apply_live_flair_to_match(match_buf.as_mut_ptr(), &cfg, MatchTickSource::Pressing, None)
        };
        assert_eq!(n3, 1);
        assert_eq!(read_i32(&p_t3, MP_EFF_FLAIR_OFFSET), 90);

        p_t3[MP_EFF_FLAIR_OFFSET..MP_EFF_FLAIR_OFFSET + 4].copy_from_slice(&50i32.to_le_bytes());
        match_buf[MATCH_FINISHED_OFFSET] = MATCH_FINISHED_MASK;
        let n4 = unsafe {
            apply_live_flair_to_match(match_buf.as_mut_ptr(), &cfg, MatchTickSource::Pressing, None)
        };
        assert_eq!(n4, 0);
        assert_eq!(read_i32(&p_t3, MP_EFF_FLAIR_OFFSET), 50);
    }

    #[test]
    fn vanilla_cap_mode_never_triggers_live_boost_and_rolled_stays_strictly_below_120() {
        let cfg_vanilla = StarFlairConfig::with_mode(StarFlairMode::VanillaCap);
        assert_eq!(
            compute_live_flair_boost(&cfg_vanilla, 1, 1, 98, PPM_BIT_PMTT, 190, 195, 9500, 50, 50, 1, 0, 0, 0),
            None
        );

        let mut cfg_max = StarFlairConfig::with_mode(StarFlairMode::PressingOnly);
        cfg_max.t3.live_eff_flair = 150;
        let (_, eff, rolled) = compute_live_flair_boost(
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
