use std::ffi::{CStr, c_char, c_void};

const VM_REGION_BASIC_INFO_64: i32 = 9;
const VM_REGION_BASIC_INFO_COUNT_64: u32 = 9;
const READ: i32 = 1;
const WRITE: i32 = 2;
const EXECUTE: i32 = 4;
const VM_PROT_COPY: i32 = 0x10;

#[repr(C, packed(4))]
#[derive(Default)]
struct VmRegionBasicInfo64 {
    protection: i32,
    max_protection: i32,
    inheritance: u32,
    shared: i32,
    reserved: i32,
    offset: u64,
    behavior: i32,
    user_wired_count: u16,
}

const _: () = assert!(size_of::<VmRegionBasicInfo64>() == 36);

#[repr(C)]
struct DlInfo {
    filename: *const c_char,
    base: *const c_void,
    symbol: *const c_char,
    address: *const c_void,
}

#[link(name = "System")]
unsafe extern "C" {
    static mach_task_self_: u32;
    fn mach_vm_region(
        task: u32,
        addr: *mut u64,
        size: *mut u64,
        flavor: i32,
        info: *mut VmRegionBasicInfo64,
        count: *mut u32,
        object: *mut u32,
    ) -> i32;
    fn mach_port_deallocate(task: u32, name: u32) -> i32;
    fn mach_vm_protect(task: u32, addr: u64, size: u64, maximum: i32, prot: i32) -> i32;
    fn mach_vm_read_overwrite(task: u32, addr: u64, size: u64, dst: u64, copied: *mut u64) -> i32;
    fn getpagesize() -> i32;
    fn mprotect(addr: *mut c_void, len: usize, prot: i32) -> i32;
    fn _dyld_image_count() -> u32;
    fn _dyld_get_image_name(index: u32) -> *const c_char;
    fn _dyld_get_image_header(index: u32) -> *const c_void;
    fn _dyld_get_image_vmaddr_slide(index: u32) -> isize;
    fn dladdr(addr: *const c_void, info: *mut DlInfo) -> i32;
}

/// Darwin's mach_task_self() macro reads this libSystem port name.
fn mach_task_self() -> u32 {
    unsafe { mach_task_self_ }
}

/// Returns the containing region's half-open bounds and current R/W/X permissions.
pub fn query_vm_region(addr: usize) -> Option<(usize, usize, bool, bool, bool)> {
    let task = mach_task_self();
    let mut base = addr as u64;
    let mut size = 0;
    let mut object = 0;
    let mut info = VmRegionBasicInfo64::default();
    let mut count = VM_REGION_BASIC_INFO_COUNT_64;
    let status = unsafe {
        mach_vm_region(
            task,
            &mut base,
            &mut size,
            VM_REGION_BASIC_INFO_64,
            &mut info,
            &mut count,
            &mut object,
        )
    };
    if object != 0 {
        unsafe { mach_port_deallocate(task, object) };
    }
    if status != 0 || count != VM_REGION_BASIC_INFO_COUNT_64 {
        return None;
    }
    let end = base.checked_add(size)? as usize;
    let base = base as usize;
    if !(base <= addr && addr < end) {
        return None;
    }
    let p = info.protection;
    Some((base, end, p & READ != 0, p & WRITE != 0, p & EXECUTE != 0))
}

fn check_range(start: usize, len: usize, write: bool) -> bool {
    let Some(end) = start.checked_add(len) else {
        return false;
    };
    if start < 0x10000 || len == 0 {
        return false;
    }
    let mut cursor = start;
    while cursor < end {
        let Some((_, next, true, writable, _)) = query_vm_region(cursor) else {
            return false;
        };
        if write && !writable {
            return false;
        }
        cursor = next;
    }
    true
}

pub fn is_range_readable(start: usize, len: usize) -> bool {
    check_range(start, len, false)
}

pub fn is_range_writable(start: usize, len: usize) -> bool {
    check_range(start, len, true)
}

pub fn is_address_executable(addr: usize) -> bool {
    query_vm_region(addr).is_some_and(|region| region.4)
}

/// Copies dyld metadata without creating Rust references into mutable game memory.
pub fn snapshot(addr: usize, len: usize) -> Option<Vec<u8>> {
    if !is_range_readable(addr, len) {
        return None;
    }
    let mut out = vec![0u8; len];
    let mut copied = 0;
    let status = unsafe {
        mach_vm_read_overwrite(
            mach_task_self(),
            addr as u64,
            len as u64,
            out.as_mut_ptr() as u64,
            &mut copied,
        )
    };
    (status == 0 && copied == len as u64).then_some(out)
}

pub fn page_size() -> usize {
    unsafe { getpagesize() as usize }
}

/// # Safety
/// The caller owns the protection transition on this aligned, non-executable vtable page.
pub unsafe fn make_page_writable(page: usize, size: usize) -> bool {
    unsafe {
        mprotect(page as *mut c_void, size, READ | WRITE) == 0
            || mach_vm_protect(
                mach_task_self(),
                page as u64,
                size as u64,
                0,
                READ | WRITE | VM_PROT_COPY,
            ) == 0
    }
}

/// # Safety
/// The caller must have made this read-only vtable page writable.
pub unsafe fn restore_page_readonly(page: usize, size: usize) -> bool {
    unsafe {
        mprotect(page as *mut c_void, size, READ) == 0
            || mach_vm_protect(mach_task_self(), page as u64, size as u64, 0, READ) == 0
    }
}

fn find_image(matches: impl Fn(&str) -> bool) -> Option<u32> {
    (0..unsafe { _dyld_image_count() }).find(|&i| {
        let name = unsafe { _dyld_get_image_name(i) };
        !name.is_null() && matches(&unsafe { CStr::from_ptr(name) }.to_string_lossy())
    })
}

pub fn is_conflicting_module_loaded() -> bool {
    find_image(crate::win32::is_conflicting_module_path).is_some()
}

pub fn game_plugin() -> Option<(usize, isize)> {
    let i = find_image(|path| path.rsplit('/').next() == Some("game_plugin"))?;
    let header = unsafe { _dyld_get_image_header(i) };
    (!header.is_null()).then(|| (header as usize, unsafe { _dyld_get_image_vmaddr_slide(i) }))
}

pub fn module_path_for_address(addr: usize) -> Option<String> {
    let mut info = std::mem::MaybeUninit::uninit();
    if addr == 0 || unsafe { dladdr(addr as *const c_void, info.as_mut_ptr()) } == 0 {
        return None;
    }
    let name = unsafe { info.assume_init() }.filename;
    (!name.is_null()).then(|| {
        unsafe { CStr::from_ptr(name) }
            .to_string_lossy()
            .into_owned()
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    unsafe extern "C" {
        fn mach_vm_allocate(task: u32, addr: *mut u64, size: u64, flags: i32) -> i32;
        fn mach_vm_deallocate(task: u32, addr: u64, size: u64) -> i32;
    }

    struct Pages(u64, u64);

    impl Drop for Pages {
        fn drop(&mut self) {
            unsafe { mach_vm_deallocate(mach_task_self(), self.0, self.1) };
        }
    }

    #[test]
    fn macos_atomic_slot_restores_readonly_and_preserves_neighbor() {
        use crate::hook::patch::install_vtable_slot_hook;
        use crate::match_cache::MbiCache;
        use std::sync::atomic::{AtomicUsize, Ordering};

        let size = page_size();
        let mut addr = 0;
        let len = (2 * size) as u64;
        assert_eq!(
            unsafe { mach_vm_allocate(mach_task_self(), &mut addr, len, 1) },
            0
        );
        let _pages = Pages(addr, len);
        let page = addr as usize + size;
        let orig = is_range_readable as *const () as usize;
        let wrapper = is_range_writable as *const () as usize;
        let saved = AtomicUsize::new(0);
        unsafe { (page as *mut usize).write(orig) };
        assert!(unsafe { restore_page_readonly(page, size) });
        assert!(is_range_readable(page - 8, 16));
        assert!(!is_range_writable(page - 8, 16));
        unsafe { install_vtable_slot_hook(page, orig, &saved, wrapper, "test") }.unwrap();
        assert_eq!(saved.load(Ordering::Acquire), orig);
        assert_eq!(unsafe { (page as *const usize).read() }, wrapper);
        let mut cache = MbiCache::new();
        assert!(cache.is_readable(page - 8, 16));
        assert!(cache.is_writable(page - 8, 8));
        assert!(!cache.is_writable(page - 8, 16));
        assert!(!is_range_writable(page, size));
    }

    #[test]
    fn macos_regions_check_actual_protection() {
        let mut v = [1u8; 32];
        let addr = v.as_mut_ptr() as usize;
        assert!(is_range_writable(addr, v.len()));
        assert!(is_range_readable(addr, v.len()));
        assert!(!is_range_readable(0, 8));
        assert!(!is_range_readable(usize::MAX, 1));
        let code = query_vm_region as *const () as usize;
        assert!(is_address_executable(code));
        assert!(module_path_for_address(code).is_some());
    }
}
