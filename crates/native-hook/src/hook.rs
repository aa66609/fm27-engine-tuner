//! Atomic single-slot vtable return wrappers with 69-byte layout sanity guard and zero
//! hand-written assembly (full MSVC `.pdata` SEH unwind tables):
//! - Pre-match remap + Star Gate: `GAME_MATCH_BUILDER::vtable[20]` (`0x184596750`, 10-arg Win64 ABI)
//! - In-match primary universal hook: `MATCH_PRESSING_MANAGER_DEFENDER::vtable[1]` (`0x184838fc0`, 4-reg Win64 ABI)
//! - In-match watched fallback hook: `COMMENTARY_SYSTEM::vtable[4]` (`0x1845cbaf0`, 2-reg Win64 ABI)

use std::ffi::c_void;
use std::sync::{Arc, OnceLock};
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, AtomicUsize, Ordering};

use fm27_tuner_core::{HeroConfig, LeverConfig, MatchScope, StarFlairMode};

use crate::flair_boost::{self, MatchTickSource};
use crate::hero_runtime;
use crate::hot_reload::{HotConfig, HotHeroConfig};
use crate::logger::{self, Logger};
use crate::match_cache;
use crate::role_isolation;
use crate::star_gate;
#[cfg(any(windows, target_os = "macos"))]
use crate::memory;

pub(crate) mod patch;

/// Offset inside `playing_data` (`MATCH_PLAYER + 0x2E0` on Windows, `+0x2D8` on macOS).
pub const ATTR_BLOCK_OFFSET: usize = 0x1a0;
/// Exact length of the player attribute block (`0..15` locked positions, `15..69` match attributes).
pub const ATTR_BLOCK_LEN: usize = 69;

/// Player builder: Win64 slot 20 or Darwin slot 21. The system ABI places the first
/// 4 (Win64), 6 (Intel Mac), or 8 (Apple Silicon) integer arguments in registers.
/// `a10` is a single byte on the stack, not a pointer-sized argument.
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
// The patcher publishes originals before swapping slots, even if restoring protection fails.
#[cfg(any(windows, target_os = "macos"))]
static ORIG_PRESSING_VT1: AtomicUsize = AtomicUsize::new(0);
static PRESSING_HOOK_INSTALLED: AtomicBool = AtomicBool::new(false);
#[cfg(any(windows, target_os = "macos"))]
static ORIG_COMMENTARY_VT4: AtomicUsize = AtomicUsize::new(0);
static COMMENTARY_HOOK_INSTALLED: AtomicBool = AtomicBool::new(false);
static DISABLED: AtomicBool = AtomicBool::new(false);
static PLAYERS_REMAPPED: AtomicU64 = AtomicU64::new(0);
static PLAYERS_SKIPPED_SCOPE: AtomicU64 = AtomicU64::new(0);
#[cfg(any(windows, target_os = "macos"))]
static WARNED_MISSING_VT1: AtomicBool = AtomicBool::new(false);
#[cfg(any(windows, target_os = "macos"))]
static WARNED_INVALID_VT1_RET: AtomicBool = AtomicBool::new(false);
static HOT_CONFIG: OnceLock<HotConfig> = OnceLock::new();
static HOT_HERO_CONFIG: OnceLock<HotHeroConfig> = OnceLock::new();

/// Result of evaluating whether a `vtable[20]` call is in scope for the `levers.cfg` mix/remap.
/// `scope` does not gate pre-match Star Gate, in-match Star Boost or Hero Mode.
/// Both in-match features exclude the engine's throwaway shadow simulations.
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
    /// `vtable[20]` path the layout guard has still passed and pre-match Star Gate has still run.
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

/// Registers the validated watched getter (slot 1 on Windows, slot 2 on Darwin).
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

pub fn is_disabled() -> bool { DISABLED.load(Ordering::Acquire) }

/// Sets the process-wide hook disabled flag (latching `true` converts all installed wrappers into
/// pure passthroughs and restores Hero Mode snapshots on the next eligible in-match callback).
pub fn set_disabled(disabled: bool) {
    DISABLED.store(disabled, Ordering::Release);
}

/// Atomically latches `DISABLED = true` and returns `true` iff this call performed the
/// `false -> true` transition (useful for emitting a single runtime coexistence `[ERROR]`).
#[cfg(any(windows, target_os = "macos"))]
pub(crate) fn latch_disabled() -> bool {
    !DISABLED.swap(true, Ordering::AcqRel)
}

pub(crate) fn is_pressing_hook_installed() -> bool {
    PRESSING_HOOK_INSTALLED.load(Ordering::Acquire)
}

pub(crate) fn is_commentary_hook_installed() -> bool {
    COMMENTARY_HOOK_INSTALLED.load(Ordering::Acquire)
}

pub fn hooks_installed() -> (bool, bool, bool) {
    (
        ORIG_VTABLE20.load(Ordering::Acquire) != 0,
        is_pressing_hook_installed(),
        is_commentary_hook_installed(),
    )
}

/// Returns `(ip_vt1_installed, oop_vt2_installed)` for Option C AI role isolation hooks.
pub fn role_isolation_hooks_installed() -> (bool, bool) {
    role_isolation::role_isolation_hooks_installed()
}

pub fn active_levers_config() -> Option<Arc<LeverConfig>> {
    HOT_CONFIG.get().map(HotConfig::get_active)
}

pub fn hot_hero_config() -> Option<&'static HotHeroConfig> { HOT_HERO_CONFIG.get() }

#[cfg(any(windows, target_os = "macos"))]
pub(crate) fn enable_background_config_polling() {
    if let Some(h) = HOT_CONFIG.get() {
        h.set_background_polled(true);
    }
    if let Some(h) = HOT_HERO_CONFIG.get() {
        h.set_background_polled(true);
    }
}

#[cfg(any(windows, target_os = "macos"))]
pub(crate) fn poll_configs_once() {
    if let Some(h) = HOT_CONFIG.get() {
        h.poll_background();
    }
    if let Some(h) = HOT_HERO_CONFIG.get() {
        h.poll_background();
    }
    role_isolation::bump_role_mbi_epoch();
}

fn emit_info(custom_logger: Option<&Logger>, msg: &str) {
    if let Some(l) = custom_logger { l.info(msg); } else { logger::info(msg); }
}

fn emit_warn(custom_logger: Option<&Logger>, msg: &str) {
    if let Some(l) = custom_logger { l.warn(msg); } else { logger::warn(msg); }
}

fn emit_error(custom_logger: Option<&Logger>, msg: &str) {
    if let Some(l) = custom_logger { l.error(msg); } else { logger::error(msg); }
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
                        "scope=watched_only: GAME_MATCH_BUILDER watched getter returned unexpected value {other} (expected 0 or 1) — failing safe by skipping remaps"
                    ),
                );
            }
            ScopeCheck::Skip
        }
        None => {
            if !warned_missing.swap(true, Ordering::AcqRel) {
                emit_warn(
                    custom_logger,
                    "scope=watched_only: validated GAME_MATCH_BUILDER watched getter is unavailable — failing safe by skipping remaps (switch to 'scope all' to remap all matches)",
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
/// the 69-byte layout guard, because the in-match Star Boost / Hero hooks have no layout check of their own
/// and rely on `DISABLED` latching here after a game update shifts the layout. A hero hot-added
/// mid-match after a passthrough build is written without this guard having run for that match
/// (as after switching Hero Mode on mid-match); the hero writes still check every range with
/// `VirtualQuery` first.
/// `hero_mode_active` is only evaluated when `levers.cfg` has no rule.
pub fn vtable20_is_passthrough(cfg: &LeverConfig, hero_mode_active: impl FnOnce() -> bool) -> bool {
    cfg.is_empty() && !hero_mode_active()
}

/// Option C snapshot registry target for [`apply_vtable20_post_call_with_sink`].
pub enum SnapshotSink<'a> {
    /// Process-wide global Option C snapshot registry (live `vtable[20]` hook).
    Global,
    /// Isolated registry instance (unit tests, avoiding cross-test global state interference).
    Local(&'a role_isolation::SnapshotRegistry),
    /// Disable Option C registry side effects (legacy isolated `apply_vtable20_post_call` tests).
    None,
}

impl SnapshotSink<'_> {
    #[inline]
    fn has_entries(&self) -> bool {
        match self {
            Self::Global => role_isolation::has_vanilla_snapshots(),
            Self::Local(reg) => reg.has_entries(),
            Self::None => false,
        }
    }

    #[inline]
    fn record(
        &self,
        uid: u32,
        live_attrs: &[u8; ATTR_BLOCK_LEN],
        vanilla_attrs: &[u8; ATTR_BLOCK_LEN],
        allow_unchanged: bool,
    ) {
        match self {
            Self::Global => {
                let _ = role_isolation::record_vanilla_snapshot_for_player(
                    uid,
                    live_attrs,
                    vanilla_attrs,
                    allow_unchanged,
                );
            }
            Self::Local(reg) => {
                let _ = reg.record_for_player(uid, live_attrs, vanilla_attrs, allow_unchanged);
            }
            Self::None => {}
        }
    }

    #[inline]
    fn evict(&self, uid: u32, live_attrs: &[u8; ATTR_BLOCK_LEN]) {
        match self {
            Self::Global => {
                let _ = role_isolation::evict_vanilla_snapshot(uid, live_attrs);
            }
            Self::Local(reg) => {
                let _ = reg.evict(uid, live_attrs);
            }
            Self::None => {}
        }
    }
}

/// Evicts any stale Option C snapshot for a player being built unremapped (`a10 == 0` and
/// `sink.has_entries()`) without ever running the layout-mismatch `DISABLED` latch.
///
/// # Safety
/// `playing_data` must be a plausible non-null `GAME_MATCH_BUILDER::vtable[20]` pointer; `a3`
/// may be `0`.
unsafe fn evict_unremapped_player_if_needed(
    playing_data: *const u8,
    a3: usize,
    a10: u8,
    sink: &SnapshotSink<'_>,
) {
    if !sink.has_entries() || a10 != 0 {
        return;
    }
    let block_ptr = unsafe { playing_data.add(ATTR_BLOCK_OFFSET) };
    #[cfg(any(windows, target_os = "macos"))]
    if !memory::is_range_readable(block_ptr as usize, ATTR_BLOCK_LEN) {
        return;
    }
    let mut raw_buf = [0u8; ATTR_BLOCK_LEN];
    unsafe {
        std::ptr::copy_nonoverlapping(block_ptr, raw_buf.as_mut_ptr(), ATTR_BLOCK_LEN);
    }
    if check_attr_block_layout(&raw_buf) == LayoutCheck::Valid {
        let uid = unsafe { role_isolation::read_uid_from_vt20_a3(playing_data, a3) };
        sink.evict(uid, &raw_buf);
    }
}

/// Everything the `vtable[20]` hook does to one player's `playing_data` after the original
/// returns: whole-tuner-off passthrough -> 69-byte layout guard -> `levers.cfg` mix/remap (the
/// only step `MatchScope` can skip) -> pre-match Star Gate. One `cfg` snapshot decides all of
/// them.
///
/// A call whose remap is skipped by `scope watched_only` returns right there, without reading
/// `playing_data`, when nothing else would act on it (Star ladder off, Hero Mode not active):
/// such background / non-match buffers can never trip `DISABLED`, exactly as on `main`. With the
/// Star ladder on or Hero Mode active (on / observe with at least one configured player) the
/// skipped call still runs the layout guard (which latches `DISABLED` on a mismatch) and pre-match Star Gate,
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
    unsafe {
        apply_vtable20_post_call_with_sink(
            playing_data,
            0,
            a10,
            query_vt1,
            cfg,
            hero_mode_active,
            |_| true,
            state,
            SnapshotSink::None,
            custom_logger,
        )
    }
}

/// Full `vtable[20]` post-call path accepting raw argument `a3` (`MATCH_PLAYER + 0x10` when
/// `playing_data - a3 == 0x2D0`) so Option C's vanilla snapshot registry can record the optional
/// `MATCH_PLAYER + 0x50` UID disambiguator alongside `non_flair_68b`.
///
/// # Safety
/// Same requirements as [`apply_vtable20_post_call`]; `a3` may be `0` if unavailable.
#[allow(clippy::too_many_arguments)]
pub unsafe fn apply_vtable20_post_call_with_a3(
    playing_data: *mut u8,
    a3: usize,
    a10: u8,
    query_vt1: impl FnOnce() -> Option<u8>,
    cfg: &LeverConfig,
    hero_mode_active: impl FnOnce() -> bool,
    state: &Vtable20State<'_>,
    custom_logger: Option<&Logger>,
) -> Option<ProcessOutcome> {
    unsafe {
        apply_vtable20_post_call_with_sink(
            playing_data,
            a3,
            a10,
            query_vt1,
            cfg,
            hero_mode_active,
            |_| true,
            state,
            SnapshotSink::Global,
            custom_logger,
        )
    }
}

/// Production & testable `vtable[20]` post-call path with injectable per-UID Hero target predicate
/// and Option C [`SnapshotSink`].
///
/// # Safety
/// Same requirements as [`apply_vtable20_post_call`]; `a3` may be `0` if unavailable.
#[allow(clippy::too_many_arguments)]
pub unsafe fn apply_vtable20_post_call_with_sink(
    playing_data: *mut u8,
    a3: usize,
    a10: u8,
    query_vt1: impl FnOnce() -> Option<u8>,
    cfg: &LeverConfig,
    hero_mode_active: impl FnOnce() -> bool,
    hero_targets_uid: impl FnOnce(u32) -> bool,
    state: &Vtable20State<'_>,
    sink: SnapshotSink<'_>,
    custom_logger: Option<&Logger>,
) -> Option<ProcessOutcome> {
    if state.disabled.load(Ordering::Acquire) {
        return Some(ProcessOutcome::Disabled);
    }
    if playing_data.is_null() || (playing_data as usize) < 0x10000 {
        return None;
    }
    if a10 == 0 {
        role_isolation::bump_role_mbi_epoch();
    }

    let ext_supported = crate::match_cache::layout::extended_layout_supported();
    let star_active = ext_supported && cfg.star_flair.is_enabled();
    let mut hero_query = Some(hero_mode_active);
    let mut hero_answer: Option<bool> = None;
    let mut hero_active = || {
        ext_supported
            && *hero_answer.get_or_insert_with(|| hero_query.take().is_some_and(|query| query()))
    };

    if cfg.active_channel_count() == 0 && !star_active && !hero_active() {
        unsafe {
            evict_unremapped_player_if_needed(playing_data, a3, a10, &sink);
        }
        return Some(ProcessOutcome::NoActiveRules);
    }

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

    if let Some(total_skipped) = scope_skip_total
        && !star_active
        && !hero_active()
    {
        unsafe {
            evict_unremapped_player_if_needed(playing_data, a3, a10, &sink);
        }
        return Some(ProcessOutcome::SkippedByScope { total_skipped });
    }

    let block_ptr = unsafe { playing_data.add(ATTR_BLOCK_OFFSET) };

    #[cfg(any(windows, target_os = "macos"))]
    {
        let will_remap = scope_skip_total.is_none() && cfg.active_channel_count() > 0;
        let accessible = if will_remap {
            memory::is_range_writable(block_ptr as usize, ATTR_BLOCK_LEN)
        } else {
            memory::is_range_readable(block_ptr as usize, ATTR_BLOCK_LEN)
        };
        if !accessible {
            return None;
        }
    }

    let mut buf = [0u8; ATTR_BLOCK_LEN];
    unsafe {
        std::ptr::copy_nonoverlapping(block_ptr, buf.as_mut_ptr(), ATTR_BLOCK_LEN);
    }
    let vanilla_snapshot = buf;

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
                unsafe {
                    std::ptr::copy_nonoverlapping(buf.as_ptr(), block_ptr, ATTR_BLOCK_LEN);
                }
            }
            outcome
        }
    };

    if !state.disabled.load(Ordering::Acquire) && star_active {
        unsafe {
            let _ = star_gate::apply_prematch_star_gate_to_playing_data(
                playing_data,
                &vanilla_snapshot,
                &cfg.star_flair,
                custom_logger,
            );
            // Reflect any pre-match Star Gate Flair write in `buf` before Option C snapshot check.
            buf[role_isolation::ATTR_IDX_FLAIR] = *block_ptr.add(role_isolation::ATTR_IDX_FLAIR);
        }
    }

    if !state.disabled.load(Ordering::Acquire) {
        let uid = unsafe { role_isolation::read_uid_from_vt20_a3(playing_data, a3) };
        let hero_mutates_player = hero_active() && hero_targets_uid(uid);
        if buf != vanilla_snapshot || hero_mutates_player {
            sink.record(uid, &buf, &vanilla_snapshot, hero_mutates_player);
        } else if a10 == 0 && sink.has_entries() {
            sink.evict(uid, &buf);
        }
    }

    Some(outcome)
}

/// Atomically patches the player builder slot (Windows 20, macOS 21).
///
/// # Safety
/// `slot_addr` must be the aligned player builder slot and `orig_fn` its executable target.
#[cfg(any(windows, target_os = "macos"))]
pub unsafe fn install_vtable20_hook(slot_addr: usize, orig_fn: usize) -> Result<(), String> {
    unsafe {
        patch::install_vtable_slot_hook(
            slot_addr,
            orig_fn,
            &ORIG_VTABLE20,
            vtable20_wrapper as *const () as usize,
            "GAME_MATCH_BUILDER::player_builder",
        )
    }
}

/// Atomically patches the pressing slot (Windows 1, macOS 2).
///
/// # Safety
/// `slot_addr` must be the aligned pressing slot and `orig_fn` its executable target.
#[cfg(any(windows, target_os = "macos"))]
pub unsafe fn install_pressing_vtable1_hook(slot_addr: usize, orig_fn: usize) -> Result<(), String> {
    unsafe {
        patch::install_vtable_slot_hook(
            slot_addr,
            orig_fn,
            &ORIG_PRESSING_VT1,
            vtable_pressing1_wrapper as *const () as usize,
            "MATCH_PRESSING_MANAGER_DEFENDER::pressing",
        )?;
    }
    PRESSING_HOOK_INSTALLED.store(true, Ordering::Release);
    Ok(())
}

/// Atomically patches the commentary fallback slot (Windows 4, macOS 5).
///
/// # Safety
/// `slot_addr` must be the aligned commentary slot and `orig_fn` its executable target.
#[cfg(any(windows, target_os = "macos"))]
pub unsafe fn install_commentary_vtable4_hook(
    slot_addr: usize,
    orig_fn: usize,
) -> Result<(), String> {
    unsafe {
        patch::install_vtable_slot_hook(
            slot_addr,
            orig_fn,
            &ORIG_COMMENTARY_VT4,
            vtable_commentary4_wrapper as *const () as usize,
            "COMMENTARY_SYSTEM::commentary",
        )?;
    }
    COMMENTARY_HOOK_INSTALLED.store(true, Ordering::Release);
    Ok(())
}

/// Forwards all ten native arguments before applying the pre-match rules.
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

    let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        post_vtable20_return(this, playing_data, a3, a10);
    }));
}

#[cfg(any(windows, target_os = "macos"))]
fn query_vtable1_flag(this: *mut c_void) -> Option<u8> {
    if this.is_null() || (this as usize) < 0x10000 {
        return None;
    }
    let vt1_addr = ORIG_VTABLE1.load(Ordering::Acquire);
    if vt1_addr == 0 {
        return None;
    }
    let offset = ORIG_VTABLE1_OFFSET.load(Ordering::Acquire) as usize;
    let required_bytes = if offset > 0 {
        offset.saturating_add(1)
    } else {
        std::mem::size_of::<usize>()
    };
    if !memory::is_range_readable(this as usize, required_bytes) {
        return None;
    }
    let vt1: Vtable1Fn = unsafe { std::mem::transmute(vt1_addr) };
    Some(unsafe { vt1(this) })
}

#[cfg(any(windows, target_os = "macos"))]
fn post_vtable20_return(this: *mut c_void, playing_data: *mut u8, a3: usize, a10: u8) {
    if DISABLED.load(Ordering::Acquire) {
        return;
    }
    if playing_data.is_null() || (playing_data as usize) < 0x10000 {
        return;
    }
    let Some(hot_config) = HOT_CONFIG.get() else {
        return;
    };

    let state = Vtable20State {
        disabled: &DISABLED,
        remapped: &PLAYERS_REMAPPED,
        skipped_scope: &PLAYERS_SKIPPED_SCOPE,
        warned_missing_vt1: &WARNED_MISSING_VT1,
        warned_invalid_vt1: &WARNED_INVALID_VT1_RET,
    };
    hot_config.with_active_fast(|_ver, cfg| unsafe {
        let _ = apply_vtable20_post_call_with_sink(
            playing_data,
            a3,
            a10,
            || query_vtable1_flag(this),
            cfg,
            hero_mode_is_active,
            hero_targets_player,
            &state,
            SnapshotSink::Global,
            None,
        );
    });
}

/// `true` while sibling `heroes.cfg` is active (`HeroMode::On` or `HeroMode::Observe`) and
/// targets `uid` (or `uid == 0` when unavailable), so pre-match Option C snapshots are already
/// captured if the user promotes `Observe -> On` mid-match.
#[cfg(any(windows, target_os = "macos"))]
fn hero_targets_player(uid: u32) -> bool {
    HOT_HERO_CONFIG.get().is_some_and(|h| {
        h.with_active_fast(|_ver, cfg| {
            cfg.mode.is_active()
                && !cfg.players.is_empty()
                && (uid == 0 || cfg.find_player(uid).is_some())
        })
    })
}

/// `true` while sibling `heroes.cfg` asks Hero Mode to act (`on` or `observe`) on at least one
/// configured player. Its only caller is the `vtable[20]` passthrough / layout-guard decision;
/// hero restores never depend on it (the in-match Star Boost hooks run them from `has_active_snapshots`).
#[cfg(any(windows, target_os = "macos", test))]
fn hero_mode_is_active() -> bool {
    HOT_HERO_CONFIG
        .get()
        .is_some_and(|h| h.with_active_fast(|_ver, cfg| cfg.is_runtime_active()))
}

/// Forwards the native pressing call before reading the manager's match pointer.
#[cfg(any(windows, target_os = "macos"))]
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

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct InMatchDispatchPlan {
    pub run_hero: bool,
    pub run_star: bool,
    pub collect_readonly_hero_exclusions: bool,
}

/// A watched replay may receive commentary callbacks absent from the background simulation.
/// Give both Hero writes and restores to pressing whenever that hook installed successfully.
#[inline]
pub(crate) fn hero_source_allowed(source: MatchTickSource, pressing_installed: bool) -> bool {
    match source {
        MatchTickSource::Pressing => true,
        MatchTickSource::Commentary => !pressing_installed,
    }
}

pub(crate) fn plan_in_match_dispatch(
    source: MatchTickSource,
    pressing_installed: bool,
    levers: Option<&LeverConfig>,
    heroes: Option<&HeroConfig>,
    has_active_hero_snapshots: bool,
) -> InMatchDispatchPlan {
    let hero_allowed = hero_source_allowed(source, pressing_installed);
    let hero_wanted = heroes.is_some_and(HeroConfig::is_runtime_active) || has_active_hero_snapshots;
    let run_hero = hero_wanted && hero_allowed;
    let run_star = levers.is_some_and(|c| match (c.star_flair.mode, source) {
        (StarFlairMode::BeyondCap, MatchTickSource::Commentary) => !pressing_installed,
        (StarFlairMode::BeyondCap | StarFlairMode::PressingOnly, MatchTickSource::Pressing)
        | (StarFlairMode::CommentaryOnly, MatchTickSource::Commentary) => true,
        _ => false,
    });
    let collect_readonly_hero_exclusions = !run_hero
        && run_star
        && heroes.is_some_and(|h| h.mode == fm27_tuner_core::HeroMode::On && !h.players.is_empty());
    InMatchDispatchPlan {
        run_hero,
        run_star,
        collect_readonly_hero_exclusions,
    }
}

#[cfg(any(windows, target_os = "macos"))]
fn dispatch_in_match(match_ptr: *mut u8, source: MatchTickSource) {
    let pressing_installed = is_pressing_hook_installed();
    dispatch_in_match_with_state(
        match_ptr,
        source,
        pressing_installed,
        DISABLED.load(Ordering::Acquire),
    );
}

#[cfg(any(windows, target_os = "macos", test))]
fn dispatch_in_match_with_state(
    match_ptr: *mut u8,
    source: MatchTickSource,
    pressing_installed: bool,
    disabled: bool,
) {
    if !match_cache::layout::extended_layout_supported() || !match_cache::ptr_plausible(match_ptr) {
        return;
    }
    if disabled {
        if hero_runtime::has_active_snapshots() && hero_source_allowed(source, pressing_installed) {
            unsafe { hero_runtime::restore_match_if_needed(match_ptr, None) };
        }
        return;
    }
    run_in_match_post_call(match_ptr, source, pressing_installed);
}

#[cfg(any(windows, target_os = "macos"))]
fn post_pressing_vtable1_return(this: *mut u8) {
    dispatch_in_match(
        unsafe { match_cache::read_pressing_match_ptr(this) },
        MatchTickSource::Pressing,
    );
}

/// Forwards the native commentary call before using its second argument as the match.
#[cfg(any(windows, target_os = "macos"))]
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

#[cfg(any(windows, target_os = "macos"))]
fn post_commentary_vtable4_return(match_ptr: *mut u8) {
    dispatch_in_match(match_ptr, MatchTickSource::Commentary);
}

/// Binds the live config snapshots and hook availability to the same dispatch policy as tests.
#[cfg(any(windows, target_os = "macos", test))]
fn run_in_match_post_call(match_ptr: *mut u8, source: MatchTickSource, pressing_installed: bool) {
    let dispatch = |levers: Option<&LeverConfig>, levers_gen: u64| {
        let apply = |heroes: Option<&Arc<HeroConfig>>| unsafe {
            apply_in_match_post_call_with_policy(
                match_ptr,
                source,
                pressing_installed,
                levers,
                levers_gen,
                heroes,
                None,
            );
        };
        if let Some(hh) = HOT_HERO_CONFIG.get() {
            hh.with_active_fast(|_, heroes| apply(Some(heroes)));
        } else {
            apply(None);
        }
    };
    if let Some(hc) = HOT_CONFIG.get() {
        hc.with_active_fast(|levers_gen, levers| dispatch(Some(levers.as_ref()), levers_gen));
    } else {
        dispatch(None, 0);
    }
}

/// Synthetic post-call entry point assuming the primary pressing hook is installed.
///
/// `levers.cfg` `scope` gates only the `vtable[20]` mix/remap. Star Boost and Hero Mode
/// apply to real matches, replays and highlights, but not throwaway shadow simulations.
/// Dispatch still runs so Hero can discard leaked shadow snapshots without restoring them.
///
/// # Safety
/// `match_ptr` must be the live `MATCH*` seen by the hook (or null/implausible). Initial scans
/// are `VirtualQuery`-guarded via `MbiCache`, and subsequent per-thread cache hits re-validate
/// match headers, team slot pointers, and candidate UIDs before reading or writing.
pub unsafe fn apply_in_match_post_call(
    match_ptr: *mut u8,
    source: MatchTickSource,
    levers: Option<&LeverConfig>,
    heroes: Option<&Arc<HeroConfig>>,
    custom_logger: Option<&Logger>,
) {
    unsafe {
        apply_in_match_post_call_with_gen(match_ptr, source, levers, 0, heroes, custom_logger);
    }
}

pub(crate) unsafe fn apply_in_match_post_call_with_gen(
    match_ptr: *mut u8,
    source: MatchTickSource,
    levers: Option<&LeverConfig>,
    levers_gen: u64,
    heroes: Option<&Arc<HeroConfig>>,
    custom_logger: Option<&Logger>,
) {
    unsafe {
        apply_in_match_post_call_with_policy(
            match_ptr,
            source,
            true,
            levers,
            levers_gen,
            heroes,
            custom_logger,
        );
    }
}

pub(crate) unsafe fn apply_in_match_post_call_with_policy(
    match_ptr: *mut u8,
    source: MatchTickSource,
    pressing_installed: bool,
    levers: Option<&LeverConfig>,
    levers_gen: u64,
    heroes: Option<&Arc<HeroConfig>>,
    custom_logger: Option<&Logger>,
) {
    if !match_cache::ptr_plausible(match_ptr) {
        return;
    }
    let plan = plan_in_match_dispatch(
        source,
        pressing_installed,
        levers,
        heroes.map(Arc::as_ref),
        hero_runtime::has_active_snapshots(),
    );
    if !plan.run_hero && !plan.run_star {
        return;
    }
    let handled_heroes = if plan.run_hero {
        unsafe { hero_runtime::apply_in_match_heroes(match_ptr, heroes, source, custom_logger) }
    } else if plan.collect_readonly_hero_exclusions {
        unsafe { hero_runtime::collect_readonly_hero_exclusions(match_ptr, heroes.unwrap()) }
    } else {
        match_cache::HandledHeroes::new()
    };

    if plan.run_star
        && let Some(cfg) = levers
    {
        unsafe {
            flair_boost::apply_live_flair_to_match_cached(
                match_ptr,
                &cfg.star_flair,
                levers_gen,
                source,
                handled_heroes.as_slice(),
                custom_logger,
            );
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
            player[i] = (i as u8) + 1;
        }
        player[22] = 80;
        player[49] = 100;

        let outcome = process_attr_block(&mut player, &disabled, &hot, &counter, Some(&log));
        assert_eq!(outcome, ProcessOutcome::Remapped { total_players: 1 });
        assert!(!disabled.load(Ordering::Acquire));
        assert_eq!(counter.load(Ordering::Relaxed), 1);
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

        let mut bg = make_player();
        let out_bg = run(&mut bg, 0, &mut || Some(0));
        assert_eq!(out_bg, Some(ProcessOutcome::SkippedByScope { total_skipped: 1 }));
        assert_eq!(bg[ATTR_BLOCK_OFFSET + 22], 80);
        assert_eq!(remapped.load(Ordering::Relaxed), 0);

        let mut non_match_corrupt = playing_data_with_block([0xFFu8; 69]);
        let mut vt1_called = false;
        let out_a10 = run(&mut non_match_corrupt, 1, &mut || {
            vt1_called = true;
            Some(1)
        });
        assert_eq!(out_a10, Some(ProcessOutcome::SkippedByScope { total_skipped: 2 }));
        assert!(!vt1_called, "a10 != 0 fast guard must short-circuit before vt1");
        assert!(!disabled.load(Ordering::Acquire), "skipped buffer must never trip DISABLED");

        let mut watched = make_player();
        let out_live = run(&mut watched, 0, &mut || Some(1));
        assert_eq!(out_live, Some(ProcessOutcome::Remapped { total_players: 1 }));
        assert_eq!(watched[ATTR_BLOCK_OFFSET + 22], 105);

        let mut fallback_missing = make_player();
        for _ in 0..2 {
            let out = run(&mut fallback_missing, 0, &mut || None);
            assert!(matches!(out, Some(ProcessOutcome::SkippedByScope { .. })));
        }
        assert_eq!(fallback_missing[ATTR_BLOCK_OFFSET + 22], 80);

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

    #[cfg(any(windows, target_os = "macos"))]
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
                let dst = unsafe { playing_data.add(ATTR_BLOCK_OFFSET) };
                for i in 0..15 {
                    unsafe { *dst.add(i) = 12 };
                }
                for i in 15..ATTR_BLOCK_LEN {
                    unsafe { *dst.add(i) = 60 };
                }
                unsafe { *dst.add(22) = 80 };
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

        let mut vtable = [0usize; 25];
        for (i, slot) in vtable.iter_mut().enumerate() {
            *slot = 0xDEAD_BEEF_0000_0000usize + i;
        }
        let orig_addr = fake_orig_vtable20 as *const () as usize;
        vtable[20] = orig_addr;

        let slot20_addr = (&vtable[20] as *const usize) as usize;
        unsafe { install_vtable20_hook(slot20_addr, orig_addr) }
            .expect("atomic single-slot vtable[20] patch must succeed");

        for (i, &slot) in vtable.iter().enumerate() {
            if i == 20 {
                assert_eq!(slot, vtable20_wrapper as *const () as usize);
            } else {
                assert_eq!(slot, 0xDEAD_BEEF_0000_0000usize + i, "slot {i} was unexpectedly modified");
            }
        }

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

        assert_eq!(playing_data[ATTR_BLOCK_OFFSET - 1], 0xAA);
        assert_eq!(playing_data[ATTR_BLOCK_OFFSET + 0], 12);
        assert_eq!(playing_data[ATTR_BLOCK_OFFSET + 22], 105);
        assert_eq!(playing_data[ATTR_BLOCK_OFFSET + ATTR_BLOCK_LEN], 0xAA);
        assert_eq!(players_remapped(), before_count + 1);

        unsafe {
            patched_fn(this_ptr, std::ptr::null_mut(), 1, 2, 3, 4, 5, 6, 7, 1);
        }
        assert!(!DISABLED.load(Ordering::Acquire));
        assert_eq!(players_remapped(), before_count + 1);

        set_vtable1_getter(Some(fake_vtable1 as *const () as usize), Some(0x1df));
        crate::hot_reload::write_file_and_bump_mtime(
            &cfg_path,
            "scope watched_only\nremap 22 2.25 -75.0 -55 127\n",
        );
        std::thread::sleep(Duration::from_millis(20));

        let mut fake_builder = vec![0u8; 0x200];
        let builder_ptr = fake_builder.as_mut_ptr() as *mut c_void;
        let before_skip = players_skipped_scope();

        fake_builder[0x1df] = 0;
        unsafe {
            patched_fn(builder_ptr, playing_data.as_mut_ptr(), 0, 0, 0, 0, 0, 0, 0, 0);
        }
        assert_eq!(playing_data[ATTR_BLOCK_OFFSET + 22], 80);
        assert_eq!(players_skipped_scope(), before_skip + 1);

        fake_builder[0x1df] = 1;
        unsafe {
            patched_fn(builder_ptr, playing_data.as_mut_ptr(), 0, 0, 0, 0, 0, 0, 0, 1);
        }
        assert_eq!(playing_data[ATTR_BLOCK_OFFSET + 22], 80);
        assert_eq!(players_skipped_scope(), before_skip + 2);

        unsafe {
            patched_fn(builder_ptr, playing_data.as_mut_ptr(), 0, 0, 0, 0, 0, 0, 0, 0);
        }
        assert_eq!(playing_data[ATTR_BLOCK_OFFSET + 22], 105);
        assert_eq!(players_remapped(), before_count + 2);

        let _ = fs::remove_dir_all(&dir);
    }

    #[cfg(any(windows, target_os = "macos"))]
    #[test]
    fn pressing_and_commentary_wrappers_forward_exact_args() {
        use std::sync::Mutex;

        static PRESSING_CAPTURED: Mutex<Option<(usize, usize, usize, usize)>> = Mutex::new(None);
        static COMMENTARY_CAPTURED: Mutex<Option<(usize, usize)>> = Mutex::new(None);

        unsafe extern "system" fn fake_pressing_vt1(
            this: *mut u8,
            ctx: *mut c_void,
            player: *mut c_void,
            out_vec: *mut c_void,
        ) {
            *PRESSING_CAPTURED.lock().unwrap() =
                Some((this as usize, ctx as usize, player as usize, out_vec as usize));
        }

        unsafe extern "system" fn fake_commentary_vt4(
            listener: *mut c_void,
            match_ptr: *mut u8,
        ) {
            *COMMENTARY_CAPTURED.lock().unwrap() = Some((listener as usize, match_ptr as usize));
        }

        let mut pressing_vt = [0xCAFE_0000usize; 6];
        let orig_pressing = fake_pressing_vt1 as *const () as usize;
        pressing_vt[1] = orig_pressing;
        unsafe { install_pressing_vtable1_hook((&pressing_vt[1] as *const usize) as usize, orig_pressing) }
            .expect("pressing slot patch must succeed");
        assert!(is_pressing_hook_installed());
        assert!(hooks_installed().1);
        assert_eq!(pressing_vt[0], 0xCAFE_0000);
        assert_eq!(pressing_vt[1], vtable_pressing1_wrapper as *const () as usize);
        assert_eq!(pressing_vt[2], 0xCAFE_0000);

        let mut fake_mgr = [0usize; 4];
        let pressing_fn: PressingVtable1Fn = unsafe { std::mem::transmute(pressing_vt[1]) };
        unsafe {
            pressing_fn(
                fake_mgr.as_mut_ptr() as *mut u8,
                0x1111 as *mut c_void,
                0x2222 as *mut c_void,
                0x3333 as *mut c_void,
            );
        }
        assert_eq!(
            *PRESSING_CAPTURED.lock().unwrap(),
            Some((fake_mgr.as_ptr() as usize, 0x1111, 0x2222, 0x3333))
        );

        let mut comm_vt = [0xBEEF_0000usize; 8];
        let orig_commentary = fake_commentary_vt4 as *const () as usize;
        comm_vt[4] = orig_commentary;
        unsafe { install_commentary_vtable4_hook((&comm_vt[4] as *const usize) as usize, orig_commentary) }
            .expect("commentary slot patch must succeed");
        assert!(is_commentary_hook_installed());
        assert!(hooks_installed().2);
        assert_eq!(comm_vt[3], 0xBEEF_0000);
        assert_eq!(comm_vt[4], vtable_commentary4_wrapper as *const () as usize);
        assert_eq!(comm_vt[5], 0xBEEF_0000);

        let commentary_fn: CommentaryVtable4Fn = unsafe { std::mem::transmute(comm_vt[4]) };
        unsafe {
            commentary_fn(0x4444 as *mut c_void, std::ptr::null_mut());
        }
        assert_eq!(*COMMENTARY_CAPTURED.lock().unwrap(), Some((0x4444, 0)));
    }


    use crate::flair_boost::{
        MATCH_AWAY_TEAM_OFFSET, MATCH_HOME_TEAM_OFFSET, MATCH_SEED_OFFSET, MP_CA_OFFSET,
        MP_CURRENT_REP_OFFSET, MP_EFF_FLAIR_OFFSET, MP_FLAIR_ROLLED_OFFSET, MP_FLAIR_SIGNED_OFFSET,
        MP_GK_POS_OFFSET, MP_LAST_REFRESH_TICK_OFFSET, MP_PA_OFFSET, MP_PPM_OFFSET,
        MP_STATUS_OFFSET, TEAM_COUNT_OFFSET, TEAM_PLAYERS_OFFSET,
    };
    use crate::match_cache::layout::{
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
    fn vtable20_scope_skipped_player_keeps_remap_bytes_and_still_gets_prematch() {
        let (dir, log, log_path) = make_test_logger("vt20_scope_prematch");
        let cfg = LeverConfig::parse_strict(
            "scope watched_only\nremap 22 2.25 -75.0 -55 127\nremap 41 1.0 10.0 1 100\nstar_flair_mode vanilla_cap\n",
        )
        .expect("scope + remap + star_flair must parse together");
        let st = TestVt20State::new();
        let vanilla = make_star_playing_data();

        let mut vanilla_cap_only = vanilla.clone();
        vanilla_cap_only[ATTR_BLOCK_OFFSET + star_gate::ATTR_IDX_FLAIR] = 88;
        vanilla_cap_only[star_gate::PPM_BITMASK_OFFSET..star_gate::PPM_BITMASK_OFFSET + 8]
            .copy_from_slice(&(PPM_BIT_PMTT | PPM_BIT_PMOO).to_le_bytes());

        let mut bg = vanilla.clone();
        let out_bg = unsafe {
            apply_vtable20_post_call(bg.as_mut_ptr(), 0, || Some(0), &cfg, || false, &st.view(), Some(&log))
        };
        assert_eq!(out_bg, Some(ProcessOutcome::SkippedByScope { total_skipped: 1 }));
        assert_eq!(bg[ATTR_BLOCK_OFFSET + 22], 55, "scope-skipped remap byte must stay raw");
        assert_eq!(
            bg[ATTR_BLOCK_OFFSET + star_gate::ATTR_IDX_FLAIR],
            88,
            "pre-match Star Gate floor must land on the raw Flair 84, not on the remapped 94"
        );
        assert_eq!(read_pd_ppm(&bg), PPM_BIT_PMTT | PPM_BIT_PMOO);
        assert_eq!(bg, vanilla_cap_only, "a scope-skipped star changes by pre-match Star Gate only");
        assert_eq!(st.skipped.load(Ordering::Relaxed), 1);
        assert_eq!(st.remapped.load(Ordering::Relaxed), 0);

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
        assert_eq!(non_match, vanilla_cap_only);

        let mut missing = vanilla.clone();
        let out_missing = unsafe {
            apply_vtable20_post_call(missing.as_mut_ptr(), 0, || None, &cfg, || false, &st.view(), Some(&log))
        };
        assert_eq!(out_missing, Some(ProcessOutcome::SkippedByScope { total_skipped: 3 }));
        assert_eq!(missing, vanilla_cap_only);
        assert_eq!(st.remapped.load(Ordering::Relaxed), 0);

        let mut watched = vanilla.clone();
        let out_watched = unsafe {
            apply_vtable20_post_call(watched.as_mut_ptr(), 0, || Some(1), &cfg, || false, &st.view(), Some(&log))
        };
        assert_eq!(out_watched, Some(ProcessOutcome::Remapped { total_players: 1 }));
        assert_eq!(watched[ATTR_BLOCK_OFFSET + 22], 49);
        assert_eq!(watched[ATTR_BLOCK_OFFSET + star_gate::ATTR_IDX_FLAIR], 94);
        assert_eq!(read_pd_ppm(&watched), PPM_BIT_PMTT | PPM_BIT_PMOO);
        assert_eq!(st.skipped.load(Ordering::Relaxed), 3);

        let star_only = LeverConfig::parse_strict("scope watched_only\nstar_flair_mode vanilla_cap\n")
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
        assert_eq!(bg_star, vanilla_cap_only);

        let all_cfg = LeverConfig::parse_strict(
            "remap 22 2.25 -75.0 -55 127\nremap 41 1.0 10.0 1 100\nstar_flair_mode vanilla_cap\n",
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
        let cfg = LeverConfig::parse_strict("scope watched_only\nremap 22 2.25 -75.0 -55 127\n")
            .expect("remap-only watched_only");
        let st = TestVt20State::new();
        let vanilla = make_star_playing_data();

        let mut bg = vanilla.clone();
        let out_bg = unsafe {
            apply_vtable20_post_call(bg.as_mut_ptr(), 0, || Some(0), &cfg, || false, &st.view(), Some(&log))
        };
        assert_eq!(out_bg, Some(ProcessOutcome::SkippedByScope { total_skipped: 1 }));
        assert_eq!(bg, vanilla);

        let mut zero = vanilla.clone();
        zero[ATTR_BLOCK_OFFSET..ATTR_BLOCK_OFFSET + ATTR_BLOCK_LEN].fill(0);
        let zero_before = zero.clone();
        let out_zero = unsafe {
            apply_vtable20_post_call(zero.as_mut_ptr(), 0, || Some(0), &cfg, || false, &st.view(), Some(&log))
        };
        assert_eq!(out_zero, Some(ProcessOutcome::SkippedByScope { total_skipped: 2 }));
        assert_eq!(zero, zero_before);
        assert!(!st.disabled.load(Ordering::Acquire));

        let mut corrupt = vanilla.clone();
        corrupt[ATTR_BLOCK_OFFSET..ATTR_BLOCK_OFFSET + ATTR_BLOCK_LEN].fill(0xFF);
        let corrupt_before = corrupt.clone();
        let out_quiet = unsafe {
            apply_vtable20_post_call(corrupt.as_mut_ptr(), 0, || Some(0), &cfg, || false, &st.view(), Some(&log))
        };
        assert_eq!(out_quiet, Some(ProcessOutcome::SkippedByScope { total_skipped: 3 }));
        assert!(!st.disabled.load(Ordering::Acquire), "remap-only scope skip must never latch");
        assert_eq!(corrupt, corrupt_before);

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

        let st_off = TestVt20State::new();
        let out_off = unsafe {
            apply_vtable20_post_call(corrupt.as_mut_ptr(), 0, || None, &levers_off, || false, &st_off.view(), Some(&log))
        };
        assert_eq!(out_off, Some(ProcessOutcome::NoActiveRules));
        assert!(!st_off.disabled.load(Ordering::Acquire));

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
        p[MP_GK_POS_OFFSET + 9] = 20;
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

    // Give the final player to Away so both teams are complete and cacheable.
    fn make_replay_match(players: &mut [Vec<u8>], seed: u32) -> (Vec<u8>, Vec<u8>, Vec<u8>) {
        let (last, rest) = players.split_last_mut().unwrap();
        let (home, mut away, m) = make_match(rest, seed);
        away[TEAM_COUNT_OFFSET] = 1;
        away[TEAM_PLAYERS_OFFSET..TEAM_PLAYERS_OFFSET + 8]
            .copy_from_slice(&(last.as_mut_ptr() as usize).to_ne_bytes());
        (home, away, m)
    }

    fn replay_heroes(mode: HeroMode, uids: &[u32]) -> HeroConfig {
        HeroConfig {
            mode,
            players: uids
                .iter()
                .map(|&uid| HeroPlayerEntry::new(uid, HeroPresetKind::Overload))
                .collect(),
            ..HeroConfig::default()
        }
    }

    #[test]
    fn in_match_dispatch_matrix() {
        use MatchTickSource::{Commentary, Pressing};
        use StarFlairMode::{BeyondCap, CommentaryOnly, Off, PressingOnly, VanillaCap};

        let mut cfg = LeverConfig::parse_strict("").unwrap();
        let heroes = [
            (None, false, false),
            (Some(replay_heroes(HeroMode::Off, &[1])), false, false),
            (Some(replay_heroes(HeroMode::Observe, &[1])), true, false),
            (Some(replay_heroes(HeroMode::On, &[1])), true, true),
            (Some(replay_heroes(HeroMode::On, &[])), false, false),
        ];
        // Columns: hero source, BeyondCap, PressingOnly, CommentaryOnly.
        for (source, installed, eligible, beyond, pressing, commentary) in [
            (Pressing, true, true, true, true, false),
            (Pressing, false, true, true, true, false),
            (Commentary, true, false, false, false, true),
            (Commentary, false, true, true, false, true),
        ] {
            for (mode, run_star) in [
                (Off, false),
                (VanillaCap, false),
                (BeyondCap, beyond),
                (PressingOnly, pressing),
                (CommentaryOnly, commentary),
            ] {
                cfg.star_flair.mode = mode;
                for (hero, active, on) in &heroes {
                    for snapshots in [false, true] {
                        let plan = plan_in_match_dispatch(
                            source,
                            installed,
                            Some(&cfg),
                            hero.as_ref(),
                            snapshots,
                        );
                        assert_eq!(
                            plan,
                            InMatchDispatchPlan {
                                run_hero: eligible && (*active || snapshots),
                                run_star,
                                collect_readonly_hero_exclusions: !eligible && run_star && *on,
                            },
                            "{source:?} installed={installed} {mode:?} {hero:?} snapshots={snapshots}"
                        );
                    }
                }
            }
            let restore = plan_in_match_dispatch(source, installed, None, None, true);
            assert_eq!(restore.run_hero, eligible);
            assert!(!restore.run_star && !restore.collect_readonly_hero_exclusions);
        }
    }

    #[test]
    fn ai_background_and_highlight_replay_match_after_every_callback() {
        use crate::match_cache::layout::{MP_BALL_CARRIER_OFFSET, MP_LAST_T3_ROLL_TICK_OFFSET};
        use MatchTickSource::{Commentary, Pressing};

        let levers = LeverConfig::parse_strict("star_flair_mode beyond_cap\n").unwrap();
        let mut cfg = replay_heroes(HeroMode::On, &[101]);
        cfg.overload.rare_prob_pct = 100;
        let cfg = Arc::new(cfg);
        let mut background = [
            make_match_player(101, 20, PPM_BIT_PMOO, 70, 5000, 15, 8),
            make_match_player(102, 98, PPM_BIT_PMTT, 188, 9200, 50, 52),
        ];
        let mut replay = background.clone();
        let seed = 0x5C0F_E021;
        let (_bh, _ba, mut bg) = make_replay_match(&mut background, seed);
        let (_rh, _ra, mut hl) = make_replay_match(&mut replay, seed);
        let post = |m: &mut [u8], source| unsafe {
            apply_in_match_post_call_with_gen(
                m.as_mut_ptr(),
                source,
                Some(&levers),
                1,
                Some(&cfg),
                None,
            );
        };
        let compare = |a: &[Vec<u8>], b: &[Vec<u8>]| {
            for (p, q) in a.iter().zip(b) {
                for (offset, len) in [
                    (MP_FLAIR_SIGNED_OFFSET, 1),
                    (MP_PPM_OFFSET, 8),
                    (MP_EFF_FLAIR_OFFSET, 4),
                    (MP_FLAIR_ROLLED_OFFSET, 4),
                    (MP_DRIB_ROLLED_OFFSET, 4),
                    (MP_FT_ROLLED_OFFSET, 4),
                    (MP_SALT_OFFSET, 4),
                ] {
                    assert_eq!(p[offset..offset + len], q[offset..offset + len], "{offset:#x}");
                }
            }
        };
        for tick in [1, 480, 481] {
            set_match_tick(&mut bg, tick);
            set_match_tick(&mut hl, tick);
            if tick >= 480 {
                let refresh = if tick == 480 { -5000 } else { tick };
                for players in [&mut background, &mut replay] {
                    for p in players.iter_mut() {
                        for (off, value) in [
                            (MP_LAST_REFRESH_TICK_OFFSET, refresh),
                            (MP_LAST_T3_ROLL_TICK_OFFSET, tick),
                            (MP_FLAIR_ROLLED_OFFSET, 9),
                            (MP_DRIB_ROLLED_OFFSET, 4),
                            (MP_FT_ROLLED_OFFSET, 3),
                            (MP_EFF_FLAIR_OFFSET, 50),
                            (MP_SALT_OFFSET, 30001 + tick),
                        ] {
                            p[off..off + 4].copy_from_slice(&value.to_le_bytes());
                        }
                    }
                    let carrier = if tick == 480 {
                        players[0].as_ptr() as usize
                    } else {
                        0
                    };
                    players[0][MP_BALL_CARRIER_OFFSET..MP_BALL_CARRIER_OFFSET + 8]
                        .copy_from_slice(&carrier.to_ne_bytes());
                }
            }
            post(&mut hl, Commentary); // Watched-only dead ball, before either pressing call.
            compare(&background, &replay);
            post(&mut bg, Pressing);
            post(&mut hl, Pressing);
            compare(&background, &replay);
            assert_eq!(background[0][MP_FLAIR_SIGNED_OFFSET], 98);
            assert_eq!(read_i32(&background[1], MP_EFF_FLAIR_OFFSET), 90);
            if tick == 480 {
                assert_ne!(read_i32(&background[0], MP_SALT_OFFSET), 30001 + tick);
            }
            post(&mut hl, Commentary);
            compare(&background, &replay);
        }
        for m in [&mut bg, &mut hl] {
            let restored = unsafe { hero_runtime::restore_match_if_needed(m.as_mut_ptr(), None) };
            assert_eq!(restored, 1);
        }
        compare(&background, &replay);
    }

    #[test]
    fn commentary_only_excludes_unique_eligible_heroes_without_running_hero_mode() {
        use crate::match_cache::layout::{MATCH_FINISHED_MASK, MATCH_FINISHED_OFFSET};

        hero_runtime::isolated_store(|| {
            let levers = LeverConfig::parse_strict("star_flair_mode commentary\n").unwrap();
            let mut cfg = replay_heroes(HeroMode::On, &[11, 13, 14, 15]);
            cfg.players[3].allow_gk = true;
            let mut cfg = Arc::new(cfg);
            let mut players = [11, 12, 13, 14, 15, 11, 13]
                .map(|uid| make_match_player(uid, 98, PPM_BIT_PMTT, 188, 9200, 50, 52));
            players[3][MP_GK_POS_OFFSET] = 15;
            players[4][MP_GK_POS_OFFSET] = 15;
            players[5][MP_STATUS_OFFSET] = 2; // Bench copy does not disqualify UID 11.
            players[6][MP_STATUS_OFFSET] = 7;
            let original = players.clone();
            let (_home, _away, mut m) = make_replay_match(&mut players, 0x5C0F_E022);
            let before = hero_runtime::hero_stats();
            let generation = match_cache::snapshot_generation();
            let exclusions = |m: &mut [u8], cfg: &HeroConfig| unsafe {
                hero_runtime::collect_readonly_hero_exclusions(m.as_mut_ptr(), cfg).to_vec()
            };
            assert!(exclusions(&mut m, &replay_heroes(HeroMode::On, &[])).is_empty());
            assert!(exclusions(&mut m, &replay_heroes(HeroMode::Off, &[11])).is_empty());
            {
                use crate::match_cache::layout::{ExtendedLayoutVersion, ScopedExtendedLayout};
                let _layout = ScopedExtendedLayout::new(ExtendedLayoutVersion::Unsupported);
                assert!(exclusions(&mut m, &cfg).is_empty());
            }
            let eligible = exclusions(&mut m, &cfg);
            assert_eq!(eligible, [players[0].as_ptr() as usize, players[4].as_ptr() as usize]);
            assert!(players == original);
            let post = |m: &mut [u8], cfg: &Arc<HeroConfig>| unsafe {
                apply_in_match_post_call_with_gen(
                    m.as_mut_ptr(),
                    MatchTickSource::Commentary,
                    Some(&levers),
                    1,
                    Some(cfg),
                    None,
                );
            };
            post(&mut m, &cfg);
            for i in [0, 3, 4, 5] {
                assert!(players[i] == original[i]);
            }
            for i in [1, 2, 6] {
                assert_eq!(read_i32(&players[i], MP_EFF_FLAIR_OFFSET), 90);
            }
            m[MATCH_FINISHED_OFFSET] = MATCH_FINISHED_MASK;
            assert!(exclusions(&mut m, &cfg).is_empty());
            m[MATCH_FINISHED_OFFSET] = 0;
            m[MATCH_SEED_OFFSET..MATCH_SEED_OFFSET + 4]
                .copy_from_slice(&hero_runtime::SHADOW_SIM_MATCH_SEED.to_le_bytes());
            assert!(exclusions(&mut m, &cfg).is_empty());
            m[MATCH_SEED_OFFSET..MATCH_SEED_OFFSET + 4]
                .copy_from_slice(&0x5C0F_E022u32.to_le_bytes());
            Arc::make_mut(&mut cfg).mode = HeroMode::Observe;
            assert!(exclusions(&mut m, &cfg).is_empty());
            post(&mut m, &cfg);
            assert_eq!(read_i32(&players[0], MP_EFF_FLAIR_OFFSET), 90);
            assert_eq!(hero_runtime::hero_stats(), before);
            assert_eq!(match_cache::snapshot_generation(), generation);
            assert!(!hero_runtime::has_active_snapshots());

            Arc::make_mut(&mut cfg).mode = HeroMode::On;
            let handled = unsafe {
                hero_runtime::apply_in_match_heroes(
                    m.as_mut_ptr(),
                    Some(&cfg),
                    MatchTickSource::Pressing,
                    None,
                )
            };
            assert_eq!(handled.as_slice(), eligible.as_slice());
            let restored = unsafe { hero_runtime::restore_match_if_needed(m.as_mut_ptr(), None) };
            assert_eq!(restored, 2);
        });
    }

    #[test]
    fn disabled_eligible_source_drops_reused_match_without_restoring() {
        use MatchTickSource::{Commentary, Pressing};

        hero_runtime::isolated_store(|| {
            let cfg = Arc::new(replay_heroes(HeroMode::On, &[16]));
            for installed in [true, false] {
                for tick in [1, 2] {
                    for (change_home, change_away) in [(true, false), (false, true), (true, true)] {
                        let mut players = [
                            make_match_player(16, 20, 0, 70, 5000, 15, 8),
                            make_match_player(17, 30, 0, 70, 5000, 15, 8),
                        ];
                        let (home, away, mut m) = make_replay_match(&mut players, 0x5C0F_E024);
                        set_match_tick(&mut m, 1);
                        let source = if installed { Pressing } else { Commentary };
                        unsafe {
                            apply_in_match_post_call_with_policy(
                                m.as_mut_ptr(), source, installed, None, 0, Some(&cfg), None,
                            );
                        }
                        assert!(hero_runtime::has_active_snapshots());
                        let fresh = players.clone();
                        let mut h2 = home.clone();
                        let mut a2 = away.clone();
                        if change_home {
                            m[MATCH_HOME_TEAM_OFFSET..MATCH_HOME_TEAM_OFFSET + 8]
                                .copy_from_slice(&(h2.as_mut_ptr() as usize).to_ne_bytes());
                        }
                        if change_away {
                            m[MATCH_AWAY_TEAM_OFFSET..MATCH_AWAY_TEAM_OFFSET + 8]
                                .copy_from_slice(&(a2.as_mut_ptr() as usize).to_ne_bytes());
                        }
                        set_match_tick(&mut m, tick);
                        let stats = hero_runtime::hero_stats();
                        if installed {
                            dispatch_in_match_with_state(m.as_mut_ptr(), Commentary, true, true);
                            assert!(hero_runtime::has_active_snapshots());
                        }
                        dispatch_in_match_with_state(m.as_mut_ptr(), source, installed, true);
                        assert!(!hero_runtime::has_active_snapshots());
                        assert_eq!(hero_runtime::hero_stats(), stats);
                        assert!(players == fresh);
                    }
                }
            }
        });
    }

    #[test]
    fn disabled_restore_waits_for_the_eligible_source() {
        use MatchTickSource::{Commentary, Pressing};

        let cfg = Arc::new(replay_heroes(HeroMode::On, &[16]));
        let mut players = [make_match_player(16, 20, 0, 70, 5000, 15, 8)];
        let original = players.clone();
        let (_home, _away, mut m) = make_match(&mut players, 0x5C0F_E023);
        for installed in [true, false] {
            unsafe {
                apply_in_match_post_call_with_policy(
                    m.as_mut_ptr(),
                    if installed { Pressing } else { Commentary },
                    installed,
                    None,
                    0,
                    Some(&cfg),
                    None,
                );
            }
            let boosted = players.clone();
            assert_ne!(
                boosted[0][MP_FLAIR_SIGNED_OFFSET],
                original[0][MP_FLAIR_SIGNED_OFFSET]
            );
            dispatch_in_match_with_state(m.as_mut_ptr(), Commentary, installed, true);
            if installed {
                assert!(players == boosted);
                dispatch_in_match_with_state(m.as_mut_ptr(), Pressing, installed, true);
            }
            assert!(players == original);
        }
    }

    #[test]
    fn watched_only_scope_does_not_gate_in_match_or_hero_hooks() {
        const HERO_UID: u32 = 2_000_555_001;
        const OBSERVED_UID: u32 = 2_000_555_002;
        let (dir, log, log_path) = make_test_logger("in_match_scope");

        let all_cfg = LeverConfig::parse_strict("star_flair_mode beyond_cap\n").expect("scope all");
        let watched_cfg =
            LeverConfig::parse_strict("scope watched_only\nstar_flair_mode beyond_cap\n")
                .expect("scope watched_only");
        let mut hero_on = HeroConfig {
            mode: HeroMode::On,
            ..HeroConfig::default()
        };
        hero_on
            .players
            .push(HeroPlayerEntry::new(HERO_UID, HeroPresetKind::Overload));
        let hero_on = Arc::new(hero_on);

        let make_players = || {
            vec![
                make_match_player(HERO_UID, 20, PPM_BIT_PMOO, 70, 5000, 15, 8),
                make_match_player(2_000_555_009, 98, PPM_BIT_PMTT, 188, 9200, 50, 52),
            ]
        };
        let hero_vanilla = make_players()[0].clone();
        let star_vanilla = make_players()[1].clone();

        let run_match = |levers: &LeverConfig| -> Vec<(Vec<u8>, Vec<u8>)> {
            let mut players = make_players();
            let (_home, _away, mut m) = make_match(&mut players, 0x5C0F_E001);
            let mut steps = Vec::new();
            for (tick, source) in [
                (0, MatchTickSource::Pressing),
                (1, MatchTickSource::Pressing),
                (2, MatchTickSource::Commentary),
            ] {
                if tick == 1 {
                    players[1].copy_from_slice(&star_vanilla);
                }
                set_match_tick(&mut m, tick);
                unsafe {
                    apply_in_match_post_call(
                        m.as_mut_ptr(),
                        source,
                        Some(levers),
                        Some(&hero_on),
                        Some(&log),
                    );
                }
                steps.push((players[0].clone(), players[1].clone()));
            }
            unsafe {
                let _ = hero_runtime::restore_match_if_needed(m.as_mut_ptr(), Some(&log));
            }
            assert_eq!(players[0], hero_vanilla, "Hero snapshot restore must give every byte back");
            steps
        };

        let under_all = run_match(&all_cfg);
        for (step, (hero, star)) in under_all.iter().enumerate() {
            assert_ne!(hero, &hero_vanilla, "scope all, call {step}: Hero Mode must act");
            assert!(read_i32(hero, MP_FLAIR_ROLLED_OFFSET) > 8, "call {step}");
            assert_eq!(read_i32(star, MP_EFF_FLAIR_OFFSET), 90, "scope all, call {step}: in-match Star Boost must act");
        }

        let under_watched = run_match(&watched_cfg);
        assert!(
            under_watched == under_all,
            "scope watched_only must not change what the in-match Star Boost / Hero hooks do"
        );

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
            apply_in_match_post_call(
                m2.as_mut_ptr(),
                MatchTickSource::Pressing,
                Some(&watched_cfg),
                Some(&Arc::new(hero_observe)),
                Some(&log),
            );
        }
        let log_txt = fs::read_to_string(&log_path).expect("read log");
        assert!(
            log_txt.contains(&format!("matched UID {OBSERVED_UID}")),
            "watched_only must still emit Hero observe lines, got:\n{log_txt}"
        );
        assert_eq!(observed[0], observed_vanilla, "observe never writes");

        assert!(
            !log_txt.contains("scope=watched_only"),
            "the in-match Star Boost / Hero hooks must not log anything about scope, got:\n{log_txt}"
        );
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn last_hero_removed_with_mode_on_still_restores_through_in_match_hook() {
        const HERO_UID: u32 = 2_000_555_011;
        let mut hero_on = HeroConfig {
            mode: HeroMode::On,
            ..HeroConfig::default()
        };
        hero_on
            .players
            .push(HeroPlayerEntry::new(HERO_UID, HeroPresetKind::Overload));
        let mut hero_on = Arc::new(hero_on);
        let mut players = vec![make_match_player(HERO_UID, 20, PPM_BIT_PMOO, 70, 5000, 15, 8)];
        let vanilla = players[0].clone();
        let (_home, _away, mut m) = make_match(&mut players, 0x5C0F_E011);

        set_match_tick(&mut m, 1);
        unsafe {
            apply_in_match_post_call(m.as_mut_ptr(), MatchTickSource::Pressing, None, Some(&hero_on), None);
        }
        assert_eq!(players[0][MP_FLAIR_SIGNED_OFFSET] as i8, 98, "Hero Mode must boost first");

        Arc::make_mut(&mut hero_on).players.clear();
        set_match_tick(&mut m, 2);
        unsafe {
            apply_in_match_post_call(m.as_mut_ptr(), MatchTickSource::Pressing, None, Some(&hero_on), None);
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
        let star_only = LeverConfig::parse_strict("scope watched_only\nstar_flair_mode vanilla_cap\n")
            .expect("star only");
        assert!(vtable20_is_passthrough(&off, || false));
        assert!(vtable20_is_passthrough(&off_watched, || false));
        assert!(!vtable20_is_passthrough(&off, || true));
        assert!(!vtable20_is_passthrough(&off_watched, || true));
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

    #[test]
    fn vtable20_records_option_c_vanilla_snapshot_with_uid_after_remap_and_star_gate() {
        let cfg = LeverConfig::parse_strict(
            "remap 22 2.25 -75.0 -55 127\nstar_flair_mode vanilla_cap\n",
        )
        .expect("remap + star_flair cfg");
        let st = TestVt20State::new();

        // Full synthetic MATCH_PLAYER with UID at +0x50, a3 at +0x10, playing_data at +0x2E0.
        let uid: u32 = 2_000_919_001;
        let mut mp = vec![0u8; 0x1400];
        mp[0x50..0x54].copy_from_slice(&uid.to_le_bytes());

        let pd_off = 0x2E0usize;
        let block_off = pd_off + ATTR_BLOCK_OFFSET;
        for i in 0..15 {
            mp[block_off + i] = 1;
        }
        mp[block_off + 12] = 20;
        for i in 15..ATTR_BLOCK_LEN {
            mp[block_off + i] = ((i * 7 + 13) % 70 + 15) as u8;
        }
        mp[block_off + 22] = 31; // Finishing remaps negative: round(31*2.25 - 75) = -5
        mp[block_off + star_gate::ATTR_IDX_FLAIR] = 84;
        mp[block_off + star_gate::ATTR_IDX_TECHNIQUE] = 82;
        mp[pd_off + star_gate::PA_OFFSET..pd_off + star_gate::PA_OFFSET + 2]
            .copy_from_slice(&175u16.to_le_bytes());
        mp[pd_off + star_gate::CURRENT_REPUTATION_OFFSET
            ..pd_off + star_gate::CURRENT_REPUTATION_OFFSET + 2]
            .copy_from_slice(&7600u16.to_le_bytes());
        mp[pd_off + star_gate::CA_OFFSET..pd_off + star_gate::CA_OFFSET + 2]
            .copy_from_slice(&162u16.to_le_bytes());

        let mut vanilla = [0u8; ATTR_BLOCK_LEN];
        vanilla.copy_from_slice(&mp[block_off..block_off + ATTR_BLOCK_LEN]);

        let a3 = unsafe { mp.as_ptr().add(0x10) } as usize;
        let pd_ptr = unsafe { mp.as_mut_ptr().add(pd_off) };

        let out = unsafe {
            apply_vtable20_post_call_with_a3(pd_ptr, a3, 0, || Some(1), &cfg, || false, &st.view(), None)
        };
        assert_eq!(out, Some(ProcessOutcome::Remapped { total_players: 1 }));

        let mut after = [0u8; ATTR_BLOCK_LEN];
        after.copy_from_slice(&mp[block_off..block_off + ATTR_BLOCK_LEN]);
        assert_ne!(after, vanilla);
        assert_eq!(after[star_gate::ATTR_IDX_FLAIR], 88, "Star Gate must lift live Flair to 88");

        assert!(role_isolation::has_vanilla_snapshots());
        assert_eq!(
            role_isolation::lookup_vanilla_snapshot(uid, &after),
            Some(vanilla),
            "Option C registry must recover exact pre-remap + pre-Star-Gate vanilla block"
        );
        // Simulate Hero Mode mutating #41 Flair in-match -> lookup MUST still hit!
        let mut hero_live = after;
        hero_live[role_isolation::ATTR_IDX_FLAIR] = 99;
        assert_eq!(
            role_isolation::lookup_vanilla_snapshot(uid, &hero_live),
            Some(vanilla)
        );
    }

    fn make_full_mp_with_uid(uid: u32, flair: u8, finishing: u8) -> (Vec<u8>, [u8; ATTR_BLOCK_LEN]) {
        let mut mp = vec![0u8; 0x1400];
        mp[0x50..0x54].copy_from_slice(&uid.to_le_bytes());
        let pd_off = 0x2E0usize;
        let block_off = pd_off + ATTR_BLOCK_OFFSET;
        for slot in mp[block_off..block_off + 15].iter_mut() {
            *slot = 1;
        }
        mp[block_off + 12] = 20;
        for (i, slot) in mp[block_off + 15..block_off + ATTR_BLOCK_LEN]
            .iter_mut()
            .enumerate()
        {
            *slot = (((i + 15) * 5 + 11) % 65 + 15) as u8;
        }
        mp[block_off + 22] = finishing;
        mp[block_off + star_gate::ATTR_IDX_FLAIR] = flair;
        mp[block_off + star_gate::ATTR_IDX_TECHNIQUE] = 82;
        mp[pd_off + star_gate::PA_OFFSET..pd_off + star_gate::PA_OFFSET + 2]
            .copy_from_slice(&175u16.to_le_bytes());
        mp[pd_off + star_gate::CURRENT_REPUTATION_OFFSET
            ..pd_off + star_gate::CURRENT_REPUTATION_OFFSET + 2]
            .copy_from_slice(&7600u16.to_le_bytes());
        mp[pd_off + star_gate::CA_OFFSET..pd_off + star_gate::CA_OFFSET + 2]
            .copy_from_slice(&162u16.to_le_bytes());
        let mut vanilla = [0u8; ATTR_BLOCK_LEN];
        vanilla.copy_from_slice(&mp[block_off..block_off + ATTR_BLOCK_LEN]);
        (mp, vanilla)
    }

    #[test]
    fn unsupported_layout_keeps_channel_remap_and_option_c_but_skips_star_and_hero() {
        use crate::match_cache::layout::{ExtendedLayoutVersion, ScopedExtendedLayout};

        let _layout = ScopedExtendedLayout::new(ExtendedLayoutVersion::Unsupported);
        let st = TestVt20State::new();
        let reg = role_isolation::SnapshotRegistry::new();
        let uid = 2_000_810_003;
        let (mut mp, vanilla) = make_full_mp_with_uid(uid, 84, 32);
        const PD: usize = 0x2E0;
        for off in [0xE68, 0xE88] {
            mp[PD + off..PD + off + 8].fill(0xA5);
        }
        let mut expected = mp.clone();
        let run = |mp: &mut [u8], cfg: &LeverConfig| unsafe {
            apply_vtable20_post_call_with_sink(
                mp.as_mut_ptr().add(PD),
                mp.as_ptr().add(0x10) as usize,
                0,
                || panic!("unexpected watched getter query"),
                cfg,
                || panic!("unsupported layout queried Hero Mode"),
                |_| panic!("unsupported layout queried Hero UID"),
                &st.view(),
                SnapshotSink::Local(&reg),
                None,
            )
        };
        let cfg = LeverConfig::parse_strict(
            "scope all\nremap 22 0.5 40.0 1 100\nstar_flair_mode vanilla_cap\n",
        )
        .unwrap();
        assert_eq!(run(&mut mp, &cfg), Some(ProcessOutcome::Remapped { total_players: 1 }));
        expected[PD + ATTR_BLOCK_OFFSET + 22] = 56;
        assert_eq!(mp, expected, "only the remapped byte may change");
        let mut live = vanilla;
        live[22] = 56;
        assert_eq!(reg.lookup(uid, &live), Some(vanilla));

        // An invalid block would trip the latch if the Star-only call reached the guard.
        let star_only = LeverConfig::parse_strict("star_flair_mode vanilla_cap\n").unwrap();
        mp[PD + ATTR_BLOCK_OFFSET] = 0xFF;
        let before = mp.clone();
        assert_eq!(run(&mut mp, &star_only), Some(ProcessOutcome::NoActiveRules));
        assert_eq!(mp, before);
        assert!(!st.disabled.load(Ordering::Acquire));
    }

    #[test]
    fn vtable20_hero_on_records_unchanged_hero_player_and_skips_non_hero_teammate() {
        let levers_off = LeverConfig::parse_strict("").expect("Mod Off levers.cfg");
        let st = TestVt20State::new();
        let reg = role_isolation::SnapshotRegistry::new();

        let hero_uid: u32 = 2_000_810_001;
        let teammate_uid: u32 = 2_000_810_002;
        let (mut mp_hero, vanilla_hero) = make_full_mp_with_uid(hero_uid, 24, 65);
        let (mut mp_mate, vanilla_mate) = make_full_mp_with_uid(teammate_uid, 50, 65);

        let hero_a3 = unsafe { mp_hero.as_ptr().add(0x10) } as usize;
        let hero_pd = unsafe { mp_hero.as_mut_ptr().add(0x2E0) };
        let out_hero = unsafe {
            apply_vtable20_post_call_with_sink(
                hero_pd,
                hero_a3,
                0,
                || Some(1),
                &levers_off,
                || true,
                |uid| uid == hero_uid,
                &st.view(),
                SnapshotSink::Local(&reg),
                None,
            )
        };
        assert_eq!(out_hero, Some(ProcessOutcome::NoActiveRules));
        // Hero player's unchanged block IS recorded; after in-match Hero Mode writes #41 -> 98,
        // Option C still recovers vanilla Flair 24!
        let mut hero_boosted = vanilla_hero;
        hero_boosted[role_isolation::ATTR_IDX_FLAIR] = 98;
        assert_eq!(reg.lookup(hero_uid, &hero_boosted), Some(vanilla_hero));

        // Non-hero teammate is NOT recorded when unchanged.
        let mate_a3 = unsafe { mp_mate.as_ptr().add(0x10) } as usize;
        let mate_pd = unsafe { mp_mate.as_mut_ptr().add(0x2E0) };
        let out_mate = unsafe {
            apply_vtable20_post_call_with_sink(
                mate_pd,
                mate_a3,
                0,
                || Some(1),
                &levers_off,
                || true,
                |uid| uid == hero_uid,
                &st.view(),
                SnapshotSink::Local(&reg),
                None,
            )
        };
        assert_eq!(out_mate, Some(ProcessOutcome::NoActiveRules));
        assert_eq!(reg.lookup(teammate_uid, &vanilla_mate), None);
    }

    #[test]
    fn vtable20_evicts_stale_snapshot_on_unremapped_build_and_clears_on_mod_off() {
        let star_and_watched = LeverConfig::parse_strict(
            "scope watched_only\nremap 41 1.0 10.0 1 100\n",
        )
        .expect("flair-only watched_only cfg");
        let levers_off = LeverConfig::parse_strict("").expect("Mod Off");
        let st = TestVt20State::new();
        let reg = role_isolation::SnapshotRegistry::new();

        let uid_a: u32 = 2_000_820_001;
        let uid_b: u32 = 2_000_820_002;
        let (mut mp_a1, vanilla_a) = make_full_mp_with_uid(uid_a, 70, 62);
        let (mut mp_b1, vanilla_b) = make_full_mp_with_uid(uid_b, 72, 68);

        // Match 1 (watched): Flair-only remap mutates byte #41 -> 68B non-Flair key equals vanilla!
        let a3_a1 = unsafe { mp_a1.as_ptr().add(0x10) } as usize;
        let pd_a1 = unsafe { mp_a1.as_mut_ptr().add(0x2E0) };
        assert_eq!(
            unsafe {
                apply_vtable20_post_call_with_sink(
                    pd_a1,
                    a3_a1,
                    0,
                    || Some(1),
                    &star_and_watched,
                    || false,
                    |_| false,
                    &st.view(),
                    SnapshotSink::Local(&reg),
                    None,
                )
            },
            Some(ProcessOutcome::Remapped { total_players: 1 })
        );
        let a3_b1 = unsafe { mp_b1.as_ptr().add(0x10) } as usize;
        let pd_b1 = unsafe { mp_b1.as_mut_ptr().add(0x2E0) };
        assert_eq!(
            unsafe {
                apply_vtable20_post_call_with_sink(
                    pd_b1,
                    a3_b1,
                    0,
                    || Some(1),
                    &star_and_watched,
                    || false,
                    |_| false,
                    &st.view(),
                    SnapshotSink::Local(&reg),
                    None,
                )
            },
            Some(ProcessOutcome::Remapped { total_players: 2 })
        );
        assert_eq!(reg.lookup(uid_a, &vanilla_a), Some(vanilla_a));
        assert_eq!(reg.lookup(uid_b, &vanilla_b), Some(vanilla_b));

        // Match 2 (background `watched_only` skip for uid_a): stale snapshot for uid_a MUST be
        // evicted while uid_b remains untouched (and corrupt non-match buffers must not trip latch).
        let (mut mp_a2, _) = make_full_mp_with_uid(uid_a, 75, 62);
        let a3_a2 = unsafe { mp_a2.as_ptr().add(0x10) } as usize;
        let pd_a2 = unsafe { mp_a2.as_mut_ptr().add(0x2E0) };
        assert_eq!(
            unsafe {
                apply_vtable20_post_call_with_sink(
                    pd_a2,
                    a3_a2,
                    0,
                    || Some(0),
                    &star_and_watched,
                    || false,
                    |_| false,
                    &st.view(),
                    SnapshotSink::Local(&reg),
                    None,
                )
            },
            Some(ProcessOutcome::SkippedByScope { total_skipped: 1 })
        );
        assert_eq!(reg.lookup(uid_a, &vanilla_a), None, "unremapped match must evict stale uid_a");
        assert_eq!(reg.lookup(uid_b, &vanilla_b), Some(vanilla_b), "other player uid_b must stay");

        // Corrupt buffer on scope skip must never trip DISABLED even when `reg.has_entries()`.
        let mut corrupt_pd = playing_data_with_block([0xFFu8; 69]);
        assert_eq!(
            unsafe {
                apply_vtable20_post_call_with_sink(
                    corrupt_pd.as_mut_ptr(),
                    0,
                    0,
                    || Some(0),
                    &star_and_watched,
                    || false,
                    |_| false,
                    &st.view(),
                    SnapshotSink::Local(&reg),
                    None,
                )
            },
            Some(ProcessOutcome::SkippedByScope { total_skipped: 2 })
        );
        assert!(!st.disabled.load(Ordering::Acquire));

        // Hot-reload to `Mod Off` + `Hero Off` on corrupt / unrelated buffer must NOT wipe active
        // match snapshot for uid_b until uid_b itself is rebuilt unremapped (Round-2 M1).
        assert_eq!(
            unsafe {
                apply_vtable20_post_call_with_sink(
                    corrupt_pd.as_mut_ptr(),
                    0,
                    0,
                    || None,
                    &levers_off,
                    || false,
                    |_| false,
                    &st.view(),
                    SnapshotSink::Local(&reg),
                    None,
                )
            },
            Some(ProcessOutcome::NoActiveRules)
        );
        assert!(reg.has_entries(), "Mod Off on corrupt buffer must not wipe unrelated active match");
        assert_eq!(reg.lookup(uid_b, &vanilla_b), Some(vanilla_b));
        assert!(!st.disabled.load(Ordering::Acquire));

        // Rebuilding uid_b unremapped under `Mod Off` evicts uid_b cleanly.
        let (mut mp_b2, _) = make_full_mp_with_uid(uid_b, 72, 68);
        let a3_b2 = unsafe { mp_b2.as_ptr().add(0x10) } as usize;
        let pd_b2 = unsafe { mp_b2.as_mut_ptr().add(0x2E0) };
        assert_eq!(
            unsafe {
                apply_vtable20_post_call_with_sink(
                    pd_b2,
                    a3_b2,
                    0,
                    || None,
                    &levers_off,
                    || false,
                    |_| false,
                    &st.view(),
                    SnapshotSink::Local(&reg),
                    None,
                )
            },
            Some(ProcessOutcome::NoActiveRules)
        );
        assert_eq!(reg.lookup(uid_b, &vanilla_b), None);
        assert!(!st.disabled.load(Ordering::Acquire));
    }

    #[test]
    fn mid_match_mod_off_preserves_active_match_isolation_until_player_rebuilt_unremapped() {
        unsafe extern "system" fn mock_orig_sum(
            this: *mut u8,
            _role_mask: u64,
            _pos_mask: u32,
            _pos_rating: i8,
            _arg5: i32,
            _arg6: u8,
        ) -> u8 {
            unsafe {
                let p = this.add(role_isolation::PLAYING_DATA_ATTRS_OFFSET);
                (*p.add(22)).wrapping_add(*p.add(role_isolation::ATTR_IDX_FLAIR))
            }
        }

        unsafe extern "system" fn mock_base_sum(
            shadow_ptr: *mut u8,
            _role_mask: u64,
            _pos_mask: u32,
            _pos_rating: i8,
            _arg5: i32,
            _arg6: u8,
        ) -> u8 {
            let shadow = unsafe { &*(shadow_ptr as *const role_isolation::BasePlayingDataShadow) };
            shadow.attrs[22].wrapping_add(shadow.attrs[role_isolation::ATTR_IDX_FLAIR])
        }

        let cfg_on = LeverConfig::parse_strict(
            "remap 22 0.5 40.0 1 100\nremap 41 1.0 10.0 1 100\n",
        )
        .expect("in-range remap cfg");
        let levers_off = LeverConfig::parse_strict("").expect("Mod Off");
        let st = TestVt20State::new();
        let reg = role_isolation::SnapshotRegistry::new();

        let uid_a: u32 = 2_000_830_001;
        let uid_b: u32 = 2_000_830_002;
        let uid_c: u32 = 2_000_830_003;
        let (mut mp_a, vanilla_a) = make_full_mp_with_uid(uid_a, 50, 32); // 32->56, 50->60
        let (mut mp_b, vanilla_b) = make_full_mp_with_uid(uid_b, 40, 24); // 24->52, 40->50

        let build_player = |mp: &mut Vec<u8>, a10: u8, cfg: &LeverConfig| unsafe {
            let a3 = mp.as_ptr().add(0x10) as usize;
            let pd = mp.as_mut_ptr().add(0x2E0);
            apply_vtable20_post_call_with_sink(
                pd,
                a3,
                a10,
                || Some(1),
                cfg,
                || false,
                |_| false,
                &st.view(),
                SnapshotSink::Local(&reg),
                None,
            )
        };

        assert_eq!(
            build_player(&mut mp_a, 0, &cfg_on),
            Some(ProcessOutcome::Remapped { total_players: 1 })
        );
        assert_eq!(
            build_player(&mut mp_b, 0, &cfg_on),
            Some(ProcessOutcome::Remapped { total_players: 2 })
        );

        let eval_mp = |mp: &mut Vec<u8>, uid: u32, role_mask: u64| unsafe {
            role_isolation::dispatch_role_rating(
                mp.as_mut_ptr().add(0x478),
                role_mask,
                0x10,
                18,
                -1,
                1,
                false,
                false,
                mock_orig_sum as *const () as usize,
                mock_base_sum as *const () as usize,
                0x1_84EF_4B48,
                Some(&reg),
                |_| uid,
            )
        };

        // Both active-match players isolate back to vanilla sums (32+50=82, 24+40=64).
        assert_eq!(eval_mp(&mut mp_a, uid_a, 1), vanilla_a[22] + vanilla_a[41]);
        assert_eq!(eval_mp(&mut mp_b, uid_b, 2), vanilla_b[22] + vanilla_b[41]);

        // Mid-match switch to Mod Off: corrupt buffer, a10=1 non-match call for uid_a, and a10=0
        // build for unrelated uid_c must ALL preserve active match isolation for uid_a and uid_b.
        let mut corrupt_pd = playing_data_with_block([0xFFu8; 69]);
        assert_eq!(
            unsafe {
                apply_vtable20_post_call_with_sink(
                    corrupt_pd.as_mut_ptr(),
                    0,
                    0,
                    || None,
                    &levers_off,
                    || false,
                    |_| false,
                    &st.view(),
                    SnapshotSink::Local(&reg),
                    None,
                )
            },
            Some(ProcessOutcome::NoActiveRules)
        );
        let (mut mp_a_nonmatch, _) = make_full_mp_with_uid(uid_a, 50, 32);
        assert_eq!(
            build_player(&mut mp_a_nonmatch, 1, &levers_off),
            Some(ProcessOutcome::NoActiveRules)
        );
        let (mut mp_c, _) = make_full_mp_with_uid(uid_c, 60, 70);
        assert_eq!(
            build_player(&mut mp_c, 0, &levers_off),
            Some(ProcessOutcome::NoActiveRules)
        );

        assert!(!st.disabled.load(Ordering::Acquire));
        assert_eq!(eval_mp(&mut mp_a, uid_a, 3), vanilla_a[22] + vanilla_a[41]);
        assert_eq!(eval_mp(&mut mp_b, uid_b, 4), vanilla_b[22] + vanilla_b[41]);

        // Next match: rebuild uid_a unremapped under Mod Off (using a Flair-only remap case where
        // 68B non-Flair key matches vanilla, or remapped key if recreated) -> evicts uid_a only.
        let (mut mp_a_rebuilt, _) = make_full_mp_with_uid(uid_a, 50, 56);
        assert_eq!(
            build_player(&mut mp_a_rebuilt, 0, &levers_off),
            Some(ProcessOutcome::NoActiveRules)
        );
        assert_eq!(
            eval_mp(&mut mp_a_rebuilt, uid_a, 5),
            56 + 50,
            "rebuilt unremapped uid_a must passthrough current vanilla attrs"
        );
        assert_eq!(
            eval_mp(&mut mp_b, uid_b, 6),
            vanilla_b[22] + vanilla_b[41],
            "uid_b must stay isolated until uid_b is rebuilt unremapped"
        );

        // Rebuilding uid_b unremapped finally evicts uid_b too.
        let (mut mp_b_rebuilt, _) = make_full_mp_with_uid(uid_b, 40, 52);
        assert_eq!(
            build_player(&mut mp_b_rebuilt, 0, &levers_off),
            Some(ProcessOutcome::NoActiveRules)
        );
        assert_eq!(eval_mp(&mut mp_b_rebuilt, uid_b, 7), 52 + 40);
    }

    #[test]
    fn a10_nonzero_non_match_call_never_evicts_active_snapshot_under_star_or_other_hero() {
        unsafe extern "system" fn mock_orig_flair(
            this: *mut u8,
            _role_mask: u64,
            _pos_mask: u32,
            _pos_rating: i8,
            _arg5: i32,
            _arg6: u8,
        ) -> u8 {
            unsafe {
                *this.add(role_isolation::PLAYING_DATA_ATTRS_OFFSET + role_isolation::ATTR_IDX_FLAIR)
            }
        }

        unsafe extern "system" fn mock_base_flair(
            shadow_ptr: *mut u8,
            _role_mask: u64,
            _pos_mask: u32,
            _pos_rating: i8,
            _arg5: i32,
            _arg6: u8,
        ) -> u8 {
            let shadow = unsafe { &*(shadow_ptr as *const role_isolation::BasePlayingDataShadow) };
            shadow.attrs[role_isolation::ATTR_IDX_FLAIR]
        }

        let levers_off = LeverConfig::parse_strict("").expect("Mod Off");
        let star_cfg = LeverConfig::parse_strict(
            "scope watched_only\nremap 41 1.0 10.0 1 100\nstar_flair_mode vanilla_cap\n",
        )
        .expect("watched_only + flair remap + star_flair");
        let flair_cfg = LeverConfig::parse_strict(
            "scope watched_only\nremap 41 1.0 10.0 1 100\n",
        )
        .expect("watched_only + flair remap");

        let eval_live_flair =
            |mp: &mut Vec<u8>, uid: u32, role_mask: u64, reg: &role_isolation::SnapshotRegistry| unsafe {
                role_isolation::dispatch_role_rating(
                    mp.as_mut_ptr().add(0x478),
                    role_mask,
                    0x10,
                    18,
                    -1,
                    1,
                    false,
                    false,
                    mock_orig_flair as *const () as usize,
                    mock_base_flair as *const () as usize,
                    0x1_84EF_4B48,
                    Some(reg),
                    |_| uid,
                )
            };

        for (case_idx, (uid, cfg, hero_on, other_hero_uid)) in [
            (2_000_840_001u32, &star_cfg, false, 0u32),
            (2_000_840_002u32, &flair_cfg, true, 999u32),
        ]
        .into_iter()
        .enumerate()
        {
            let st = TestVt20State::new();
            let reg = role_isolation::SnapshotRegistry::new();

            // Watched match build (a10 = 0, query_vt1 = Some(1)): Flair remaps 50 -> 60.
            let (mut mp_live, vanilla) = make_full_mp_with_uid(uid, 50, 32);
            let a3_live = unsafe { mp_live.as_ptr().add(0x10) } as usize;
            let pd_live = unsafe { mp_live.as_mut_ptr().add(0x2E0) };
            assert_eq!(
                unsafe {
                    apply_vtable20_post_call_with_sink(
                        pd_live,
                        a3_live,
                        0,
                        || Some(1),
                        cfg,
                        || hero_on,
                        |u| u == other_hero_uid,
                        &st.view(),
                        SnapshotSink::Local(&reg),
                        None,
                    )
                },
                Some(ProcessOutcome::Remapped { total_players: 1 })
            );
            assert_eq!(mp_live[0x2E0 + ATTR_BLOCK_OFFSET + role_isolation::ATTR_IDX_FLAIR], 60);
            assert_eq!(eval_live_flair(&mut mp_live, uid, 10 + case_idx as u64, &reg), 50);

            // Mid-match non-match call (a10 = 1) for the SAME uid: falls past scope_skip_total
            // because Star Gate or other-UID Hero Mode is active, and MUST NOT evict the live
            // match snapshot!
            let (mut mp_non_match, _) = make_full_mp_with_uid(uid, 50, 32);
            let a3_nm = unsafe { mp_non_match.as_ptr().add(0x10) } as usize;
            let pd_nm = unsafe { mp_non_match.as_mut_ptr().add(0x2E0) };
            assert_eq!(
                unsafe {
                    apply_vtable20_post_call_with_sink(
                        pd_nm,
                        a3_nm,
                        1,
                        || Some(1),
                        cfg,
                        || hero_on,
                        |u| u == other_hero_uid,
                        &st.view(),
                        SnapshotSink::Local(&reg),
                        None,
                    )
                },
                Some(ProcessOutcome::SkippedByScope { total_skipped: 1 })
            );
            let mut live_block = [0u8; ATTR_BLOCK_LEN];
            live_block.copy_from_slice(&mp_live[0x2E0 + ATTR_BLOCK_OFFSET..0x2E0 + ATTR_BLOCK_OFFSET + ATTR_BLOCK_LEN]);
            assert_eq!(
                reg.lookup(uid, &live_block),
                Some(vanilla),
                "a10 != 0 non-match call must never evict active match snapshot"
            );
            assert_eq!(
                eval_live_flair(&mut mp_live, uid, 20 + case_idx as u64, &reg),
                50,
                "live match AI role evaluation must stay isolated at vanilla Flair 50"
            );

            // Real next-match unremapped build (a10 = 0, Mod Off + Hero Off) DOES evict.
            let (mut mp_next, _) = make_full_mp_with_uid(uid, 50, 32);
            let a3_next = unsafe { mp_next.as_ptr().add(0x10) } as usize;
            let pd_next = unsafe { mp_next.as_mut_ptr().add(0x2E0) };
            assert_eq!(
                unsafe {
                    apply_vtable20_post_call_with_sink(
                        pd_next,
                        a3_next,
                        0,
                        || None,
                        &levers_off,
                        || false,
                        |_| false,
                        &st.view(),
                        SnapshotSink::Local(&reg),
                        None,
                    )
                },
                Some(ProcessOutcome::NoActiveRules)
            );
            assert_eq!(reg.lookup(uid, &live_block), None);
        }
    }
}
