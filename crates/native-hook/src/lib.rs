//! FM27 Engine Tuner — Platform-native match-engine attribute hook library.
//!
//! Exports a UTF-8 C ABI consumed by the thin BepInEx 6 IL2CPP loader (`FM27EngineTuner.dll`):
//! - [`fm27_hook_start`]
//! - [`fm27_hook_players_remapped`]
//! - [`fm27_hook_players_skipped_scope`]

pub mod hook;
pub mod hot_reload;
pub mod logger;
pub mod rtti;
pub mod win32;

use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};

use hot_reload::HotConfig;

/// Return codes for [`fm27_hook_start`].
pub const HOOK_START_OK: i32 = 0;
pub const HOOK_START_INVALID_OR_EMPTY_CONFIG: i32 = 1;
pub const HOOK_START_THREAD_SPAWN_FAILED: i32 = 2;
pub const HOOK_START_ALREADY_STARTED: i32 = 3;

static STARTED: AtomicBool = AtomicBool::new(false);

fn decode_utf8_path(ptr: *const u8, len: usize) -> Result<PathBuf, &'static str> {
    if ptr.is_null() || len == 0 {
        return Err("path pointer is null or empty");
    }
    let bytes = unsafe { std::slice::from_raw_parts(ptr, len) };
    let text = std::str::from_utf8(bytes).map_err(|_| "path is not valid UTF-8")?;
    let trimmed = text.trim_end_matches('\0');
    if trimmed.is_empty() {
        return Err("path is empty");
    }
    Ok(PathBuf::from(trimmed))
}

/// Initializes the UTF-8 file logger, validates `levers.cfg` via `fm27_tuner_core::LeverConfig::parse_strict`,
/// and spawns the background `fm27-tuner-hook` worker thread to locate and atomically wrap
/// `GAME_MATCH_BUILDER::vtable[20]` inside `game_plugin.dll`.
///
/// # Return Codes
/// - `0`: Started cleanly (including Mod Off passthrough when `levers.cfg` is missing or has 0 rules).
/// - `1`: Config path invalid, file unreadable, or syntax/validation error.
/// - `2`: Failed to spawn background worker thread.
/// - `3`: Already started (idempotent double-start guard).
///
/// # Safety
/// - `cfg_path_utf8` must be valid for reads of `cfg_len` bytes (UTF-8 path to `levers.cfg`).
/// - `log_path_utf8` must be valid for reads of `log_len` bytes (UTF-8 path to `FM27EngineTuner.log`).
#[unsafe(no_mangle)]
pub unsafe extern "C" fn fm27_hook_start(
    cfg_path_utf8: *const u8,
    cfg_len: usize,
    log_path_utf8: *const u8,
    log_len: usize,
) -> i32 {
    let result = std::panic::catch_unwind(|| {
        if STARTED
            .compare_exchange(false, true, Ordering::AcqRel, Ordering::Acquire)
            .is_err()
        {
            return HOOK_START_ALREADY_STARTED;
        }

        // Initialize log file first so any config error is recorded cleanly on disk.
        if let Ok(log_path) = decode_utf8_path(log_path_utf8, log_len) {
            let _ = logger::init(&log_path);
        }

        let cfg_path = match decode_utf8_path(cfg_path_utf8, cfg_len) {
            Ok(p) => p,
            Err(reason) => {
                logger::error(&format!("Cannot start hook: invalid config path ({reason})"));
                STARTED.store(false, Ordering::Release);
                return HOOK_START_INVALID_OR_EMPTY_CONFIG;
            }
        };

        let (hot_cfg, summary) = match HotConfig::load_initial(cfg_path.clone()) {
            Ok(loaded) => loaded,
            Err(reason) => {
                logger::warn(&format!("Hook inactive — {reason}"));
                STARTED.store(false, Ordering::Release);
                return HOOK_START_INVALID_OR_EMPTY_CONFIG;
            }
        };

        logger::info(&format!(
            "FM27 Engine Tuner native hook v{} starting",
            env!("CARGO_PKG_VERSION")
        ));
        if summary.active_rules == 0 {
            logger::info(&format!(
                "Starting in Mod Off (vanilla passthrough) mode for {} [scope={}] — hot-reload will activate automatically when rules are deployed",
                cfg_path.display(),
                summary.scope.as_str()
            ));
        } else {
            logger::info(&format!(
                "Loaded {} ({} channels, {} rules, scope={})",
                cfg_path.display(),
                summary.active_channels,
                summary.active_rules,
                summary.scope.as_str()
            ));
        }

        if hook::init_hot_config(hot_cfg).is_err() {
            return HOOK_START_ALREADY_STARTED;
        }

        let spawn_res = std::thread::Builder::new()
            .name("fm27-tuner-hook".to_string())
            .spawn(worker_main);

        match spawn_res {
            Ok(_handle) => HOOK_START_OK,
            Err(e) => {
                logger::error(&format!("Failed to spawn fm27-tuner-hook worker thread: {e}"));
                STARTED.store(false, Ordering::Release);
                HOOK_START_THREAD_SPAWN_FAILED
            }
        }
    });

    result.unwrap_or(HOOK_START_INVALID_OR_EMPTY_CONFIG)
}

/// Returns the total number of match players remapped since the hook was installed.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn fm27_hook_players_remapped() -> u64 {
    hook::players_remapped()
}

/// Returns the total number of match-builder player calls skipped by `scope watched_only`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn fm27_hook_players_skipped_scope() -> u64 {
    hook::players_skipped_scope()
}

fn worker_main() {
    #[cfg(windows)]
    {
        let target = match rtti::wait_and_locate_vtable20() {
            Ok(t) => t,
            Err(diag) => {
                logger::error(&format!(
                    "RTTI discovery failed — exiting cleanly without modifying memory: {diag}"
                ));
                return;
            }
        };

        logger::info(&format!(
            "Located GAME_MATCH_BUILDER RTTI (td_rva={:#x}, col_rva={:#x}, vtable={:#x}, slot20={:#x}, orig_rva={:#x}, data_sections={}, exec_sections={})",
            target.td_rva,
            target.col_rva,
            target.vtable_addr,
            target.vtable20_slot_addr,
            target.orig_fn_rva,
            target.data_sections_scanned,
            target.exec_sections_found
        ));

        match (
            target.vtable1_fn_addr,
            target.vtable1_fn_rva,
            target.vtable1_flag_offset,
        ) {
            (Some(fn_addr), Some(fn_rva), Some(flag_offset)) => {
                logger::info(&format!(
                    "Validated GAME_MATCH_BUILDER vtable[1] watched-flag getter (fn={fn_addr:#x}, rva={fn_rva:#x}, flag_offset=+{flag_offset:#x})"
                ));
                hook::set_vtable1_getter(Some(fn_addr), Some(flag_offset));
            }
            _ => {
                logger::warn(
                    "GAME_MATCH_BUILDER vtable[1] prologue did not match expected watched-flag getter — 'scope watched_only' will fail safe by keeping matches vanilla ('scope all' remains unaffected)",
                );
                hook::set_vtable1_getter(None, None);
            }
        }

        match unsafe { hook::install_vtable20_hook(target.vtable20_slot_addr, target.orig_fn_addr) }
        {
            Ok(()) => {
                logger::info(&format!(
                    "Hook installed on GAME_MATCH_BUILDER vtable[20] (slot={:#x}, orig={:#x}) — hot-reload enabled (1000ms)",
                    target.vtable20_slot_addr, target.orig_fn_addr
                ));
            }
            Err(e) => {
                logger::error(&format!(
                    "Failed to install vtable[20] hook — exiting cleanly: {e}"
                ));
            }
        }
    }

    #[cfg(target_os = "macos")]
    {
        let target = match rtti::wait_and_locate_vtable20_macos() {
            Ok(target) => target,
            Err(diag) => {
                logger::error(&format!("Mach-O RTTI discovery failed safely: {diag}"));
                return;
            }
        };
        logger::info(&format!(
            "Located GAME_MATCH_BUILDER Mach-O RTTI (typeinfo={:#x}, vtable={:#x}, slot20={:#x}, target={:#x})",
            target.col_rva, target.vtable_addr, target.vtable20_slot_addr, target.orig_fn_addr
        ));
        if let (Some(fn_addr), Some(flag_offset)) = (target.vtable1_fn_addr, target.vtable1_flag_offset) {
            hook::set_vtable1_getter(Some(fn_addr), Some(flag_offset));
        }
        match unsafe { hook::install_vtable20_hook(target.vtable20_slot_addr, target.orig_fn_addr) } {
            Ok(()) => logger::info("Hook installed on macOS GAME_MATCH_BUILDER vtable[20]."),
            Err(e) => logger::error(&format!("Failed to install macOS vtable hook: {e}")),
        }
    }

    #[cfg(not(any(windows, target_os = "macos")))]
    {
        logger::error("fm27_engine_hook only supports Windows x64 targets");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn decode_utf8_path_supports_cjk_and_rejects_null_or_invalid_utf8() {
        let sample = r"D:\遊戲\FM27_テスト_테스트\BepInEx\plugins\FM27EngineTuner\levers.cfg";
        let bytes = sample.as_bytes();
        let p = decode_utf8_path(bytes.as_ptr(), bytes.len()).expect("valid UTF-8 CJK path");
        assert_eq!(p, PathBuf::from(sample));

        // Trailing NUL bytes are stripped safely
        let with_nul = b"C:\\test\\levers.cfg\0";
        let p2 = decode_utf8_path(with_nul.as_ptr(), with_nul.len()).expect("strip NUL");
        assert_eq!(p2, PathBuf::from(r"C:\test\levers.cfg"));

        // Null pointer or zero length rejected
        assert!(decode_utf8_path(std::ptr::null(), 10).is_err());
        assert!(decode_utf8_path(bytes.as_ptr(), 0).is_err());

        // Invalid UTF-8 rejected cleanly
        let bad = [0xFFu8, 0xFE, 0x41];
        assert!(decode_utf8_path(bad.as_ptr(), bad.len()).is_err());
    }

    #[test]
    fn c_abi_start_returns_1_on_invalid_config_with_unicode_log() {
        let dir = std::env::temp_dir().join(format!(
            "fm27_hook_abi_test_{}_測試目錄",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("create temp dir");

        let cfg_path = dir.join("invalid_levers.cfg");
        let log_path = dir.join("日誌.log");
        std::fs::write(&cfg_path, "remap 0 2.0 -60.0 1 100\n").expect("write invalid cfg");

        let cfg_s = cfg_path.to_string_lossy().into_owned();
        let log_s = log_path.to_string_lossy().into_owned();

        let rc = unsafe {
            fm27_hook_start(
                cfg_s.as_ptr(),
                cfg_s.len(),
                log_s.as_ptr(),
                log_s.len(),
            )
        };
        assert_eq!(rc, HOOK_START_INVALID_OR_EMPTY_CONFIG);
        let _ = unsafe { fm27_hook_players_remapped() };
        let _ = unsafe { fm27_hook_players_skipped_scope() };

        let log_txt = std::fs::read_to_string(&log_path).expect("log should exist on CJK path");
        assert!(
            log_txt.contains("Hook inactive"),
            "expected inactive message in log, got:\n{log_txt}"
        );

        let _ = std::fs::remove_dir_all(&dir);
    }
}
