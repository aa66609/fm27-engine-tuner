use crate::flair_boost::match_layout::{
    MP_FLAIR_SIGNED_OFFSET, MP_LAST_REFRESH_TICK_OFFSET, MP_LAST_T3_ROLL_TICK_OFFSET,
    MP_PPM_OFFSET,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RefreshTicks {
    pub t3_roll: i32,
    pub t2_refresh: i32,
}

impl RefreshTicks {
    pub const fn same(tick: i32) -> Self {
        Self {
            t3_roll: tick,
            t2_refresh: tick,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct HeroSnapshot {
    pub uid: u32,
    pub orig_raw_flair: i8,
    pub last_raw_flair: Option<i8>,
    pub owned_ppm: u64,
    pub orig_flair_rolled: i32,
    pub orig_drib_rolled: i32,
    pub orig_ft_rolled: i32,
    pub orig_salt: i32,
    pub last_t3_roll_tick: i32,
    pub last_refresh_tick: i32,
    pub salt_modified: bool,
}

impl HeroSnapshot {
    pub(super) fn apply_raw(&mut self, current: i8, floor: i8) -> i8 {
        if floor > 0 && floor > self.orig_raw_flair {
            if current != floor {
                self.last_raw_flair = Some(floor);
            }
            floor
        } else {
            let next = self.raw_restore(current).unwrap_or(current);
            self.last_raw_flair = None;
            next
        }
    }

    fn raw_restore(&self, current: i8) -> Option<i8> {
        (self.last_raw_flair == Some(current)).then_some(self.orig_raw_flair)
    }

    pub(super) fn apply_ppm(&mut self, current: u64, desired: u64) -> u64 {
        let base = current & !self.owned_ppm;
        let next = base | desired;
        self.owned_ppm = next & !base;
        next
    }

    pub(super) fn ppm_restore(&self, current: u64) -> Option<u64> {
        let next = current & !self.owned_ppm;
        (next != current).then_some(next)
    }

    pub(super) unsafe fn restore_raw_and_ppm(&self, player: *mut u8) {
        unsafe {
            let raw = player.add(MP_FLAIR_SIGNED_OFFSET).cast::<i8>();
            if let Some(next) = self.raw_restore(raw.read()) {
                raw.write(next);
            }
            let ppm = player.add(MP_PPM_OFFSET).cast::<u64>();
            if let Some(next) = self.ppm_restore(ppm.read_unaligned()) {
                ppm.write_unaligned(next);
            }
        }
    }
}

pub(super) unsafe fn read_refresh_ticks(player: *const u8) -> RefreshTicks {
    unsafe {
        RefreshTicks {
            t3_roll: std::ptr::read_unaligned(
                player.add(MP_LAST_T3_ROLL_TICK_OFFSET) as *const i32,
            ),
            t2_refresh: std::ptr::read_unaligned(
                player.add(MP_LAST_REFRESH_TICK_OFFSET) as *const i32,
            ),
        }
    }
}

pub(super) fn sync_refresh(
    snap: &mut HeroSnapshot,
    ticks: RefreshTicks,
    rolls: (i32, i32, i32, i32),
    pending_tick: i32,
) {
    let t3_changed = snap.last_t3_roll_tick != ticks.t3_roll;
    let t2_changed = ticks.t2_refresh != pending_tick && snap.last_refresh_tick != ticks.t2_refresh;
    if t3_changed || t2_changed {
        (
            snap.orig_flair_rolled,
            snap.orig_drib_rolled,
            snap.orig_ft_rolled,
            snap.orig_salt,
        ) = rolls;
        snap.last_t3_roll_tick = ticks.t3_roll;
        if ticks.t2_refresh != pending_tick {
            snap.last_refresh_tick = ticks.t2_refresh;
        }
        snap.salt_modified = false;
    }
}

pub(super) fn should_restore_tier3(
    snap: &HeroSnapshot,
    ticks: RefreshTicks,
    pending_tick: i32,
) -> bool {
    ticks.t3_roll == snap.last_t3_roll_tick
        && (ticks.t2_refresh == snap.last_refresh_tick || ticks.t2_refresh == pending_tick)
}
