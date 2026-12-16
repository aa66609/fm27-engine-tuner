//! Exports a UTF-8 C ABI consumed by the thin BepInEx 6 IL2CPP loader (`FM27EngineTuner.dll`):
//! - [`fm27_hook_start`]
//! - [`fm27_hook_players_remapped`]
//! - [`fm27_hook_players_skipped_scope`]
//! - [`fm27_hook_star_players_gated`]
//! - [`fm27_hook_live_flair_boosts`]
//! - [`fm27_hook_hero_boosts`]

pub mod flair_boost;
pub mod hero_runtime;
pub mod hook;
pub mod hot_reload;
pub mod logger;
#[cfg(target_os = "macos")]
mod macos_mem;
#[cfg(any(target_os = "macos", test))]
pub mod macos_rtti;
#[cfg(target_os = "macos")]
use macos_mem as memory;
#[cfg(windows)]
use win32 as memory;
pub mod match_cache;
pub mod panel_api;
pub mod panel_codec;
pub mod panel_json;
pub mod role_isolation;
pub mod rtti;
pub mod star_gate;
pub mod win32;

use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicI32, Ordering};

use hot_reload::{HotConfig, HotHeroConfig};

/// Return codes for [`fm27_hook_start`].
pub const HOOK_START_OK: i32 = 0;
pub const HOOK_START_INVALID_OR_EMPTY_CONFIG: i32 = 1;
pub const HOOK_START_THREAD_SPAWN_FAILED: i32 = 2;
pub const HOOK_START_ALREADY_STARTED: i32 = 3;

static STARTED: AtomicBool = AtomicBool::new(false);
static START_STATUS: AtomicI32 = AtomicI32::new(-1);

pub(crate) fn is_hook_started() -> bool {
    STARTED.load(Ordering::Acquire)
}

pub(crate) fn hook_start_status() -> i32 {
    START_STATUS.load(Ordering::Acquire)
}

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
/// the `GAME_MATCH_BUILDER` player builder inside `game_plugin`.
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

        if let Ok(log_path) = decode_utf8_path(log_path_utf8, log_len) {
            let _ = logger::init(&log_path);
        }

        let cfg_path = match decode_utf8_path(cfg_path_utf8, cfg_len) {
            Ok(p) => p,
            Err(reason) => {
                logger::error(&format!(
                    "Cannot start hook: invalid config path ({reason})"
                ));
                START_STATUS.store(HOOK_START_INVALID_OR_EMPTY_CONFIG, Ordering::Release);
                STARTED.store(false, Ordering::Release);
                return HOOK_START_INVALID_OR_EMPTY_CONFIG;
            }
        };
        let cache_path = cfg_path.with_file_name("FM27EngineTuner.optc_cache.bin");
        panel_api::remember_fallback_hero_path(&cfg_path);

        let (hot_cfg, summary) = match HotConfig::load_initial(cfg_path.clone()) {
            Ok(loaded) => loaded,
            Err(reason) => {
                logger::warn(&format!("Hook inactive — {reason}"));
                START_STATUS.store(HOOK_START_INVALID_OR_EMPTY_CONFIG, Ordering::Release);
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
                "Starting in Mod Off (vanilla passthrough) mode for {} [scope={}] — hot-reload will activate automatically when rules are deployed (levers.cfg only: Hero Mode follows heroes.cfg)",
                cfg_path.display(),
                summary.scope.as_str()
            ));
        } else {
            let sf_mode = hot_cfg.get_active().star_flair.mode;
            let sf_suffix = if sf_mode.is_enabled() {
                format!(" | star_flair={}", sf_mode.as_str())
            } else {
                String::new()
            };
            logger::info(&format!(
                "Loaded {} ({} channels, {} rules, scope={}){sf_suffix}",
                cfg_path.display(),
                summary.active_channels,
                summary.active_rules,
                summary.scope.as_str()
            ));
        }

        let (hot_hero, hero_summary) = HotHeroConfig::load_for_levers_path(&cfg_path);
        if hero_summary.file_present && !hero_summary.had_parse_error {
            logger::info(&format!(
                "Loaded sibling {} (mode={}, players={})",
                hot_hero.hero_path().display(),
                hero_summary.mode.as_str(),
                hero_summary.player_count
            ));
        } else if !hero_summary.file_present {
            logger::info(&format!(
                "No sibling {} found — Hero Mode off (watching for hot-reload)",
                hot_hero.hero_path().display()
            ));
        }

        if hook::init_hot_config(hot_cfg).is_err() {
            return HOOK_START_ALREADY_STARTED;
        }
        let _ = hook::init_hot_hero_config(hot_hero);

        let spawn_res = std::thread::Builder::new()
            .name("fm27-tuner-hook".to_string())
            .spawn(move || worker_main(cache_path));

        match spawn_res {
            Ok(_handle) => {
                START_STATUS.store(HOOK_START_OK, Ordering::Release);
                HOOK_START_OK
            }
            Err(e) => {
                logger::error(&format!(
                    "Failed to spawn fm27-tuner-hook worker thread: {e}"
                ));
                START_STATUS.store(HOOK_START_THREAD_SPAWN_FAILED, Ordering::Release);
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

/// Returns the total number of star players upgraded by pre-match Star Gate.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn fm27_hook_star_players_gated() -> u64 {
    star_gate::star_players_gated()
}

/// Returns the total number of in-match `eff_flair` lifts (`pressing + commentary`).
#[unsafe(no_mangle)]
pub unsafe extern "C" fn fm27_hook_live_flair_boosts() -> u64 {
    let st = flair_boost::live_flair_stats();
    st.pressing_boosts
        .saturating_add(st.commentary_fallback_boosts)
}

/// Returns the total number of Hero Mode per-tick boosts applied across all active heroes.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn fm27_hook_hero_boosts() -> u64 {
    hero_runtime::hero_boosts()
}

#[cfg(not(any(windows, target_os = "macos")))]
fn worker_main(_cache_path: PathBuf) {
    logger::error("fm27_engine_hook supports Windows x64 and macOS ARM64/x86_64");
}

#[cfg(any(windows, target_os = "macos"))]
fn worker_main(cache_path: PathBuf) {
    match install_hooks(&cache_path) {
        Err(reason) => logger::error(&reason),
        Ok(prepared) if !hook::is_disabled() => {
            if let Some(session) = prepared {
                session.spawn();
            }
            run_background_maintenance_loop();
        }
        Ok(_) => {}
    }
    logger::drain_async();
}

#[cfg(any(windows, target_os = "macos"))]
fn check_coexistence(stage: &str) -> Result<(), String> {
    if !memory::is_conflicting_module_loaded() {
        return Ok(());
    }
    hook::set_disabled(true);
    Err(format!(
        "Coexistence guard ({stage}): realfootball_native loaded — disabling FM27 Engine Tuner before patching"
    ))
}

#[cfg(any(windows, target_os = "macos"))]
fn install_hooks(
    cache_path: &std::path::Path,
) -> Result<Option<role_isolation::PreparedPersistence>, String> {
    check_coexistence("startup")?;
    #[cfg(windows)]
    let target = rtti::wait_and_locate_vtable20()?;
    #[cfg(target_os = "macos")]
    let (img, target) = macos_rtti::wait_and_locate_vtable20_macos()?;
    check_coexistence("pre-patch")?;

    #[cfg(windows)]
    let layout_probe = unsafe { rtti::probe_windows_extended_layout(target.orig_fn_addr) };
    #[cfg(target_os = "macos")]
    let layout_probe = macos_rtti::probe_macos_extended_layout(&img);
    // Publish the verified layout before any wrapper can run on another thread.
    match_cache::layout::set_extended_layout(layout_probe.version);
    let ext_supported = layout_probe.version != match_cache::layout::ExtendedLayoutVersion::Unsupported;
    if ext_supported {
        logger::info(&format!(
            "Verified extended struct layout: FM27 {} ({})",
            layout_probe.version.as_str(), layout_probe.detail
        ));
    } else {
        logger::warn(&format!(
            "Unrecognized extended struct layout ({}) — Star Gate, Star Boost & Hero Mode safely disabled to prevent memory corruption; base +0x1A0 attribute curves & Option C role isolation remain active",
            layout_probe.detail
        ));
    }
    let prepared = role_isolation::init_global_persistence(cache_path);
    check_coexistence("post-cache")?;
    if hook::is_disabled() {
        return Ok(None);
    }
    install_builder(&target)?;
    if hook::is_disabled() {
        return Ok(None);
    }
    if ext_supported {
        #[cfg(windows)]
        let pressing = unsafe {
            rtti::locate_pressing_vtable1_in_image(target.module_base, memory::is_address_executable)
        };
        #[cfg(target_os = "macos")]
        let pressing = macos_rtti::locate_pressing_vtable_macos(&img);
        install_tick("pressing", pressing, hook::install_pressing_vtable1_hook);
        if hook::is_disabled() {
            return Ok(None);
        }
        #[cfg(windows)]
        let commentary = unsafe {
            rtti::locate_commentary_vtable4_in_image(
                target.module_base,
                memory::is_address_executable,
            )
        };
        #[cfg(target_os = "macos")]
        let commentary = macos_rtti::locate_commentary_vtable_macos(&img);
        install_tick(
            "commentary fallback",
            commentary,
            hook::install_commentary_vtable4_hook,
        );
        if hook::is_commentary_hook_installed() && !hook::is_disabled() {
            if hook::is_pressing_hook_installed() {
                logger::info(
                    "Commentary on standby (fallback only for Hero Mode and BeyondCap); pressing keeps background AI sims and highlight replays symmetric.",
                );
            } else {
                logger::warn(
                    "Pressing hook unavailable; watched-only commentary fallback active. AI vs. AI highlight replay symmetry is not guaranteed.",
                );
            }
        }
    } else {
        logger::info(
            "Skipped in-match pressing/commentary hooks because extended struct layout is unsupported",
        );
    }
    if hook::is_disabled() {
        return Ok(None);
    }
    #[cfg(windows)]
    unsafe {
        install_roles(
            rtti::locate_base_playing_data_vtables_in_image(
                target.module_base,
                memory::is_address_executable,
            ),
            rtti::locate_match_playing_data_vtables_in_image(
                target.module_base,
                memory::is_address_executable,
            ),
        );
    }
    #[cfg(target_os = "macos")]
    install_roles(
        macos_rtti::locate_base_playing_data_vtables_macos(&img),
        macos_rtti::locate_match_playing_data_vtables_macos(&img),
    );
    Ok(prepared)
}

#[cfg(any(windows, target_os = "macos"))]
fn install_builder(target: &rtti::VtableTarget) -> Result<(), String> {
    logger::info(&format!(
        "Located GAME_MATCH_BUILDER RTTI (td_rva={:#x}, col_rva={:#x}, vtable={:#x}, builder_slot={:#x}, orig_rva={:#x}, data_sections={}, exec_sections={})",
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
                "Validated GAME_MATCH_BUILDER watched-flag getter (fn={fn_addr:#x}, rva={fn_rva:#x}, flag_offset=+{flag_offset:#x})"
            ));
            hook::set_vtable1_getter(Some(fn_addr), Some(flag_offset));
        }
        _ => {
            if let Some(ref ext_diag) = target.vtable1_external_hook {
                logger::warn(&format!(
                    "Watched getter appears externally hooked ({ext_diag}) — 'scope watched_only' will skip all remaps"
                ));
            } else {
                logger::warn(
                    "Watched getter prologue mismatch — 'scope watched_only' will skip all remaps",
                );
            }
            hook::set_vtable1_getter(None, None);
        }
    }

    unsafe { hook::install_vtable20_hook(target.vtable20_slot_addr, target.orig_fn_addr) }?;
    logger::info(if match_cache::layout::extended_layout_supported() {
        "Hook installed on GAME_MATCH_BUILDER — pre-match Star Gate & levers.cfg hot-reload enabled (1000ms)"
    } else {
        "Hook installed on GAME_MATCH_BUILDER — levers.cfg hot-reload enabled (1000ms)"
    });
    Ok(())
}

#[cfg(any(windows, target_os = "macos"))]
fn install_tick(
    label: &str,
    slot: Result<rtti::VtableSlotTarget, String>,
    install: unsafe fn(usize, usize) -> Result<(), String>,
) {
    let result = slot.and_then(|s| {
        unsafe { install(s.slot_addr, s.orig_fn_addr) }?;
        logger::info(&format!(
            "In-match {label} hook installed on vtable[{}] (vtable={:#x}, slot={:#x}, orig_rva={:#x})",
            s.vtable_index, s.vtable_addr, s.slot_addr, s.orig_fn_rva
        ));
        Ok(())
    });
    if let Err(e) = result {
        logger::warn(&format!("Optional in-match {label} hook unavailable: {e}"));
    }
}

#[cfg(any(windows, target_os = "macos"))]
fn install_roles(
    base: Result<rtti::PlayingDataVtableTarget, String>,
    playing: Result<rtti::PlayingDataVtableTarget, String>,
) {
    match (base, playing) {
        (Ok(base_vt), Ok(match_vt)) => {
            let (res_ip, res_oop) =
                unsafe { role_isolation::install_role_isolation_hooks(&base_vt, &match_vt) };
            match (res_ip, res_oop) {
                (Ok(()), Ok(())) if hook::is_disabled() => return,
                (Ok(()), Ok(())) => logger::info(&format!(
                    "Option C AI role isolation hooks installed on MATCH_PLAYING_DATA (vtable={:#x}, ip_rva={:#x}, oop_rva={:#x}; read-only BASE_PLAYING_DATA vtable={:#x}, ip_rva={:#x}, oop_rva={:#x})",
                    match_vt.vtable_addr,
                    match_vt.vt1_fn_rva,
                    match_vt.vt2_fn_rva,
                    base_vt.vtable_addr,
                    base_vt.vt1_fn_rva,
                    base_vt.vt2_fn_rva
                )),
                (res_ip, res_oop) => {
                    if let Err(e) = res_ip {
                        logger::warn(&format!(
                            "Optional Option C AI role isolation IP patch failed (core hooks unaffected): {e}"
                        ));
                    }
                    if let Err(e) = res_oop {
                        logger::warn(&format!(
                            "Optional Option C AI role isolation OOP patch failed (core hooks unaffected): {e}"
                        ));
                    }
                    let (ip_ok, oop_ok) = role_isolation::role_isolation_hooks_installed();
                    if !hook::is_disabled() && (ip_ok || oop_ok) {
                        logger::info(&format!(
                            "Option C AI role isolation partially installed (ip={ip_ok}, oop={oop_ok})"
                        ));
                    }
                }
            }
        }
        (Err(diag), _) => {
            logger::warn(&format!(
                "Optional Option C BASE_PLAYING_DATA RTTI not located (core hooks unaffected): {diag}"
            ));
        }
        (_, Err(diag)) => {
            logger::warn(&format!(
                "Optional Option C MATCH_PLAYING_DATA RTTI not located (core hooks unaffected): {diag}"
            ));
        }
    }
}

#[cfg(any(windows, target_os = "macos"))]
fn run_background_maintenance_loop() {
    logger::enable_async_worker();
    hook::enable_background_config_polling();
    let mut tick: u32 = 0;
    loop {
        std::thread::sleep(std::time::Duration::from_millis(250));
        logger::drain_async();
        tick = tick.wrapping_add(1);
        if tick % 4 == 0 {
            if !hook::is_disabled()
                && memory::is_conflicting_module_loaded()
                && hook::latch_disabled()
            {
                logger::error(
                    "Coexistence guard (runtime): realfootball_native was late-loaded — disabling FM27 Engine Tuner into pure passthrough (active Hero Mode snapshots restore automatically on the next eligible in-match callback).",
                );
            }
            hook::poll_configs_once();
        }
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

        let with_nul = b"C:\\test\\levers.cfg\0";
        let p2 = decode_utf8_path(with_nul.as_ptr(), with_nul.len()).expect("strip NUL");
        assert_eq!(p2, PathBuf::from(r"C:\test\levers.cfg"));

        assert!(decode_utf8_path(std::ptr::null(), 10).is_err());
        assert!(decode_utf8_path(bytes.as_ptr(), 0).is_err());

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

        let rc =
            unsafe { fm27_hook_start(cfg_s.as_ptr(), cfg_s.len(), log_s.as_ptr(), log_s.len()) };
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
