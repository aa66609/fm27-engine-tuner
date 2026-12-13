use std::cell::RefCell;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

use fm27_tuner_core::HeroConfig;

use crate::flair_boost::match_layout::{
    MATCH_AWAY_TEAM_OFFSET, MATCH_HOME_TEAM_OFFSET, MP_STATUS_OFFSET, TEAM_COUNT_OFFSET,
    TEAM_MAX_SLOTS, TEAM_PLAYERS_OFFSET,
};

pub const TEAM_GOALS_OFFSET: usize = 0x732;
pub const MP_UID_OFFSET: usize = 0x50;

static SNAPSHOT_GENERATION: AtomicU64 = AtomicU64::new(0);

pub(super) fn snapshot_created() {
    SNAPSHOT_GENERATION.fetch_add(1, Ordering::Release);
}

#[inline]
pub(super) fn ptr_plausible(p: *const u8) -> bool {
    !p.is_null() && (p as usize) >= 0x10000
}

#[inline]
pub(super) fn range_readable(addr: usize, len: usize) -> bool {
    #[cfg(windows)]
    {
        crate::win32::is_range_readable(addr, len)
    }
    #[cfg(not(windows))]
    {
        addr >= 0x10000 && len > 0
    }
}

pub(super) struct ScannedPlayer {
    pub team_idx: usize,
    pub player_ptr: *mut u8,
    pub uid: u32,
    pub status: u8,
}

#[derive(Clone, Copy, PartialEq, Eq)]
struct Team {
    ptr: *mut u8,
    count: i8,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) struct Teams([Option<Team>; 2]);

impl Teams {
    pub(super) unsafe fn read(match_ptr: *mut u8) -> Self {
        Self(
            [MATCH_HOME_TEAM_OFFSET, MATCH_AWAY_TEAM_OFFSET].map(|offset| {
                let ptr = unsafe { match_ptr.add(offset).cast::<*mut u8>().read_unaligned() };
                if !ptr_plausible(ptr) || !range_readable(ptr as usize + TEAM_COUNT_OFFSET, 1) {
                    return None;
                }
                let count = unsafe { ptr.add(TEAM_COUNT_OFFSET).cast::<i8>().read() };
                Some(Team { ptr, count })
            }),
        )
    }

    pub(super) unsafe fn scan(self) -> (Vec<ScannedPlayer>, [i8; 2]) {
        let mut goals = [0; 2];
        let mut players = Vec::with_capacity(2 * TEAM_MAX_SLOTS);
        for (team_idx, team) in self.0.into_iter().enumerate() {
            let Some(Team { ptr, count }) = team else {
                continue;
            };
            if !range_readable(ptr as usize + TEAM_GOALS_OFFSET, 1) {
                continue;
            }
            goals[team_idx] = unsafe { ptr.add(TEAM_GOALS_OFFSET).cast::<i8>().read() };
            let count = count.clamp(0, TEAM_MAX_SLOTS as i8) as usize;
            if count == 0
                || !range_readable(
                    ptr as usize + TEAM_PLAYERS_OFFSET,
                    count * size_of::<usize>(),
                )
            {
                continue;
            }
            let slots = unsafe { ptr.add(TEAM_PLAYERS_OFFSET).cast::<*mut u8>() };
            for slot in 0..count {
                let player_ptr = unsafe { slots.add(slot).read_unaligned() };
                if !ptr_plausible(player_ptr)
                    || !range_readable(player_ptr as usize + MP_UID_OFFSET, 4)
                    || !range_readable(player_ptr as usize + MP_STATUS_OFFSET, 1)
                {
                    continue;
                }
                let uid = unsafe { player_ptr.add(MP_UID_OFFSET).cast::<u32>().read_unaligned() };
                if uid == 0 || uid == u32::MAX {
                    continue;
                }
                let status = unsafe { *player_ptr.add(MP_STATUS_OFFSET) };
                players.push(ScannedPlayer {
                    team_idx,
                    player_ptr,
                    uid,
                    status,
                });
            }
        }
        (players, goals)
    }

    fn complete(self, scanned: usize) -> bool {
        let [Some(home), Some(away)] = self.0 else {
            return false;
        };
        home.count > 0 && away.count > 0 && scanned == home.count as usize + away.count as usize
    }
}

#[derive(PartialEq, Eq)]
struct ScanKey {
    match_key: (usize, u32),
    tick: i32,
    teams: Teams,
    generation: u64,
}

thread_local! {
    static LAST_MISS: RefCell<Option<(ScanKey, Arc<HeroConfig>)>> = const { RefCell::new(None) };
}

pub(super) struct Lookup<'a> {
    key: ScanKey,
    config: &'a Arc<HeroConfig>,
}

impl<'a> Lookup<'a> {
    pub(super) unsafe fn new(
        match_key: (usize, u32),
        tick: i32,
        config: &'a Arc<HeroConfig>,
    ) -> Self {
        let teams = unsafe { Teams::read(match_key.0 as *mut u8) };
        let generation = SNAPSHOT_GENERATION.load(Ordering::Acquire);
        Self {
            key: ScanKey {
                match_key,
                tick,
                teams,
                generation,
            },
            config,
        }
    }

    pub(super) fn matches(&self) -> bool {
        LAST_MISS.with_borrow_mut(|last| {
            let hit = last
                .as_ref()
                .is_some_and(|(key, cfg)| *key == self.key && Arc::ptr_eq(cfg, self.config));
            if !hit {
                *last = None;
            }
            hit
        })
    }

    pub(super) fn teams(&self) -> Teams {
        self.key.teams
    }

    pub(super) fn remember(self, scanned: usize) {
        if self.key.teams.complete(scanned) {
            LAST_MISS.set(Some((self.key, Arc::clone(self.config))));
        }
    }
}
