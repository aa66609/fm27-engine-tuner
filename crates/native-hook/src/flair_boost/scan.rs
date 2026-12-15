use fm27_tuner_core::{StarFlairConfig, StarTier};

use crate::flair_boost::math::{StarLiveInput, eval_live_flair_boost};
use crate::match_cache::layout::{
    MATCH_AWAY_TEAM_OFFSET, MATCH_FINISHED_MASK, MATCH_FINISHED_OFFSET, MATCH_HOME_TEAM_OFFSET,
    MATCH_SEED_OFFSET, MP_CA_OFFSET, MP_CURRENT_REP_OFFSET, MP_EFF_FLAIR_OFFSET,
    MP_FLAIR_ROLLED_OFFSET, MP_FLAIR_SIGNED_OFFSET, MP_GK_POS_OFFSET, MP_LAST_REFRESH_TICK_OFFSET,
    MP_PA_OFFSET, MP_PPM_OFFSET, MP_STATUS_OFFSET, MP_UID_OFFSET, TEAM_COUNT_OFFSET,
    TEAM_MAX_SLOTS, TEAM_PLAYERS_OFFSET,
};
use crate::match_cache::{
    self, MAX_MATCH_SLOTS, MatchHeader, MbiCache, StarCandidate, ptr_plausible,
};

pub(super) type BoostSample = (StarTier, u16, i32, i32, i32);

pub(super) unsafe fn apply_star_to_verified_player(
    player_ptr: *mut u8,
    cfg: &StarFlairConfig,
    match_seed: u32,
    team_idx: usize,
    slot_idx: usize,
) -> Option<BoostSample> {
    let status = unsafe { *player_ptr.add(MP_STATUS_OFFSET) };
    if !matches!(status, 1 | 4 | 7) {
        return None;
    }
    let eff_cur = unsafe {
        std::ptr::read_unaligned(player_ptr.add(MP_EFF_FLAIR_OFFSET) as *const i32)
    };
    if eff_cur <= 0 || eff_cur > 50 {
        return None;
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
    let (tier, new_eff, new_rolled) = eval_live_flair_boost(
        cfg,
        StarLiveInput {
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
    )?;
    unsafe {
        std::ptr::write_unaligned(player_ptr.add(MP_EFF_FLAIR_OFFSET) as *mut i32, new_eff);
        std::ptr::write_unaligned(player_ptr.add(MP_FLAIR_ROLLED_OFFSET) as *mut i32, new_rolled);
    }
    Some((tier, ca, eff_cur, new_eff, new_rolled))
}

fn check_star_player_ranges(mbi: &mut MbiCache, p_addr: usize) -> bool {
    mbi.is_readable(p_addr + MP_UID_OFFSET, 4)
        && mbi.is_readable(p_addr + MP_STATUS_OFFSET, 1)
        && mbi.is_readable(p_addr + MP_GK_POS_OFFSET, 1)
        && mbi.is_readable(p_addr + MP_FLAIR_SIGNED_OFFSET, 1)
        && mbi.is_readable(p_addr + MP_PPM_OFFSET, 8)
        && mbi.is_readable(p_addr + MP_PA_OFFSET, 2)
        && mbi.is_readable(p_addr + MP_CURRENT_REP_OFFSET, 4)
        && mbi.is_readable(p_addr + MP_LAST_REFRESH_TICK_OFFSET, 4)
        && mbi.is_writable(p_addr + MP_FLAIR_ROLLED_OFFSET, 4)
        && mbi.is_writable(p_addr + MP_EFF_FLAIR_OFFSET, 4)
}

unsafe fn qualifies_as_star_candidate(player_ptr: *mut u8, cfg: &StarFlairConfig) -> bool {
    let gk_pos = unsafe { *player_ptr.add(MP_GK_POS_OFFSET) };
    let flair_signed = unsafe { *(player_ptr.add(MP_FLAIR_SIGNED_OFFSET) as *const i8) };
    let ppm = unsafe { std::ptr::read_unaligned(player_ptr.add(MP_PPM_OFFSET) as *const u64) };
    let pa = unsafe { std::ptr::read_unaligned(player_ptr.add(MP_PA_OFFSET) as *const u16) };
    let rep =
        unsafe { std::ptr::read_unaligned(player_ptr.add(MP_CURRENT_REP_OFFSET) as *const u16) };
    let ca = unsafe { std::ptr::read_unaligned(player_ptr.add(MP_CA_OFFSET) as *const u16) };
    cfg.select_live(gk_pos, flair_signed, ppm, ca, pa, rep).is_ok()
}

struct StarScanOut {
    cands: [StarCandidate; MAX_MATCH_SLOTS],
    cand_len: usize,
    boosted: usize,
    sample: Option<BoostSample>,
}

unsafe fn scan_one_team_stars(
    team_idx: usize,
    team_ptr: *mut u8,
    cfg: &StarFlairConfig,
    match_seed: u32,
    excluded_player_ptrs: &[usize],
    mbi: &mut MbiCache,
    complete: &mut bool,
    out: &mut StarScanOut,
) -> i8 {
    if !ptr_plausible(team_ptr) || !mbi.is_readable(team_ptr as usize + TEAM_COUNT_OFFSET, 1) {
        *complete = false;
        return 0;
    }
    let raw_count = unsafe { *(team_ptr.add(TEAM_COUNT_OFFSET) as *const i8) };
    let count = (raw_count.clamp(0, TEAM_MAX_SLOTS as i8)) as usize;
    if count == 0
        || !mbi.is_readable(
            team_ptr as usize + TEAM_PLAYERS_OFFSET,
            count * std::mem::size_of::<usize>(),
        )
    {
        *complete = false;
        return raw_count;
    }
    for slot_idx in 0..count {
        let p_addr = unsafe {
            std::ptr::read_unaligned(
                team_ptr.add(TEAM_PLAYERS_OFFSET + slot_idx * std::mem::size_of::<usize>())
                    as *const usize,
            )
        };
        let player_ptr = p_addr as *mut u8;
        if !ptr_plausible(player_ptr) || !check_star_player_ranges(mbi, p_addr) {
            *complete = false;
            continue;
        }
        if *complete
            && unsafe { qualifies_as_star_candidate(player_ptr, cfg) }
            && out.cand_len < MAX_MATCH_SLOTS
        {
            let uid = unsafe { std::ptr::read_unaligned(player_ptr.add(MP_UID_OFFSET) as *const u32) };
            out.cands[out.cand_len] = StarCandidate {
                team_idx: team_idx as u8,
                slot_idx: slot_idx as u8,
                player_ptr: p_addr,
                uid,
            };
            out.cand_len += 1;
        }
        if excluded_player_ptrs.contains(&p_addr) {
            continue;
        }
        if let Some(s) =
            unsafe { apply_star_to_verified_player(player_ptr, cfg, match_seed, team_idx, slot_idx) }
        {
            out.boosted += 1;
            out.sample.get_or_insert(s);
        }
    }
    raw_count
}

pub(super) unsafe fn scan_and_apply_live_flair(
    match_ptr: *mut u8,
    cfg: &StarFlairConfig,
    levers_gen: u64,
    excluded_player_ptrs: &[usize],
) -> (usize, Option<BoostSample>) {
    let base = match_ptr as usize;
    let mut mbi = MbiCache::new();
    if !mbi.is_readable(base + MATCH_SEED_OFFSET, 4)
        || !mbi.is_readable(base + MATCH_HOME_TEAM_OFFSET, 16)
        || !mbi.is_readable(base + MATCH_FINISHED_OFFSET, 1)
    {
        return (0, None);
    }
    if (unsafe { *match_ptr.add(MATCH_FINISHED_OFFSET) } & MATCH_FINISHED_MASK) != 0 {
        match_cache::evict_match(base);
        match_cache::clear_pressing_this_cache();
        return (0, None);
    }
    let can_cache_header = levers_gen != 0
        && mbi.is_readable(base + match_cache::layout::MATCH_TICK_OFFSET, 4)
        && mbi.is_readable(base + match_cache::layout::MATCH_CLOCK_OFFSET, 4);
    let match_tick = if can_cache_header {
        unsafe {
            std::ptr::read_unaligned(
                match_ptr.add(match_cache::layout::MATCH_TICK_OFFSET) as *const i32,
            )
        }
    } else {
        0
    };
    let match_seed =
        unsafe { std::ptr::read_unaligned(match_ptr.add(MATCH_SEED_OFFSET) as *const u32) };
    let team_ptrs = [
        unsafe {
            std::ptr::read_unaligned(match_ptr.add(MATCH_HOME_TEAM_OFFSET) as *const usize) as *mut u8
        },
        unsafe {
            std::ptr::read_unaligned(match_ptr.add(MATCH_AWAY_TEAM_OFFSET) as *const usize) as *mut u8
        },
    ];

    let snap_gen = match_cache::snapshot_generation();
    let mut complete = can_cache_header;
    let mut out = StarScanOut {
        cands: [StarCandidate::default(); MAX_MATCH_SLOTS],
        cand_len: 0,
        boosted: 0,
        sample: None,
    };
    let home_count = unsafe {
        scan_one_team_stars(0, team_ptrs[0], cfg, match_seed, excluded_player_ptrs, &mut mbi, &mut complete, &mut out)
    };
    let away_count = unsafe {
        scan_one_team_stars(1, team_ptrs[1], cfg, match_seed, excluded_player_ptrs, &mut mbi, &mut complete, &mut out)
    };

    if complete && home_count > 0 && away_count > 0 && snap_gen == match_cache::snapshot_generation() {
        let header = MatchHeader {
            match_ptr: base,
            match_seed,
            home_ptr: team_ptrs[0] as usize,
            away_ptr: team_ptrs[1] as usize,
            home_count,
            away_count,
            match_tick,
        };
        match_cache::store_star_candidates(header, levers_gen, snap_gen, out.cand_len, out.cands);
    }

    (out.boosted, out.sample)
}
