#[cfg(windows)]
use std::ffi::c_void;
#[cfg(any(windows, target_os = "macos"))]
use std::sync::atomic::{AtomicUsize, Ordering};

#[cfg(any(windows, target_os = "macos", test))]
use crate::win32;
#[cfg(any(windows, target_os = "macos"))]
use crate::{logger, memory};

/// Formats the concurrent-modification diagnostic and reports whether the observed owner is a
/// known conflicting native mod that must immediately disable hooks.
#[cfg(any(windows, target_os = "macos", test))]
pub(crate) fn evaluate_concurrent_patch_owner(
    label: &str,
    orig_fn: usize,
    prev: usize,
    owner_path: Option<&str>,
) -> (String, bool) {
    let owner_desc = win32::format_external_module(prev, owner_path);
    let warn_msg = format!(
        "{label} changed concurrently during patch (expected {orig_fn:#x}, observed {owner_desc})"
    );
    let conflicting = owner_path.is_some_and(win32::is_conflicting_module_path);
    (warn_msg, conflicting)
}

#[cfg(target_os = "macos")]
unsafe fn writable_slot(slot_addr: usize, label: &str) -> Result<impl FnOnce() -> bool, String> {
    let size = memory::page_size();
    if !size.is_power_of_two() {
        return Err("invalid page size".into());
    }
    let page = slot_addr & !(size - 1);
    let Some((_, end, true, writable, false)) = memory::query_vm_region(page) else {
        return Err(format!("invalid {label} data page at {page:#x}"));
    };
    if end - page < size {
        return Err(format!("incomplete {label} data page"));
    }
    if !writable && !unsafe { memory::make_page_writable(page, size) } {
        return Err(format!("cannot make {label} page writable at {page:#x}"));
    }
    Ok(move || writable || unsafe { memory::restore_page_readonly(page, size) })
}

#[cfg(windows)]
unsafe fn writable_slot(slot_addr: usize, label: &str) -> Result<impl FnOnce() -> bool, String> {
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

    Ok(move || unsafe {
        let mut discard = 0;
        win32::VirtualProtect(slot_ptr, size_of::<usize>(), old_protect, &mut discard) != 0
    })
}

/// # Safety
/// The slot belongs to the resolved game vtable and both functions have its native ABI.
#[cfg(any(windows, target_os = "macos"))]
pub(crate) unsafe fn install_vtable_slot_hook(
    slot_addr: usize,
    orig_fn: usize,
    orig_storage: &AtomicUsize,
    wrapper_addr: usize,
    label: &str,
) -> Result<(), String> {
    if slot_addr == 0
        || slot_addr % align_of::<AtomicUsize>() != 0
        || !memory::is_address_executable(orig_fn)
        || !memory::is_address_executable(wrapper_addr)
    {
        return Err(format!(
            "invalid {label} hook target (slot={slot_addr:#x}, orig={orig_fn:#x})"
        ));
    }
    let restore = unsafe { writable_slot(slot_addr, label) }?;
    orig_storage.store(orig_fn, Ordering::Release);
    let slot = unsafe { &*(slot_addr as *const AtomicUsize) };
    let prev = slot.swap(wrapper_addr, Ordering::AcqRel);
    let restored = restore();

    if prev != orig_fn && prev != wrapper_addr {
        if memory::is_address_executable(prev) {
            orig_storage.store(prev, Ordering::Release);
        } else {
            crate::hook::set_disabled(true);
            logger::error(&format!(
                "Non-executable previous {label} target; using validated original in passthrough"
            ));
        }
        let owner_path = memory::module_path_for_address(prev);
        let (warn_msg, conflicting) =
            evaluate_concurrent_patch_owner(label, orig_fn, prev, owner_path.as_deref());
        logger::warn(&warn_msg);
        if conflicting {
            crate::hook::set_disabled(true);
            let owner_desc = win32::format_external_module(prev, owner_path.as_deref());
            logger::error(&format!(
                "Coexistence guard: detected conflicting native module {owner_desc} while patching {label} — disabling FM27 Engine Tuner to prevent double-remapping."
            ));
        }
    }

    if !restored {
        crate::hook::set_disabled(true);
        return Err(format!(
            "Failed to restore {label} protection at {slot_addr:#x}; hooks disabled"
        ));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn concurrent_patch_owner_flags_conflicting_dll_and_includes_owner_path() {
        let (msg, conflict) = evaluate_concurrent_patch_owner(
            "GAME_MATCH_BUILDER::vtable[20]",
            0x1_8459_6750,
            0x7ff8_1122_3344,
            Some(r"D:\FM27\BepInEx\plugins\RealFootball\realfootball_native.dll"),
        );
        assert!(conflict);
        assert!(msg.contains("realfootball_native.dll"));
        assert!(msg.contains("0x7ff811223344"));
        assert!(msg.contains("0x184596750"));
        let (_, dylib_conflict) = evaluate_concurrent_patch_owner(
            "builder",
            0x10000,
            0x20000,
            Some("/mods/libRealFootball_Native.dylib"),
        );
        assert!(dylib_conflict);

        let (other_msg, other_conflict) = evaluate_concurrent_patch_owner(
            "GAME_MATCH_BUILDER::vtable[20]",
            0x1_8459_6750,
            0x7ff8_5566_7788,
            Some(r"C:\mods\some_other_overlay.dll"),
        );
        assert!(!other_conflict);
        assert!(other_msg.contains("some_other_overlay.dll"));

        let (unk_msg, unk_conflict) = evaluate_concurrent_patch_owner(
            "MATCH_PLAYING_DATA::vtable[1]",
            0x1_849b_b070,
            0x7ff8_99aa_bbcc,
            None,
        );
        assert!(!unk_conflict);
        assert!(unk_msg.contains("unknown external module (0x7ff899aabbcc)"));
    }
}
