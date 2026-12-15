use std::ffi::{CString, c_char};
use std::panic::UnwindSafe;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock, RwLock};
use std::time::Duration;

use fm27_tuner_core::Lang;

use crate::hook;
use crate::hot_reload::HotHeroConfig;
use crate::panel_codec::{HookRuntimeSnapshot, encode_simple_error, lang_from_u8};

mod ops;
#[cfg(test)]
#[path = "panel_api_tests.rs"]
mod tests;

pub const PANEL_API_VERSION: u32 = 1;
const MAX_PANEL_INPUT_BYTES: usize = 256 * 1024;

static FINGERPRINTS: OnceLock<Mutex<ops::FingerprintStore>> = OnceLock::new();
static FALLBACK_HERO_PATH: OnceLock<RwLock<Option<PathBuf>>> = OnceLock::new();

fn fingerprints() -> &'static Mutex<ops::FingerprintStore> {
    FINGERPRINTS.get_or_init(|| Mutex::new(ops::FingerprintStore::new()))
}

pub(crate) fn remember_fallback_hero_path(levers_path: &Path) {
    let cell = FALLBACK_HERO_PATH.get_or_init(|| RwLock::new(None));
    let mut guard = cell.write().unwrap_or_else(|e| e.into_inner());
    *guard = Some(HotHeroConfig::sibling_path_for(levers_path));
}

fn current_hero_path() -> Option<PathBuf> {
    if let Some(hot) = hook::hot_hero_config() {
        return Some(hot.hero_path());
    }
    FALLBACK_HERO_PATH
        .get()
        .and_then(|c| c.read().unwrap_or_else(|e| e.into_inner()).clone())
}

fn into_c_string(s: String) -> *mut c_char {
    let clean = if s.as_bytes().contains(&0) {
        s.replace('\0', "")
    } else {
        s
    };
    CString::new(clean)
        .unwrap_or_else(|_| CString::new("{\"ok\":false,\"error_kind\":\"internal\"}").unwrap())
        .into_raw()
}

unsafe fn decode_input_utf8<'a>(ptr: *const u8, len: usize) -> Result<&'a str, &'static str> {
    if ptr.is_null() || len == 0 {
        return Err("input pointer is null or empty");
    }
    if len > MAX_PANEL_INPUT_BYTES {
        return Err("input exceeds 256 KiB limit");
    }
    let bytes = unsafe { std::slice::from_raw_parts(ptr, len) };
    std::str::from_utf8(bytes).map_err(|_| "input is not valid UTF-8")
}

fn run_json_call<F>(tag: &str, f: F) -> *mut c_char
where
    F: FnOnce() -> String + UnwindSafe,
{
    let res = std::panic::catch_unwind(f);
    into_c_string(
        res.unwrap_or_else(|_| encode_simple_error("internal", &format!("panic in {tag}"))),
    )
}

fn run_with_hero_path<F>(lang_code: u8, tag: &str, f: F) -> *mut c_char
where
    F: FnOnce(&Path, Lang) -> String + UnwindSafe,
{
    run_json_call(tag, move || {
        let lang = lang_from_u8(lang_code);
        let Some(hero_path) = current_hero_path() else {
            return encode_simple_error("not_ready", "native hook has not been started");
        };
        f(&hero_path, lang)
    })
}

/// Returns the Panel C ABI version (`1`).
#[unsafe(no_mangle)]
pub unsafe extern "C" fn fm27_panel_api_version() -> u32 {
    PANEL_API_VERSION
}

/// Frees a UTF-8 JSON string returned by any `fm27_panel_*` export. Null-safe.
///
/// # Safety
/// `ptr` must either be null or a pointer previously returned by `fm27_panel_*` and not yet freed.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn fm27_panel_free_string(ptr: *mut c_char) {
    let _ = std::panic::catch_unwind(|| {
        if !ptr.is_null() {
            unsafe {
                let _ = CString::from_raw(ptr);
            }
        }
    });
}

/// Reads `heroes.cfg` without locking or creating files and returns a JSON snapshot with an opaque
/// `fingerprint_id`. Caller must free the returned pointer with [`fm27_panel_free_string`].
#[unsafe(no_mangle)]
pub unsafe extern "C" fn fm27_panel_read_snapshot(lang_code: u8) -> *mut c_char {
    run_with_hero_path(lang_code, "read_snapshot", |hero_path, lang| {
        ops::read_snapshot_for(hero_path, lang, fingerprints())
    })
}

/// Applies one lock-protected [`fm27_tuner_core::HeroFileOp`] JSON request to `heroes.cfg` and
/// immediately installs the updated configuration into the running hook on success.
///
/// # Safety
/// `op_json` must be valid for reads of `op_len` UTF-8 bytes. Caller must free the return pointer
/// with [`fm27_panel_free_string`].
#[unsafe(no_mangle)]
pub unsafe extern "C" fn fm27_panel_apply_op(
    op_json: *const u8,
    op_len: usize,
    lang_code: u8,
    timeout_ms: u32,
) -> *mut c_char {
    let ptr_addr = op_json as usize;
    run_with_hero_path(lang_code, "apply_op", move |hero_path, lang| {
        let input = match unsafe { decode_input_utf8(ptr_addr as *const u8, op_len) } {
            Ok(s) => s,
            Err(reason) => return encode_simple_error("bad_request", reason),
        };
        ops::apply_op_for(
            hero_path,
            hook::hot_hero_config(),
            input,
            lang,
            Duration::from_millis(timeout_ms as u64),
        )
    })
}

/// Replaces `heroes.cfg` only when it still matches the snapshot recorded for `fingerprint_id`,
/// then immediately installs the updated configuration into the running hook on success.
///
/// # Safety
/// `cfg_json` must be valid for reads of `cfg_len` UTF-8 bytes. Caller must free the return
/// pointer with [`fm27_panel_free_string`].
#[unsafe(no_mangle)]
pub unsafe extern "C" fn fm27_panel_replace_if_unchanged(
    fingerprint_id: u64,
    cfg_json: *const u8,
    cfg_len: usize,
    lang_code: u8,
    timeout_ms: u32,
) -> *mut c_char {
    let ptr_addr = cfg_json as usize;
    run_with_hero_path(lang_code, "replace_if_unchanged", move |hero_path, lang| {
        let input = match unsafe { decode_input_utf8(ptr_addr as *const u8, cfg_len) } {
            Ok(s) => s,
            Err(reason) => return encode_simple_error("bad_request", reason),
        };
        ops::replace_if_unchanged_for(
            hero_path,
            hook::hot_hero_config(),
            fingerprint_id,
            input,
            lang,
            Duration::from_millis(timeout_ms as u64),
            fingerprints(),
        )
    })
}

/// Immediately reloads and installs `heroes.cfg` into the running hook without waiting for the
/// 1-second hot-reload poll interval. Returns `0` on success, `1` if not started, `2` if invalid,
/// or `-1` on an internal panic.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn fm27_panel_install_hero_config() -> i32 {
    let res = std::panic::catch_unwind(|| {
        let Some(hot) = hook::hot_hero_config() else {
            return 1;
        };
        match hot.force_reload_now() {
            Ok(()) => 0,
            Err(_) => 2,
        }
    });
    res.unwrap_or(-1)
}

/// Gate `!ext_supported` on `hooks.0` (vtable[20] installed) to avoid a false pause toast:
/// `started` can be true while `EXTENDED_LAYOUT` is still `Unsupported` during `install_hooks`.
/// Load `hook::hooks_installed()` (Acquire) strictly before `extended_layout_supported()`
/// (Acquire): `lib.rs` publishes `set_extended_layout` (Release) before `install_builder`
/// stores `ORIG_VTABLE20` (Release).
pub(crate) fn snapshot_for_panel(
    started: bool,
    start_code: i32,
    hook_disabled: bool,
    hooks: (bool, bool, bool),
    ext_supported: bool,
) -> HookRuntimeSnapshot {
    HookRuntimeSnapshot {
        api_version: PANEL_API_VERSION,
        started,
        start_code,
        disabled: hook_disabled || (hooks.0 && !ext_supported),
        hooks,
    }
}

/// Returns a JSON snapshot of hook startup/disabled status, installed vtables, loaded Hero count,
/// stale-invalid flag, and read-only Star Boost / scope summary. Caller must free with
/// [`fm27_panel_free_string`].
#[unsafe(no_mangle)]
pub unsafe extern "C" fn fm27_panel_hook_state(lang_code: u8) -> *mut c_char {
    run_json_call("hook_state", move || {
        let lang = lang_from_u8(lang_code);
        let hooks = hook::hooks_installed();
        let ext_supported = crate::match_cache::layout::extended_layout_supported();
        let rt = snapshot_for_panel(
            crate::is_hook_started(),
            crate::hook_start_status(),
            hook::is_disabled(),
            hooks,
            ext_supported,
        );
        let hero_status = hook::hot_hero_config().map(HotHeroConfig::status);
        let levers = hook::active_levers_config();
        ops::hook_state_for(rt, hero_status.as_ref(), levers.as_deref(), lang)
    })
}

/// Returns L1 projected Hero Mode targets for every player currently listed in `heroes.cfg`.
/// Caller must free with [`fm27_panel_free_string`].
#[unsafe(no_mangle)]
pub unsafe extern "C" fn fm27_panel_resolve_targets(lang_code: u8) -> *mut c_char {
    run_with_hero_path(lang_code, "resolve_targets", ops::resolve_targets_for)
}

/// Returns the complete localized UI string dictionary for the in-game panel in `lang_code`
/// (`0=zh-TW, 1=zh-CN, 2=en, 3=ko, 4=ja`). Caller must free with [`fm27_panel_free_string`].
#[unsafe(no_mangle)]
pub unsafe extern "C" fn fm27_panel_strings(lang_code: u8) -> *mut c_char {
    run_json_call("strings", move || ops::strings_json(lang_from_u8(lang_code)))
}
