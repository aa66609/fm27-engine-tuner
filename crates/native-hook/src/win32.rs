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

/// Do not increment the module reference count (`GetModuleHandleExW` — prevents `FreeLibrary` leaks).
pub const GET_MODULE_HANDLE_EX_FLAG_UNCHANGED_REFCOUNT: u32 = 0x0000_0002;
/// Interpret `lp_module_name` as a code/data address inside the target module (`GetModuleHandleExW`).
pub const GET_MODULE_HANDLE_EX_FLAG_FROM_ADDRESS: u32 = 0x0000_0004;

/// Filename of the known conflicting third-party native FM27 levers hook DLL.
pub const CONFLICTING_NATIVE_DLL_NAME: &str = "realfootball_native.dll";

/// NUL-terminated UTF-16LE name of [`CONFLICTING_NATIVE_DLL_NAME`] for `GetModuleHandleW`.
pub const CONFLICTING_NATIVE_DLL_W: &[u16] = &[
    b'r' as u16,
    b'e' as u16,
    b'a' as u16,
    b'l' as u16,
    b'f' as u16,
    b'o' as u16,
    b'o' as u16,
    b't' as u16,
    b'b' as u16,
    b'a' as u16,
    b'l' as u16,
    b'l' as u16,
    b'_' as u16,
    b'n' as u16,
    b'a' as u16,
    b't' as u16,
    b'i' as u16,
    b'v' as u16,
    b'e' as u16,
    b'.' as u16,
    b'd' as u16,
    b'l' as u16,
    b'l' as u16,
    0,
];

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
    pub fn GetModuleHandleExW(
        dw_flags: u32,
        lp_module_name: *const u16,
        ph_module: *mut *mut c_void,
    ) -> i32;
    pub fn GetModuleFileNameW(
        h_module: *mut c_void,
        lp_filename: *mut u16,
        n_size: u32,
    ) -> u32;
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

/// Returns `true` if the NUL-terminated UTF-16 module name is currently loaded in this process.
///
/// Safe on non-Windows targets (always returns `false`) and rejects non-NUL-terminated slices.
pub fn is_module_loaded(wide_nul: &[u16]) -> bool {
    if wide_nul.is_empty() || *wide_nul.last().unwrap_or(&1) != 0 {
        return false;
    }
    #[cfg(windows)]
    {
        !unsafe { GetModuleHandleW(wide_nul.as_ptr()) }.is_null()
    }
    #[cfg(not(windows))]
    {
        false
    }
}

/// Resolves the full file path of the PE module owning `addr` without incrementing its refcount
/// (`GET_MODULE_HANDLE_EX_FLAG_UNCHANGED_REFCOUNT | GET_MODULE_HANDLE_EX_FLAG_FROM_ADDRESS = 0x6`).
///
/// Uses a fixed 512-`u16` stack buffer and returns `None` on non-Windows targets or when `addr`
/// does not belong to any loaded module.
pub fn module_path_for_address(addr: usize) -> Option<String> {
    if addr == 0 {
        return None;
    }
    #[cfg(windows)]
    {
        let mut hmod: *mut c_void = std::ptr::null_mut();
        let flags =
            GET_MODULE_HANDLE_EX_FLAG_UNCHANGED_REFCOUNT | GET_MODULE_HANDLE_EX_FLAG_FROM_ADDRESS;
        let ok = unsafe { GetModuleHandleExW(flags, addr as *const u16, &mut hmod) };
        if ok == 0 || hmod.is_null() {
            return None;
        }
        let mut buf = [0u16; 512];
        let len = unsafe { GetModuleFileNameW(hmod, buf.as_mut_ptr(), buf.len() as u32) } as usize;
        if len == 0 {
            return None;
        }
        let capped = len.min(buf.len());
        let decoded = String::from_utf16_lossy(&buf[..capped]);
        let trimmed = decoded.trim_end_matches('\0');
        if trimmed.is_empty() {
            None
        } else {
            Some(trimmed.to_string())
        }
    }
    #[cfg(not(windows))]
    {
        let _ = addr;
        None
    }
}

/// Extracts the trailing filename from either Windows (`\`) or POSIX (`/`) module paths.
pub fn extract_module_filename(path: &str) -> &str {
    let trimmed = path.trim().trim_end_matches(['\\', '/']);
    trimmed.rsplit(['\\', '/']).next().unwrap_or(trimmed)
}

/// Formats an external module owner diagnostic including the resolved path (when available) and
/// raw target address.
pub fn format_external_module(addr: usize, path: Option<&str>) -> String {
    match path.map(str::trim).filter(|p| !p.is_empty()) {
        Some(p) => format!("{p} ({addr:#x})"),
        None => format!("unknown external module ({addr:#x})"),
    }
}

#[cfg(windows)]
pub fn is_conflicting_module_loaded() -> bool {
    is_module_loaded(CONFLICTING_NATIVE_DLL_W)
}

/// Matches the exact Windows or macOS native module basename, ignoring ASCII case.
pub fn is_conflicting_module_path(path: &str) -> bool {
    let name = extract_module_filename(path);
    [CONFLICTING_NATIVE_DLL_NAME, "realfootball_native.dylib", "librealfootball_native.dylib"]
        .iter()
        .any(|candidate| name.eq_ignore_ascii_case(candidate))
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

    #[test]
    fn conflicting_dll_wide_constant_and_flags_match_win32_contract() {
        assert_eq!(
            GET_MODULE_HANDLE_EX_FLAG_UNCHANGED_REFCOUNT | GET_MODULE_HANDLE_EX_FLAG_FROM_ADDRESS,
            0x6
        );
        assert_eq!(CONFLICTING_NATIVE_DLL_W.last().copied(), Some(0));
        let decoded = String::from_utf16_lossy(
            &CONFLICTING_NATIVE_DLL_W[..CONFLICTING_NATIVE_DLL_W.len() - 1],
        );
        assert_eq!(decoded, CONFLICTING_NATIVE_DLL_NAME);
        assert!(!is_module_loaded(&[]));
        assert!(!is_module_loaded(&[b'x' as u16]));
    }

    #[test]
    fn extract_module_filename_handles_windows_posix_and_bare_names() {
        assert_eq!(
            extract_module_filename(r"D:\FM27\BepInEx\plugins\RealFootball\realfootball_native.dll"),
            "realfootball_native.dll"
        );
        assert_eq!(
            extract_module_filename("/opt/fm27/BepInEx/plugins/realfootball_native.dll"),
            "realfootball_native.dll"
        );
        assert_eq!(
            extract_module_filename("realfootball_native.dll"),
            "realfootball_native.dll"
        );
        assert_eq!(
            extract_module_filename(r"  C:\dir/mixed\SomeMod.DLL  "),
            "SomeMod.DLL"
        );
        assert_eq!(extract_module_filename(""), "");
    }

    #[test]
    fn format_external_module_handles_known_and_unknown_paths() {
        assert_eq!(
            format_external_module(
                0x7ff8_1234_5678,
                Some(r"C:\FM27\BepInEx\plugins\realfootball_native.dll")
            ),
            r"C:\FM27\BepInEx\plugins\realfootball_native.dll (0x7ff812345678)"
        );
        assert_eq!(
            format_external_module(0xdead_beef, None),
            "unknown external module (0xdeadbeef)"
        );
        assert_eq!(
            format_external_module(0xdead_beef, Some("   ")),
            "unknown external module (0xdeadbeef)"
        );
    }

    #[test]
    fn is_conflicting_module_path_matches_case_insensitively_on_filename_only() {
        assert!(is_conflicting_module_path("realfootball_native.dll"));
        assert!(is_conflicting_module_path("REALFOOTBALL_NATIVE.DLL"));
        assert!(is_conflicting_module_path("/mods/RealFootball_Native.dylib"));
        assert!(is_conflicting_module_path("/mods/libREALFOOTBALL_NATIVE.DYLIB"));
        assert!(!is_conflicting_module_path("/mods/librealfootball_native.dylib.bak"));
        assert!(is_conflicting_module_path(
            r"C:\SteamLibrary\Football Manager 27\BepInEx\plugins\RealFootball_Native.dll"
        ));
        assert!(is_conflicting_module_path(
            "/games/fm27/plugins/realfootball_native.dll"
        ));
        assert!(!is_conflicting_module_path("fm27_engine_hook.dll"));
        assert!(!is_conflicting_module_path("not_realfootball_native.dll"));
        assert!(!is_conflicting_module_path("realfootball_native.dll.bak"));
        assert!(!is_conflicting_module_path(
            r"C:\realfootball_native.dll\other_mod.dll"
        ));
        assert!(!is_conflicting_module_path(""));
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

    #[cfg(windows)]
    #[test]
    fn module_loaded_and_path_for_address_work_on_live_process() {
        const KERNEL32_W: &[u16] = &[
            b'k' as u16,
            b'e' as u16,
            b'r' as u16,
            b'n' as u16,
            b'e' as u16,
            b'l' as u16,
            b'3' as u16,
            b'2' as u16,
            b'.' as u16,
            b'd' as u16,
            b'l' as u16,
            b'l' as u16,
            0,
        ];
        assert!(is_module_loaded(KERNEL32_W));
        assert!(!is_module_loaded(CONFLICTING_NATIVE_DLL_W));

        let fn_addr = is_writable_protect as *const () as usize;
        let path = module_path_for_address(fn_addr)
            .expect("current test executable function address must resolve to module path");
        assert!(
            extract_module_filename(&path)
                .to_ascii_lowercase()
                .ends_with(".exe"),
            "unexpected test module path: {path}"
        );
        assert_eq!(module_path_for_address(0), None);
        let heap = Box::new([0u8; 64]);
        assert_eq!(module_path_for_address(heap.as_ptr() as usize), None);
    }
}
