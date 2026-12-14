//! Atomic single-slot `GAME_MATCH_BUILDER::vtable[20]` return wrapper with 69-byte layout
//! sanity guard and zero hand-written assembly (full MSVC `.pdata` SEH unwind tables).

use std::ffi::c_void;
use std::sync::OnceLock;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, AtomicUsize, Ordering};

use fm27_tuner_core::{LeverConfig, MatchScope};

use crate::hot_reload::HotConfig;
use crate::logger::{self, Logger};
#[cfg(windows)]
use crate::win32;

/// Offset of the 69-byte match player attribute block inside `playing_data` (`MATCH_PLAYER + 0x2E0`).
pub const ATTR_BLOCK_OFFSET: usize = 0x1a0;
/// Exact length of the player attribute block (`0..15` locked positions, `15..69` match attributes).
pub const ATTR_BLOCK_LEN: usize = 69;

/// Exact Win64 x64 ABI of `GAME_MATCH_BUILDER::vtable[20]`:
/// 4 register args (`rcx`, `rdx`, `r8`, `r9`) + 6 stack args (`[rsp+0x20..=0x48]`),
/// 0 XMM args, `void` return, and `a10` passed as a raw `u8` (upper 7 bytes uninitialized).
pub type Vtable20Fn = unsafe extern "system" fn(
    this: *mut c_void,
    playing_data: *mut u8,
    a3: usize,
    a4: usize,
    a5: usize,
    a6: usize,
    a7: usize,
    a8: usize,
    a9: usize,
    a10: u8,
);

/// Exact Win64 x64 ABI of `GAME_MATCH_BUILDER::vtable[1]`:
/// `bool __thiscall GAME_MATCH_BUILDER::is_watched_match(this)`
/// (`movzx eax, byte ptr [rcx + disp32]; ret`, `disp32 = 0x1DF` on FM 27.2.0).
pub type Vtable1Fn = unsafe extern "system" fn(this: *mut c_void) -> u8;

static ORIG_VTABLE20: AtomicUsize = AtomicUsize::new(0);
static ORIG_VTABLE1: AtomicUsize = AtomicUsize::new(0);
static ORIG_VTABLE1_OFFSET: AtomicU32 = AtomicU32::new(0);
static DISABLED: AtomicBool = AtomicBool::new(false);
static PLAYERS_REMAPPED: AtomicU64 = AtomicU64::new(0);
static PLAYERS_SKIPPED_SCOPE: AtomicU64 = AtomicU64::new(0);
static WARNED_MISSING_VT1: AtomicBool = AtomicBool::new(false);
static WARNED_INVALID_VT1_RET: AtomicBool = AtomicBool::new(false);
static HOT_CONFIG: OnceLock<HotConfig> = OnceLock::new();

/// Result of evaluating whether a `vtable[20]` call is in scope for remapping.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ScopeCheck {
    /// In scope — proceed to layout validation and attribute remapping.
    Allow,
    /// Out of scope (or fail-safe fallback) — leave attributes untouched (vanilla).
    Skip,
}

/// Result of validating a 69-byte attribute block before applying remaps.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LayoutCheck {
    /// All 69 bytes are zero (e.g., missing player record path) — skip cleanly without disabling.
    AllZeroSkip,
    /// `buf[0..15] <= 20` and `buf[15..69] <= 100` — layout matches FM27 expectations.
    Valid,
    /// Non-zero buffer violated expected attribute ranges — likely a game update layout shift.
    Mismatch {
        index: usize,
        value: u8,
        max_expected: u8,
    },
}

/// Outcome of processing one 69-byte attribute block.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ProcessOutcome {
    Disabled,
    SkippedByScope {
        total_skipped: u64,
    },
    SkippedAllZero,
    TrippedLayoutMismatch {
        index: usize,
        value: u8,
        max_expected: u8,
    },
    NoActiveRules,
    Remapped {
        total_players: u64,
    },
}

/// Installs the active `HotConfig` before starting the hook worker thread.
pub fn init_hot_config(cfg: HotConfig) -> Result<(), HotConfig> {
    HOT_CONFIG.set(cfg)
}

/// Registers the prologue-validated `GAME_MATCH_BUILDER::vtable[1]` watched-flag getter.
///
/// Must be called with Release ordering before exposing `vtable20_wrapper`. Passing `None`
/// leaves the getter unset so `MatchScope::WatchedOnly` fails safe by skipping remaps.
pub fn set_vtable1_getter(fn_addr: Option<usize>, flag_offset: Option<u32>) {
    ORIG_VTABLE1_OFFSET.store(flag_offset.unwrap_or(0), Ordering::Release);
    ORIG_VTABLE1.store(fn_addr.unwrap_or(0), Ordering::Release);
}

/// Returns total number of players remapped since hook startup.
pub fn players_remapped() -> u64 {
    PLAYERS_REMAPPED.load(Ordering::Relaxed)
}

/// Returns total number of match-builder player calls skipped by `scope watched_only`.
pub fn players_skipped_scope() -> u64 {
    PLAYERS_SKIPPED_SCOPE.load(Ordering::Relaxed)
}

fn emit_info(custom_logger: Option<&Logger>, msg: &str) {
    if let Some(l) = custom_logger {
        l.info(msg);
    } else {
        logger::info(msg);
    }
}

fn emit_warn(custom_logger: Option<&Logger>, msg: &str) {
    if let Some(l) = custom_logger {
        l.warn(msg);
    } else {
        logger::warn(msg);
    }
}

fn emit_error(custom_logger: Option<&Logger>, msg: &str) {
    if let Some(l) = custom_logger {
        l.error(msg);
    } else {
        logger::error(msg);
    }
}

/// Evaluates `MatchScope` before reading or mutating any attribute block.
///
/// - `MatchScope::All`: always `Allow` without invoking `query_vt1`.
/// - `MatchScope::WatchedOnly`:
///   - Requires `a10 == 0` (secondary fast guard against `mode 1..3` non-match calls).
///   - Invokes `query_vt1()` (`GAME_MATCH_BUILDER::vtable[1](this)`):
///     - `Some(1)` -> `Allow` (watched live match / scheduled spectated match / mid-match Instant Result).
///     - `Some(0)` -> `Skip` (background `FIXTURE_TO_PLAY_FULL`, pre-kickoff Instant Result, Holiday, non-match `mode 4..5`).
///     - `Some(other)` -> warn once and fail-safe `Skip`.
///     - `None` -> warn once and fail-safe `Skip`.
pub fn check_match_scope(
    scope: MatchScope,
    a10: u8,
    query_vt1: impl FnOnce() -> Option<u8>,
    warned_missing: &AtomicBool,
    warned_invalid: &AtomicBool,
    custom_logger: Option<&Logger>,
) -> ScopeCheck {
    if scope == MatchScope::All {
        return ScopeCheck::Allow;
    }
    if a10 != 0 {
        return ScopeCheck::Skip;
    }
    match query_vt1() {
        Some(1) => ScopeCheck::Allow,
        Some(0) => ScopeCheck::Skip,
        Some(other) => {
            if !warned_invalid.swap(true, Ordering::AcqRel) {
                emit_warn(
                    custom_logger,
                    &format!(
                        "scope=watched_only: GAME_MATCH_BUILDER::vtable[1] returned unexpected value {other} (expected 0 or 1) — failing safe by skipping remaps"
                    ),
                );
            }
            ScopeCheck::Skip
        }
        None => {
            if !warned_missing.swap(true, Ordering::AcqRel) {
                emit_warn(
                    custom_logger,
                    "scope=watched_only: validated GAME_MATCH_BUILDER::vtable[1] getter is unavailable — failing safe by skipping remaps (switch to 'scope all' to remap all matches)",
                );
            }
            ScopeCheck::Skip
        }
    }
}

fn record_scope_skip(skipped_counter: &AtomicU64, custom_logger: Option<&Logger>) -> u64 {
    let total_skipped = skipped_counter.fetch_add(1, Ordering::Relaxed) + 1;
    if total_skipped == 1 || total_skipped % 360 == 0 {
        emit_info(
            custom_logger,
            &format!(
                "Players skipped by scope=watched_only: {total_skipped} (background/non-watched matches kept vanilla)"
            ),
        );
    }
    total_skipped
}

/// Validates a 69-byte FM27 player attribute block:
/// - All-zero `[0u8; 69]` -> `AllZeroSkip` (never trips mismatch latch).
/// - `buf[0..15]` (position ratings) must all be `<= 20`.
/// - `buf[15..69]` (raw match attributes) must all be `<= 100`.
pub fn check_attr_block_layout(buf: &[u8; ATTR_BLOCK_LEN]) -> LayoutCheck {
    if buf.iter().all(|&b| b == 0) {
        return LayoutCheck::AllZeroSkip;
    }
    for (idx, &val) in buf[..15].iter().enumerate() {
        if val > 20 {
            return LayoutCheck::Mismatch {
                index: idx,
                value: val,
                max_expected: 20,
            };
        }
    }
    for (offset, &val) in buf[15..ATTR_BLOCK_LEN].iter().enumerate() {
        if val > 100 {
            return LayoutCheck::Mismatch {
                index: 15 + offset,
                value: val,
                max_expected: 100,
            };
        }
    }
    LayoutCheck::Valid
}

fn process_attr_block_with_cfg(
    buf: &mut [u8; ATTR_BLOCK_LEN],
    cfg: &LeverConfig,
    disabled: &AtomicBool,
    remapped_counter: &AtomicU64,
    skipped_counter: Option<&AtomicU64>,
    custom_logger: Option<&Logger>,
) -> ProcessOutcome {
    if disabled.load(Ordering::Acquire) {
        return ProcessOutcome::Disabled;
    }
    if cfg.is_empty() {
        return ProcessOutcome::NoActiveRules;
    }

    match check_attr_block_layout(buf) {
        LayoutCheck::AllZeroSkip => ProcessOutcome::SkippedAllZero,
        LayoutCheck::Mismatch {
            index,
            value,
            max_expected,
        } => {
            if !disabled.swap(true, Ordering::AcqRel) {
                emit_error(
                    custom_logger,
                    &format!(
                        "Attribute block layout mismatch — auto-disabling hook safely (slot #{index} = {value}, expected <= {max_expected})"
                    ),
                );
            }
            ProcessOutcome::TrippedLayoutMismatch {
                index,
                value,
                max_expected,
            }
        }
        LayoutCheck::Valid => {
            if !cfg.apply_in_place(buf) {
                return ProcessOutcome::NoActiveRules;
            }

            let total = remapped_counter.fetch_add(1, Ordering::Relaxed) + 1;
            if total == 1 || total % 36 == 0 {
                let skipped = skipped_counter.map_or(0, |c| c.load(Ordering::Relaxed));
                let msg = if skipped > 0 {
                    format!(
                        "Players remapped: {total} ({} channels, {} rules active, scope={}, skipped={skipped})",
                        cfg.active_channel_count(),
                        cfg.active_rule_count(),
                        cfg.scope.as_str()
                    )
                } else {
                    format!(
                        "Players remapped: {total} ({} channels, {} rules active, scope={})",
                        cfg.active_channel_count(),
                        cfg.active_rule_count(),
                        cfg.scope.as_str()
                    )
                };
                emit_info(custom_logger, &msg);
            }
            ProcessOutcome::Remapped {
                total_players: total,
            }
        }
    }
}

/// Core testable post-call processor for a 69-byte attribute block (without scope gating).
pub fn process_attr_block(
    buf: &mut [u8; ATTR_BLOCK_LEN],
    disabled: &AtomicBool,
    hot_config: &HotConfig,
    counter: &AtomicU64,
    custom_logger: Option<&Logger>,
) -> ProcessOutcome {
    if disabled.load(Ordering::Acquire) {
        return ProcessOutcome::Disabled;
    }
    let cfg = if let Some(l) = custom_logger {
        hot_config.get_active_with_logger(l)
    } else {
        hot_config.get_active()
    };
    process_attr_block_with_cfg(buf, &cfg, disabled, counter, None, custom_logger)
}

/// Core testable post-call processor evaluating `MatchScope` BEFORE layout validation or remapping.
#[allow(clippy::too_many_arguments)]
pub fn process_attr_block_with_scope(
    buf: &mut [u8; ATTR_BLOCK_LEN],
    a10: u8,
    query_vt1: impl FnOnce() -> Option<u8>,
    disabled: &AtomicBool,
    hot_config: &HotConfig,
    remapped_counter: &AtomicU64,
    skipped_counter: &AtomicU64,
    warned_missing: &AtomicBool,
    warned_invalid: &AtomicBool,
    custom_logger: Option<&Logger>,
) -> ProcessOutcome {
    if disabled.load(Ordering::Acquire) {
        return ProcessOutcome::Disabled;
    }
    let cfg = if let Some(l) = custom_logger {
        hot_config.get_active_with_logger(l)
    } else {
        hot_config.get_active()
    };
    if cfg.is_empty() {
        return ProcessOutcome::NoActiveRules;
    }
    if check_match_scope(
        cfg.scope,
        a10,
        query_vt1,
        warned_missing,
        warned_invalid,
        custom_logger,
    ) == ScopeCheck::Skip
    {
        let total_skipped = record_scope_skip(skipped_counter, custom_logger);
        return ProcessOutcome::SkippedByScope { total_skipped };
    }
    process_attr_block_with_cfg(
        buf,
        &cfg,
        disabled,
        remapped_counter,
        Some(skipped_counter),
        custom_logger,
    )
}

/// Atomically patches ONLY `vtable[20]` (8 bytes) via `VirtualProtect` + `AtomicUsize::swap`,
/// restoring the original page protection immediately afterward.
///
/// # Safety
/// `slot_addr` must be the valid 8-byte aligned address of `GAME_MATCH_BUILDER::vtable[20]`,
/// and `orig_fn` must be its original valid executable function pointer.
#[cfg(windows)]
pub unsafe fn install_vtable20_hook(slot_addr: usize, orig_fn: usize) -> Result<(), String> {
    if slot_addr == 0 || orig_fn == 0 || (slot_addr & (std::mem::align_of::<usize>() - 1)) != 0 {
        return Err(format!(
            "invalid hook target (slot={slot_addr:#x}, orig={orig_fn:#x})"
        ));
    }

    // Store original target with Release ordering BEFORE exposing `vtable20_wrapper`.
    ORIG_VTABLE20.store(orig_fn, Ordering::Release);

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
            "VirtualProtect(PAGE_READWRITE) failed for vtable[20] at {slot_addr:#x}"
        ));
    }

    let wrapper_addr = vtable20_wrapper as *const () as usize;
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
            "VirtualProtect restore returned 0 for vtable[20] at {slot_addr:#x}"
        ));
    }

    if prev != orig_fn && prev != wrapper_addr {
        ORIG_VTABLE20.store(prev, Ordering::Release);
        logger::warn(&format!(
            "vtable[20] changed concurrently during patch (expected {orig_fn:#x}, observed {prev:#x})"
        ));
    }

    Ok(())
}

/// Installs the same single-slot hook on macOS, where Mach-O constant data uses `mprotect`.
#[cfg(target_os = "macos")]
pub unsafe fn install_vtable20_hook(slot_addr: usize, orig_fn: usize) -> Result<(), String> {
    use std::ffi::c_void;
    unsafe extern "C" {
        fn getpagesize() -> i32;
        fn mprotect(addr: *mut c_void, len: usize, prot: i32) -> i32;
    }
    if slot_addr == 0 || orig_fn == 0 || slot_addr & 7 != 0 {
        return Err(format!("invalid hook target (slot={slot_addr:#x}, orig={orig_fn:#x})"));
    }
    let page_size = unsafe { getpagesize() } as usize;
    if page_size == 0 { return Err("getpagesize returned 0".into()); }
    let page = slot_addr & !(page_size - 1);
    ORIG_VTABLE20.store(orig_fn, Ordering::Release);
    if unsafe { mprotect(page as *mut c_void, page_size, 1 | 2) } != 0 {
        return Err(format!("mprotect(PROT_READ|PROT_WRITE) failed for vtable[20] at {slot_addr:#x}"));
    }
    let wrapper_addr = vtable20_wrapper as *const () as usize;
    let prev = unsafe { (&*(slot_addr as *const AtomicUsize)).swap(wrapper_addr, Ordering::AcqRel) };
    if unsafe { mprotect(page as *mut c_void, page_size, 1) } != 0 {
        logger::warn(&format!("mprotect(PROT_READ) restore failed for vtable[20] at {slot_addr:#x}"));
    }
    if prev != orig_fn && prev != wrapper_addr {
        ORIG_VTABLE20.store(prev, Ordering::Release);
        logger::warn(&format!("vtable[20] changed concurrently (expected {orig_fn:#x}, observed {prev:#x})"));
    }
    Ok(())
}

/// Compiler-emitted 10-argument Win64 return wrapper for `GAME_MATCH_BUILDER::vtable[20]`.
/// Preserves all 4 register arguments and all 6 stack arguments (including byte-only `a10: u8`)
/// with full SEH `.pdata` unwind metadata and zero shared mutable pointer globals.
#[cfg(any(windows, target_os = "macos"))]
unsafe extern "system" fn vtable20_wrapper(
    this: *mut c_void,
    playing_data: *mut u8,
    a3: usize,
    a4: usize,
    a5: usize,
    a6: usize,
    a7: usize,
    a8: usize,
    a9: usize,
    a10: u8,
) {
    let orig_addr = ORIG_VTABLE20.load(Ordering::Acquire);
    if orig_addr == 0 {
        return;
    }

    let orig: Vtable20Fn = unsafe { std::mem::transmute(orig_addr) };
    unsafe {
        orig(this, playing_data, a3, a4, a5, a6, a7, a8, a9, a10);
    }

    // Never allow a Rust panic to unwind across the C++ / MSVC vtable boundary.
    let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        post_vtable20_return(this, playing_data, a10);
    }));
}

fn query_vtable1_flag(this: *mut c_void) -> Option<u8> {
    if this.is_null() || (this as usize) < 0x10000 {
        return None;
    }
    let vt1_addr = ORIG_VTABLE1.load(Ordering::Acquire);
    if vt1_addr == 0 {
        return None;
    }
    #[cfg(windows)]
    {
        let offset = ORIG_VTABLE1_OFFSET.load(Ordering::Acquire) as usize;
        let required_bytes = if offset > 0 {
            offset.saturating_add(1)
        } else {
            std::mem::size_of::<usize>()
        };
        if !win32::is_range_readable(this as usize, required_bytes) {
            return None;
        }
    }
    let vt1: Vtable1Fn = unsafe { std::mem::transmute(vt1_addr) };
    Some(unsafe { vt1(this) })
}

fn post_vtable20_return(this: *mut c_void, playing_data: *mut u8, a10: u8) {
    if DISABLED.load(Ordering::Acquire) {
        return;
    }
    if playing_data.is_null() || (playing_data as usize) < 0x10000 {
        return;
    }
    let Some(hot_config) = HOT_CONFIG.get() else {
        return;
    };

    // Fetch active config FIRST so hot-reload keeps working even when Mod Off or all calls skip.
    let cfg = hot_config.get_active();

    // True zero-overhead passthrough when Mod Off (0 active rules): never query vtable[1],
    // never inflate skip counters/logs, and never read playing_data or latch DISABLED.
    if cfg.is_empty() {
        return;
    }

    // Evaluate MatchScope BEFORE reading playing_data or running layout validation so
    // non-match or background buffers in `scope watched_only` can never trip `DISABLED`.
    if check_match_scope(
        cfg.scope,
        a10,
        || query_vtable1_flag(this),
        &WARNED_MISSING_VT1,
        &WARNED_INVALID_VT1_RET,
        None,
    ) == ScopeCheck::Skip
    {
        let _ = record_scope_skip(&PLAYERS_SKIPPED_SCOPE, None);
        return;
    }

    let block_ptr = unsafe { playing_data.add(ATTR_BLOCK_OFFSET) };

    #[cfg(windows)]
    if !win32::is_range_readable(block_ptr as usize, ATTR_BLOCK_LEN) {
        return;
    }

    let mut buf = [0u8; ATTR_BLOCK_LEN];
    unsafe {
        std::ptr::copy_nonoverlapping(block_ptr, buf.as_mut_ptr(), ATTR_BLOCK_LEN);
    }

    let outcome = process_attr_block_with_cfg(
        &mut buf,
        &cfg,
        &DISABLED,
        &PLAYERS_REMAPPED,
        Some(&PLAYERS_SKIPPED_SCOPE),
        None,
    );
    if matches!(outcome, ProcessOutcome::Remapped { .. }) {
        unsafe {
            std::ptr::copy_nonoverlapping(buf.as_ptr(), block_ptr, ATTR_BLOCK_LEN);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use std::path::PathBuf;
    use std::time::Duration;

    static TEST_DIR_SEQ: AtomicU64 = AtomicU64::new(0);

    fn make_hot_config(cfg_content: &str) -> (PathBuf, HotConfig, Logger, PathBuf) {
        let id = TEST_DIR_SEQ.fetch_add(1, Ordering::Relaxed);
        let dir = std::env::temp_dir().join(format!("fm27_hook_test_{}_{}", std::process::id(), id));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).expect("create temp dir");
        let cfg_path = dir.join("levers.cfg");
        let log_path = dir.join("FM27EngineTuner.log");
        fs::write(&cfg_path, cfg_content).expect("write cfg");
        let (hot, _) = HotConfig::load_initial_with_interval(cfg_path, Duration::from_secs(60))
            .expect("load hot config");
        let log = Logger::new();
        log.init(&log_path).expect("init logger");
        (dir, hot, log, log_path)
    }

    #[test]
    fn valid_player_block_passes_sanity_guard_and_remaps_in_place() {
        let (dir, hot, log, log_path) =
            make_hot_config("remap 22 2.25 -75.0 -55 127\nremap 49 0.85 9.0 1 100\n");
        let disabled = AtomicBool::new(false);
        let counter = AtomicU64::new(0);

        let mut player = [60u8; 69];
        for i in 0..15 {
            player[i] = (i as u8) + 1; // valid positions 1..=15 (all <= 20)
        }
        player[22] = 80; // Passing raw 80 -> round(2.25*80 - 75) = 105
        player[49] = 100; // Acceleration raw 100 -> round(0.85*100 + 9) = 94

        let outcome = process_attr_block(&mut player, &disabled, &hot, &counter, Some(&log));
        assert_eq!(outcome, ProcessOutcome::Remapped { total_players: 1 });
        assert!(!disabled.load(Ordering::Acquire));
        assert_eq!(counter.load(Ordering::Relaxed), 1);
        // Locked position slots untouched
        for i in 0..15 {
            assert_eq!(player[i], (i as u8) + 1);
        }
        assert_eq!(player[22], 105);
        assert_eq!(player[49], 94);

        let log_txt = fs::read_to_string(&log_path).expect("read log");
        assert!(log_txt.contains("Players remapped: 1"));
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn all_zero_block_is_skipped_without_tripping_mismatch_latch() {
        let (dir, hot, log, _log_path) = make_hot_config("remap 22 2.25 -75.0 -55 127\n");
        let disabled = AtomicBool::new(false);
        let counter = AtomicU64::new(0);

        let mut zero_buf = [0u8; 69];
        let outcome = process_attr_block(&mut zero_buf, &disabled, &hot, &counter, Some(&log));
        assert_eq!(outcome, ProcessOutcome::SkippedAllZero);
        assert!(!disabled.load(Ordering::Acquire), "all-zero buffer must NOT trip DISABLED");
        assert_eq!(counter.load(Ordering::Relaxed), 0);
        assert_eq!(zero_buf, [0u8; 69]);

        // Subsequent valid player must STILL be remapped!
        let mut valid = [60u8; 69];
        for i in 0..15 {
            valid[i] = 10;
        }
        valid[22] = 80;
        let outcome2 = process_attr_block(&mut valid, &disabled, &hot, &counter, Some(&log));
        assert_eq!(outcome2, ProcessOutcome::Remapped { total_players: 1 });
        assert_eq!(valid[22], 105);

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn corrupted_non_zero_block_permanently_disables_hook_and_leaves_memory_untouched() {
        let (dir, hot, log, log_path) = make_hot_config("remap 22 2.25 -75.0 -55 127\n");
        let disabled = AtomicBool::new(false);
        let counter = AtomicU64::new(0);

        // Case A: position slot #3 > 20 triggers permanent disable
        let mut bad_pos = [60u8; 69];
        for i in 0..15 {
            bad_pos[i] = 10;
        }
        bad_pos[3] = 25;
        let snapshot = bad_pos;
        let outcome = process_attr_block(&mut bad_pos, &disabled, &hot, &counter, Some(&log));
        assert_eq!(
            outcome,
            ProcessOutcome::TrippedLayoutMismatch {
                index: 3,
                value: 25,
                max_expected: 20,
            }
        );
        assert!(disabled.load(Ordering::Acquire));
        assert_eq!(bad_pos, snapshot, "corrupted buffer must not be modified");
        assert_eq!(counter.load(Ordering::Relaxed), 0);

        // Subsequent valid player is permanently bypassed once DISABLED is latched
        let mut valid = [60u8; 69];
        for i in 0..15 {
            valid[i] = 10;
        }
        valid[22] = 80;
        let outcome2 = process_attr_block(&mut valid, &disabled, &hot, &counter, Some(&log));
        assert_eq!(outcome2, ProcessOutcome::Disabled);
        assert_eq!(valid[22], 80, "disabled hook must leave attributes untouched");

        let log_txt = fs::read_to_string(&log_path).expect("read log");
        assert!(
            log_txt.contains("[ERROR] Attribute block layout mismatch — auto-disabling hook safely"),
            "expected layout mismatch error in log, got:\n{log_txt}"
        );

        // Case B: attribute slot #22 > 100 also triggers mismatch
        let mut bad_attr = [60u8; 69];
        for i in 0..15 {
            bad_attr[i] = 20;
        }
        bad_attr[22] = 101;
        assert_eq!(
            check_attr_block_layout(&bad_attr),
            LayoutCheck::Mismatch {
                index: 22,
                value: 101,
                max_expected: 100,
            }
        );

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn logs_periodic_summary_every_36_players() {
        let (dir, hot, log, log_path) = make_hot_config("remap 22 2.0 -60.0 -30 127\n");
        let disabled = AtomicBool::new(false);
        let counter = AtomicU64::new(0);

        for _ in 0..72 {
            let mut p = [60u8; 69];
            for i in 0..15 {
                p[i] = 10;
            }
            p[22] = 70;
            let out = process_attr_block(&mut p, &disabled, &hot, &counter, Some(&log));
            assert!(matches!(out, ProcessOutcome::Remapped { .. }));
        }
        assert_eq!(counter.load(Ordering::Relaxed), 72);

        let log_txt = fs::read_to_string(&log_path).expect("read log");
        assert!(log_txt.contains("Players remapped: 1"));
        assert!(log_txt.contains("Players remapped: 36"));
        assert!(log_txt.contains("Players remapped: 72"));
        assert!(!log_txt.contains("Players remapped: 35"));

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn watched_only_scope_gates_background_and_non_match_calls_safely() {
        let (dir, hot, log, log_path) =
            make_hot_config("scope watched_only\nremap 22 2.25 -75.0 -55 127\n");
        let disabled = AtomicBool::new(false);
        let remapped = AtomicU64::new(0);
        let skipped = AtomicU64::new(0);
        let warn_missing = AtomicBool::new(false);
        let warn_invalid = AtomicBool::new(false);

        let make_player = || {
            let mut p = [60u8; 69];
            for i in 0..15 {
                p[i] = 10;
            }
            p[22] = 80;
            p
        };

        // 1. Background Full Detail / mode 4..5 (a10=0, vt1=0) -> skipped, untouched!
        let mut bg = make_player();
        let out_bg = process_attr_block_with_scope(
            &mut bg,
            0,
            || Some(0),
            &disabled,
            &hot,
            &remapped,
            &skipped,
            &warn_missing,
            &warn_invalid,
            Some(&log),
        );
        assert_eq!(out_bg, ProcessOutcome::SkippedByScope { total_skipped: 1 });
        assert_eq!(bg[22], 80);
        assert_eq!(remapped.load(Ordering::Relaxed), 0);

        // 2. Non-match mode 1..3 (a10=1) -> skipped WITHOUT even invoking vt1, and corrupted bytes
        //    in a skipped buffer MUST NOT trip DISABLED!
        let mut non_match_corrupt = [0xFFu8; 69];
        let mut vt1_called = false;
        let out_a10 = process_attr_block_with_scope(
            &mut non_match_corrupt,
            1,
            || {
                vt1_called = true;
                Some(1)
            },
            &disabled,
            &hot,
            &remapped,
            &skipped,
            &warn_missing,
            &warn_invalid,
            Some(&log),
        );
        assert_eq!(out_a10, ProcessOutcome::SkippedByScope { total_skipped: 2 });
        assert!(!vt1_called, "a10 != 0 fast guard must short-circuit before vt1");
        assert!(!disabled.load(Ordering::Acquire), "skipped buffer must never trip DISABLED");

        // 3. Live watched match (a10=0, vt1=1) -> allowed and remapped!
        let mut watched = make_player();
        let out_live = process_attr_block_with_scope(
            &mut watched,
            0,
            || Some(1),
            &disabled,
            &hot,
            &remapped,
            &skipped,
            &warn_missing,
            &warn_invalid,
            Some(&log),
        );
        assert_eq!(out_live, ProcessOutcome::Remapped { total_players: 1 });
        assert_eq!(watched[22], 105);

        // 4. Missing vtable[1] (None) -> fails safe by skipping and logs warning ONCE.
        let mut fallback_missing = make_player();
        for _ in 0..2 {
            let out = process_attr_block_with_scope(
                &mut fallback_missing,
                0,
                || None,
                &disabled,
                &hot,
                &remapped,
                &skipped,
                &warn_missing,
                &warn_invalid,
                Some(&log),
            );
            assert!(matches!(out, ProcessOutcome::SkippedByScope { .. }));
        }
        assert_eq!(fallback_missing[22], 80);

        // 5. Unexpected non-boolean vtable[1] return (Some(42)) -> fails safe and warns ONCE.
        let mut fallback_bad = make_player();
        for _ in 0..2 {
            let out = process_attr_block_with_scope(
                &mut fallback_bad,
                0,
                || Some(42),
                &disabled,
                &hot,
                &remapped,
                &skipped,
                &warn_missing,
                &warn_invalid,
                Some(&log),
            );
            assert!(matches!(out, ProcessOutcome::SkippedByScope { .. }));
        }
        assert_eq!(fallback_bad[22], 80);

        let log_txt = fs::read_to_string(&log_path).expect("read log");
        assert!(log_txt.contains("Players skipped by scope=watched_only: 1"));
        assert!(log_txt.contains("Players remapped: 1"));
        assert!(log_txt.contains("scope=watched_only, skipped=2"));
        assert_eq!(
            log_txt.matches("getter is unavailable").count(),
            1,
            "missing vtable[1] warning must emit once"
        );
        assert_eq!(
            log_txt.matches("returned unexpected value 42").count(),
            1,
            "invalid vtable[1] return warning must emit once"
        );

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn scope_all_bypasses_vtable1_query_and_hot_reloads_from_watched_only() {
        let id = TEST_DIR_SEQ.fetch_add(1, Ordering::Relaxed);
        let dir = std::env::temp_dir().join(format!("fm27_hook_scope_reload_{}_{}", std::process::id(), id));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).expect("create temp dir");
        let cfg_path = dir.join("levers.cfg");
        let log_path = dir.join("FM27EngineTuner.log");
        fs::write(&cfg_path, "scope watched_only\nremap 22 2.25 -75.0 -55 127\n").expect("write v1");

        let (hot, _) =
            HotConfig::load_initial_with_interval(cfg_path.clone(), Duration::from_millis(10))
                .expect("load hot config");
        let log = Logger::new();
        log.init(&log_path).expect("init logger");

        let disabled = AtomicBool::new(false);
        let remapped = AtomicU64::new(0);
        let skipped = AtomicU64::new(0);
        let warn_missing = AtomicBool::new(false);
        let warn_invalid = AtomicBool::new(false);

        // Under watched_only, background match (vt1=0) is skipped
        let mut p1 = [60u8; 69];
        for i in 0..15 {
            p1[i] = 10;
        }
        p1[22] = 80;
        let out1 = process_attr_block_with_scope(
            &mut p1,
            0,
            || Some(0),
            &disabled,
            &hot,
            &remapped,
            &skipped,
            &warn_missing,
            &warn_invalid,
            Some(&log),
        );
        assert_eq!(out1, ProcessOutcome::SkippedByScope { total_skipped: 1 });
        assert_eq!(p1[22], 80);

        // Hot-reload back to scope all -> vt1 must NOT even be queried and remap succeeds!
        crate::hot_reload::write_file_and_bump_mtime(
            &cfg_path,
            "scope all\nremap 22 2.25 -75.0 -55 127\n",
        );
        std::thread::sleep(Duration::from_millis(20));

        let mut vt1_called = false;
        let out2 = process_attr_block_with_scope(
            &mut p1,
            1,
            || {
                vt1_called = true;
                Some(0)
            },
            &disabled,
            &hot,
            &remapped,
            &skipped,
            &warn_missing,
            &warn_invalid,
            Some(&log),
        );
        assert!(!vt1_called, "scope all must not query vtable[1]");
        assert_eq!(out2, ProcessOutcome::Remapped { total_players: 1 });
        assert_eq!(p1[22], 105);

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn mod_off_with_watched_only_short_circuits_without_vtable1_or_layout_latch() {
        let (dir, hot, log, log_path) = make_hot_config("scope watched_only\n");
        let disabled = AtomicBool::new(false);
        let remapped = AtomicU64::new(0);
        let skipped = AtomicU64::new(0);
        let warn_missing = AtomicBool::new(false);
        let warn_invalid = AtomicBool::new(false);

        let mut corrupt_buf = [0xFFu8; 69];
        let mut vt1_called = false;
        let out = process_attr_block_with_scope(
            &mut corrupt_buf,
            0,
            || {
                vt1_called = true;
                None
            },
            &disabled,
            &hot,
            &remapped,
            &skipped,
            &warn_missing,
            &warn_invalid,
            Some(&log),
        );
        assert_eq!(out, ProcessOutcome::NoActiveRules);
        assert!(!vt1_called, "Mod Off must short-circuit before calling vtable[1]");
        assert!(!disabled.load(Ordering::Acquire), "Mod Off must never trip DISABLED");
        assert!(!warn_missing.load(Ordering::Acquire), "Mod Off must never emit vt1 warnings");
        assert_eq!(skipped.load(Ordering::Relaxed), 0);
        assert_eq!(remapped.load(Ordering::Relaxed), 0);
        assert_eq!(corrupt_buf, [0xFFu8; 69]);

        let log_txt = fs::read_to_string(&log_path).expect("read log");
        assert!(
            !log_txt.contains("Players skipped by scope=watched_only")
                && !log_txt.contains("failing safe"),
            "Mod Off must not emit scope skip/warning logs, got:\n{log_txt}"
        );

        let _ = fs::remove_dir_all(&dir);
    }

    #[cfg(windows)]
    #[test]
    fn vtable20_wrapper_forwards_all_10_args_and_patches_only_slot_20() {
        use std::sync::Mutex;

        static CAPTURED: Mutex<Option<(usize, usize, [usize; 7], u8)>> = Mutex::new(None);

        unsafe extern "system" fn fake_orig_vtable20(
            this: *mut c_void,
            playing_data: *mut u8,
            a3: usize,
            a4: usize,
            a5: usize,
            a6: usize,
            a7: usize,
            a8: usize,
            a9: usize,
            a10: u8,
        ) {
            *CAPTURED.lock().unwrap() = Some((
                this as usize,
                playing_data as usize,
                [a3, a4, a5, a6, a7, a8, a9],
                a10,
            ));
            if !playing_data.is_null() {
                // Populate a valid 69-byte vanilla player attribute block at +0x1a0
                let dst = unsafe { playing_data.add(ATTR_BLOCK_OFFSET) };
                for i in 0..15 {
                    unsafe { *dst.add(i) = 12 };
                }
                for i in 15..ATTR_BLOCK_LEN {
                    unsafe { *dst.add(i) = 60 };
                }
                unsafe { *dst.add(22) = 80 }; // Passing raw 80
            }
        }

        unsafe extern "system" fn fake_vtable1(this: *mut c_void) -> u8 {
            unsafe { *(this as *const u8).add(0x1df) }
        }

        let id = TEST_DIR_SEQ.fetch_add(1, Ordering::Relaxed);
        let dir = std::env::temp_dir().join(format!("fm27_hook_vtable_e2e_{}_{}", std::process::id(), id));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).expect("create temp dir");
        let cfg_path = dir.join("levers.cfg");
        fs::write(&cfg_path, "remap 22 2.25 -75.0 -55 127\n").expect("write cfg");
        let (hot, _) =
            HotConfig::load_initial_with_interval(cfg_path.clone(), Duration::from_millis(10))
                .expect("load hot config");
        let _ = init_hot_config(hot);

        // Construct a 25-slot synthetic vtable with sentinel values in every non-20 slot
        let mut vtable = [0usize; 25];
        for (i, slot) in vtable.iter_mut().enumerate() {
            *slot = 0xDEAD_BEEF_0000_0000usize + i;
        }
        let orig_addr = fake_orig_vtable20 as *const () as usize;
        vtable[20] = orig_addr;

        let slot20_addr = (&vtable[20] as *const usize) as usize;
        unsafe { install_vtable20_hook(slot20_addr, orig_addr) }
            .expect("atomic single-slot vtable[20] patch must succeed");

        // Verify ONLY slot 20 changed; slots 0..20 and 21..25 are untouched!
        for (i, &slot) in vtable.iter().enumerate() {
            if i == 20 {
                assert_eq!(slot, vtable20_wrapper as *const () as usize);
            } else {
                assert_eq!(slot, 0xDEAD_BEEF_0000_0000usize + i, "slot {i} was unexpectedly modified");
            }
        }

        // Invoke through patched vtable[20] with all 10 distinct arguments (default scope=all)
        let patched_fn: Vtable20Fn = unsafe { std::mem::transmute(vtable[20]) };
        let mut playing_data = vec![0xAAu8; 0x300];
        let this_ptr = 0x1234_5678usize as *mut c_void;
        let before_count = players_remapped();

        unsafe {
            patched_fn(
                this_ptr,
                playing_data.as_mut_ptr(),
                0x3333_0003,
                0x4444_0004,
                0x5555_0005,
                0x6666_0006,
                0x7777_0007,
                0x8888_0008,
                0x9999_0009,
                0xA7,
            );
        }

        let got = CAPTURED.lock().unwrap().expect("orig should have been called");
        assert_eq!(got.0, this_ptr as usize);
        assert_eq!(got.1, playing_data.as_ptr() as usize);
        assert_eq!(
            got.2,
            [
                0x3333_0003,
                0x4444_0004,
                0x5555_0005,
                0x6666_0006,
                0x7777_0007,
                0x8888_0008,
                0x9999_0009,
            ]
        );
        assert_eq!(got.3, 0xA7);

        // Verify attribute #22 was remapped from 80 -> 105, while surrounding memory remained 0xAA
        assert_eq!(playing_data[ATTR_BLOCK_OFFSET - 1], 0xAA);
        assert_eq!(playing_data[ATTR_BLOCK_OFFSET + 0], 12);
        assert_eq!(playing_data[ATTR_BLOCK_OFFSET + 22], 105);
        assert_eq!(playing_data[ATTR_BLOCK_OFFSET + ATTR_BLOCK_LEN], 0xAA);
        assert_eq!(players_remapped(), before_count + 1);

        // Null playing_data must skip cleanly without tripping DISABLED
        unsafe {
            patched_fn(this_ptr, std::ptr::null_mut(), 1, 2, 3, 4, 5, 6, 7, 1);
        }
        assert!(!DISABLED.load(Ordering::Acquire));
        assert_eq!(players_remapped(), before_count + 1);

        // End-to-end watched_only test through real vtable20_wrapper + vtable[1] getter
        set_vtable1_getter(Some(fake_vtable1 as *const () as usize), Some(0x1df));
        crate::hot_reload::write_file_and_bump_mtime(
            &cfg_path,
            "scope watched_only\nremap 22 2.25 -75.0 -55 127\n",
        );
        std::thread::sleep(Duration::from_millis(20));

        let mut fake_builder = vec![0u8; 0x200];
        let builder_ptr = fake_builder.as_mut_ptr() as *mut c_void;
        let before_skip = players_skipped_scope();

        // Background Full Detail AI vs AI: flag at +0x1df == 0, a10 == 0 -> kept vanilla (80)
        fake_builder[0x1df] = 0;
        unsafe {
            patched_fn(builder_ptr, playing_data.as_mut_ptr(), 0, 0, 0, 0, 0, 0, 0, 0);
        }
        assert_eq!(playing_data[ATTR_BLOCK_OFFSET + 22], 80);
        assert_eq!(players_skipped_scope(), before_skip + 1);

        // Non-match mode 1..3: flag == 1, a10 == 1 -> kept vanilla (80)
        fake_builder[0x1df] = 1;
        unsafe {
            patched_fn(builder_ptr, playing_data.as_mut_ptr(), 0, 0, 0, 0, 0, 0, 0, 1);
        }
        assert_eq!(playing_data[ATTR_BLOCK_OFFSET + 22], 80);
        assert_eq!(players_skipped_scope(), before_skip + 2);

        // Watched live match: flag == 1, a10 == 0 -> remapped (80 -> 105)
        unsafe {
            patched_fn(builder_ptr, playing_data.as_mut_ptr(), 0, 0, 0, 0, 0, 0, 0, 0);
        }
        assert_eq!(playing_data[ATTR_BLOCK_OFFSET + 22], 105);
        assert_eq!(players_remapped(), before_count + 2);

        let _ = fs::remove_dir_all(&dir);
    }
}
