use crate::flair_boost::plan_b::{MP_FLAIR_SIGNED_OFFSET, MP_PPM_OFFSET};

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
