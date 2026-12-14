use std::cell::Cell;

#[cfg(windows)]
use crate::win32;
use super::layout::{PRESSING_MANAGER_MATCH_PTR_OFFSET, TEAM_MAX_SLOTS};

pub const MAX_MATCH_SLOTS: usize = 2 * TEAM_MAX_SLOTS;

#[inline]
pub fn ptr_plausible(p: *const u8) -> bool {
    !p.is_null() && (p as usize) >= 0x10000
}

#[derive(Clone, Copy)]
pub struct HandledHeroes {
    ptrs: [usize; MAX_MATCH_SLOTS],
    len: usize,
}

impl Default for HandledHeroes {
    fn default() -> Self {
        Self::new()
    }
}

impl HandledHeroes {
    #[inline]
    pub const fn new() -> Self {
        Self {
            ptrs: [0; MAX_MATCH_SLOTS],
            len: 0,
        }
    }

    #[inline]
    pub fn push(&mut self, addr: usize) {
        if self.len < MAX_MATCH_SLOTS {
            self.ptrs[self.len] = addr;
            self.len += 1;
        }
    }

    #[inline]
    pub fn as_slice(&self) -> &[usize] {
        &self.ptrs[..self.len]
    }

    #[inline]
    pub fn to_vec(&self) -> Vec<usize> {
        self.as_slice().to_vec()
    }
}

#[cfg(any(windows, test))]
#[derive(Clone, Copy, Default)]
pub(crate) struct MbiRegion {
    pub(crate) base: usize,
    pub(crate) end: usize,
    pub(crate) writable: bool,
}

pub struct MbiCache {
    #[cfg(any(windows, test))]
    entries: [MbiRegion; 8],
    #[cfg(any(windows, test))]
    len: u8,
    #[cfg(any(windows, test))]
    next: u8,
}

impl Default for MbiCache {
    fn default() -> Self {
        Self::new()
    }
}

impl MbiCache {
    #[inline]
    pub const fn new() -> Self {
        Self {
            #[cfg(any(windows, test))]
            entries: [MbiRegion {
                base: 0,
                end: 0,
                writable: false,
            }; 8],
            #[cfg(any(windows, test))]
            len: 0,
            #[cfg(any(windows, test))]
            next: 0,
        }
    }

    #[inline]
    pub fn is_readable(&mut self, start: usize, len: usize) -> bool {
        self.check_range(start, len, false)
    }

    #[inline]
    pub fn is_writable(&mut self, start: usize, len: usize) -> bool {
        self.check_range(start, len, true)
    }

    #[cfg(not(windows))]
    #[inline]
    fn check_range(&mut self, start: usize, len: usize, _need_write: bool) -> bool {
        start >= 0x10000 && len > 0 && start.checked_add(len).is_some()
    }

    #[cfg(windows)]
    fn check_range(&mut self, start: usize, len: usize, need_write: bool) -> bool {
        if start < 0x10000 || len == 0 {
            return false;
        }
        let Some(end) = start.checked_add(len) else {
            return false;
        };
        let mut cursor = start;
        while cursor < end {
            if let Some(hit_end) = self.find_cached(cursor, need_write) {
                cursor = hit_end;
                continue;
            }
            let mut mbi = win32::MemoryBasicInformation::default();
            let ret = unsafe {
                win32::VirtualQuery(
                    cursor as *const std::ffi::c_void,
                    &mut mbi,
                    std::mem::size_of::<win32::MemoryBasicInformation>(),
                )
            };
            if ret == 0 || mbi.region_size == 0 || mbi.state != win32::MEM_COMMIT {
                return false;
            }
            let writable = win32::is_writable_protect(mbi.protect);
            let readable = writable || win32::is_readable_protect(mbi.protect);
            if !readable || (need_write && !writable) {
                return false;
            }
            let region_base = mbi.base_address as usize;
            let Some(region_end) = region_base.checked_add(mbi.region_size) else {
                return false;
            };
            if region_end <= cursor {
                return false;
            }
            self.record(MbiRegion {
                base: region_base,
                end: region_end,
                writable,
            });
            cursor = region_end;
        }
        true
    }

    #[cfg(any(windows, test))]
    #[inline]
    pub(crate) fn find_cached(&self, addr: usize, need_write: bool) -> Option<usize> {
        let count = self.len as usize;
        for i in 0..count {
            let r = self.entries[i];
            if addr >= r.base && addr < r.end {
                if need_write && !r.writable {
                    return None;
                }
                return Some(r.end);
            }
        }
        None
    }

    /// Records a freshly queried memory region, evicting/replacing every existing cached entry
    /// overlapping `[region.base, region.end)` so split sub-regions are never shadowed by stale
    /// super-regions.
    #[cfg(any(windows, test))]
    #[inline]
    pub(crate) fn record(&mut self, region: MbiRegion) {
        let mut count = self.len as usize;
        let mut i = 0;
        let mut replaced = false;
        while i < count {
            let e = self.entries[i];
            if e.base < region.end && region.base < e.end {
                if !replaced {
                    self.entries[i] = region;
                    replaced = true;
                    i += 1;
                } else {
                    count -= 1;
                    self.entries[i] = self.entries[count];
                }
            } else {
                i += 1;
            }
        }
        self.len = count as u8;
        if replaced {
            return;
        }
        if count < self.entries.len() {
            self.entries[count] = region;
            self.len = (count + 1) as u8;
        } else {
            let idx = (self.next as usize) % self.entries.len();
            self.entries[idx] = region;
            self.next = self.next.wrapping_add(1);
        }
    }

    #[cfg(test)]
    pub(crate) fn cached_len(&self) -> usize {
        self.len as usize
    }
}

thread_local! {
    static LAST_PRESSING_THIS: Cell<usize> = const { Cell::new(0) };
}

#[inline]
pub fn clear_pressing_this_cache() {
    LAST_PRESSING_THIS.set(0);
}

#[inline]
pub unsafe fn read_pressing_match_ptr(this_ptr: *mut u8) -> *mut u8 {
    if !ptr_plausible(this_ptr) {
        return std::ptr::null_mut();
    }
    let addr = this_ptr as usize;
    let slot = unsafe { this_ptr.add(PRESSING_MANAGER_MATCH_PTR_OFFSET) };
    let cached = LAST_PRESSING_THIS.get() == addr;
    #[cfg(windows)]
    if !cached && !win32::is_range_readable(slot as usize, std::mem::size_of::<usize>()) {
        return std::ptr::null_mut();
    }
    let match_ptr = unsafe { std::ptr::read_unaligned(slot as *const usize) as *mut u8 };
    if !cached && ptr_plausible(match_ptr) {
        LAST_PRESSING_THIS.set(addr);
    }
    match_ptr
}
