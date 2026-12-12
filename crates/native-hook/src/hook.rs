//! Atomic single-slot vtable return wrappers with 69-byte layout sanity guard and zero
//! hand-written assembly (full MSVC `.pdata` SEH unwind tables):
//! - Plan A + `levers.cfg`: `GAME_MATCH_BUILDER::vtable[20]` (`0x184596750`, 10-arg Win64 ABI)
//! - Plan B-2 (primary universal): `MATCH_PRESSING_MANAGER_DEFENDER::vtable[1]` (`0x184838fc0`, 4-reg Win64 ABI)
//! - Plan B-1 (watched fallback): `COMMENTARY_SYSTEM::vtable[4]` (`0x1845cbaf0`, 2-reg Win64 ABI)

use std::ffi::c_void;
use std::sync::OnceLock;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, AtomicUsize, Ordering};

use fm27_tuner_core::{HeroConfig, LeverConfig, MatchScope};

use crate::flair_boost::{self, PRESSING_MANAGER_MATCH_PTR_OFFSET, PlanBSource};
use crate::hero_runtime;
use crate::hot_reload::{HotConfig, HotHeroConfig};
use crate::logger::{self, Logger};
use crate::star_gate;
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

/// Exact Win64 x64 ABI of `MATCH_PRESSING_MANAGER_DEFENDER::vtable[1]` (`0x184838fc0`):
/// 4 register args (`rcx = this`, `rdx = ctx`, `r8 = player`, `r9 = out_vec`), 0 stack args,
/// 0 XMM args, `void` return. `*(usize*)(this + 0x08) == MATCH*`.
pub type PressingVtable1Fn = unsafe extern "system" fn(
    this: *mut u8,
    ctx: *mut c_void,
    player: *mut c_void,
    out_vec: *mut c_void,
);

/// Exact Win64 x64 ABI of `COMMENTARY_SYSTEM::vtable[4]` (`0x1845cbaf0`):
/// 2 register args (`rcx = listener`, `rdx = match_ptr`), 0 stack args, 0 XMM args, `void` return.
pub type CommentaryVtable4Fn = unsafe extern "system" fn(
    listener: *mut c_void,
    match_ptr: *mut u8,
);

/// Exact Win64 x64 ABI of `GAME_MATCH_BUILDER::vtable[1]`:
/// `bool __thiscall GAME_MATCH_BUILDER::is_watched_match(this)`
/// (`movzx eax, byte ptr [rcx + disp32]; ret`, `disp32 = 0x1DF` on FM 27.2.0).
pub type Vtable1Fn = unsafe extern "system" fn(this: *mut c_void) -> u8;

static ORIG_VTABLE20: AtomicUsize = AtomicUsize::new(0);
static ORIG_VTABLE1: AtomicUsize = AtomicUsize::new(0);
static ORIG_VTABLE1_OFFSET: AtomicU32 = AtomicU32::new(0);
static ORIG_PRESSING_VT1: AtomicUsize = AtomicUsize::new(0);
static ORIG_COMMENTARY_VT4: AtomicUsize = AtomicUsize::new(0);
static DISABLED: AtomicBool = AtomicBool::new(false);
static PLAYERS_REMAPPED: AtomicU64 = AtomicU64::new(0);
static PLAYERS_SKIPPED_SCOPE: AtomicU64 = AtomicU64::new(0);
static WARNED_MISSING_VT1: AtomicBool = AtomicBool::new(false);
static WARNED_INVALID_VT1_RET: AtomicBool = AtomicBool::new(false);
static HOT_CONFIG: OnceLock<HotConfig> = OnceLock::new();
static HOT_HERO_CONFIG: OnceLock<HotHeroConfig> = OnceLock::new();

/// Result of evaluating whether a `vtable[20]` call is in scope for the `levers.cfg` mix/remap.
/// `scope` decides nothing else: Plan A, Plan B and Hero Mode act on every match (Hero Mode
/// excepts the shadow-simulator clones, `match_seed` `0x020F933B`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ScopeCheck {
    /// In scope — the mix/remap is applied.
    Allow,
    /// Out of scope (or fail-safe fallback) — the mix/remap is not applied.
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
    /// `scope watched_only` kept the `levers.cfg` mix/remap off this call (counted). On the live
    /// `vtable[20]` path the layout guard has still passed and Plan A has still run.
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

/// Installs the sibling `heroes.cfg` hot-reload holder before starting the hook worker thread.
pub fn init_hot_hero_config(cfg: HotHeroConfig) -> Result<(), HotHeroConfig> {
    HOT_HERO_CONFIG.set(cfg)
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

/// Evaluates `MatchScope` for the `levers.cfg` mix/remap of one `vtable[20]` call, without
/// reading or mutating any attribute block.
///
/// - `MatchScope::All`: always `Allow` without invoking `query_vt1`.
/// - `MatchScope::WatchedOnly`:
///   - Requires `a10 == 0` (secondary fast guard against `mode 1..3` non-match calls).
///   - Invokes `query_vt1()` (`GAME_MATCH_BUILDER::vtable[1](this)`):
///     - `Some(1)` -> `Allow` (watched live match / scheduled spectated match / mid-match Instant Result).
///     - `Some(0)` -> `Skip` (background `FIXTURE_TO_PLAY_FULL`, pre-kickoff Instant Result, Holiday, non-match `mode 4..5`).
///       "Pre-kickoff Instant Result" is UNVERIFIED: the native writers found store only 0 or 2
///       into `watcher+0xc`, no native writer was found for the `=1` skip branch, and VM, IL2CPP
///       and save-restored values were not checked. "Holiday": the flag branch is verified, the
///       downstream build path is inferred.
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
                "Players skipped by scope=watched_only: {total_skipped} (levers.cfg mix/remap not applied to background/non-watched matches)"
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

/// 69-byte layout guard, latching `disabled` (and logging once) on a mismatch.
///
/// Returns the outcome that ends the processing of this block, or `None` when the layout is
/// valid and the caller may go on.
fn guard_attr_block_layout(
    buf: &[u8; ATTR_BLOCK_LEN],
    disabled: &AtomicBool,
    custom_logger: Option<&Logger>,
) -> Option<ProcessOutcome> {
    if disabled.load(Ordering::Acquire) {
        return Some(ProcessOutcome::Disabled);
    }

    match check_attr_block_layout(buf) {
        LayoutCheck::AllZeroSkip => Some(ProcessOutcome::SkippedAllZero),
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
            Some(ProcessOutcome::TrippedLayoutMismatch {
                index,
                value,
                max_expected,
            })
        }
        LayoutCheck::Valid => None,
    }
}

/// `levers.cfg` mix/remap of a block that already passed [`guard_attr_block_layout`].
fn remap_valid_attr_block(
    buf: &mut [u8; ATTR_BLOCK_LEN],
    cfg: &LeverConfig,
    remapped_counter: &AtomicU64,
    skipped_counter: Option<&AtomicU64>,
    custom_logger: Option<&Logger>,
) -> ProcessOutcome {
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

/// 69-byte layout guard (latching `disabled` on mismatch) followed by the `levers.cfg` remap.
/// Whether a rule-less config should reach this guard at all is decided by each caller.
fn process_attr_block_with_cfg(
    buf: &mut [u8; ATTR_BLOCK_LEN],
    cfg: &LeverConfig,
    disabled: &AtomicBool,
    remapped_counter: &AtomicU64,
    skipped_counter: Option<&AtomicU64>,
    custom_logger: Option<&Logger>,
) -> ProcessOutcome {
    if let Some(stop) = guard_attr_block_layout(buf, disabled, custom_logger) {
        return stop;
    }
    remap_valid_attr_block(buf, cfg, remapped_counter, skipped_counter, custom_logger)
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
    if cfg.is_empty() {
        return ProcessOutcome::NoActiveRules;
    }
    process_attr_block_with_cfg(buf, &cfg, disabled, counter, None, custom_logger)
}

/// Process-wide state touched by the `vtable[20]` post-call path. Injected so unit tests run the
/// exact production path on synthetic memory without sharing the real statics.
pub struct Vtable20State<'a> {
    pub disabled: &'a AtomicBool,
    pub remapped: &'a AtomicU64,
    pub skipped_scope: &'a AtomicU64,
    pub warned_missing_vt1: &'a AtomicBool,
    pub warned_invalid_vt1: &'a AtomicBool,
}

/// `true` when the `vtable[20]` hook has nothing to do for this call and must stay a pure
/// passthrough: never query `vtable[1]`, never count a scope skip, never read `playing_data` and
/// never latch `DISABLED`.
///
/// That is the whole tuner off: `levers.cfg` without any rule (no mix/remap, Star ladder off)
/// AND Hero Mode not active. Hero Mode is active only with `hero_mode on` / `observe` AND at least
/// one configured player; `on` / `observe` with an empty list counts as not active, so such a
/// call is a passthrough too. `scope` plays no part. While Hero Mode is active the call still runs
/// the 69-byte layout guard, because the Plan B / Hero hooks have no layout check of their own
/// and rely on `DISABLED` latching here after a game update shifts the layout. A hero hot-added
/// mid-match after a passthrough build is written without this guard having run for that match
/// (as after switching Hero Mode on mid-match); the hero writes still check every range with
/// `VirtualQuery` first.
/// `hero_mode_active` is only evaluated when `levers.cfg` has no rule.
pub fn vtable20_is_passthrough(cfg: &LeverConfig, hero_mode_active: impl FnOnce() -> bool) -> bool {
    cfg.is_empty() && !hero_mode_active()
}

/// Everything the `vtable[20]` hook does to one player's `playing_data` after the original
/// returns: whole-tuner-off passthrough -> 69-byte layout guard -> `levers.cfg` mix/remap (the
/// only step `MatchScope` can skip) -> Plan A Star Flair Gate. One `cfg` snapshot decides all of
/// them.
///
/// A call whose remap is skipped by `scope watched_only` returns right there, without reading
/// `playing_data`, when nothing else would act on it (Star ladder off, Hero Mode not active):
/// such background / non-match buffers can never trip `DISABLED`, exactly as on `main`. With the
/// Star ladder on or Hero Mode active (on / observe with at least one configured player) the
/// skipped call still runs the layout guard (which latches `DISABLED` on a mismatch) and Plan A,
/// on the raw attributes.
///
/// Returns `None` when `playing_data` is null/implausible or not accessible.
///
/// # Safety
/// `playing_data` must be the `rdx` pointer of a `GAME_MATCH_BUILDER::vtable[20]` call (or
/// null). On Windows every read and write is `VirtualQuery`-guarded.
pub unsafe fn apply_vtable20_post_call(
    playing_data: *mut u8,
    a10: u8,
    query_vt1: impl FnOnce() -> Option<u8>,
    cfg: &LeverConfig,
    hero_mode_active: impl FnOnce() -> bool,
    state: &Vtable20State<'_>,
    custom_logger: Option<&Logger>,
) -> Option<ProcessOutcome> {
    if state.disabled.load(Ordering::Acquire) {
        return Some(ProcessOutcome::Disabled);
    }
    if playing_data.is_null() || (playing_data as usize) < 0x10000 {
        return None;
    }

    // True zero-overhead passthrough when the whole tuner is off (no levers.cfg rule, Hero Mode
    // not active): never query vtable[1], never inflate skip counters/logs, never read
    // playing_data or latch DISABLED.
    // Hero Mode is asked at most once per call, and only when the answer matters.
    let mut hero_query = Some(hero_mode_active);
    let mut hero_answer: Option<bool> = None;
    let mut hero_active = || {
        *hero_answer.get_or_insert_with(|| hero_query.take().is_some_and(|query| query()))
    };

    if vtable20_is_passthrough(cfg, &mut hero_active) {
        return Some(ProcessOutcome::NoActiveRules);
    }

    // `scope` gates the mix/remap only, so it is evaluated only when there is a mix/remap rule
    // to gate (no vtable[1] query, skip count or warning for a Star-only / Hero-only setup). The
    // verdict needs just `a10` and vtable[1], and is counted here, before playing_data is read.
    let scope_skip_total = if cfg.active_channel_count() > 0
        && check_match_scope(
            cfg.scope,
            a10,
            query_vt1,
            state.warned_missing_vt1,
            state.warned_invalid_vt1,
            custom_logger,
        ) == ScopeCheck::Skip
    {
        Some(record_scope_skip(state.skipped_scope, custom_logger))
    } else {
        None
    };

    // Remap skipped and nothing else to do for this player: leave the buffer unread (main's
    // guarantee that a scope-skipped buffer can never trip DISABLED).
    if let Some(total_skipped) = scope_skip_total
        && !cfg.star_flair.is_enabled()
        && !hero_active()
    {
        return Some(ProcessOutcome::SkippedByScope { total_skipped });
    }

    let block_ptr = unsafe { playing_data.add(ATTR_BLOCK_OFFSET) };

    #[cfg(windows)]
    if !win32::is_range_readable(block_ptr as usize, ATTR_BLOCK_LEN) {
        return None;
    }

    let mut buf = [0u8; ATTR_BLOCK_LEN];
    unsafe {
        std::ptr::copy_nonoverlapping(block_ptr, buf.as_mut_ptr(), ATTR_BLOCK_LEN);
    }
    let vanilla_snapshot = buf;

    // The layout guard runs even when `scope` skipped the remap: Plan A below, and the Plan B /
    // Hero hooks in every match, rely on `DISABLED` latching here.
    if let Some(stop) = guard_attr_block_layout(&buf, state.disabled, custom_logger) {
        return Some(stop);
    }

    let outcome = match scope_skip_total {
        Some(total_skipped) => ProcessOutcome::SkippedByScope { total_skipped },
        None => {
            let outcome = remap_valid_attr_block(
                &mut buf,
                cfg,
                state.remapped,
                Some(state.skipped_scope),
                custom_logger,
            );
            if matches!(outcome, ProcessOutcome::Remapped { .. }) {
                #[cfg(windows)]
                if !win32::is_range_writable(block_ptr as usize, ATTR_BLOCK_LEN) {
                    return None;
                }
                unsafe {
                    std::ptr::copy_nonoverlapping(buf.as_ptr(), block_ptr, ATTR_BLOCK_LEN);
                }
            }
            outcome
        }
    };

    // Plan A Star Flair Gate, on every block with a valid layout (remapped, without remap rules,
    // or with the remap skipped by `scope`): evaluates strictly on pre-remap `vanilla_snapshot` so
    // `levers.cfg` Technique/Flair remaps never corrupt eligibility; writes signed i8
    // Flair floor (`<= 100`) and match-scoped PPM bits onto `playing_data`. It reuses the SAME
    // `cfg` snapshot as the remap above, never a second (possibly hot-reloaded) read.
    if !state.disabled.load(Ordering::Acquire) && cfg.star_flair.is_enabled() {
        unsafe {
            let _ = star_gate::apply_plan_a_star_gate_to_playing_data(
                playing_data,
                &vanilla_snapshot,
                &cfg.star_flair,
                custom_logger,
            );
        }
    }

    Some(outcome)
}

/// Atomically patches ONE 8-byte vtable slot via `VirtualProtect` + `AtomicUsize::swap`,
/// restoring the original page protection immediately afterward.
#[cfg(windows)]
unsafe fn install_vtable_slot_hook(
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

    // Store original target with Release ordering BEFORE exposing the wrapper.
    orig_storage.store(orig_fn, Ordering::Release);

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

/// Atomically patches ONLY `GAME_MATCH_BUILDER::vtable[20]` (8 bytes).
///
/// # Safety
/// `slot_addr` must be the valid 8-byte aligned address of `GAME_MATCH_BUILDER::vtable[20]`,
/// and `orig_fn` must be its original valid executable function pointer.
#[cfg(windows)]
pub unsafe fn install_vtable20_hook(slot_addr: usize, orig_fn: usize) -> Result<(), String> {
    unsafe {
        install_vtable_slot_hook(
            slot_addr,
            orig_fn,
            &ORIG_VTABLE20,
            vtable20_wrapper as *const () as usize,
            "GAME_MATCH_BUILDER::vtable[20]",
        )
    }
}

/// Atomically patches ONLY `MATCH_PRESSING_MANAGER_DEFENDER::vtable[1]` (Plan B-2 primary).
///
/// # Safety
/// `slot_addr` must be the valid 8-byte aligned address of `vtable[1]`, and `orig_fn` its original target.
#[cfg(windows)]
pub unsafe fn install_pressing_vtable1_hook(slot_addr: usize, orig_fn: usize) -> Result<(), String> {
    unsafe {
        install_vtable_slot_hook(
            slot_addr,
            orig_fn,
            &ORIG_PRESSING_VT1,
            vtable_pressing1_wrapper as *const () as usize,
            "MATCH_PRESSING_MANAGER_DEFENDER::vtable[1]",
        )
    }
}

/// Atomically patches ONLY `COMMENTARY_SYSTEM::vtable[4]` (Plan B-1 watched-match fallback).
///
/// # Safety
/// `slot_addr` must be the valid 8-byte aligned address of `vtable[4]`, and `orig_fn` its original target.
#[cfg(windows)]
pub unsafe fn install_commentary_vtable4_hook(
    slot_addr: usize,
    orig_fn: usize,
) -> Result<(), String> {
    unsafe {
        install_vtable_slot_hook(
            slot_addr,
            orig_fn,
            &ORIG_COMMENTARY_VT4,
            vtable_commentary4_wrapper as *const () as usize,
            "COMMENTARY_SYSTEM::vtable[4]",
        )
    }
}

/// Compiler-emitted 10-argument Win64 return wrapper for `GAME_MATCH_BUILDER::vtable[20]`.
/// Preserves all 4 register arguments and all 6 stack arguments (including byte-only `a10: u8`)
/// with full SEH `.pdata` unwind metadata and zero shared mutable pointer globals.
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

    let state = Vtable20State {
        disabled: &DISABLED,
        remapped: &PLAYERS_REMAPPED,
        skipped_scope: &PLAYERS_SKIPPED_SCOPE,
        warned_missing_vt1: &WARNED_MISSING_VT1,
        warned_invalid_vt1: &WARNED_INVALID_VT1_RET,
    };
    unsafe {
        let _ = apply_vtable20_post_call(
            playing_data,
            a10,
            || query_vtable1_flag(this),
            &cfg,
            hero_mode_is_active,
            &state,
            None,
        );
    }
}

/// `true` while sibling `heroes.cfg` asks Hero Mode to act (`on` or `observe`) on at least one
/// configured player. Its only caller is the `vtable[20]` passthrough / layout-guard decision;
/// hero restores never depend on it (the Plan B hooks run them from `has_active_snapshots`).
fn hero_mode_is_active() -> bool {
    HOT_HERO_CONFIG
        .get()
        .is_some_and(|h| h.get_active().is_runtime_active())
}

/// Compiler-emitted 4-register Win64 return wrapper for Plan B-2
/// `MATCH_PRESSING_MANAGER_DEFENDER::vtable[1]` (`0x184838fc0`).
unsafe extern "system" fn vtable_pressing1_wrapper(
    this: *mut u8,
    ctx: *mut c_void,
    player: *mut c_void,
    out_vec: *mut c_void,
) {
    let orig_addr = ORIG_PRESSING_VT1.load(Ordering::Acquire);
    if orig_addr == 0 {
        return;
    }

    let orig: PressingVtable1Fn = unsafe { std::mem::transmute(orig_addr) };
    unsafe {
        orig(this, ctx, player, out_vec);
    }

    let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        post_pressing_vtable1_return(this);
    }));
}

fn post_pressing_vtable1_return(this: *mut u8) {
    if this.is_null() || (this as usize) < 0x10000 {
        return;
    }

    let match_ptr_slot = unsafe { this.add(PRESSING_MANAGER_MATCH_PTR_OFFSET) };
    #[cfg(windows)]
    if !win32::is_range_readable(match_ptr_slot as usize, std::mem::size_of::<usize>()) {
        return;
    }
    let match_ptr = unsafe { std::ptr::read_unaligned(match_ptr_slot as *const usize) as *mut u8 };

    // If DISABLED latched mid-match, restore any previously boosted heroes before returning!
    if DISABLED.load(Ordering::Acquire) {
        if hero_runtime::has_active_snapshots() {
            unsafe {
                let _ = hero_runtime::restore_match_if_needed(match_ptr, None);
            }
        }
        return;
    }

    run_plan_b_post_call(match_ptr, PlanBSource::B2Pressing);
}

/// Compiler-emitted 2-register Win64 return wrapper for Plan B-1
/// `COMMENTARY_SYSTEM::vtable[4]` (`0x1845cbaf0`).
unsafe extern "system" fn vtable_commentary4_wrapper(
    listener: *mut c_void,
    match_ptr: *mut u8,
) {
    let orig_addr = ORIG_COMMENTARY_VT4.load(Ordering::Acquire);
    if orig_addr == 0 {
        return;
    }

    let orig: CommentaryVtable4Fn = unsafe { std::mem::transmute(orig_addr) };
    unsafe {
        orig(listener, match_ptr);
    }

    let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        post_commentary_vtable4_return(match_ptr);
    }));
}

fn post_commentary_vtable4_return(match_ptr: *mut u8) {
    if match_ptr.is_null() || (match_ptr as usize) < 0x10000 {
        return;
    }

    // If DISABLED latched mid-match, restore any previously boosted heroes before returning!
    if DISABLED.load(Ordering::Acquire) {
        if hero_runtime::has_active_snapshots() {
            unsafe {
                let _ = hero_runtime::restore_match_if_needed(match_ptr, None);
            }
        }
        return;
    }

    run_plan_b_post_call(match_ptr, PlanBSource::B1Commentary);
}

/// Binds the live `levers.cfg` / `heroes.cfg` snapshots to [`apply_plan_b_post_call`].
fn run_plan_b_post_call(match_ptr: *mut u8, source: PlanBSource) {
    let hero_cfg = HOT_HERO_CONFIG.get().map(|h| h.get_active());
    let star_cfg = HOT_CONFIG.get().map(|h| h.get_active());
    unsafe {
        apply_plan_b_post_call(
            match_ptr,
            source,
            star_cfg.as_deref(),
            hero_cfg.as_deref(),
            None,
        );
    }
}

/// Shared post-call body of both Plan B hook points: Hero Mode -> Plan B Star Tiers (skipping
/// the players Hero Mode already handles).
///
/// `levers.cfg` `scope` is not consulted: it gates the `vtable[20]` mix/remap only, and Plan B
/// and Hero Mode act on every match (Hero Mode excepts the shadow-simulator clones,
/// `match_seed` `0x020F933B`). Plan B and Hero Mode also act on the `MATCH` of replay and
/// highlight viewers.
///
/// # Safety
/// `match_ptr` must be the `MATCH*` seen by the hook (or null/implausible). Every access is
/// `VirtualQuery`-guarded inside `hero_runtime` / `flair_boost`.
pub unsafe fn apply_plan_b_post_call(
    match_ptr: *mut u8,
    source: PlanBSource,
    levers: Option<&LeverConfig>,
    heroes: Option<&HeroConfig>,
    custom_logger: Option<&Logger>,
) {
    if match_ptr.is_null() || (match_ptr as usize) < 0x10000 {
        return;
    }

    // The snapshot check keeps restores running after the last hero is removed from the config.
    let run_hero =
        heroes.is_some_and(|h| h.is_runtime_active()) || hero_runtime::has_active_snapshots();
    let run_star = levers.is_some_and(|c| match source {
        PlanBSource::B2Pressing => c.star_flair.mode.uses_plan_b2(),
        PlanBSource::B1Commentary => c.star_flair.mode.uses_plan_b1(),
    });

    if !run_hero && !run_star {
        return;
    }

    let handled_heroes = if run_hero {
        if let Some(hcfg) = heroes {
            unsafe { hero_runtime::apply_hero_mode_to_match(match_ptr, hcfg, source, custom_logger) }
        } else {
            unsafe {
                let _ = hero_runtime::restore_match_if_needed(match_ptr, custom_logger);
            }
            Vec::new()
        }
    } else {
        Vec::new()
    };

    if run_star {
        if let Some(cfg) = levers {
            unsafe {
                let _ = flair_boost::apply_plan_b_to_match_excluding(
                    match_ptr,
                    &cfg.star_flair,
                    source,
                    &handled_heroes,
                    custom_logger,
                );
            }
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

    /// Synthetic `playing_data` holding `block` at `ATTR_BLOCK_OFFSET`, zero elsewhere.
    fn playing_data_with_block(block: [u8; ATTR_BLOCK_LEN]) -> Vec<u8> {
        let mut pd = vec![0u8; ATTR_BLOCK_OFFSET + ATTR_BLOCK_LEN + 0x40];
        pd[ATTR_BLOCK_OFFSET..ATTR_BLOCK_OFFSET + ATTR_BLOCK_LEN].copy_from_slice(&block);
        pd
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
        let state = Vtable20State {
            disabled: &disabled,
            remapped: &remapped,
            skipped_scope: &skipped,
            warned_missing_vt1: &warn_missing,
            warned_invalid_vt1: &warn_invalid,
        };
        // The production path, with the config read the way `post_vtable20_return` reads it.
        let run = |pd: &mut Vec<u8>, a10: u8, query_vt1: &mut dyn FnMut() -> Option<u8>| unsafe {
            apply_vtable20_post_call(
                pd.as_mut_ptr(),
                a10,
                query_vt1,
                &hot.get_active_with_logger(&log),
                || false,
                &state,
                Some(&log),
            )
        };

        let make_player = || {
            let mut p = [60u8; 69];
            for i in 0..15 {
                p[i] = 10;
            }
            p[22] = 80;
            playing_data_with_block(p)
        };

        // 1. Background Full Detail / mode 4..5 (a10=0, vt1=0) -> skipped, untouched!
        let mut bg = make_player();
        let out_bg = run(&mut bg, 0, &mut || Some(0));
        assert_eq!(out_bg, Some(ProcessOutcome::SkippedByScope { total_skipped: 1 }));
        assert_eq!(bg[ATTR_BLOCK_OFFSET + 22], 80);
        assert_eq!(remapped.load(Ordering::Relaxed), 0);

        // 2. Non-match mode 1..3 (a10=1) -> skipped WITHOUT even invoking vt1, and corrupted bytes
        //    in a skipped buffer MUST NOT trip DISABLED!
        let mut non_match_corrupt = playing_data_with_block([0xFFu8; 69]);
        let mut vt1_called = false;
        let out_a10 = run(&mut non_match_corrupt, 1, &mut || {
            vt1_called = true;
            Some(1)
        });
        assert_eq!(out_a10, Some(ProcessOutcome::SkippedByScope { total_skipped: 2 }));
        assert!(!vt1_called, "a10 != 0 fast guard must short-circuit before vt1");
        assert!(!disabled.load(Ordering::Acquire), "skipped buffer must never trip DISABLED");

        // 3. Live watched match (a10=0, vt1=1) -> allowed and remapped!
        let mut watched = make_player();
        let out_live = run(&mut watched, 0, &mut || Some(1));
        assert_eq!(out_live, Some(ProcessOutcome::Remapped { total_players: 1 }));
        assert_eq!(watched[ATTR_BLOCK_OFFSET + 22], 105);

        // 4. Missing vtable[1] (None) -> fails safe by skipping and logs warning ONCE.
        let mut fallback_missing = make_player();
        for _ in 0..2 {
            let out = run(&mut fallback_missing, 0, &mut || None);
            assert!(matches!(out, Some(ProcessOutcome::SkippedByScope { .. })));
        }
        assert_eq!(fallback_missing[ATTR_BLOCK_OFFSET + 22], 80);

        // 5. Unexpected non-boolean vtable[1] return (Some(42)) -> fails safe and warns ONCE.
        let mut fallback_bad = make_player();
        for _ in 0..2 {
            let out = run(&mut fallback_bad, 0, &mut || Some(42));
            assert!(matches!(out, Some(ProcessOutcome::SkippedByScope { .. })));
        }
        assert_eq!(fallback_bad[ATTR_BLOCK_OFFSET + 22], 80);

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
        let state = Vtable20State {
            disabled: &disabled,
            remapped: &remapped,
            skipped_scope: &skipped,
            warned_missing_vt1: &warn_missing,
            warned_invalid_vt1: &warn_invalid,
        };

        // Under watched_only, background match (vt1=0) is skipped
        let mut block = [60u8; 69];
        for i in 0..15 {
            block[i] = 10;
        }
        block[22] = 80;
        let mut p1 = playing_data_with_block(block);
        let out1 = unsafe {
            apply_vtable20_post_call(
                p1.as_mut_ptr(),
                0,
                || Some(0),
                &hot.get_active_with_logger(&log),
                || false,
                &state,
                Some(&log),
            )
        };
        assert_eq!(out1, Some(ProcessOutcome::SkippedByScope { total_skipped: 1 }));
        assert_eq!(p1[ATTR_BLOCK_OFFSET + 22], 80);

        // Hot-reload back to scope all -> vt1 must NOT even be queried and remap succeeds!
        crate::hot_reload::write_file_and_bump_mtime(
            &cfg_path,
            "scope all\nremap 22 2.25 -75.0 -55 127\n",
        );
        std::thread::sleep(Duration::from_millis(20));

        let mut vt1_called = false;
        let out2 = unsafe {
            apply_vtable20_post_call(
                p1.as_mut_ptr(),
                1,
                || {
                    vt1_called = true;
                    Some(0)
                },
                &hot.get_active_with_logger(&log),
                || false,
                &state,
                Some(&log),
            )
        };
        assert!(!vt1_called, "scope all must not query vtable[1]");
        assert_eq!(out2, Some(ProcessOutcome::Remapped { total_players: 1 }));
        assert_eq!(p1[ATTR_BLOCK_OFFSET + 22], 105);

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

        let state = Vtable20State {
            disabled: &disabled,
            remapped: &remapped,
            skipped_scope: &skipped,
            warned_missing_vt1: &warn_missing,
            warned_invalid_vt1: &warn_invalid,
        };

        let mut corrupt_pd = playing_data_with_block([0xFFu8; 69]);
        let mut vt1_called = false;
        let out = unsafe {
            apply_vtable20_post_call(
                corrupt_pd.as_mut_ptr(),
                0,
                || {
                    vt1_called = true;
                    None
                },
                &hot.get_active_with_logger(&log),
                || false,
                &state,
                Some(&log),
            )
        };
        assert_eq!(out, Some(ProcessOutcome::NoActiveRules));
        assert!(!vt1_called, "Mod Off must short-circuit before calling vtable[1]");
        assert!(!disabled.load(Ordering::Acquire), "Mod Off must never trip DISABLED");
        assert!(!warn_missing.load(Ordering::Acquire), "Mod Off must never emit vt1 warnings");
        assert_eq!(skipped.load(Ordering::Relaxed), 0);
        assert_eq!(remapped.load(Ordering::Relaxed), 0);
        assert_eq!(corrupt_pd, playing_data_with_block([0xFFu8; 69]));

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

    #[cfg(windows)]
    #[test]
    fn plan_b2_pressing_and_plan_b1_commentary_wrappers_forward_exact_args() {
        use std::sync::Mutex;

        static B2_CAPTURED: Mutex<Option<(usize, usize, usize, usize)>> = Mutex::new(None);
        static B1_CAPTURED: Mutex<Option<(usize, usize)>> = Mutex::new(None);

        unsafe extern "system" fn fake_pressing_vt1(
            this: *mut u8,
            ctx: *mut c_void,
            player: *mut c_void,
            out_vec: *mut c_void,
        ) {
            *B2_CAPTURED.lock().unwrap() =
                Some((this as usize, ctx as usize, player as usize, out_vec as usize));
        }

        unsafe extern "system" fn fake_commentary_vt4(
            listener: *mut c_void,
            match_ptr: *mut u8,
        ) {
            *B1_CAPTURED.lock().unwrap() = Some((listener as usize, match_ptr as usize));
        }

        let mut pressing_vt = [0xCAFE_0000usize; 6];
        let orig_b2 = fake_pressing_vt1 as *const () as usize;
        pressing_vt[1] = orig_b2;
        unsafe { install_pressing_vtable1_hook((&pressing_vt[1] as *const usize) as usize, orig_b2) }
            .expect("B-2 slot patch must succeed");
        assert_eq!(pressing_vt[0], 0xCAFE_0000);
        assert_eq!(pressing_vt[1], vtable_pressing1_wrapper as *const () as usize);
        assert_eq!(pressing_vt[2], 0xCAFE_0000);

        let mut fake_mgr = [0usize; 4]; // this + 0x08 == 0 (null match ptr -> safe skip)
        let b2_fn: PressingVtable1Fn = unsafe { std::mem::transmute(pressing_vt[1]) };
        unsafe {
            b2_fn(
                fake_mgr.as_mut_ptr() as *mut u8,
                0x1111 as *mut c_void,
                0x2222 as *mut c_void,
                0x3333 as *mut c_void,
            );
        }
        assert_eq!(
            *B2_CAPTURED.lock().unwrap(),
            Some((fake_mgr.as_ptr() as usize, 0x1111, 0x2222, 0x3333))
        );

        let mut comm_vt = [0xBEEF_0000usize; 8];
        let orig_b1 = fake_commentary_vt4 as *const () as usize;
        comm_vt[4] = orig_b1;
        unsafe { install_commentary_vtable4_hook((&comm_vt[4] as *const usize) as usize, orig_b1) }
            .expect("B-1 slot patch must succeed");
        assert_eq!(comm_vt[3], 0xBEEF_0000);
        assert_eq!(comm_vt[4], vtable_commentary4_wrapper as *const () as usize);
        assert_eq!(comm_vt[5], 0xBEEF_0000);

        let b1_fn: CommentaryVtable4Fn = unsafe { std::mem::transmute(comm_vt[4]) };
        unsafe {
            b1_fn(0x4444 as *mut c_void, std::ptr::null_mut());
        }
        assert_eq!(*B1_CAPTURED.lock().unwrap(), Some((0x4444, 0)));
    }

    // ---- `scope` gates the levers.cfg mix/remap only (Plan A, Plan B, Hero Mode run in every match;
    //      Hero Mode excepts the shadow-simulator clones, `match_seed` `0x020F933B`) ----

    use crate::flair_boost::{
        MATCH_AWAY_TEAM_OFFSET, MATCH_HOME_TEAM_OFFSET, MATCH_SEED_OFFSET, MP_CA_OFFSET,
        MP_CURRENT_REP_OFFSET, MP_EFF_FLAIR_OFFSET, MP_FLAIR_ROLLED_OFFSET, MP_FLAIR_SIGNED_OFFSET,
        MP_GK_POS_OFFSET, MP_LAST_REFRESH_TICK_OFFSET, MP_PA_OFFSET, MP_PPM_OFFSET,
        MP_STATUS_OFFSET, TEAM_COUNT_OFFSET, TEAM_PLAYERS_OFFSET,
    };
    use crate::hero_runtime::{
        MATCH_CLOCK_OFFSET, MATCH_TICK_OFFSET, MP_DRIB_ROLLED_OFFSET, MP_FT_ROLLED_OFFSET,
        MP_SALT_OFFSET, MP_UID_OFFSET,
    };
    use fm27_tuner_core::{
        HeroMode, HeroPlayerEntry, HeroPresetKind, PPM_BIT_PMOO, PPM_BIT_PMTT,
    };

    fn make_test_logger(tag: &str) -> (PathBuf, Logger, PathBuf) {
        let id = TEST_DIR_SEQ.fetch_add(1, Ordering::Relaxed);
        let dir = std::env::temp_dir().join(format!("fm27_hook_{tag}_{}_{}", std::process::id(), id));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).expect("create temp dir");
        let log_path = dir.join("FM27EngineTuner.log");
        let log = Logger::new();
        log.init(&log_path).expect("init logger");
        (dir, log, log_path)
    }

    /// Private copies of the `vtable[20]` statics so tests never touch (or race on) the real ones.
    struct TestVt20State {
        disabled: AtomicBool,
        remapped: AtomicU64,
        skipped: AtomicU64,
        warned_missing: AtomicBool,
        warned_invalid: AtomicBool,
    }

    impl TestVt20State {
        fn new() -> Self {
            Self {
                disabled: AtomicBool::new(false),
                remapped: AtomicU64::new(0),
                skipped: AtomicU64::new(0),
                warned_missing: AtomicBool::new(false),
                warned_invalid: AtomicBool::new(false),
            }
        }

        fn view(&self) -> Vtable20State<'_> {
            Vtable20State {
                disabled: &self.disabled,
                remapped: &self.remapped,
                skipped_scope: &self.skipped,
                warned_missing_vt1: &self.warned_missing,
                warned_invalid_vt1: &self.warned_invalid,
            }
        }
    }

    /// Synthetic `playing_data` of a T2 star: vanilla Flair 84 / Technique 82, CA 162, PA 175,
    /// Current Rep 7600 (default T2 -> live Flair floor 88, `PMtt | PMoo`).
    fn make_star_playing_data() -> Vec<u8> {
        let mut pd = vec![0u8; 0x1000];
        let block = &mut pd[ATTR_BLOCK_OFFSET..ATTR_BLOCK_OFFSET + ATTR_BLOCK_LEN];
        block.fill(55);
        block[..15].fill(1);
        block[12] = 20;
        block[star_gate::ATTR_IDX_FLAIR] = 84;
        block[star_gate::ATTR_IDX_TECHNIQUE] = 82;
        pd[star_gate::PA_OFFSET..star_gate::PA_OFFSET + 2].copy_from_slice(&175u16.to_le_bytes());
        pd[star_gate::CURRENT_REPUTATION_OFFSET..star_gate::CURRENT_REPUTATION_OFFSET + 2]
            .copy_from_slice(&7600u16.to_le_bytes());
        pd[star_gate::CA_OFFSET..star_gate::CA_OFFSET + 2].copy_from_slice(&162u16.to_le_bytes());
        pd
    }

    fn read_pd_ppm(pd: &[u8]) -> u64 {
        u64::from_le_bytes(
            pd[star_gate::PPM_BITMASK_OFFSET..star_gate::PPM_BITMASK_OFFSET + 8]
                .try_into()
                .unwrap(),
        )
    }

    #[test]
    fn vtable20_scope_skipped_player_keeps_remap_bytes_and_still_gets_plan_a() {
        let (dir, log, log_path) = make_test_logger("vt20_scope_plan_a");
        // Flair (#41) is remapped as well, so the Flair byte of a skipped player shows which stage
        // wrote it: watched = remap (84 -> 94, above the T2 floor), skipped = Plan A floor on the
        // raw 84 (-> 88).
        let cfg = LeverConfig::parse_strict(
            "scope watched_only\nremap 22 2.25 -75.0 -55 127\nremap 41 1.0 10.0 1 100\nstar_flair_mode plan_a\n",
        )
        .expect("scope + remap + star_flair must parse together");
        let st = TestVt20State::new();
        let vanilla = make_star_playing_data();

        // What a scope-skipped star must look like: no remap byte changed, Plan A alone applied
        // on the raw attributes (signed Flair floor 88 + `PMtt | PMoo`).
        let mut plan_a_only = vanilla.clone();
        plan_a_only[ATTR_BLOCK_OFFSET + star_gate::ATTR_IDX_FLAIR] = 88;
        plan_a_only[star_gate::PPM_BITMASK_OFFSET..star_gate::PPM_BITMASK_OFFSET + 8]
            .copy_from_slice(&(PPM_BIT_PMTT | PPM_BIT_PMOO).to_le_bytes());

        // 1. Background Full Detail AI vs AI (a10=0, vt1=0): the remap is skipped and counted,
        //    Plan A still applies.
        let mut bg = vanilla.clone();
        let out_bg = unsafe {
            apply_vtable20_post_call(bg.as_mut_ptr(), 0, || Some(0), &cfg, || false, &st.view(), Some(&log))
        };
        assert_eq!(out_bg, Some(ProcessOutcome::SkippedByScope { total_skipped: 1 }));
        assert_eq!(bg[ATTR_BLOCK_OFFSET + 22], 55, "scope-skipped remap byte must stay raw");
        assert_eq!(
            bg[ATTR_BLOCK_OFFSET + star_gate::ATTR_IDX_FLAIR],
            88,
            "Plan A floor must land on the raw Flair 84, not on the remapped 94"
        );
        assert_eq!(read_pd_ppm(&bg), PPM_BIT_PMTT | PPM_BIT_PMOO);
        assert_eq!(bg, plan_a_only, "a scope-skipped star changes by Plan A only");
        assert_eq!(st.skipped.load(Ordering::Relaxed), 1);
        assert_eq!(st.remapped.load(Ordering::Relaxed), 0);

        // 2. Non-match mode 1..3 (a10=1): remap skipped without querying vtable[1]; Plan A applies.
        let mut non_match = vanilla.clone();
        let mut vt1_called = false;
        let out_a10 = unsafe {
            apply_vtable20_post_call(
                non_match.as_mut_ptr(),
                1,
                || {
                    vt1_called = true;
                    Some(1)
                },
                &cfg,
                || false,
                &st.view(),
                Some(&log),
            )
        };
        assert_eq!(out_a10, Some(ProcessOutcome::SkippedByScope { total_skipped: 2 }));
        assert!(!vt1_called);
        assert_eq!(non_match, plan_a_only);

        // 3. Getter unavailable: the remap fails safe (skipped); Plan A applies.
        let mut missing = vanilla.clone();
        let out_missing = unsafe {
            apply_vtable20_post_call(missing.as_mut_ptr(), 0, || None, &cfg, || false, &st.view(), Some(&log))
        };
        assert_eq!(out_missing, Some(ProcessOutcome::SkippedByScope { total_skipped: 3 }));
        assert_eq!(missing, plan_a_only);
        assert_eq!(st.remapped.load(Ordering::Relaxed), 0);

        // 4. Watched match (a10=0, vt1=1): remap + Plan A both apply, from the same config snapshot.
        let mut watched = vanilla.clone();
        let out_watched = unsafe {
            apply_vtable20_post_call(watched.as_mut_ptr(), 0, || Some(1), &cfg, || false, &st.view(), Some(&log))
        };
        assert_eq!(out_watched, Some(ProcessOutcome::Remapped { total_players: 1 }));
        assert_eq!(watched[ATTR_BLOCK_OFFSET + 22], 49); // round(2.25 * 55 - 75)
        assert_eq!(watched[ATTR_BLOCK_OFFSET + star_gate::ATTR_IDX_FLAIR], 94); // remapped 84 + 10 >= floor 88
        assert_eq!(read_pd_ppm(&watched), PPM_BIT_PMTT | PPM_BIT_PMOO);
        assert_eq!(st.skipped.load(Ordering::Relaxed), 3);

        // 5. Star ladder WITHOUT any mix/remap rule: `scope` has nothing to gate, so it is not
        //    evaluated at all (no vtable[1] query, no skip count) and Plan A runs in every match.
        let star_only = LeverConfig::parse_strict("scope watched_only\nstar_flair_mode plan_a\n")
            .expect("scope + star_flair_mode must parse");
        let st_star = TestVt20State::new();
        let mut bg_star = vanilla.clone();
        let mut vt1_called_star = false;
        let out_bg_star = unsafe {
            apply_vtable20_post_call(
                bg_star.as_mut_ptr(),
                0,
                || {
                    vt1_called_star = true;
                    Some(0)
                },
                &star_only,
                || false,
                &st_star.view(),
                Some(&log),
            )
        };
        assert_eq!(out_bg_star, Some(ProcessOutcome::NoActiveRules));
        assert!(!vt1_called_star, "no mix/remap rule: scope must not query vtable[1]");
        assert_eq!(st_star.skipped.load(Ordering::Relaxed), 0);
        assert_eq!(bg_star, plan_a_only);

        // 6. `scope all`: vtable[1] is never queried and every match gets remap + Plan A.
        let all_cfg = LeverConfig::parse_strict(
            "remap 22 2.25 -75.0 -55 127\nremap 41 1.0 10.0 1 100\nstar_flair_mode plan_a\n",
        )
        .expect("scope all config");
        let st_all = TestVt20State::new();
        let mut any = vanilla.clone();
        let mut vt1_called_all = false;
        let out_all = unsafe {
            apply_vtable20_post_call(
                any.as_mut_ptr(),
                1,
                || {
                    vt1_called_all = true;
                    Some(0)
                },
                &all_cfg,
                || false,
                &st_all.view(),
                Some(&log),
            )
        };
        assert!(!vt1_called_all, "scope all must not query vtable[1]");
        assert_eq!(out_all, Some(ProcessOutcome::Remapped { total_players: 1 }));
        assert_eq!(any, watched, "scope all result equals the watched result of watched_only");
        assert_eq!(st_all.skipped.load(Ordering::Relaxed), 0);

        let log_txt = fs::read_to_string(&log_path).expect("read log");
        assert_eq!(log_txt.matches("getter is unavailable").count(), 1);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn vtable20_scope_skip_is_not_a_passthrough_for_the_layout_fuse() {
        let (dir, log, log_path) = make_test_logger("vt20_scope_fuse");
        // Remap-only user (no Star ladder, Hero Mode off) under `scope watched_only`.
        let cfg = LeverConfig::parse_strict("scope watched_only\nremap 22 2.25 -75.0 -55 127\n")
            .expect("remap-only watched_only");
        let st = TestVt20State::new();
        let vanilla = make_star_playing_data();

        // 1. Healthy scope-skipped player: byte-identical and counted (same as main).
        let mut bg = vanilla.clone();
        let out_bg = unsafe {
            apply_vtable20_post_call(bg.as_mut_ptr(), 0, || Some(0), &cfg, || false, &st.view(), Some(&log))
        };
        assert_eq!(out_bg, Some(ProcessOutcome::SkippedByScope { total_skipped: 1 }));
        assert_eq!(bg, vanilla);

        // 2. All-zero scope-skipped block (missing player record): counted like any skipped call,
        //    never read, nothing written, never latches (same as main).
        let mut zero = vanilla.clone();
        zero[ATTR_BLOCK_OFFSET..ATTR_BLOCK_OFFSET + ATTR_BLOCK_LEN].fill(0);
        let zero_before = zero.clone();
        let out_zero = unsafe {
            apply_vtable20_post_call(zero.as_mut_ptr(), 0, || Some(0), &cfg, || false, &st.view(), Some(&log))
        };
        assert_eq!(out_zero, Some(ProcessOutcome::SkippedByScope { total_skipped: 2 }));
        assert_eq!(zero, zero_before);
        assert!(!st.disabled.load(Ordering::Acquire));

        // 3. Scope-skipped buffer that fails the layout guard while nothing else would act on
        //    it (Star ladder off, Hero Mode off): main's guarantee holds, the buffer is never
        //    read and can never trip DISABLED.
        let mut corrupt = vanilla.clone();
        corrupt[ATTR_BLOCK_OFFSET..ATTR_BLOCK_OFFSET + ATTR_BLOCK_LEN].fill(0xFF);
        let corrupt_before = corrupt.clone();
        let out_quiet = unsafe {
            apply_vtable20_post_call(corrupt.as_mut_ptr(), 0, || Some(0), &cfg, || false, &st.view(), Some(&log))
        };
        assert_eq!(out_quiet, Some(ProcessOutcome::SkippedByScope { total_skipped: 3 }));
        assert!(!st.disabled.load(Ordering::Acquire), "remap-only scope skip must never latch");
        assert_eq!(corrupt, corrupt_before);

        // 3b. Same buffer while Hero Mode is active: the Plan B / Hero hooks rely on this fuse,
        //     so the 69-byte guard still runs and latches DISABLED (and never writes).
        let out_corrupt = unsafe {
            apply_vtable20_post_call(corrupt.as_mut_ptr(), 0, || Some(0), &cfg, || true, &st.view(), Some(&log))
        };
        assert_eq!(
            out_corrupt,
            Some(ProcessOutcome::TrippedLayoutMismatch {
                index: 0,
                value: 0xFF,
                max_expected: 20,
            })
        );
        assert!(st.disabled.load(Ordering::Acquire), "scope-skipped layout mismatch must latch DISABLED");
        assert_eq!(corrupt, corrupt_before);

        // 4. Once latched, a watched player is left alone too.
        let mut watched = vanilla.clone();
        let out_latched = unsafe {
            apply_vtable20_post_call(watched.as_mut_ptr(), 0, || Some(1), &cfg, || false, &st.view(), Some(&log))
        };
        assert_eq!(out_latched, Some(ProcessOutcome::Disabled));
        assert_eq!(watched, vanilla);
        assert_eq!(st.remapped.load(Ordering::Relaxed), 0);

        let log_txt = fs::read_to_string(&log_path).expect("read log");
        assert_eq!(
            log_txt.matches("Attribute block layout mismatch — auto-disabling hook safely").count(),
            1,
            "log:\n{log_txt}"
        );
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn hero_only_keeps_layout_fuse_under_any_scope_while_mod_off_stays_passthrough() {
        let (dir, log, log_path) = make_test_logger("vt20_hero_fuse");
        let levers_off = LeverConfig::parse_strict("").expect("empty levers.cfg is Mod Off");
        let levers_off_watched =
            LeverConfig::parse_strict("scope watched_only\n").expect("scope-only levers.cfg");
        assert!(levers_off.is_empty() && levers_off_watched.is_empty());

        let mut corrupt = make_star_playing_data();
        corrupt[ATTR_BLOCK_OFFSET..ATTR_BLOCK_OFFSET + ATTR_BLOCK_LEN].fill(0xFF);
        let corrupt_before = corrupt.clone();

        // 1. Whole tuner off (no levers rules, Hero Mode off): pure passthrough, never latches.
        let st_off = TestVt20State::new();
        let out_off = unsafe {
            apply_vtable20_post_call(corrupt.as_mut_ptr(), 0, || None, &levers_off, || false, &st_off.view(), Some(&log))
        };
        assert_eq!(out_off, Some(ProcessOutcome::NoActiveRules));
        assert!(!st_off.disabled.load(Ordering::Acquire));

        // 2. `scope watched_only` + Hero Mode active + no levers rules: Hero Mode acts on every
        //    match whatever `scope` says, so the layout guard runs and latches here too. With no
        //    mix/remap rule `scope` has nothing to gate: no vtable[1] query, no skip count.
        let st_watched = TestVt20State::new();
        let mut vt1_called = false;
        let out_watched = unsafe {
            apply_vtable20_post_call(
                corrupt.as_mut_ptr(),
                0,
                || {
                    vt1_called = true;
                    None
                },
                &levers_off_watched,
                || true,
                &st_watched.view(),
                Some(&log),
            )
        };
        assert_eq!(
            out_watched,
            Some(ProcessOutcome::TrippedLayoutMismatch {
                index: 0,
                value: 0xFF,
                max_expected: 20,
            })
        );
        assert!(
            st_watched.disabled.load(Ordering::Acquire),
            "hero-only layout mismatch must latch DISABLED under scope watched_only too"
        );
        assert!(!vt1_called);
        assert_eq!(st_watched.skipped.load(Ordering::Relaxed), 0);
        assert!(!st_watched.warned_missing.load(Ordering::Acquire));

        // 3. Hero-only user under `scope all` (heroes.cfg active, levers.cfg without rules): the
        //    69-byte layout guard still runs and latches DISABLED, which is what stops the Plan B /
        //    Hero hooks after a game update shifts the layout.
        let st_hero = TestVt20State::new();
        let out_hero = unsafe {
            apply_vtable20_post_call(corrupt.as_mut_ptr(), 0, || None, &levers_off, || true, &st_hero.view(), Some(&log))
        };
        assert_eq!(
            out_hero,
            Some(ProcessOutcome::TrippedLayoutMismatch {
                index: 0,
                value: 0xFF,
                max_expected: 20,
            })
        );
        assert!(st_hero.disabled.load(Ordering::Acquire), "hero-only layout mismatch must latch DISABLED");
        let out_latched = unsafe {
            apply_vtable20_post_call(corrupt.as_mut_ptr(), 0, || None, &levers_off, || true, &st_hero.view(), Some(&log))
        };
        assert_eq!(out_latched, Some(ProcessOutcome::Disabled));
        assert_eq!(corrupt, corrupt_before, "the layout guard never writes");

        // 4. Hero-only + healthy layout: nothing is written and nothing latches.
        let st_ok = TestVt20State::new();
        let vanilla = make_star_playing_data();
        let mut healthy = vanilla.clone();
        let out_ok = unsafe {
            apply_vtable20_post_call(healthy.as_mut_ptr(), 0, || None, &levers_off, || true, &st_ok.view(), Some(&log))
        };
        assert_eq!(out_ok, Some(ProcessOutcome::NoActiveRules));
        assert_eq!(healthy, vanilla);
        assert!(!st_ok.disabled.load(Ordering::Acquire));
        assert_eq!(st_ok.remapped.load(Ordering::Relaxed), 0);

        let log_txt = fs::read_to_string(&log_path).expect("read log");
        assert_eq!(
            log_txt.matches("Attribute block layout mismatch — auto-disabling hook safely").count(),
            2,
            "one latch per hero-active state (sections 2 and 3), log:\n{log_txt}"
        );
        assert!(!log_txt.contains("Players skipped by scope=watched_only"), "log:\n{log_txt}");
        let _ = fs::remove_dir_all(&dir);
    }

    /// Synthetic outfield `MATCH_PLAYER` (natural LW, PA 200, active status, off the ball).
    fn make_match_player(
        uid: u32,
        raw_flair: i8,
        ppm: u64,
        ca: u16,
        rep: u16,
        eff_flair: i32,
        flair_rolled: i32,
    ) -> Vec<u8> {
        let mut p = vec![0u8; 0x2400];
        p[MP_UID_OFFSET..MP_UID_OFFSET + 4].copy_from_slice(&uid.to_le_bytes());
        p[MP_GK_POS_OFFSET] = 1;
        p[MP_GK_POS_OFFSET + 9] = 20; // natural LW
        p[MP_FLAIR_SIGNED_OFFSET] = raw_flair as u8;
        p[MP_PPM_OFFSET..MP_PPM_OFFSET + 8].copy_from_slice(&ppm.to_le_bytes());
        p[MP_PA_OFFSET..MP_PA_OFFSET + 2].copy_from_slice(&200u16.to_le_bytes());
        p[MP_CURRENT_REP_OFFSET..MP_CURRENT_REP_OFFSET + 2].copy_from_slice(&rep.to_le_bytes());
        p[MP_CA_OFFSET..MP_CA_OFFSET + 2].copy_from_slice(&ca.to_le_bytes());
        p[MP_FLAIR_ROLLED_OFFSET..MP_FLAIR_ROLLED_OFFSET + 4]
            .copy_from_slice(&flair_rolled.to_le_bytes());
        p[MP_DRIB_ROLLED_OFFSET..MP_DRIB_ROLLED_OFFSET + 4].copy_from_slice(&3i32.to_le_bytes());
        p[MP_FT_ROLLED_OFFSET..MP_FT_ROLLED_OFFSET + 4].copy_from_slice(&2i32.to_le_bytes());
        p[MP_SALT_OFFSET..MP_SALT_OFFSET + 4].copy_from_slice(&10001i32.to_le_bytes());
        p[MP_EFF_FLAIR_OFFSET..MP_EFF_FLAIR_OFFSET + 4].copy_from_slice(&eff_flair.to_le_bytes());
        p[MP_LAST_REFRESH_TICK_OFFSET..MP_LAST_REFRESH_TICK_OFFSET + 4]
            .copy_from_slice(&480i32.to_le_bytes());
        p[MP_STATUS_OFFSET] = 1;
        p
    }

    /// Returns `(home_team, away_team, match)`; the team buffers must outlive the match buffer use.
    fn make_match(players: &mut [Vec<u8>], seed: u32) -> (Vec<u8>, Vec<u8>, Vec<u8>) {
        let mut home = vec![0u8; 0x800];
        let mut away = vec![0u8; 0x800];
        home[TEAM_COUNT_OFFSET] = players.len() as u8;
        for (i, p) in players.iter_mut().enumerate() {
            let off = TEAM_PLAYERS_OFFSET + i * std::mem::size_of::<usize>();
            home[off..off + std::mem::size_of::<usize>()]
                .copy_from_slice(&(p.as_mut_ptr() as usize).to_ne_bytes());
        }
        let mut m = vec![0u8; 0x15600];
        m[MATCH_SEED_OFFSET..MATCH_SEED_OFFSET + 4].copy_from_slice(&seed.to_le_bytes());
        m[MATCH_CLOCK_OFFSET..MATCH_CLOCK_OFFSET + 4].copy_from_slice(&200i32.to_le_bytes());
        m[MATCH_HOME_TEAM_OFFSET..MATCH_HOME_TEAM_OFFSET + std::mem::size_of::<usize>()]
            .copy_from_slice(&(home.as_mut_ptr() as usize).to_ne_bytes());
        m[MATCH_AWAY_TEAM_OFFSET..MATCH_AWAY_TEAM_OFFSET + std::mem::size_of::<usize>()]
            .copy_from_slice(&(away.as_mut_ptr() as usize).to_ne_bytes());
        (home, away, m)
    }

    fn set_match_tick(m: &mut [u8], tick: i32) {
        m[MATCH_TICK_OFFSET..MATCH_TICK_OFFSET + 4].copy_from_slice(&tick.to_le_bytes());
    }

    fn read_i32(buf: &[u8], off: usize) -> i32 {
        i32::from_le_bytes(buf[off..off + 4].try_into().unwrap())
    }

    #[test]
    fn watched_only_scope_does_not_gate_plan_b_or_hero_hooks() {
        const HERO_UID: u32 = 2_000_555_001;
        const OBSERVED_UID: u32 = 2_000_555_002;
        let (dir, log, log_path) = make_test_logger("plan_b_scope");

        let all_cfg = LeverConfig::parse_strict("star_flair_mode plan_b_auto\n").expect("scope all");
        let watched_cfg =
            LeverConfig::parse_strict("scope watched_only\nstar_flair_mode plan_b_auto\n")
                .expect("scope watched_only");
        let mut hero_on = HeroConfig {
            mode: HeroMode::On,
            ..HeroConfig::default()
        };
        hero_on
            .players
            .push(HeroPlayerEntry::new(HERO_UID, HeroPresetKind::Overload));

        // Home team: one configured hero (low CA) and one natural T3 star (Plan B target).
        let make_players = || {
            vec![
                make_match_player(HERO_UID, 20, PPM_BIT_PMOO, 70, 5000, 15, 8),
                make_match_player(2_000_555_009, 98, PPM_BIT_PMTT, 188, 9200, 50, 52),
            ]
        };
        let hero_vanilla = make_players()[0].clone();
        let star_vanilla = make_players()[1].clone();

        // Three consecutive hook calls on one match: B-2, then B-2 right after a vanilla 480-tick
        // refresh reset the star, then B-1. Returns `(hero, star)` bytes after each call.
        let run_match = |levers: &LeverConfig| -> Vec<(Vec<u8>, Vec<u8>)> {
            let mut players = make_players();
            let (_home, _away, mut m) = make_match(&mut players, 0x5C0F_E001);
            let mut steps = Vec::new();
            for (tick, source) in [
                (0, PlanBSource::B2Pressing),
                (1, PlanBSource::B2Pressing),
                (2, PlanBSource::B1Commentary),
            ] {
                if tick == 1 {
                    players[1].copy_from_slice(&star_vanilla);
                }
                set_match_tick(&mut m, tick);
                unsafe {
                    apply_plan_b_post_call(
                        m.as_mut_ptr(),
                        source,
                        Some(levers),
                        Some(&hero_on),
                        Some(&log),
                    );
                }
                steps.push((players[0].clone(), players[1].clone()));
            }
            // Leave no Hero snapshot behind for this synthetic match.
            unsafe {
                let _ = hero_runtime::restore_match_if_needed(m.as_mut_ptr(), Some(&log));
            }
            assert_eq!(players[0], hero_vanilla, "Hero snapshot restore must give every byte back");
            steps
        };

        // 1. `scope all` reference: Hero Mode boosts the hero and Plan B lifts the star on every call.
        let under_all = run_match(&all_cfg);
        for (step, (hero, star)) in under_all.iter().enumerate() {
            assert_ne!(hero, &hero_vanilla, "scope all, call {step}: Hero Mode must act");
            assert!(read_i32(hero, MP_FLAIR_ROLLED_OFFSET) > 8, "call {step}");
            assert_eq!(read_i32(star, MP_EFF_FLAIR_OFFSET), 90, "scope all, call {step}: Plan B must act");
        }

        // 2. `scope watched_only`: the Plan B hooks do not look at `scope`, so the very same calls
        //    give byte-identical players (Hero Mode still boosts, Plan B still lifts, nothing is
        //    restored in between).
        let under_watched = run_match(&watched_cfg);
        assert!(
            under_watched == under_all,
            "scope watched_only must not change what the Plan B / Hero hooks do"
        );

        // 3. Hero `observe` (dry-run log lines) keeps running under `scope watched_only` as well.
        let mut hero_observe = HeroConfig {
            mode: HeroMode::Observe,
            ..HeroConfig::default()
        };
        hero_observe
            .players
            .push(HeroPlayerEntry::new(OBSERVED_UID, HeroPresetKind::Showman));
        let mut observed = vec![make_match_player(OBSERVED_UID, 30, 0, 80, 5000, 15, 10)];
        let observed_vanilla = observed[0].clone();
        let (_home2, _away2, mut m2) = make_match(&mut observed, 0x5C0F_E002);
        unsafe {
            apply_plan_b_post_call(
                m2.as_mut_ptr(),
                PlanBSource::B2Pressing,
                Some(&watched_cfg),
                Some(&hero_observe),
                Some(&log),
            );
        }
        let log_txt = fs::read_to_string(&log_path).expect("read log");
        assert!(
            log_txt.contains(&format!("matched UID {OBSERVED_UID}")),
            "watched_only must still emit Hero observe lines, got:\n{log_txt}"
        );
        assert_eq!(observed[0], observed_vanilla, "observe never writes");

        // 4. No scope-related warning comes out of the Plan B hook points.
        assert!(
            !log_txt.contains("scope=watched_only"),
            "the Plan B / Hero hooks must not log anything about scope, got:\n{log_txt}"
        );
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn last_hero_removed_with_mode_on_still_restores_through_plan_b_hook() {
        const HERO_UID: u32 = 2_000_555_011;
        let mut hero_on = HeroConfig {
            mode: HeroMode::On,
            ..HeroConfig::default()
        };
        hero_on
            .players
            .push(HeroPlayerEntry::new(HERO_UID, HeroPresetKind::Overload));
        let mut players = vec![make_match_player(HERO_UID, 20, PPM_BIT_PMOO, 70, 5000, 15, 8)];
        let vanilla = players[0].clone();
        let (_home, _away, mut m) = make_match(&mut players, 0x5C0F_E011);

        set_match_tick(&mut m, 1);
        unsafe {
            apply_plan_b_post_call(m.as_mut_ptr(), PlanBSource::B2Pressing, None, Some(&hero_on), None);
        }
        assert_eq!(players[0][MP_FLAIR_SIGNED_OFFSET] as i8, 98, "Hero Mode must boost first");

        // The last hero leaves heroes.cfg while `hero_mode on` stays: the next visit restores.
        hero_on.players.clear();
        set_match_tick(&mut m, 2);
        unsafe {
            apply_plan_b_post_call(m.as_mut_ptr(), PlanBSource::B2Pressing, None, Some(&hero_on), None);
        }
        let left_behind = unsafe { hero_runtime::restore_match_if_needed(m.as_mut_ptr(), None) };
        assert_eq!(players[0], vanilla, "raw_Flair, PPM and Tier-3 must be given back");
        assert_eq!(left_behind, 0, "the match must own no snapshot after the restore");
    }

    #[test]
    fn vtable20_passthrough_needs_no_levers_rules_and_hero_mode_off() {
        let off = LeverConfig::parse_strict("").expect("Mod Off");
        let off_watched = LeverConfig::parse_strict("scope watched_only\n").expect("scope only");
        let rules = LeverConfig::parse_strict("remap 22 2.25 -75.0 -55 127\n").expect("rules");
        let star_only = LeverConfig::parse_strict("scope watched_only\nstar_flair_mode plan_a\n")
            .expect("star only");
        // Whole tuner off: passthrough, whatever `scope` says.
        assert!(vtable20_is_passthrough(&off, || false));
        assert!(vtable20_is_passthrough(&off_watched, || false));
        // Hero Mode active: never a passthrough, whatever `scope` says.
        assert!(!vtable20_is_passthrough(&off, || true));
        assert!(!vtable20_is_passthrough(&off_watched, || true));
        // Any levers.cfg rule (mix/remap or the Star ladder): never a passthrough.
        assert!(!vtable20_is_passthrough(&rules, || false));
        assert!(!vtable20_is_passthrough(&star_only, || false));
    }

    /// Only this test installs `HOT_HERO_CONFIG`. With zero players and no reload, Hero Mode
    /// stays inactive for every reader, just as it does when the global is unset. Tests that
    /// need an active configuration pass it directly to keep parallel tests independent.
    #[test]
    fn hero_mode_on_with_zero_players_keeps_vtable20_passthrough() {
        let id = TEST_DIR_SEQ.fetch_add(1, Ordering::Relaxed);
        let dir = std::env::temp_dir()
            .join(format!("fm27_hook_hero_passthrough_{}_{}", std::process::id(), id));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).expect("create temp dir");
        let hero_path = dir.join("heroes.cfg");
        fs::write(&hero_path, "hero_mode on\n").expect("write heroes.cfg");
        let (hot, summary) = HotHeroConfig::load_initial_with_interval(
            hero_path,
            Duration::from_secs(24 * 60 * 60),
            None,
        );
        assert_eq!((summary.mode, summary.player_count), (HeroMode::On, 0));
        assert!(init_hot_hero_config(hot).is_ok(), "no other test installs HOT_HERO_CONFIG");

        assert!(!hero_mode_is_active(), "on with zero players is not active");
        let off = LeverConfig::parse_strict("").expect("Mod Off");
        assert!(vtable20_is_passthrough(&off, hero_mode_is_active));
        let _ = fs::remove_dir_all(&dir);
    }
}
