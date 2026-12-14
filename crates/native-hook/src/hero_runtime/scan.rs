use std::collections::BTreeMap;

use fm27_tuner_core::HeroConfig;

use crate::hero_runtime::state::is_natural_attacker;
use crate::match_cache::layout::{
    MATCH_AWAY_TEAM_OFFSET, MATCH_HOME_TEAM_OFFSET, MP_BALL_CARRIER_OFFSET, MP_CA_OFFSET,
    MP_CROWD_PRESSURE_OFFSET, MP_DRIB_ROLLED_OFFSET, MP_FLAIR_ROLLED_OFFSET,
    MP_FLAIR_SIGNED_OFFSET, MP_GK_POS_OFFSET, MP_LAST_T3_ROLL_TICK_OFFSET, MP_OPPS_RADIUS_OFFSET,
    MP_POS_BLOCK_LEN, MP_PPM_OFFSET, MP_SALT_OFFSET, MP_STATUS_OFFSET, TEAM_COUNT_OFFSET,
    TEAM_MAX_SLOTS, TEAM_PLAYERS_OFFSET,
};
pub use crate::match_cache::layout::{MP_UID_OFFSET, TEAM_GOALS_OFFSET};
use crate::match_cache::{
    HeroCandidate, MAX_HERO_FAST, MAX_MATCH_SLOTS, MatchHeader, MbiCache, ptr_plausible,
};

#[derive(Clone, Copy)]
pub(super) struct ScannedPlayer {
    pub team_idx: usize,
    pub slot_idx: usize,
    pub player_ptr: *mut u8,
    pub uid: u32,
    pub status: u8,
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
    pub(super) unsafe fn read(match_ptr: *mut u8, mbi: &mut MbiCache) -> Self {
        Self(
            [MATCH_HOME_TEAM_OFFSET, MATCH_AWAY_TEAM_OFFSET].map(|offset| {
                let ptr = unsafe { match_ptr.add(offset).cast::<*mut u8>().read_unaligned() };
                if !ptr_plausible(ptr) || !mbi.is_readable(ptr as usize + TEAM_COUNT_OFFSET, 1) {
                    return None;
                }
                let count = unsafe { ptr.add(TEAM_COUNT_OFFSET).cast::<i8>().read() };
                Some(Team { ptr, count })
            }),
        )
    }

    pub(super) unsafe fn scan(
        self,
        mbi: &mut MbiCache,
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
                    || !mbi.is_readable(player_ptr as usize + MP_STATUS_OFFSET, 1)
                {
                    continue;
                }
                let uid = unsafe { player_ptr.add(MP_UID_OFFSET).cast::<u32>().read_unaligned() };
                if uid == 0 || uid == u32::MAX {
                    continue;
                }
                let status = unsafe { *player_ptr.add(MP_STATUS_OFFSET) };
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

pub(super) fn check_hero_player_rw(mbi: &mut MbiCache, p_addr: usize) -> bool {
    mbi.is_readable(p_addr + MP_GK_POS_OFFSET, crate::hook::ATTR_BLOCK_LEN)
        && mbi.is_readable(p_addr + MP_CA_OFFSET, 2)
        && mbi.is_readable(p_addr + MP_BALL_CARRIER_OFFSET, std::mem::size_of::<usize>())
        && mbi.is_readable(p_addr + MP_CROWD_PRESSURE_OFFSET, 4)
        && mbi.is_readable(p_addr + MP_LAST_T3_ROLL_TICK_OFFSET, 8)
        && mbi.is_readable(p_addr + MP_OPPS_RADIUS_OFFSET, 1)
        && mbi.is_writable(p_addr + MP_FLAIR_SIGNED_OFFSET, 1)
        && mbi.is_writable(p_addr + MP_PPM_OFFSET, 8)
        && mbi.is_writable(p_addr + MP_FLAIR_ROLLED_OFFSET, 4)
        && mbi.is_writable(p_addr + MP_DRIB_ROLLED_OFFSET, 8)
        && mbi.is_writable(p_addr + MP_SALT_OFFSET, 4)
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

pub(super) unsafe fn collect_hero_candidates(
    scanned: &[ScannedPlayer],
    hero_cfg: &HeroConfig,
    restore_only: bool,
    mbi: &mut MbiCache,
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
        if matches!(sp.status, 1 | 4 | 7) {
            *out.active_uid_counts.entry(sp.uid).or_insert(0) += 1;
        }
        let p_addr = sp.player_ptr as usize;
        if !check_hero_player_rw(mbi, p_addr) {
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
