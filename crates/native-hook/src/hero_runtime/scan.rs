use std::collections::BTreeMap;

use fm27_tuner_core::{HeroConfig, HeroMode};

use crate::hero_runtime::state::{TeamPtrPair, is_natural_attacker};
use crate::match_cache::layout::{
    ExtendedOffsets, MP_FLAIR_SIGNED_OFFSET, MP_GK_POS_OFFSET, MP_POS_BLOCK_LEN, TEAM_COUNT_OFFSET,
    TEAM_MAX_SLOTS, TEAM_PLAYERS_OFFSET,
};
pub use crate::match_cache::layout::{MP_UID_OFFSET, TEAM_GOALS_OFFSET};
use crate::match_cache::{
    HandledHeroes, HeroCandidate, MAX_HERO_FAST, MAX_MATCH_SLOTS, MatchHeader, MbiCache,
    ptr_plausible,
};

#[derive(Clone, Copy)]
pub(super) struct ScannedPlayer {
    pub team_idx: usize,
    pub slot_idx: usize,
    pub player_ptr: *mut u8,
    pub uid: u32,
    pub status: u8,
}

impl ScannedPlayer {
    pub(super) fn is_active(&self) -> bool {
        matches!(self.status, 1 | 4 | 7)
    }
}

impl Default for ScannedPlayer {
    fn default() -> Self {
        Self {
            team_idx: 0,
            slot_idx: 0,
            player_ptr: std::ptr::null_mut(),
            uid: 0,
            status: 0,
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
struct Team {
    ptr: *mut u8,
    count: i8,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) struct Teams([Option<Team>; 2]);

impl Teams {
    /// Use only the current header's validated count pages, never a merged store marker.
    pub(super) unsafe fn from_validated_ptrs(teams: TeamPtrPair) -> Self {
        Self([teams.home, teams.away].map(|side| {
            let ptr = side? as *mut u8;
            let count = unsafe { ptr.add(TEAM_COUNT_OFFSET).cast::<i8>().read() };
            Some(Team { ptr, count })
        }))
    }

    pub(super) unsafe fn scan(
        self,
        mbi: &mut MbiCache,
        ext: ExtendedOffsets,
    ) -> ([ScannedPlayer; MAX_MATCH_SLOTS], usize, [i8; 2]) {
        let mut goals = [0i8; 2];
        let mut players = [ScannedPlayer::default(); MAX_MATCH_SLOTS];
        let mut len = 0usize;
        for (team_idx, team) in self.0.into_iter().enumerate() {
            let Some(Team { ptr, count }) = team else {
                continue;
            };
            if !mbi.is_readable(ptr as usize + TEAM_GOALS_OFFSET, 1) {
                continue;
            }
            goals[team_idx] = unsafe { ptr.add(TEAM_GOALS_OFFSET).cast::<i8>().read() };
            let count = count.clamp(0, TEAM_MAX_SLOTS as i8) as usize;
            if count == 0
                || !mbi.is_readable(
                    ptr as usize + TEAM_PLAYERS_OFFSET,
                    count * std::mem::size_of::<usize>(),
                )
            {
                continue;
            }
            let slots = unsafe { ptr.add(TEAM_PLAYERS_OFFSET).cast::<*mut u8>() };
            for slot in 0..count {
                let player_ptr = unsafe { slots.add(slot).read_unaligned() };
                if !ptr_plausible(player_ptr)
                    || !mbi.is_readable(player_ptr as usize + MP_UID_OFFSET, 4)
                    || !mbi.is_readable(player_ptr as usize + ext.mp_status, 1)
                {
                    continue;
                }
                let uid = unsafe { player_ptr.add(MP_UID_OFFSET).cast::<u32>().read_unaligned() };
                if uid == 0 || uid == u32::MAX {
                    continue;
                }
                let status = unsafe { *player_ptr.add(ext.mp_status) };
                if len < MAX_MATCH_SLOTS {
                    players[len] = ScannedPlayer {
                        team_idx,
                        slot_idx: slot,
                        player_ptr,
                        uid,
                        status,
                    };
                    len += 1;
                }
            }
        }
        (players, len, goals)
    }

    pub(super) fn complete(self, scanned: usize) -> bool {
        let [Some(home), Some(away)] = self.0 else {
            return false;
        };
        home.count > 0 && away.count > 0 && scanned == home.count as usize + away.count as usize
    }

    pub(super) fn header(
        self,
        match_ptr: usize,
        match_seed: u32,
        match_tick: i32,
    ) -> Option<MatchHeader> {
        let [Some(home), Some(away)] = self.0 else {
            return None;
        };
        Some(MatchHeader {
            match_ptr,
            match_seed,
            home_ptr: home.ptr as usize,
            away_ptr: away.ptr as usize,
            home_count: home.count,
            away_count: away.count,
            match_tick,
        })
    }
}

pub(super) fn check_hero_player_rw(mbi: &mut MbiCache, p_addr: usize, ext: ExtendedOffsets) -> bool {
    mbi.is_readable(p_addr + MP_GK_POS_OFFSET, crate::hook::ATTR_BLOCK_LEN)
        && mbi.is_readable(p_addr + ext.mp_ca, 2)
        && mbi.is_readable(p_addr + ext.mp_ball_carrier, size_of::<usize>())
        && mbi.is_readable(p_addr + ext.mp_crowd_pressure, 4)
        && mbi.is_readable(p_addr + ext.mp_last_t3_roll_tick, 8)
        && mbi.is_readable(p_addr + ext.mp_opps_radius, 1)
        && mbi.is_writable(p_addr + MP_FLAIR_SIGNED_OFFSET, 1)
        && mbi.is_writable(p_addr + ext.mp_ppm, 8)
        && mbi.is_writable(p_addr + ext.mp_flair_rolled, 4)
        && mbi.is_writable(p_addr + ext.mp_drib_rolled, 8)
        && mbi.is_writable(p_addr + ext.mp_salt, 4)
}

pub(super) struct HeroCandBatch {
    pub active_uid_counts: BTreeMap<u32, usize>,
    pub listed: bool,
    pub cands: [HeroCandidate; MAX_HERO_FAST],
    pub cand_ptrs: [usize; MAX_HERO_FAST],
    pub cand_len: usize,
    pub all_rw_ok: bool,
    pub overflow: bool,
}

impl HeroCandBatch {
    pub(super) fn is_duplicate(&self, uid: u32) -> bool {
        self.active_uid_counts.get(&uid).is_some_and(|&n| n > 1)
    }
}

/// CommentaryOnly still respects Hero precedence when pressing owns all Hero mutations.
/// Use the slow scan's eligibility checks, never its store, cache publication or telemetry.
pub(crate) unsafe fn collect_readonly_hero_exclusions(
    match_ptr: *mut u8,
    cfg: &HeroConfig,
) -> HandledHeroes {
    let mut handled = HandledHeroes::new();
    if cfg.mode != HeroMode::On || cfg.players.is_empty() || !ptr_plausible(match_ptr) {
        return handled;
    }
    let Some(ext) = crate::match_cache::layout::active_extended_offsets() else {
        return handled;
    };
    let mut mbi = MbiCache::new();
    let Some(header) = (unsafe { super::read_match_header(match_ptr, &mut mbi) }) else {
        return handled;
    };
    if header.finished || header.match_seed == super::SHADOW_SIM_MATCH_SEED {
        return handled;
    }
    let teams = unsafe { Teams::from_validated_ptrs(header.validated_teams(&mut mbi)) };
    let (players, len, _) = unsafe { teams.scan(&mut mbi, ext) };
    let scanned = &players[..len];
    let batch = unsafe { collect_hero_candidates(scanned, cfg, false, &mut mbi, ext) };
    // UID counts cover both teams, even when the fast candidate array overflows.
    for sp in scanned {
        if !sp.is_active() || batch.is_duplicate(sp.uid) {
            continue;
        }
        let Some(spec) = cfg.resolve_player(sp.uid) else {
            continue;
        };
        let addr = sp.player_ptr as usize;
        if check_hero_player_rw(&mut mbi, addr, ext)
            && (spec.allow_gk || unsafe { *sp.player_ptr.add(MP_GK_POS_OFFSET) } < 15)
        {
            handled.push(addr);
        }
    }
    handled
}

pub(super) unsafe fn collect_hero_candidates(
    scanned: &[ScannedPlayer],
    hero_cfg: &HeroConfig,
    restore_only: bool,
    mbi: &mut MbiCache,
    ext: ExtendedOffsets,
) -> HeroCandBatch {
    let mut out = HeroCandBatch {
        active_uid_counts: BTreeMap::new(),
        listed: false,
        cands: [HeroCandidate::default(); MAX_HERO_FAST],
        cand_ptrs: [0; MAX_HERO_FAST],
        cand_len: 0,
        all_rw_ok: true,
        overflow: false,
    };
    if restore_only || !hero_cfg.mode.is_active() {
        return out;
    }
    for sp in scanned {
        if hero_cfg.find_player(sp.uid).is_none() {
            continue;
        }
        out.listed = true;
        if sp.is_active() {
            *out.active_uid_counts.entry(sp.uid).or_insert(0) += 1;
        }
        let p_addr = sp.player_ptr as usize;
        if !check_hero_player_rw(mbi, p_addr, ext) {
            out.all_rw_ok = false;
            continue;
        }
        if out.cand_len >= MAX_HERO_FAST {
            out.overflow = true;
            continue;
        }
        let mut pos_block = [0u8; MP_POS_BLOCK_LEN];
        unsafe {
            std::ptr::copy_nonoverlapping(
                sp.player_ptr.add(MP_GK_POS_OFFSET),
                pos_block.as_mut_ptr(),
                MP_POS_BLOCK_LEN,
            );
        }
        out.cands[out.cand_len] = HeroCandidate {
            team_idx: sp.team_idx as u8,
            slot_idx: sp.slot_idx as u8,
            player_ptr: p_addr,
            uid: sp.uid,
            is_gk: pos_block[0] >= 15,
            natural_attacker: is_natural_attacker(&pos_block),
        };
        out.cand_ptrs[out.cand_len] = p_addr;
        out.cand_len += 1;
    }
    out
}
