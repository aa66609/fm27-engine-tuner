#[cfg(windows)]
use std::ffi::c_void;
#[cfg(windows)]
use std::sync::atomic::{AtomicUsize, Ordering};

#[cfg(windows)]
use crate::logger;
use crate::win32;

/// Formats the concurrent-modification diagnostic and reports whether the observed owner is a
/// known conflicting native mod (`realfootball_native.dll`) that must immediately disable hooks.
#[cfg_attr(not(windows), allow(dead_code))]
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
        let owner_path = win32::module_path_for_address(prev);
        let (warn_msg, conflicting) =
            evaluate_concurrent_patch_owner(label, orig_fn, prev, owner_path.as_deref());
        logger::warn(&warn_msg);
        if conflicting {
            crate::hook::set_disabled(true);
            let owner_desc = win32::format_external_module(prev, owner_path.as_deref());
            logger::error(&format!(
                "Coexistence guard: detected conflicting native DLL {owner_desc} while patching {label} — auto-disabling FM27 Engine Tuner into pure passthrough to prevent double-remapping. Remove either realfootball_native.dll or FM27EngineTuner."
            ));
        }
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
