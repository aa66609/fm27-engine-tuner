#[cfg(windows)]
use std::ffi::c_void;
#[cfg(windows)]
use std::sync::atomic::{AtomicUsize, Ordering};

#[cfg(windows)]
use crate::logger;
#[cfg(windows)]
use crate::win32;

#[cfg(windows)]
pub(crate) unsafe fn install_vtable_slot_hook(
    slot_addr: usize,
    orig_fn: usize,
    orig_storage: &AtomicUsize,
    wrapper_addr: usize,
    label: &str,
) -> Result<(), String> {
    if slot_addr == 0 || orig_fn == 0 || (slot_addr & (std::mem::align_of::<usize>() - 1)) != 0 {
        return Err(format!(
            "invalid {label} hook target (slot={slot_addr:#x}, orig={orig_fn:#x})"
        ));
    }

    let slot_ptr = slot_addr as *mut c_void;
    let mut old_protect: u32 = 0;
    let ok = unsafe {
        win32::VirtualProtect(
            slot_ptr,
            std::mem::size_of::<usize>(),
            win32::PAGE_READWRITE,
            &mut old_protect,
        )
    };
    if ok == 0 {
        return Err(format!(
            "VirtualProtect(PAGE_READWRITE) failed for {label} at {slot_addr:#x}"
        ));
    }

    orig_storage.store(orig_fn, Ordering::Release);

    let prev = unsafe {
        let atomic_slot = &*(slot_addr as *const AtomicUsize);
        atomic_slot.swap(wrapper_addr, Ordering::AcqRel)
    };

    let mut _discard: u32 = 0;
    let restore_ok = unsafe {
        win32::VirtualProtect(
            slot_ptr,
            std::mem::size_of::<usize>(),
            old_protect,
            &mut _discard,
        )
    };
    if restore_ok == 0 {
        logger::warn(&format!(
            "VirtualProtect restore returned 0 for {label} at {slot_addr:#x}"
        ));
    }

    if prev != orig_fn && prev != wrapper_addr {
        orig_storage.store(prev, Ordering::Release);
        logger::warn(&format!(
            "{label} changed concurrently during patch (expected {orig_fn:#x}, observed {prev:#x})"
        ));
    }

    Ok(())
}
