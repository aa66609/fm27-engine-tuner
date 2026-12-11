//! Minimal Win32 `kernel32.dll` FFI declarations (zero external crate dependencies).

use std::ffi::c_void;

pub const MEM_COMMIT: u32 = 0x1000;

pub const PAGE_NOACCESS: u32 = 0x01;
pub const PAGE_READONLY: u32 = 0x02;
pub const PAGE_READWRITE: u32 = 0x04;
pub const PAGE_WRITECOPY: u32 = 0x08;
pub const PAGE_EXECUTE: u32 = 0x10;
pub const PAGE_EXECUTE_READ: u32 = 0x20;
pub const PAGE_EXECUTE_READWRITE: u32 = 0x40;
pub const PAGE_EXECUTE_WRITECOPY: u32 = 0x80;
pub const PAGE_GUARD: u32 = 0x100;

/// Win64 `MEMORY_BASIC_INFORMATION` (48 bytes on x86_64).
#[repr(C)]
#[derive(Clone, Copy)]
pub struct MemoryBasicInformation {
    pub base_address: *mut c_void,
    pub allocation_base: *mut c_void,
    pub allocation_protect: u32,
    pub partition_id: u16,
    pub _pad1: u16,
    pub region_size: usize,
    pub state: u32,
    pub protect: u32,
    pub mem_type: u32,
    pub _pad2: u32,
}

impl Default for MemoryBasicInformation {
    fn default() -> Self {
        Self {
            base_address: std::ptr::null_mut(),
            allocation_base: std::ptr::null_mut(),
            allocation_protect: 0,
            partition_id: 0,
            _pad1: 0,
            region_size: 0,
            state: 0,
            protect: 0,
            mem_type: 0,
            _pad2: 0,
        }
    }
}

#[cfg(target_arch = "x86_64")]
const _: () = assert!(std::mem::size_of::<MemoryBasicInformation>() == 48);

#[cfg(windows)]
#[link(name = "kernel32")]
unsafe extern "system" {
    pub fn GetModuleHandleW(lp_module_name: *const u16) -> *mut c_void;
    pub fn VirtualQuery(
        lp_address: *const c_void,
        lp_buffer: *mut MemoryBasicInformation,
        dw_length: usize,
    ) -> usize;
    pub fn VirtualProtect(
        lp_address: *mut c_void,
        dw_size: usize,
        fl_new_protect: u32,
        lpfl_old_protect: *mut u32,
    ) -> i32;
}

/// Returns `true` if a Win32 memory protection value permits safe reading without triggering
/// access violations or guard-page faults.
#[inline]
pub fn is_readable_protect(protect: u32) -> bool {
    if protect == 0 || (protect & PAGE_GUARD) != 0 || (protect & PAGE_NOACCESS) != 0 {
        return false;
    }
    let base = protect & 0xFF;
    matches!(
        base,
        PAGE_READONLY
            | PAGE_READWRITE
            | PAGE_WRITECOPY
            | PAGE_EXECUTE_READ
            | PAGE_EXECUTE_READWRITE
            | PAGE_EXECUTE_WRITECOPY
    )
}

/// Returns `true` if a Win32 memory protection value permits safe writing without triggering
/// access violations or guard-page faults.
#[inline]
pub fn is_writable_protect(protect: u32) -> bool {
    if protect == 0 || (protect & PAGE_GUARD) != 0 || (protect & PAGE_NOACCESS) != 0 {
        return false;
    }
    let base = protect & 0xFF;
    matches!(
        base,
        PAGE_READWRITE | PAGE_WRITECOPY | PAGE_EXECUTE_READWRITE | PAGE_EXECUTE_WRITECOPY
    )
}

/// Returns `true` if a Win32 memory protection value marks executable memory.
#[inline]
pub fn is_executable_protect(protect: u32) -> bool {
    if protect == 0 || (protect & PAGE_GUARD) != 0 || (protect & PAGE_NOACCESS) != 0 {
        return false;
    }
    let base = protect & 0xFF;
    matches!(
        base,
        PAGE_EXECUTE | PAGE_EXECUTE_READ | PAGE_EXECUTE_READWRITE | PAGE_EXECUTE_WRITECOPY
    )
}

/// Verifies via `VirtualQuery` that every virtual memory region covering `[start, start + len)`
/// is `MEM_COMMIT` and readable (no `PAGE_GUARD` / `PAGE_NOACCESS`).
#[cfg(windows)]
pub fn is_range_readable(start: usize, len: usize) -> bool {
    if start == 0 || len == 0 {
        return false;
    }
    let Some(end) = start.checked_add(len) else {
        return false;
    };
    let mut cursor = start;
    while cursor < end {
        let mut mbi = MemoryBasicInformation::default();
        let ret = unsafe {
            VirtualQuery(
                cursor as *const c_void,
                &mut mbi,
                std::mem::size_of::<MemoryBasicInformation>(),
            )
        };
        if ret == 0 || mbi.region_size == 0 {
            return false;
        }
        if mbi.state != MEM_COMMIT || !is_readable_protect(mbi.protect) {
            return false;
        }
        let region_base = mbi.base_address as usize;
        let Some(region_end) = region_base.checked_add(mbi.region_size) else {
            return false;
        };
        if region_end <= cursor {
            return false;
        }
        cursor = region_end;
    }
    true
}

/// Verifies via `VirtualQuery` that every virtual memory region covering `[start, start + len)`
/// is `MEM_COMMIT` and writable (no `PAGE_READONLY` / `PAGE_GUARD` / `PAGE_NOACCESS`).
#[cfg(windows)]
pub fn is_range_writable(start: usize, len: usize) -> bool {
    if start == 0 || len == 0 {
        return false;
    }
    let Some(end) = start.checked_add(len) else {
        return false;
    };
    let mut cursor = start;
    while cursor < end {
        let mut mbi = MemoryBasicInformation::default();
        let ret = unsafe {
            VirtualQuery(
                cursor as *const c_void,
                &mut mbi,
                std::mem::size_of::<MemoryBasicInformation>(),
            )
        };
        if ret == 0 || mbi.region_size == 0 {
            return false;
        }
        if mbi.state != MEM_COMMIT || !is_writable_protect(mbi.protect) {
            return false;
        }
        let region_base = mbi.base_address as usize;
        let Some(region_end) = region_base.checked_add(mbi.region_size) else {
            return false;
        };
        if region_end <= cursor {
            return false;
        }
        cursor = region_end;
    }
    true
}

/// Walks `[start, start + len)` via `VirtualQuery` and returns all committed, readable
/// contiguous `(base_addr, byte_len)` subranges clamped to `[start, start + len)`.
#[cfg(windows)]
pub fn collect_readable_subranges(start: usize, len: usize) -> Vec<(usize, usize)> {
    let mut out = Vec::new();
    if start == 0 || len == 0 {
        return out;
    }
    let Some(end) = start.checked_add(len) else {
        return out;
    };

    let mut cursor = start;
    while cursor < end {
        let mut mbi = MemoryBasicInformation::default();
        let ret = unsafe {
            VirtualQuery(
                cursor as *const c_void,
                &mut mbi,
                std::mem::size_of::<MemoryBasicInformation>(),
            )
        };
        if ret == 0 || mbi.region_size == 0 {
            break;
        }
        let region_base = mbi.base_address as usize;
        let Some(region_end) = region_base.checked_add(mbi.region_size) else {
            break;
        };
        if region_end <= cursor {
            break;
        }
        let clamped_end = region_end.min(end);
        if mbi.state == MEM_COMMIT && is_readable_protect(mbi.protect) {
            // Merge adjacent readable subranges so byte-pattern scans never miss across
            // region boundaries.
            if let Some(last) = out.last_mut() {
                let (prev_start, prev_len): &mut (usize, usize) = last;
                if *prev_start + *prev_len == cursor {
                    *prev_len += clamped_end - cursor;
                } else {
                    out.push((cursor, clamped_end - cursor));
                }
            } else {
                out.push((cursor, clamped_end - cursor));
            }
        }
        cursor = clamped_end;
    }
    out
}

/// Checks via `VirtualQuery` whether `addr` points into committed executable memory.
#[cfg(windows)]
pub fn is_address_executable(addr: usize) -> bool {
    if addr == 0 {
        return false;
    }
    let mut mbi = MemoryBasicInformation::default();
    let ret = unsafe {
        VirtualQuery(
            addr as *const c_void,
            &mut mbi,
            std::mem::size_of::<MemoryBasicInformation>(),
        )
    };
    ret != 0 && mbi.state == MEM_COMMIT && is_executable_protect(mbi.protect)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn writable_protect_allows_rw_and_rejects_ro_guard_noaccess() {
        assert!(is_writable_protect(PAGE_READWRITE));
        assert!(is_writable_protect(PAGE_WRITECOPY));
        assert!(is_writable_protect(PAGE_EXECUTE_READWRITE));
        assert!(is_writable_protect(PAGE_EXECUTE_WRITECOPY));
        assert!(!is_writable_protect(PAGE_READONLY));
        assert!(!is_writable_protect(PAGE_EXECUTE_READ));
        assert!(!is_writable_protect(PAGE_NOACCESS));
        assert!(!is_writable_protect(PAGE_READWRITE | PAGE_GUARD));
        assert!(!is_writable_protect(0));
    }

    #[cfg(windows)]
    #[test]
    fn is_range_writable_accepts_heap_and_rejects_null_and_readonly_code() {
        let buf = vec![0u8; 64];
        assert!(is_range_writable(buf.as_ptr() as usize, buf.len()));
        assert!(!is_range_writable(0, 8));
        assert!(!is_range_writable(buf.as_ptr() as usize, 0));
        // Function pointer in `.text` is executable/readable, not writable.
        let fn_addr = is_writable_protect as *const () as usize;
        assert!(!is_range_writable(fn_addr, 4));
    }
}
