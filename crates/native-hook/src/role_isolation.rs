//! Option C — Engine-level AI role suitability isolation (`simatch::MATCH_PLAYING_DATA::vt[1]`
//! IP and `vt[2]` OOP).
//!
//! Isolates FM27's in-match AI role suitability evaluators (50 IP + 39 OOP roles) so tactical
//! decisions, substitutions, and look-ahead simulations always score immutable vanilla `1..=100`
//! attributes while live match gameplay (`get_effective_attribute` `0x184755770`) retains full
//! `levers.cfg` remapped curves (including negative signed `i8` offsets and `> 100` headroom):
//!
//! - **Design A1 (Zero-Race 80-Byte Stack Shadow)**: Resolves `simatchshared::BASE_PLAYING_DATA`
//!   `vt[1]` (`0x1800D08C0`) and `vt[2]` (`0x1849D0390`) **read-only** via RTTI (never patching
//!   `BASE_PLAYING_DATA` or `db::PLAYING_DATA`). Evaluates on an 80-byte stack-allocated
//!   [`BasePlayingDataShadow`] fronted by a collision-free 256-entry lock-free TLS result cache,
//!   NEVER mutating `this + 0x08..+0x4D` or `this`'s unsynchronized LRU caches (`+0x50..+0xB80`).
//! - **Design B (Content-Keyed Bounded Snapshot Registry)**: 16-shard 2-generation bounded
//!   `RwLock` registry (32,768 active + 32,768 previous per shard; 1,048,576 entries max) keyed by
//!   `non_flair_68b` (`attrs[0..41] || attrs[42..69]`) with optional `MATCH_PLAYER + 0x50` UID
//!   disambiguation. Survives `MATCH` serialization/deserialization, `MATCH_PLAYER::clone`,
//!   pre-match Star Gate and in-match Hero Mode `#41 Flair` writes, and `levers.cfg` hot-reload.
//! - **Design C (Complete Fallback Matrix)**: `DISABLED` / unreadable `this` -> passthrough to
//!   `orig_vt1`/`orig_vt2`; registry hit -> vanilla shadow; unseen valid vanilla (`[0..15] <= 20`
//!   and `[15..69] <= 100`) -> native passthrough; unseen out-of-range (e.g., remapped `.pkm`
//!   replay from a prior session or ring eviction) -> signed `i8` clamped shadow (`[0, 20]` /
//!   `[1, 100]`) -> `BASE_vt1`/`BASE_vt2`.

#[cfg(any(test, windows, target_os = "macos"))]
mod persistence;
#[cfg(any(test, windows, target_os = "macos"))]
pub(crate) use persistence::init_global_persistence;
#[cfg(any(windows, target_os = "macos"))]
pub(crate) use persistence::PreparedPersistence;

use std::cell::RefCell;
use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::sync::{OnceLock, RwLock};

#[cfg(any(windows, target_os = "macos"))]
use crate::hook;
use crate::hook::ATTR_BLOCK_LEN;
use crate::match_cache::MbiCache;
#[cfg(any(windows, target_os = "macos"))]
use crate::rtti::PlayingDataVtableTarget;
#[cfg(all(windows, test))]
use crate::win32;

/// Exact Win64 x64 ABI of `simatch::MATCH_PLAYING_DATA::vt[1]`/`vt[2]` and
/// `simatchshared::BASE_PLAYING_DATA::vt[1]`/`vt[2]`:
/// 4 register args (`rcx`, `rdx`, `r8d`, `r9b`) + 2 stack args (`[rsp+0x20]`, `[rsp+0x28]`),
/// 0 XMM args, returning `u8` (`0..=200` suitability score).
pub type PlayingDataRoleRatingFn = unsafe extern "system" fn(
    this: *mut u8,
    role_mask: u64,
    pos_mask: u32,
    pos_rating: i8,
    arg5: i32,
    arg6: u8,
) -> u8;

/// Offset of the 69-byte attribute block inside `BASE_PLAYING_DATA` / `MATCH_PLAYING_DATA`.
pub const PLAYING_DATA_ATTRS_OFFSET: usize = 0x08;
/// Index of `#41 Flair` inside the 69-byte attribute block (masked out of the snapshot key so
/// pre-match Star Gate and in-match Hero Mode mutations of `MP + 0x4A9` never break lookup).
pub const ATTR_IDX_FLAIR: usize = 41;
/// Length of the non-Flair primary content key (`attrs[0..41] || attrs[42..69]`).
pub const NON_FLAIR_KEY_LEN: usize = ATTR_BLOCK_LEN - 1;

/// Distance from the role data vptr to the UID; both move back eight bytes on Darwin.
pub const MATCH_PLAYING_DATA_UID_BACK_OFFSET: usize = 0x428;
/// Minimum plausible `this` address permitting subtraction of [`MATCH_PLAYING_DATA_UID_BACK_OFFSET`].
pub const MATCH_PLAYING_DATA_MIN_UID_ADDR: usize = 0x10000 + MATCH_PLAYING_DATA_UID_BACK_OFFSET;
/// Both player builders pass `playing_data - a3 == 0x2D0`.
pub const VT20_PLAYING_DATA_MINUS_A3: usize = 0x2D0;
/// Offset of the player UID from argument `a3` on both platforms.
pub const VT20_A3_UID_OFFSET: usize = 0x40;

/// Number of independent `RwLock` shards in [`SnapshotRegistry`] (power of 2).
pub const REGISTRY_SHARDS: usize = 16;
/// Lazy tables: 16 × 32,768 × 2 generations = 1,048,576 entries maximum.
pub const SHARD_GEN_CAPACITY: usize = 32_768;
/// Cap on distinct UIDs stored under an identical 68-byte non-Flair attribute fingerprint.
const MAX_UID_VARIANTS_PER_KEY: usize = 16;

/// Direct-mapped per-thread result cache size (power of 2; ~24 KB per evaluating thread).
const TLS_CACHE_ENTRIES: usize = 256;
const TLS_CACHE_MASK: usize = TLS_CACHE_ENTRIES - 1;

/// Per-thread `VirtualQuery` cache check budget before forcing a fresh OS query even within a
/// single long-running match.
const ROLE_MBI_CALL_BUDGET: u32 = 4096;

/// Global epoch invalidating per-thread [`TLS_ROLE_MBI_CACHE`] entries across match builds,
/// match teardown, and 1-second background ticks.
static ROLE_MBI_EPOCH: AtomicU64 = AtomicU64::new(1);

/// Advances the global MBI-cache epoch so every thread refreshes its cached `VirtualQuery`
/// regions on its next role-rating check.
#[inline]
pub(crate) fn bump_role_mbi_epoch() {
    ROLE_MBI_EPOCH.fetch_add(1, Ordering::Release);
}

/// Stack-allocated 80-byte (`0x50`) `simatchshared::BASE_PLAYING_DATA` shadow passed to read-only
/// `BASE_PLAYING_DATA::vt[1]` / `vt[2]` so `this` is never mutated and zero data races can occur.
#[repr(C, align(8))]
#[derive(Clone, Copy)]
pub struct BasePlayingDataShadow {
    pub vptr: usize,
    pub attrs: [u8; ATTR_BLOCK_LEN],
    pub _pad: [u8; 3],
}

const _: () = {
    assert!(std::mem::size_of::<BasePlayingDataShadow>() == 0x50);
    assert!(std::mem::align_of::<BasePlayingDataShadow>() == 8);
    assert!(std::mem::offset_of!(BasePlayingDataShadow, vptr) == 0x00);
    assert!(std::mem::offset_of!(BasePlayingDataShadow, attrs) == PLAYING_DATA_ATTRS_OFFSET);
};

#[cfg(any(windows, target_os = "macos"))]
static BASE_PLAYING_VTABLE: AtomicUsize = AtomicUsize::new(0);
#[cfg(any(windows, target_os = "macos"))]
static ORIG_BASE_PLAYING_VT1: AtomicUsize = AtomicUsize::new(0);
#[cfg(any(windows, target_os = "macos"))]
static ORIG_BASE_PLAYING_VT2: AtomicUsize = AtomicUsize::new(0);
static ORIG_MATCH_PLAYING_VT1: AtomicUsize = AtomicUsize::new(0);
static ORIG_MATCH_PLAYING_VT2: AtomicUsize = AtomicUsize::new(0);

static HAS_VANILLA_SNAPSHOTS: AtomicBool = AtomicBool::new(false);
static GLOBAL_REGISTRY: OnceLock<SnapshotRegistry> = OnceLock::new();

/// Returns `(ip_vt1_installed, oop_vt2_installed)` for Option C AI role isolation hooks.
pub fn role_isolation_hooks_installed() -> (bool, bool) {
    (
        ORIG_MATCH_PLAYING_VT1.load(Ordering::Acquire) != 0,
        ORIG_MATCH_PLAYING_VT2.load(Ordering::Acquire) != 0,
    )
}

/// Fast atomic check indicating whether any vanilla snapshot has been recorded in the global
/// registry during this session.
#[inline]
pub fn has_vanilla_snapshots() -> bool {
    HAS_VANILLA_SNAPSHOTS.load(Ordering::Acquire)
}

/// Extracts the 68-byte content key (`attrs[0..41] || attrs[42..69]`), masking out `#41 Flair`.
#[inline]
pub fn extract_non_flair_key(attrs: &[u8; ATTR_BLOCK_LEN]) -> [u8; NON_FLAIR_KEY_LEN] {
    let mut key = [0u8; NON_FLAIR_KEY_LEN];
    key[..ATTR_IDX_FLAIR].copy_from_slice(&attrs[..ATTR_IDX_FLAIR]);
    key[ATTR_IDX_FLAIR..].copy_from_slice(&attrs[ATTR_IDX_FLAIR + 1..]);
    key
}

/// Returns `true` when all 15 position bytes are `<= 20` and all 54 attribute bytes are `<= 100`
/// (including all-zero buffers). Used on snapshot misses to passthrough untouched vanilla players.
#[inline]
pub fn is_valid_vanilla_attr_block(attrs: &[u8; ATTR_BLOCK_LEN]) -> bool {
    attrs[..15].iter().all(|&b| b <= 20) && attrs[15..ATTR_BLOCK_LEN].iter().all(|&b| b <= 100)
}

/// Clamps an unseen out-of-range attribute block (e.g., a remapped `.pkm` replay from a prior
/// session or an evicted snapshot) back into safe vanilla bounds (`[0, 20]` positions, `[1, 100]`
/// attributes using signed `i8` interpretation) without mutating the source buffer.
#[inline]
pub fn sanitize_out_of_range_attr_block(attrs: &[u8; ATTR_BLOCK_LEN]) -> [u8; ATTR_BLOCK_LEN] {
    let mut out = [0u8; ATTR_BLOCK_LEN];
    for i in 0..15 {
        out[i] = (attrs[i] as i8).clamp(0, 20) as u8;
    }
    for i in 15..ATTR_BLOCK_LEN {
        out[i] = (attrs[i] as i8).clamp(1, 100) as u8;
    }
    out
}

#[inline]
fn normalize_uid(uid: u32) -> u32 {
    if uid == u32::MAX {
        0
    } else {
        uid
    }
}

/// Reads the optional `MATCH_PLAYER + 0x50` UID during `GAME_MATCH_BUILDER::vtable[20]` when
/// `playing_data - a3 == 0x2D0` holds and `a3 + 0x40` is readable. Returns `0` otherwise.
///
/// # Safety
/// `playing_data` and `a3` must come from a `GAME_MATCH_BUILDER::vtable[20]` call (or synthetic
/// test memory matching the `0x2D0` layout invariant).
pub(crate) unsafe fn read_uid_from_vt20_a3(playing_data: *const u8, a3: usize) -> u32 {
    if playing_data.is_null()
        || a3 < 0x10000
        || (playing_data as usize).wrapping_sub(a3) != VT20_PLAYING_DATA_MINUS_A3
    {
        return 0;
    }
    let Some(uid_addr) = a3.checked_add(VT20_A3_UID_OFFSET) else {
        return 0;
    };
    #[cfg(any(windows, target_os = "macos"))]
    if !crate::memory::is_range_readable(uid_addr, std::mem::size_of::<u32>()) {
        return 0;
    }
    normalize_uid(unsafe { std::ptr::read_unaligned(uid_addr as *const u32) })
}

/// Validates `[start, start + len)` readability via the epoch- and budget-bounded per-thread
/// [`MbiCache`] so repeated checks inside live match heap regions avoid per-call `VirtualQuery`
/// syscalls without retaining stale regions across page decommit/re-protect boundaries.
#[inline]
fn is_range_readable_cached(start: usize, len: usize) -> bool {
    is_range_readable_at_epoch(start, len, ROLE_MBI_EPOCH.load(Ordering::Acquire))
}

#[inline]
fn is_range_readable_at_epoch(start: usize, len: usize, cur_epoch: u64) -> bool {
    TLS_ROLE_MBI_CACHE
        .try_with(|cell| match cell.try_borrow_mut() {
            Ok(mut state) => {
                if state.epoch != cur_epoch || state.remaining_budget == 0 {
                    state.cache = MbiCache::new();
                    state.epoch = cur_epoch;
                    state.remaining_budget = ROLE_MBI_CALL_BUDGET;
                }
                state.remaining_budget -= 1;
                state.cache.is_readable(start, len)
            }
            Err(_) => MbiCache::new().is_readable(start, len),
        })
        .unwrap_or_else(|_| MbiCache::new().is_readable(start, len))
}

/// Reads the optional player UID at `this - 0x428` using the per-thread [`MbiCache`].
#[cfg(any(windows, target_os = "macos"))]
unsafe fn read_uid_from_match_playing_data(this: *const u8) -> u32 {
    let addr = this as usize;
    if addr < MATCH_PLAYING_DATA_MIN_UID_ADDR {
        return 0;
    }
    let uid_addr = addr.wrapping_sub(MATCH_PLAYING_DATA_UID_BACK_OFFSET);
    if !is_range_readable_cached(uid_addr, std::mem::size_of::<u32>()) {
        return 0;
    }
    normalize_uid(unsafe { std::ptr::read_unaligned(uid_addr as *const u32) })
}

#[inline]
fn splitmix64(mut x: u64) -> u64 {
    x ^= x >> 30;
    x = x.wrapping_mul(0xBF58_476D_1CE4_E5B9);
    x ^= x >> 27;
    x = x.wrapping_mul(0x94D0_49BB_1331_11EB);
    x ^ (x >> 31)
}

#[inline]
fn hash_bytes_68(key: &[u8; NON_FLAIR_KEY_LEN]) -> u64 {
    let mut h: u64 = 0x9E37_79B9_7F4A_7C15;
    let mut i = 0;
    while i + 8 <= NON_FLAIR_KEY_LEN {
        let chunk = u64::from_le_bytes([
            key[i],
            key[i + 1],
            key[i + 2],
            key[i + 3],
            key[i + 4],
            key[i + 5],
            key[i + 6],
            key[i + 7],
        ]);
        h = splitmix64(h ^ chunk);
        i += 8;
    }
    let tail = u32::from_le_bytes([key[64], key[65], key[66], key[67]]) as u64;
    splitmix64(h ^ tail)
}

#[inline]
fn shard_index(key: &[u8; NON_FLAIR_KEY_LEN]) -> usize {
    (hash_bytes_68(key) as usize) & (REGISTRY_SHARDS - 1)
}

#[inline]
fn hash_tls_slot(
    eval_fn: usize,
    is_oop: bool,
    attrs: &[u8; ATTR_BLOCK_LEN],
    role_mask: u64,
    pos_mask: u32,
    pos_rating: i8,
) -> usize {
    let mut h: u64 = (eval_fn as u64)
        ^ role_mask.wrapping_mul(0x9E37_79B9_7F4A_7C15)
        ^ ((pos_mask as u64) << 17)
        ^ (((pos_rating as u8) as u64) << 1)
        ^ (is_oop as u64);
    let mut i = 0;
    while i + 8 <= ATTR_BLOCK_LEN {
        let chunk = u64::from_le_bytes([
            attrs[i],
            attrs[i + 1],
            attrs[i + 2],
            attrs[i + 3],
            attrs[i + 4],
            attrs[i + 5],
            attrs[i + 6],
            attrs[i + 7],
        ]);
        h = h.rotate_left(13).wrapping_mul(0x9E37_79B9_7F4A_7C15) ^ chunk;
        i += 8;
    }
    let tail = (attrs[64] as u64)
        | ((attrs[65] as u64) << 8)
        | ((attrs[66] as u64) << 16)
        | ((attrs[67] as u64) << 24)
        | ((attrs[68] as u64) << 32);
    (splitmix64(h ^ tail) as usize) & TLS_CACHE_MASK
}

enum KeyBucket {
    Single {
        uid: u32,
        vanilla: [u8; ATTR_BLOCK_LEN],
    },
    Multi(Vec<(u32, [u8; ATTR_BLOCK_LEN])>),
}

impl KeyBucket {
    fn contains_uid(&self, uid: u32) -> bool {
        match self {
            Self::Single { uid: u, .. } => *u == uid,
            Self::Multi(entries) => entries.iter().any(|(u, _)| *u == uid),
        }
    }

    /// Inserts or updates `(uid, vanilla)` and returns `true` iff a new entry was added.
    fn upsert(&mut self, uid: u32, vanilla: [u8; ATTR_BLOCK_LEN]) -> bool {
        match self {
            Self::Single {
                uid: cur_uid,
                vanilla: cur_val,
            } => {
                if *cur_uid == uid {
                    *cur_val = vanilla;
                    false
                } else {
                    let prev_entry = (*cur_uid, *cur_val);
                    *self = Self::Multi(vec![prev_entry, (uid, vanilla)]);
                    true
                }
            }
            Self::Multi(entries) => {
                if let Some((_, slot)) = entries.iter_mut().find(|(u, _)| *u == uid) {
                    *slot = vanilla;
                    return false;
                }
                if entries.len() < MAX_UID_VARIANTS_PER_KEY {
                    entries.push((uid, vanilla));
                    true
                } else {
                    entries.remove(0);
                    entries.push((uid, vanilla));
                    false
                }
            }
        }
    }

    fn lookup_exact_uid(&self, uid: u32) -> Option<[u8; ATTR_BLOCK_LEN]> {
        match self {
            Self::Single { uid: u, vanilla } => (*u == uid).then_some(*vanilla),
            Self::Multi(entries) => entries
                .iter()
                .rev()
                .find(|(u, _)| *u == uid)
                .map(|(_, v)| *v),
        }
    }

    fn lookup_any(&self) -> [u8; ATTR_BLOCK_LEN] {
        match self {
            Self::Single { vanilla, .. } => *vanilla,
            Self::Multi(entries) => entries
                .iter()
                .rev()
                .find(|(u, _)| *u == 0)
                .or_else(|| entries.last())
                .map(|(_, v)| *v)
                .unwrap_or([0u8; ATTR_BLOCK_LEN]),
        }
    }

    /// Removes entries matching `stored_uid == target_uid || stored_uid == 0`.
    /// Returns `(removed_count, bucket_is_now_empty)`.
    fn evict_matching(&mut self, target_uid: u32) -> (usize, bool) {
        let should_remove = |stored: u32| stored == target_uid || stored == 0;
        match self {
            Self::Single { uid, .. } => {
                if should_remove(*uid) {
                    (1, true)
                } else {
                    (0, false)
                }
            }
            Self::Multi(entries) => {
                let before = entries.len();
                entries.retain(|(u, _)| !should_remove(*u));
                let removed = before - entries.len();
                if entries.is_empty() {
                    (removed, true)
                } else if entries.len() == 1 {
                    let (u, v) = entries[0];
                    *self = Self::Single { uid: u, vanilla: v };
                    (removed, false)
                } else {
                    (removed, false)
                }
            }
        }
    }
}

#[derive(Default)]
struct GenTable {
    map: HashMap<[u8; NON_FLAIR_KEY_LEN], KeyBucket>,
    entry_count: usize,
}

impl GenTable {
    fn contains(&self, key: &[u8; NON_FLAIR_KEY_LEN], uid: u32) -> bool {
        self.map.get(key).is_some_and(|b| b.contains_uid(uid))
    }

    fn insert(&mut self, key: [u8; NON_FLAIR_KEY_LEN], uid: u32, vanilla: [u8; ATTR_BLOCK_LEN]) {
        if let Some(bucket) = self.map.get_mut(&key) {
            if bucket.upsert(uid, vanilla) {
                self.entry_count += 1;
            }
        } else {
            self.map.insert(key, KeyBucket::Single { uid, vanilla });
            self.entry_count += 1;
        }
    }

    fn evict(&mut self, key: &[u8; NON_FLAIR_KEY_LEN], uid: u32) -> usize {
        let Some(bucket) = self.map.get_mut(key) else {
            return 0;
        };
        let (removed, empty) = bucket.evict_matching(uid);
        self.entry_count = self.entry_count.saturating_sub(removed);
        if empty {
            self.map.remove(key);
        }
        removed
    }

    fn clear(&mut self) {
        self.map.clear();
        self.entry_count = 0;
    }
}

#[derive(Default)]
struct RegistryShard {
    active: GenTable,
    prev: GenTable,
    #[cfg(any(test, windows, target_os = "macos"))]
    seq: u64,
}

impl RegistryShard {
    fn record(
        &mut self,
        key: [u8; NON_FLAIR_KEY_LEN],
        uid: u32,
        vanilla: [u8; ATTR_BLOCK_LEN],
        gen_cap: usize,
    ) {
        if self.active.contains(&key, uid) {
            self.active.insert(key, uid, vanilla);
            return;
        }
        if self.active.entry_count >= gen_cap {
            std::mem::swap(&mut self.prev, &mut self.active);
            self.active.clear();
        }
        self.active.insert(key, uid, vanilla);
    }

    fn lookup(&self, key: &[u8; NON_FLAIR_KEY_LEN], uid: u32) -> Option<[u8; ATTR_BLOCK_LEN]> {
        if uid != 0 && uid != u32::MAX {
            // Known player UID: check exact UID across both generations first.
            if let Some(v) = self
                .active
                .map
                .get(key)
                .and_then(|b| b.lookup_exact_uid(uid))
            {
                return Some(v);
            }
            if let Some(v) = self.prev.map.get(key).and_then(|b| b.lookup_exact_uid(uid)) {
                return Some(v);
            }
            // Only fall back to entries stored without a UID (`stored_uid == 0`); never return
            // an entry recorded under a different known non-zero UID.
            if let Some(v) = self.active.map.get(key).and_then(|b| b.lookup_exact_uid(0)) {
                return Some(v);
            }
            if let Some(v) = self.prev.map.get(key).and_then(|b| b.lookup_exact_uid(0)) {
                return Some(v);
            }
            return None;
        }
        // Unknown/unreadable UID (`0` or `u32::MAX`): fall back to content-key-only match.
        if let Some(bucket) = self.active.map.get(key) {
            return Some(bucket.lookup_any());
        }
        if let Some(bucket) = self.prev.map.get(key) {
            return Some(bucket.lookup_any());
        }
        None
    }

    fn evict(&mut self, key: &[u8; NON_FLAIR_KEY_LEN], uid: u32) -> usize {
        self.active.evict(key, uid) + self.prev.evict(key, uid)
    }
}

/// 16-shard, 2-generation bounded `RwLock` registry mapping post-remap `non_flair_68b` (+ optional
/// player UID) back to the player's immutable 69-byte vanilla attribute snapshot.
pub struct SnapshotRegistry {
    shards: [RwLock<RegistryShard>; REGISTRY_SHARDS],
    has_entries: AtomicBool,
    gen_cap: usize,
    publishes_global_flag: bool,
    #[cfg(any(test, windows, target_os = "macos"))]
    queue: Option<std::sync::Weak<std::sync::Mutex<persistence::PersistQueueState>>>,
}

impl SnapshotRegistry {
    pub fn new() -> Self {
        Self::with_shard_gen_capacity(SHARD_GEN_CAPACITY)
    }

    pub fn with_shard_gen_capacity(gen_cap: usize) -> Self {
        let cap = gen_cap.max(1);
        Self {
            shards: std::array::from_fn(|_| RwLock::new(RegistryShard::default())),
            has_entries: AtomicBool::new(false),
            gen_cap: cap,
            publishes_global_flag: false,
            #[cfg(any(test, windows, target_os = "macos"))]
            queue: None,
        }
    }

    fn global_ram() -> Self {
        Self { publishes_global_flag: true, ..Self::new() }
    }

    // Mutations publish under the shard guard, so clear cannot publish a stale false.
    fn publish_presence(&self, present: bool) {
        self.has_entries.store(present, Ordering::Release);
        if self.publishes_global_flag {
            HAS_VANILLA_SNAPSHOTS.store(present, Ordering::Release);
        }
    }

    #[inline]
    pub fn has_entries(&self) -> bool {
        self.has_entries.load(Ordering::Acquire)
    }

    /// Records `live_attrs -> vanilla_attrs` whenever `live_attrs != vanilla_attrs`.
    /// Returns `true` if a snapshot was recorded, or `false` if the block was unchanged.
    pub fn record(
        &self,
        uid: u32,
        live_attrs: &[u8; ATTR_BLOCK_LEN],
        vanilla_attrs: &[u8; ATTR_BLOCK_LEN],
    ) -> bool {
        self.record_for_player(uid, live_attrs, vanilla_attrs, false)
    }

    /// Records `live_attrs -> vanilla_attrs`; when `allow_unchanged` is `true` (e.g., Hero Mode
    /// active for this player), records the pre-match vanilla snapshot even when `live_attrs ==
    /// vanilla_attrs` so subsequent in-match `MP+0x4A9` Flair boosts stay isolated.
    pub fn record_for_player(
        &self,
        uid: u32,
        live_attrs: &[u8; ATTR_BLOCK_LEN],
        vanilla_attrs: &[u8; ATTR_BLOCK_LEN],
        allow_unchanged: bool,
    ) -> bool {
        if !allow_unchanged && live_attrs == vanilla_attrs {
            return false;
        }
        let stored_uid = normalize_uid(uid);
        let key = extract_non_flair_key(live_attrs);
        let shard_idx = shard_index(&key);
        let mut guard = self.shards[shard_idx]
            .write()
            .unwrap_or_else(|e| e.into_inner());
        guard.record(key, stored_uid, *vanilla_attrs, self.gen_cap);
        #[cfg(any(test, windows, target_os = "macos"))]
        self.enqueue(
            &mut guard, shard_idx, persistence::Kind::Upsert, stored_uid, key, *vanilla_attrs,
        );
        self.publish_presence(true);
        true
    }

    /// Looks up the vanilla 69-byte snapshot corresponding to `live_attrs` and optional `uid`
    /// (`0` or `u32::MAX` if unavailable). When `uid` is known (`!= 0 && != u32::MAX`), only exact
    /// UID matches or `stored_uid == 0` entries may match; another player's non-zero UID is never
    /// returned.
    pub fn lookup(
        &self,
        uid: u32,
        live_attrs: &[u8; ATTR_BLOCK_LEN],
    ) -> Option<[u8; ATTR_BLOCK_LEN]> {
        if !self.has_entries() {
            return None;
        }
        let key = extract_non_flair_key(live_attrs);
        let shard_idx = shard_index(&key);
        let guard = self.shards[shard_idx]
            .read()
            .unwrap_or_else(|e| e.into_inner());
        guard.lookup(&key, uid)
    }

    /// O(1) single-shard eviction removing stale snapshots matching `(uid, non_flair_68b)` and
    /// any `stored_uid == 0` entry under that key from both `active` and `prev` generations.
    /// Acquires a write lock only when `key` is present in the shard.
    pub fn evict(&self, uid: u32, live_attrs: &[u8; ATTR_BLOCK_LEN]) -> usize {
        if !self.has_entries() {
            return 0;
        }
        let target_uid = normalize_uid(uid);
        let key = extract_non_flair_key(live_attrs);
        let shard_idx = shard_index(&key);
        {
            let read_guard = self.shards[shard_idx]
                .read()
                .unwrap_or_else(|e| e.into_inner());
            if !read_guard.active.map.contains_key(&key) && !read_guard.prev.map.contains_key(&key)
            {
                return 0;
            }
        }
        let mut write_guard = self.shards[shard_idx]
            .write()
            .unwrap_or_else(|e| e.into_inner());
        let removed = write_guard.evict(&key, target_uid);
        #[cfg(any(test, windows, target_os = "macos"))]
        if removed != 0 {
            self.enqueue(
                &mut write_guard, shard_idx, persistence::Kind::Evict, target_uid, key, [0; ATTR_BLOCK_LEN],
            );
        }
        removed
    }

    /// Inserts `vanilla_attrs` into the registry ONLY if no snapshot is currently present for
    /// `(uid, extract_non_flair_key(vanilla_attrs))` and `vanilla_attrs` is a valid vanilla
    /// attribute block (`[0..15] <= 20 && [15..69] <= 100`).
    ///
    /// Never overwrites an existing pre-remap `vtable[20]` snapshot. Used by `hero_runtime` on
    /// first mid-match `MP+0x4A9` Flair write (`Off -> On`, `Observe -> On`, or hot-added UID).
    pub fn ensure_for_player(&self, uid: u32, vanilla_attrs: &[u8; ATTR_BLOCK_LEN]) -> bool {
        if !is_valid_vanilla_attr_block(vanilla_attrs) {
            return false;
        }
        let stored_uid = normalize_uid(uid);
        let key = extract_non_flair_key(vanilla_attrs);
        let shard_idx = shard_index(&key);
        if self.has_entries() {
            let read_guard = self.shards[shard_idx]
                .read()
                .unwrap_or_else(|e| e.into_inner());
            if read_guard.lookup(&key, stored_uid).is_some() {
                return false;
            }
        }
        let mut write_guard = self.shards[shard_idx]
            .write()
            .unwrap_or_else(|e| e.into_inner());
        if write_guard.lookup(&key, stored_uid).is_some() {
            return false;
        }
        write_guard.record(key, stored_uid, *vanilla_attrs, self.gen_cap);
        #[cfg(any(test, windows, target_os = "macos"))]
        self.enqueue(
            &mut write_guard, shard_idx, persistence::Kind::Ensure, stored_uid, key, *vanilla_attrs,
        );
        self.publish_presence(true);
        true
    }

    /// Clears all shards linearly by acquiring write locks in ascending shard index order
    /// (`0..REGISTRY_SHARDS`) before emptying every shard and resetting `has_entries = false`.
    pub fn clear(&self) {
        let mut guards: Vec<_> = self
            .shards
            .iter()
            .map(|shard| shard.write().unwrap_or_else(|e| e.into_inner()))
            .collect();
        for guard in &mut guards {
            guard.active.clear();
            guard.prev.clear();
        }
        #[cfg(any(test, windows, target_os = "macos"))]
        if self.has_entries() {
            self.invalidate_queue();
        }
        self.publish_presence(false);
    }

    #[cfg(any(test, windows, target_os = "macos"))]
    fn total_entries(&self) -> usize {
        self.shards
            .iter()
            .map(|s| {
                let g = s.read().unwrap_or_else(|e| e.into_inner());
                g.active.entry_count + g.prev.entry_count
            })
            .sum()
    }
}

impl Default for SnapshotRegistry {
    fn default() -> Self {
        Self::new()
    }
}

/// Records a modified player's vanilla snapshot into the process-wide Option C registry whenever
/// `live_attrs != vanilla_attrs`.
pub fn record_vanilla_snapshot(
    uid: u32,
    live_attrs: &[u8; ATTR_BLOCK_LEN],
    vanilla_attrs: &[u8; ATTR_BLOCK_LEN],
) -> bool {
    record_vanilla_snapshot_for_player(uid, live_attrs, vanilla_attrs, false)
}

/// Records a player's vanilla snapshot into the process-wide Option C registry, optionally
/// permitting unchanged pre-match blocks (`allow_unchanged = true`) when Hero Mode will mutate
/// `MP+0x4A9` Flair in-match.
pub fn record_vanilla_snapshot_for_player(
    uid: u32,
    live_attrs: &[u8; ATTR_BLOCK_LEN],
    vanilla_attrs: &[u8; ATTR_BLOCK_LEN],
    allow_unchanged: bool,
) -> bool {
    if !allow_unchanged && live_attrs == vanilla_attrs {
        return false;
    }
    GLOBAL_REGISTRY.get_or_init(SnapshotRegistry::global_ram)
        .record_for_player(uid, live_attrs, vanilla_attrs, allow_unchanged)
}

/// Looks up a player's vanilla snapshot from the process-wide Option C registry.
pub fn lookup_vanilla_snapshot(
    uid: u32,
    live_attrs: &[u8; ATTR_BLOCK_LEN],
) -> Option<[u8; ATTR_BLOCK_LEN]> {
    if !HAS_VANILLA_SNAPSHOTS.load(Ordering::Acquire) {
        return None;
    }
    GLOBAL_REGISTRY.get()?.lookup(uid, live_attrs)
}

/// O(1) single-shard eviction of a stale snapshot in the process-wide Option C registry for an
/// unremapped, non-Hero-targeted player.
pub fn evict_vanilla_snapshot(uid: u32, live_attrs: &[u8; ATTR_BLOCK_LEN]) -> usize {
    if !HAS_VANILLA_SNAPSHOTS.load(Ordering::Acquire) {
        return 0;
    }
    GLOBAL_REGISTRY
        .get()
        .map_or(0, |reg| reg.evict(uid, live_attrs))
}

/// Insert-if-absent helper for mid-match Hero Mode activation (`Off -> On`, `Observe -> On`, or
/// hot-added UID): records `vanilla_attrs` only when no pre-existing snapshot exists for
/// `(uid, non_flair_68b)` and `vanilla_attrs` passes [`is_valid_vanilla_attr_block`].
pub fn ensure_vanilla_snapshot_for_player(uid: u32, vanilla_attrs: &[u8; ATTR_BLOCK_LEN]) -> bool {
    if !is_valid_vanilla_attr_block(vanilla_attrs) {
        return false;
    }
    GLOBAL_REGISTRY.get_or_init(SnapshotRegistry::global_ram)
        .ensure_for_player(uid, vanilla_attrs)
}

/// Clears the process-wide Option C snapshot registry and resets [`has_vanilla_snapshots`] to
/// `false`.
pub fn clear_vanilla_snapshots() {
    if let Some(reg) = GLOBAL_REGISTRY.get() {
        reg.clear();
    }
}

#[cfg(test)]
pub(crate) fn global_registry_ref() -> Option<&'static SnapshotRegistry> {
    if !HAS_VANILLA_SNAPSHOTS.load(Ordering::Acquire) {
        return None;
    }
    GLOBAL_REGISTRY.get()
}

#[derive(Clone, Copy)]
struct TlsRoleCacheEntry {
    valid: bool,
    is_oop: bool,
    pos_rating: i8,
    result: u8,
    pos_mask: u32,
    eval_fn: usize,
    role_mask: u64,
    attrs: [u8; ATTR_BLOCK_LEN],
}

impl TlsRoleCacheEntry {
    const EMPTY: Self = Self {
        valid: false,
        is_oop: false,
        pos_rating: 0,
        result: 0,
        pos_mask: 0,
        eval_fn: 0,
        role_mask: 0,
        attrs: [0u8; ATTR_BLOCK_LEN],
    };
}

struct TlsRoleMbiState {
    cache: MbiCache,
    epoch: u64,
    remaining_budget: u32,
}

impl TlsRoleMbiState {
    const fn new() -> Self {
        Self {
            cache: MbiCache::new(),
            epoch: 0,
            remaining_budget: 0,
        }
    }
}

thread_local! {
    static TLS_ROLE_MBI_CACHE: RefCell<TlsRoleMbiState> =
        const { RefCell::new(TlsRoleMbiState::new()) };
    static TLS_ROLE_CACHE: RefCell<Option<Box<[TlsRoleCacheEntry; TLS_CACHE_ENTRIES]>>> =
        const { RefCell::new(None) };
}

fn tls_cache_lookup(
    eval_fn: usize,
    is_oop: bool,
    attrs: &[u8; ATTR_BLOCK_LEN],
    role_mask: u64,
    pos_mask: u32,
    pos_rating: i8,
) -> Option<u8> {
    let slot = hash_tls_slot(eval_fn, is_oop, attrs, role_mask, pos_mask, pos_rating);
    TLS_ROLE_CACHE
        .try_with(|cell| {
            let Ok(borrow) = cell.try_borrow() else {
                return None;
            };
            let table = borrow.as_ref()?;
            let entry = &table[slot];
            if entry.valid
                && entry.eval_fn == eval_fn
                && entry.is_oop == is_oop
                && entry.role_mask == role_mask
                && entry.pos_mask == pos_mask
                && entry.pos_rating == pos_rating
                && entry.attrs == *attrs
            {
                Some(entry.result)
            } else {
                None
            }
        })
        .ok()
        .flatten()
}

fn tls_cache_store(
    eval_fn: usize,
    is_oop: bool,
    attrs: &[u8; ATTR_BLOCK_LEN],
    role_mask: u64,
    pos_mask: u32,
    pos_rating: i8,
    result: u8,
) {
    let slot = hash_tls_slot(eval_fn, is_oop, attrs, role_mask, pos_mask, pos_rating);
    let _ = TLS_ROLE_CACHE.try_with(|cell| {
        if let Ok(mut borrow) = cell.try_borrow_mut() {
            let table = borrow
                .get_or_insert_with(|| Box::new([TlsRoleCacheEntry::EMPTY; TLS_CACHE_ENTRIES]));
            table[slot] = TlsRoleCacheEntry {
                valid: true,
                is_oop,
                pos_rating,
                result,
                pos_mask,
                eval_fn,
                role_mask,
                attrs: *attrs,
            };
        }
    });
}

#[cfg(test)]
fn clear_tls_cache() {
    let _ = TLS_ROLE_CACHE.try_with(|cell| {
        if let Ok(mut borrow) = cell.try_borrow_mut() {
            *borrow = None;
        }
    });
    let _ = TLS_ROLE_MBI_CACHE.try_with(|cell| {
        if let Ok(mut borrow) = cell.try_borrow_mut() {
            *borrow = TlsRoleMbiState::new();
        }
    });
}

enum WrapperPlan {
    Passthrough,
    Cached(u8),
    EvaluateShadow([u8; ATTR_BLOCK_LEN]),
}

#[allow(clippy::too_many_arguments)]
unsafe fn plan_role_rating(
    this: *mut u8,
    role_mask: u64,
    pos_mask: u32,
    pos_rating: i8,
    is_oop: bool,
    disabled: bool,
    base_fn_addr: usize,
    registry: Option<&SnapshotRegistry>,
    read_uid: impl FnOnce(*const u8) -> u32,
) -> WrapperPlan {
    if disabled || base_fn_addr == 0 || this.is_null() || (this as usize) < 0x10000 {
        return WrapperPlan::Passthrough;
    }

    let Some(attrs_addr) = (this as usize).checked_add(PLAYING_DATA_ATTRS_OFFSET) else {
        return WrapperPlan::Passthrough;
    };

    if !is_range_readable_cached(attrs_addr, ATTR_BLOCK_LEN) {
        return WrapperPlan::Passthrough;
    }

    let mut attrs = [0u8; ATTR_BLOCK_LEN];
    unsafe {
        std::ptr::copy_nonoverlapping(attrs_addr as *const u8, attrs.as_mut_ptr(), ATTR_BLOCK_LEN);
    }

    let eval_attrs = if let Some(reg) = registry.filter(|r| r.has_entries()) {
        let uid = read_uid(this as *const u8);
        if let Some(vanilla) = reg.lookup(uid, &attrs) {
            vanilla
        } else if is_valid_vanilla_attr_block(&attrs) {
            return WrapperPlan::Passthrough;
        } else {
            sanitize_out_of_range_attr_block(&attrs)
        }
    } else if is_valid_vanilla_attr_block(&attrs) {
        return WrapperPlan::Passthrough;
    } else {
        sanitize_out_of_range_attr_block(&attrs)
    };

    if let Some(cached) = tls_cache_lookup(
        base_fn_addr,
        is_oop,
        &eval_attrs,
        role_mask,
        pos_mask,
        pos_rating,
    ) {
        return WrapperPlan::Cached(cached);
    }

    WrapperPlan::EvaluateShadow(eval_attrs)
}

/// Core Design A1 + B + C role-rating dispatcher shared by both the live Win64 vtable wrappers
/// and cross-platform unit tests. Never mutates `this`.
///
/// # Safety
/// `orig_fn_addr` and `base_fn_addr` (when non-zero) must be valid [`PlayingDataRoleRatingFn`]
/// pointers, and `this` must be valid for `orig_fn` when passed through (or null/low pointer to
/// test passthrough guards).
#[allow(clippy::too_many_arguments)]
pub unsafe fn dispatch_role_rating(
    this: *mut u8,
    role_mask: u64,
    pos_mask: u32,
    pos_rating: i8,
    arg5: i32,
    arg6: u8,
    is_oop: bool,
    disabled: bool,
    orig_fn_addr: usize,
    base_fn_addr: usize,
    base_vtable_addr: usize,
    registry: Option<&SnapshotRegistry>,
    read_uid: impl FnOnce(*const u8) -> u32,
) -> u8 {
    if orig_fn_addr == 0 {
        return 0;
    }

    let plan = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| unsafe {
        plan_role_rating(
            this,
            role_mask,
            pos_mask,
            pos_rating,
            is_oop,
            disabled,
            base_fn_addr,
            registry,
            read_uid,
        )
    }))
    .unwrap_or(WrapperPlan::Passthrough);

    match plan {
        WrapperPlan::Cached(score) => score,
        WrapperPlan::Passthrough => {
            let orig: PlayingDataRoleRatingFn = unsafe { std::mem::transmute(orig_fn_addr) };
            unsafe { orig(this, role_mask, pos_mask, pos_rating, arg5, arg6) }
        }
        WrapperPlan::EvaluateShadow(eval_attrs) => {
            let mut shadow = BasePlayingDataShadow {
                vptr: base_vtable_addr,
                attrs: eval_attrs,
                _pad: [0; 3],
            };
            let base_fn: PlayingDataRoleRatingFn = unsafe { std::mem::transmute(base_fn_addr) };
            let score = unsafe {
                base_fn(
                    (&mut shadow as *mut BasePlayingDataShadow).cast::<u8>(),
                    role_mask,
                    pos_mask,
                    pos_rating,
                    arg5,
                    arg6,
                )
            };
            let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                tls_cache_store(
                    base_fn_addr,
                    is_oop,
                    &eval_attrs,
                    role_mask,
                    pos_mask,
                    pos_rating,
                    score,
                );
            }));
            score
        }
    }
}

/// Compiler-emitted Win64 x64 wrapper for `simatch::MATCH_PLAYING_DATA::vt[1]` (In-Possession).
#[cfg(any(windows, target_os = "macos"))]
unsafe extern "system" fn match_playing_vt1_wrapper(
    this: *mut u8,
    role_mask: u64,
    pos_mask: u32,
    pos_rating: i8,
    arg5: i32,
    arg6: u8,
) -> u8 {
    let orig_fn = ORIG_MATCH_PLAYING_VT1.load(Ordering::Acquire);
    let base_fn = ORIG_BASE_PLAYING_VT1.load(Ordering::Acquire);
    let base_vt = BASE_PLAYING_VTABLE.load(Ordering::Acquire);
    let disabled = hook::is_disabled();
    let registry = if !disabled && HAS_VANILLA_SNAPSHOTS.load(Ordering::Acquire) {
        GLOBAL_REGISTRY.get()
    } else {
        None
    };
    unsafe {
        dispatch_role_rating(
            this,
            role_mask,
            pos_mask,
            pos_rating,
            arg5,
            arg6,
            false,
            disabled,
            orig_fn,
            base_fn,
            base_vt,
            registry,
            |ptr| read_uid_from_match_playing_data(ptr),
        )
    }
}

/// Compiler-emitted Win64 x64 wrapper for `simatch::MATCH_PLAYING_DATA::vt[2]` (Out-Of-Possession).
#[cfg(any(windows, target_os = "macos"))]
unsafe extern "system" fn match_playing_vt2_wrapper(
    this: *mut u8,
    role_mask: u64,
    pos_mask: u32,
    pos_rating: i8,
    arg5: i32,
    arg6: u8,
) -> u8 {
    let orig_fn = ORIG_MATCH_PLAYING_VT2.load(Ordering::Acquire);
    let base_fn = ORIG_BASE_PLAYING_VT2.load(Ordering::Acquire);
    let base_vt = BASE_PLAYING_VTABLE.load(Ordering::Acquire);
    let disabled = hook::is_disabled();
    let registry = if !disabled && HAS_VANILLA_SNAPSHOTS.load(Ordering::Acquire) {
        GLOBAL_REGISTRY.get()
    } else {
        None
    };
    unsafe {
        dispatch_role_rating(
            this,
            role_mask,
            pos_mask,
            pos_rating,
            arg5,
            arg6,
            true,
            disabled,
            orig_fn,
            base_fn,
            base_vt,
            registry,
            |ptr| read_uid_from_match_playing_data(ptr),
        )
    }
}

/// Publishes the read-only base targets before patching the two match role slots
/// (Windows 1/2, macOS 2/3). Never patches `BASE_PLAYING_DATA`.
///
/// # Safety
/// `base_vt` and `match_vt` must be verified primary vtables from the loaded game plugin
/// or synthetic test vtables with valid executable function pointers.
#[cfg(any(windows, target_os = "macos"))]
pub unsafe fn install_role_isolation_hooks(
    base_vt: &PlayingDataVtableTarget,
    match_vt: &PlayingDataVtableTarget,
) -> (Result<(), String>, Result<(), String>) {
    if base_vt.vtable_addr == 0
        || base_vt.vt1_fn_addr == 0
        || base_vt.vt2_fn_addr == 0
        || base_vt.vtable_addr == match_vt.vtable_addr
    {
        let err = format!(
            "invalid BASE_PLAYING_DATA/MATCH_PLAYING_DATA vtable pair (base={:#x}, match={:#x})",
            base_vt.vtable_addr, match_vt.vtable_addr
        );
        return (Err(err.clone()), Err(err));
    }

    // Store all read-only BASE_PLAYING_DATA targets with Release ordering BEFORE exposing wrappers.
    BASE_PLAYING_VTABLE.store(base_vt.vtable_addr, Ordering::Release);
    ORIG_BASE_PLAYING_VT1.store(base_vt.vt1_fn_addr, Ordering::Release);
    ORIG_BASE_PLAYING_VT2.store(base_vt.vt2_fn_addr, Ordering::Release);

    let res_vt1 = unsafe {
        hook::patch::install_vtable_slot_hook(
            match_vt.vt1_slot_addr,
            match_vt.vt1_fn_addr,
            &ORIG_MATCH_PLAYING_VT1,
            match_playing_vt1_wrapper as *const () as usize,
            "MATCH_PLAYING_DATA::IP",
        )
    };
    if hook::is_disabled() {
        return (
            res_vt1,
            Err("skipped MATCH_PLAYING_DATA::OOP: hook disabled by coexistence guard".into()),
        );
    }
    let res_vt2 = unsafe {
        hook::patch::install_vtable_slot_hook(
            match_vt.vt2_slot_addr,
            match_vt.vt2_fn_addr,
            &ORIG_MATCH_PLAYING_VT2,
            match_playing_vt2_wrapper as *const () as usize,
            "MATCH_PLAYING_DATA::OOP",
        )
    };

    (res_vt1, res_vt2)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::AtomicUsize;
    use std::sync::Arc;

    fn make_vanilla_attrs(seed: u8) -> [u8; ATTR_BLOCK_LEN] {
        let mut attrs = [0u8; ATTR_BLOCK_LEN];
        for (i, slot) in attrs.iter_mut().enumerate().take(15) {
            *slot = ((seed as usize + i) % 20 + 1) as u8;
        }
        for (i, slot) in attrs.iter_mut().enumerate().skip(15) {
            *slot = ((seed as usize * 3 + i) % 90 + 10) as u8;
        }
        attrs
    }

    #[test]
    fn shadow_struct_layout_matches_base_playing_data_abi() {
        assert_eq!(std::mem::size_of::<BasePlayingDataShadow>(), 0x50);
        assert_eq!(std::mem::align_of::<BasePlayingDataShadow>(), 8);
        assert_eq!(std::mem::offset_of!(BasePlayingDataShadow, vptr), 0x00);
        assert_eq!(std::mem::offset_of!(BasePlayingDataShadow, attrs), 0x08);
    }

    #[test]
    fn registry_hit_miss_and_flair_41_invariance_across_star_gate_and_hero_mode() {
        let reg = SnapshotRegistry::new();
        let vanilla = make_vanilla_attrs(7);
        assert!(
            !reg.record(1001, &vanilla, &vanilla),
            "unchanged block must not be recorded"
        );
        assert!(!reg.has_entries());

        let mut remapped = vanilla;
        remapped[22] = (-35i8) as u8; // negative signed i8 remap
        remapped[41] = 88; // Star Gate Flair floor
        remapped[67] = 122; // >100 fatigue headroom

        assert!(reg.record(1001, &remapped, &vanilla));
        assert!(reg.has_entries());
        assert_eq!(reg.lookup(1001, &remapped), Some(vanilla));

        // Hero Mode mutates MP+0x4A9 (byte #41 Flair) in-match to 98 and later restores to 50.
        let mut hero_boosted = remapped;
        hero_boosted[ATTR_IDX_FLAIR] = 98;
        assert_eq!(reg.lookup(1001, &hero_boosted), Some(vanilla));

        let mut hero_restored = remapped;
        hero_restored[ATTR_IDX_FLAIR] = 50;
        assert_eq!(reg.lookup(1001, &hero_restored), Some(vanilla));

        // Changing a non-Flair byte misses the snapshot.
        let mut other = remapped;
        other[25] = other[25].wrapping_add(1);
        assert_eq!(reg.lookup(1001, &other), None);

        // Star-Gate-only mutation (only byte #41 changed) is also recorded and recovered.
        let vanilla_star = make_vanilla_attrs(19);
        let mut star_only = vanilla_star;
        star_only[ATTR_IDX_FLAIR] = 95;
        assert!(reg.record(2002, &star_only, &vanilla_star));
        assert_eq!(reg.lookup(2002, &star_only), Some(vanilla_star));
    }

    #[test]
    fn registry_uid_disambiguation_resolves_68b_collision_and_falls_back_when_uid_zero() {
        let reg = SnapshotRegistry::with_shard_gen_capacity(2);
        let mut vanilla_a = make_vanilla_attrs(11);
        let mut vanilla_b = vanilla_a;
        vanilla_a[22] = 42;
        vanilla_b[22] = 28; // different vanilla Finishing

        // Both clamp to identical remapped 68-byte non-Flair block!
        let mut remapped_shared = vanilla_a;
        remapped_shared[22] = (-55i8) as u8;

        assert!(reg.record(1001, &remapped_shared, &vanilla_a));
        assert!(reg.record(1002, &remapped_shared, &vanilla_b));

        // Exact (uid, non_flair_68b) resolves each player accurately.
        assert_eq!(reg.lookup(1001, &remapped_shared), Some(vanilla_a));
        assert_eq!(reg.lookup(1002, &remapped_shared), Some(vanilla_b));

        // UID == 0 falls back cleanly to non_flair_68b-only.
        let fallback = reg
            .lookup(0, &remapped_shared)
            .expect("uid=0 must fall back to non_flair_68b match");
        assert!(fallback == vanilla_a || fallback == vanilla_b);

        // Now force rotation on that exact shard so UID 1001 moves to `prev` while a new UID 1003
        // enters `active` under the SAME 68B key — exact UID lookup must still find 1001 in `prev`.
        let mut vanilla_c = vanilla_a;
        vanilla_c[22] = 15;
        assert!(reg.record(1003, &remapped_shared, &vanilla_c));
        assert_eq!(reg.lookup(1001, &remapped_shared), Some(vanilla_a));
        assert_eq!(reg.lookup(1002, &remapped_shared), Some(vanilla_b));
        assert_eq!(reg.lookup(1003, &remapped_shared), Some(vanilla_c));
    }

    fn matchday_player(uid: u32) -> ([u8; ATTR_BLOCK_LEN], [u8; ATTR_BLOCK_LEN]) {
        let mut vanilla = make_vanilla_attrs(3);
        vanilla[15] = (uid % 100 + 1) as u8;
        vanilla[16] = (uid / 100 + 1) as u8;
        let mut live = vanilla;
        live[22] = 90;
        (live, vanilla)
    }

    #[test]
    fn large_matchday_retains_all_players_including_early_builds() {
        let old = SnapshotRegistry::with_shard_gen_capacity(128);
        let current = SnapshotRegistry::new();
        for uid in 1..=5256 {
            let (live, vanilla) = matchday_player(uid);
            assert!(old.record(uid, &live, &vanilla));
            assert!(current.record(uid, &live, &vanilla));
        }
        assert!(old.total_entries() <= 4096);
        assert!((1..=128).any(|uid| old.lookup(uid, &matchday_player(uid).0).is_none()));
        assert_eq!(current.total_entries(), 5256);
        for uid in 1..=5256 {
            let (live, vanilla) = matchday_player(uid);
            assert_eq!(current.lookup(uid, &live), Some(vanilla), "UID {uid}");
        }
    }

    #[test]
    fn background_builder_and_replay_without_builder_score_identical_ip_and_oop() {
        use crate::hook::{
            ATTR_BLOCK_OFFSET, ProcessOutcome, SnapshotSink, Vtable20State,
            apply_vtable20_post_call_with_sink,
        };

        unsafe extern "system" fn score(
            this: *mut u8,
            role: u64,
            _: u32,
            _: i8,
            _: i32,
            _: u8,
        ) -> u8 {
            let attr = if role == 1 { 22 } else { ATTR_IDX_FLAIR };
            unsafe { *this.add(PLAYING_DATA_ATTRS_OFFSET + attr) }
        }

        let fixture = persistence::tests::Fixture::new();
        let (reg, mut writer) = fixture.open(SHARD_GEN_CAPACITY);
        let cfg = fm27_tuner_core::LeverConfig::parse_strict("remap 22 2.0 0.0 1 100\n").unwrap();
        let state = Vtable20State {
            disabled: &AtomicBool::new(false),
            remapped: &AtomicU64::new(0),
            skipped_scope: &AtomicU64::new(0),
            warned_missing_vt1: &AtomicBool::new(false),
            warned_invalid_vt1: &AtomicBool::new(false),
        };
        let uid = 80_001u32;
        let mut player = vec![0u8; 0x1400];
        player[VT20_A3_UID_OFFSET..VT20_A3_UID_OFFSET + 4].copy_from_slice(&uid.to_le_bytes());
        let block = VT20_PLAYING_DATA_MINUS_A3 + ATTR_BLOCK_OFFSET;
        let vanilla = make_vanilla_attrs(4);
        player[block..block + ATTR_BLOCK_LEN].copy_from_slice(&vanilla);
        let a3 = player.as_mut_ptr();
        let result = unsafe {
            apply_vtable20_post_call_with_sink(
                a3.add(VT20_PLAYING_DATA_MINUS_A3),
                a3 as usize,
                0,
                || Some(0),
                &cfg,
                || false,
                |_| false,
                &state,
                SnapshotSink::Local(&reg),
                None,
            )
        };
        assert_eq!(result, Some(ProcessOutcome::Remapped { total_players: 1 }));
        assert_ne!(player[block + 22], vanilla[22]);
        let ratings = |p: &mut [u8], registry: &SnapshotRegistry| {
            [false, true].map(|oop| unsafe {
                dispatch_role_rating(
                    p.as_mut_ptr().add(block - PLAYING_DATA_ATTRS_OFFSET),
                    if oop { 2 } else { 1 },
                    1,
                    18,
                    0,
                    0,
                    oop,
                    false,
                    score as *const () as usize,
                    score as *const () as usize,
                    0,
                    Some(registry),
                    |_| uid,
                )
            })
        };
        let background = ratings(&mut player, &reg);
        assert_eq!(background, [vanilla[22], vanilla[ATTR_IDX_FLAIR]]);
        for other in 1..=5256 {
            let (live, original) = matchday_player(other);
            reg.record(other, &live, &original);
        }
        clear_tls_cache();
        let mut replay = player.clone();
        replay[block + ATTR_IDX_FLAIR] = 98;
        assert_eq!(ratings(&mut replay, &reg), background);

        // Restart: no surviving registry, writer, TLS rating, or second builder call.
        writer.flush_once(&reg).unwrap();
        drop((reg, writer));
        clear_tls_cache();
        let (restored, _writer) = fixture.open(SHARD_GEN_CAPACITY);
        let mut replay = player.clone();
        replay[block + ATTR_IDX_FLAIR] = 98;
        assert_eq!(ratings(&mut replay, &restored), background);
    }

    #[test]
    fn registry_two_generation_bounded_rotation_evicts_oldest_gen_without_unbounded_growth() {
        let cap = 4;
        let reg = SnapshotRegistry::with_shard_gen_capacity(cap);

        // Find keys that all land on shard 0 so rotation is 100% deterministic.
        let mut shard0_pairs = Vec::new();
        let mut salt = 0u32;
        while shard0_pairs.len() < cap * 3 {
            let mut vanilla = make_vanilla_attrs(3);
            vanilla[15] = (salt % 90 + 1) as u8;
            vanilla[16] = ((salt / 90) % 90 + 1) as u8;
            vanilla[17] = ((salt / 8100) % 90 + 1) as u8;
            let mut remapped = vanilla;
            remapped[22] = (-10i8) as u8;
            let key = extract_non_flair_key(&remapped);
            if (hash_bytes_68(&key) as usize) & (REGISTRY_SHARDS - 1) == 0 {
                shard0_pairs.push((10_000 + salt, remapped, vanilla));
            }
            salt += 1;
        }

        // Gen 1: fill active to cap.
        for &(uid, remapped, vanilla) in &shard0_pairs[0..cap] {
            reg.record(uid, &remapped, &vanilla);
        }
        assert_eq!(reg.total_entries(), cap);

        // Updating an already-active entry must not spuriously rotate.
        let (u0, r0, mut v0_updated) = shard0_pairs[0];
        v0_updated[30] = 77;
        reg.record(u0, &r0, &v0_updated);
        assert_eq!(reg.total_entries(), cap);
        assert_eq!(reg.lookup(u0, &r0), Some(v0_updated));

        // Gen 2: rotates Gen 1 into `prev`; both Gen 1 and Gen 2 remain readable.
        for &(uid, remapped, vanilla) in &shard0_pairs[cap..cap * 2] {
            reg.record(uid, &remapped, &vanilla);
        }
        assert_eq!(reg.total_entries(), cap * 2);
        assert_eq!(reg.lookup(u0, &r0), Some(v0_updated));
        assert_eq!(
            reg.lookup(shard0_pairs[cap].0, &shard0_pairs[cap].1),
            Some(shard0_pairs[cap].2)
        );

        // Gen 3: rotates Gen 2 into `prev` and evicts Gen 1; total never exceeds 2 * cap.
        for &(uid, remapped, vanilla) in &shard0_pairs[cap * 2..cap * 3] {
            reg.record(uid, &remapped, &vanilla);
        }
        assert_eq!(reg.total_entries(), cap * 2);
        assert_eq!(
            reg.lookup(u0, &r0),
            None,
            "Gen 1 must be evicted after 2 rotations"
        );
        assert_eq!(
            reg.lookup(shard0_pairs[cap].0, &shard0_pairs[cap].1),
            Some(shard0_pairs[cap].2),
            "Gen 2 must still live in prev"
        );
        assert_eq!(
            reg.lookup(shard0_pairs[cap * 2].0, &shard0_pairs[cap * 2].1),
            Some(shard0_pairs[cap * 2].2),
            "Gen 3 must live in active"
        );
    }

    #[test]
    fn tls_cache_is_collision_free_on_same_slot_and_distinguishes_all_key_fields() {
        clear_tls_cache();
        let eval_fn = 0x1_800D_08C0usize;
        let attrs_a = make_vanilla_attrs(5);
        let mut attrs_b = attrs_a;
        attrs_b[33] = attrs_b[33].wrapping_add(1);

        // Find a second role_mask that hashes to the EXACT SAME 256-entry direct-mapped slot.
        let slot_a = hash_tls_slot(eval_fn, false, &attrs_a, 0x01, 0x10, 18);
        let mut colliding_role = 2u64;
        while hash_tls_slot(eval_fn, false, &attrs_b, colliding_role, 0x10, 18) != slot_a {
            colliding_role += 1;
        }

        tls_cache_store(eval_fn, false, &attrs_a, 0x01, 0x10, 18, 145);
        assert_eq!(
            tls_cache_lookup(eval_fn, false, &attrs_a, 0x01, 0x10, 18),
            Some(145)
        );
        // Same slot, different attrs/role -> MUST miss (zero hash collisions).
        assert_eq!(
            tls_cache_lookup(eval_fn, false, &attrs_b, colliding_role, 0x10, 18),
            None
        );
        // Different is_oop / pos_mask / pos_rating / eval_fn -> MUST miss.
        assert_eq!(
            tls_cache_lookup(eval_fn, true, &attrs_a, 0x01, 0x10, 18),
            None
        );
        assert_eq!(
            tls_cache_lookup(eval_fn, false, &attrs_a, 0x01, 0x20, 18),
            None
        );
        assert_eq!(
            tls_cache_lookup(eval_fn, false, &attrs_a, 0x01, 0x10, 12),
            None
        );
        assert_eq!(
            tls_cache_lookup(eval_fn + 8, false, &attrs_a, 0x01, 0x10, 18),
            None
        );
    }

    #[test]
    fn design_c_fallback_matrix_and_zero_mutation_of_this() {
        type CapturedRoleArgs = (u64, u32, i8, i32, u8);
        static ORIG_CALLS: AtomicUsize = AtomicUsize::new(0);
        static BASE_CALLS: AtomicUsize = AtomicUsize::new(0);
        static LAST_SHADOW_VPTR: AtomicUsize = AtomicUsize::new(0);
        static LAST_ARGS: std::sync::Mutex<Option<CapturedRoleArgs>> = std::sync::Mutex::new(None);

        unsafe extern "system" fn mock_orig_fn(
            _this: *mut u8,
            role_mask: u64,
            pos_mask: u32,
            pos_rating: i8,
            arg5: i32,
            arg6: u8,
        ) -> u8 {
            ORIG_CALLS.fetch_add(1, Ordering::Relaxed);
            *LAST_ARGS.lock().unwrap() = Some((role_mask, pos_mask, pos_rating, arg5, arg6));
            77
        }

        unsafe extern "system" fn mock_base_fn(
            shadow_ptr: *mut u8,
            role_mask: u64,
            pos_mask: u32,
            pos_rating: i8,
            arg5: i32,
            arg6: u8,
        ) -> u8 {
            BASE_CALLS.fetch_add(1, Ordering::Relaxed);
            let shadow = unsafe { &*(shadow_ptr as *const BasePlayingDataShadow) };
            LAST_SHADOW_VPTR.store(shadow.vptr, Ordering::Relaxed);
            *LAST_ARGS.lock().unwrap() = Some((role_mask, pos_mask, pos_rating, arg5, arg6));
            // Deterministic score reading from shadow.attrs (proving vanilla / clamped bytes arrived).
            shadow.attrs[22].saturating_add(shadow.attrs[0])
        }

        clear_tls_cache();
        ORIG_CALLS.store(0, Ordering::Relaxed);
        BASE_CALLS.store(0, Ordering::Relaxed);

        let orig_addr = mock_orig_fn as *const () as usize;
        let base_addr = mock_base_fn as *const () as usize;
        let fake_base_vtable = 0x1_84EF_4B48usize;

        let reg = SnapshotRegistry::new();
        let mut vanilla = make_vanilla_attrs(13);
        vanilla[0] = 5;
        vanilla[22] = 80; // Finishing = 80

        // Remapped bytes that STILL lie in [1..=100] (e.g. Finishing 80 -> 92) — registry MUST win!
        let mut remapped_in_range = vanilla;
        remapped_in_range[22] = 92;
        assert!(reg.record(5001, &remapped_in_range, &vanilla));

        // Synthetic 0xB80-byte MATCH_PLAYING_DATA buffer with canary LRU bytes.
        let mut this_buf = vec![0xA5u8; 0xB80];
        this_buf[PLAYING_DATA_ATTRS_OFFSET..PLAYING_DATA_ATTRS_OFFSET + ATTR_BLOCK_LEN]
            .copy_from_slice(&remapped_in_range);
        let this_snapshot = this_buf.clone();

        // 1. Registry hit (IP): calls base_fn with vanilla shadow (80 + 5 = 85), never mutates `this`.
        let score1 = unsafe {
            dispatch_role_rating(
                this_buf.as_mut_ptr(),
                0x1122_3344_5566_7788,
                0xABCD,
                19,
                -1,
                1,
                false,
                false,
                orig_addr,
                base_addr,
                fake_base_vtable,
                Some(&reg),
                |_| 5001,
            )
        };
        assert_eq!(score1, 85);
        assert_eq!(BASE_CALLS.load(Ordering::Relaxed), 1);
        assert_eq!(ORIG_CALLS.load(Ordering::Relaxed), 0);
        assert_eq!(LAST_SHADOW_VPTR.load(Ordering::Relaxed), fake_base_vtable);
        assert_eq!(
            *LAST_ARGS.lock().unwrap(),
            Some((0x1122_3344_5566_7788, 0xABCD, 19, -1, 1))
        );
        assert_eq!(
            this_buf, this_snapshot,
            "this buffer (attrs + LRU) must NEVER be mutated"
        );

        // 2. Second identical call hits TLS cache (BASE_CALLS stays 1!).
        let score1_cached = unsafe {
            dispatch_role_rating(
                this_buf.as_mut_ptr(),
                0x1122_3344_5566_7788,
                0xABCD,
                19,
                -1,
                1,
                false,
                false,
                orig_addr,
                base_addr,
                fake_base_vtable,
                Some(&reg),
                |_| 5001,
            )
        };
        assert_eq!(score1_cached, 85);
        assert_eq!(
            BASE_CALLS.load(Ordering::Relaxed),
            1,
            "second call must hit TLS cache"
        );

        // 3. OOP call (is_oop = true) with same args is distinct in TLS cache -> calls base_fn.
        let score1_oop = unsafe {
            dispatch_role_rating(
                this_buf.as_mut_ptr(),
                0x1122_3344_5566_7788,
                0xABCD,
                19,
                -1,
                0,
                true,
                false,
                orig_addr,
                base_addr,
                fake_base_vtable,
                Some(&reg),
                |_| 5001,
            )
        };
        assert_eq!(score1_oop, 85);
        assert_eq!(BASE_CALLS.load(Ordering::Relaxed), 2);

        // 4. DISABLED == true -> immediate passthrough to orig_fn.
        let score_disabled = unsafe {
            dispatch_role_rating(
                this_buf.as_mut_ptr(),
                0x55,
                0x10,
                15,
                -1,
                1,
                false,
                true,
                orig_addr,
                base_addr,
                fake_base_vtable,
                Some(&reg),
                |_| 5001,
            )
        };
        assert_eq!(score_disabled, 77);
        assert_eq!(ORIG_CALLS.load(Ordering::Relaxed), 1);
        assert_eq!(BASE_CALLS.load(Ordering::Relaxed), 2);

        // 5. Null / low `this` pointer -> immediate passthrough to orig_fn.
        let score_null = unsafe {
            dispatch_role_rating(
                std::ptr::null_mut(),
                0x55,
                0x10,
                15,
                -1,
                1,
                false,
                false,
                orig_addr,
                base_addr,
                fake_base_vtable,
                Some(&reg),
                |_| 0,
            )
        };
        assert_eq!(score_null, 77);
        assert_eq!(ORIG_CALLS.load(Ordering::Relaxed), 2);

        // 6. Unseen valid vanilla (e.g., watched_only skipped match / Mod Off / vanilla .pkm)
        // -> native passthrough to orig_fn.
        let mut unseen_vanilla = make_vanilla_attrs(29);
        unseen_vanilla[0] = 10;
        unseen_vanilla[22] = 75;
        this_buf[PLAYING_DATA_ATTRS_OFFSET..PLAYING_DATA_ATTRS_OFFSET + ATTR_BLOCK_LEN]
            .copy_from_slice(&unseen_vanilla);
        let score_vanilla = unsafe {
            dispatch_role_rating(
                this_buf.as_mut_ptr(),
                0x99,
                0x04,
                14,
                -1,
                1,
                false,
                false,
                orig_addr,
                base_addr,
                fake_base_vtable,
                Some(&reg),
                |_| 9999,
            )
        };
        assert_eq!(score_vanilla, 77);
        assert_eq!(ORIG_CALLS.load(Ordering::Relaxed), 3);
        assert_eq!(BASE_CALLS.load(Ordering::Relaxed), 2);

        // 7. Unseen out-of-range buffer (remapped .pkm replay from prior session with negative i8
        // and >100 bytes) -> clamped into shadow ([0, 20] pos, [1, 100] attrs), never mutates `this`.
        let mut pkm_neg = make_vanilla_attrs(31);
        pkm_neg[0] = 25; // clamps to 20
        pkm_neg[1] = (-5i8) as u8; // clamps to 0
        pkm_neg[22] = (-55i8) as u8; // clamps to 1
        pkm_neg[23] = 127; // clamps to 100
        pkm_neg[24] = 0; // clamps to 1
        let sanitized = sanitize_out_of_range_attr_block(&pkm_neg);
        assert_eq!(sanitized[0], 20);
        assert_eq!(sanitized[1], 0);
        assert_eq!(sanitized[22], 1);
        assert_eq!(sanitized[23], 100);
        assert_eq!(sanitized[24], 1);

        this_buf[PLAYING_DATA_ATTRS_OFFSET..PLAYING_DATA_ATTRS_OFFSET + ATTR_BLOCK_LEN]
            .copy_from_slice(&pkm_neg);
        let pkm_before = this_buf.clone();
        let score_pkm_neg = unsafe {
            dispatch_role_rating(
                this_buf.as_mut_ptr(),
                0xAA,
                0x08,
                16,
                -1,
                1,
                false,
                false,
                orig_addr,
                base_addr,
                fake_base_vtable,
                None, // even with empty/uninitialized registry on cold .pkm replay!
                |_| 0,
            )
        };
        // shadow.attrs[22] (clamped 1) + shadow.attrs[0] (clamped 20) == 21
        assert_eq!(score_pkm_neg, 21);
        assert_eq!(BASE_CALLS.load(Ordering::Relaxed), 3);
        assert_eq!(
            this_buf, pkm_before,
            "sanitized fallback must never mutate `this`"
        );

        // Also test >100 clamping path directly on attr[22] = 127 -> clamped 100 (+ pos[0]=5 => 105).
        let mut pkm_over100 = make_vanilla_attrs(33);
        pkm_over100[0] = 5;
        pkm_over100[22] = 127;
        this_buf[PLAYING_DATA_ATTRS_OFFSET..PLAYING_DATA_ATTRS_OFFSET + ATTR_BLOCK_LEN]
            .copy_from_slice(&pkm_over100);
        let score_pkm_over = unsafe {
            dispatch_role_rating(
                this_buf.as_mut_ptr(),
                0xBB,
                0x08,
                16,
                -1,
                1,
                true,
                false,
                orig_addr,
                base_addr,
                fake_base_vtable,
                Some(&reg),
                |_| 0,
            )
        };
        assert_eq!(score_pkm_over, 105);
        assert_eq!(BASE_CALLS.load(Ordering::Relaxed), 4);
    }

    #[test]
    fn vt20_a3_uid_extraction_validates_offset_invariant_and_bounds() {
        let mut mp = vec![0u8; 0x600];
        let expected_uid: u32 = 2_000_123_456;
        mp[0x50..0x54].copy_from_slice(&expected_uid.to_le_bytes());

        let a3 = unsafe { mp.as_ptr().add(0x10) } as usize;
        let playing_data = unsafe { mp.as_ptr().add(0x2E0) };
        assert_eq!(
            unsafe { read_uid_from_vt20_a3(playing_data, a3) },
            expected_uid
        );

        // Wrong delta (playing_data - a3 != 0x2D0) returns 0 without reading.
        assert_eq!(unsafe { read_uid_from_vt20_a3(playing_data, a3 + 8) }, 0);
        // Zero / low `a3` returns 0.
        assert_eq!(unsafe { read_uid_from_vt20_a3(playing_data, 0) }, 0);
        // Null playing_data returns 0.
        assert_eq!(unsafe { read_uid_from_vt20_a3(std::ptr::null(), a3) }, 0);
    }

    #[test]
    fn concurrent_multithread_registry_and_tls_stress_test() {
        unsafe extern "system" fn pure_eval(
            shadow_ptr: *mut u8,
            role_mask: u64,
            _pos_mask: u32,
            _pos_rating: i8,
            _arg5: i32,
            _arg6: u8,
        ) -> u8 {
            let shadow = unsafe { &*(shadow_ptr as *const BasePlayingDataShadow) };
            shadow.attrs[22].wrapping_add((role_mask & 0x0F) as u8)
        }

        unsafe extern "system" fn panic_if_called_orig(
            _this: *mut u8,
            _role_mask: u64,
            _pos_mask: u32,
            _pos_rating: i8,
            _arg5: i32,
            _arg6: u8,
        ) -> u8 {
            panic!("registered player must not fall through to orig")
        }

        let reg = Arc::new(SnapshotRegistry::new());
        let players: Vec<(u32, [u8; ATTR_BLOCK_LEN], [u8; ATTR_BLOCK_LEN])> = (0u32..64)
            .map(|i| {
                let mut v = make_vanilla_attrs((i % 200) as u8);
                v[15] = (i % 80 + 10) as u8;
                v[22] = (i % 70 + 20) as u8;
                let mut r = v;
                r[22] = (-20i8 - (i % 30) as i8) as u8;
                (100_000 + i, r, v)
            })
            .collect();
        for &(uid, r, v) in &players {
            reg.record(uid, &r, &v);
        }

        let players = Arc::new(players);
        let mut handles = Vec::new();
        for tid in 0..8usize {
            let reg = Arc::clone(&reg);
            let players = Arc::clone(&players);
            handles.push(std::thread::spawn(move || {
                clear_tls_cache();
                let mut buf = vec![0u8; 0x80];
                for iter in 0..200usize {
                    let (uid, remapped, vanilla) = players[(iter + tid * 7) % players.len()];
                    if iter % 17 == 0 {
                        // Concurrent write of same entry on worker thread.
                        reg.record(uid, &remapped, &vanilla);
                    }
                    buf[PLAYING_DATA_ATTRS_OFFSET..PLAYING_DATA_ATTRS_OFFSET + ATTR_BLOCK_LEN]
                        .copy_from_slice(&remapped);
                    let role_mask = (iter % 12) as u64;
                    let score = unsafe {
                        dispatch_role_rating(
                            buf.as_mut_ptr(),
                            role_mask,
                            0x10,
                            18,
                            -1,
                            1,
                            iter % 2 == 1,
                            false,
                            panic_if_called_orig as *const () as usize,
                            pure_eval as *const () as usize,
                            0x1_84EF_4B48,
                            Some(&reg),
                            |_| uid,
                        )
                    };
                    assert_eq!(score, vanilla[22].wrapping_add((role_mask & 0x0F) as u8));
                }
            }));
        }
        for h in handles {
            h.join().expect("stress worker must not panic");
        }
    }

    #[test]
    fn lookup_known_uid_never_returns_different_nonzero_uid_snapshot() {
        let reg = SnapshotRegistry::new();
        let mut vanilla_1001 = make_vanilla_attrs(21);
        vanilla_1001[22] = 60;
        let mut remapped_1001 = vanilla_1001;
        remapped_1001[22] = 80; // e.g., remap 22 1 20 1 80

        assert!(reg.record(1001, &remapped_1001, &vanilla_1001));

        // Exact UID 1001 hits its own vanilla snapshot.
        assert_eq!(reg.lookup(1001, &remapped_1001), Some(vanilla_1001));

        // Different known UID 1002 sharing identical 68B attributes (e.g. vanilla Passing 80,
        // unrecorded) MUST miss — NEVER receive UID 1001's snapshot!
        assert_eq!(
            reg.lookup(1002, &remapped_1001),
            None,
            "known UID 1002 must never inherit UID 1001's snapshot"
        );

        // Unknown / sentinel UIDs (0 or u32::MAX) still fall back to lookup_any().
        assert_eq!(reg.lookup(0, &remapped_1001), Some(vanilla_1001));
        assert_eq!(reg.lookup(u32::MAX, &remapped_1001), Some(vanilla_1001));

        // When an explicit `stored_uid == 0` entry exists under the same key, known UID 1002
        // may fall back to that `stored_uid == 0` entry while UID 1001 still resolves to its exact
        // snapshot.
        let mut vanilla_unknown = vanilla_1001;
        vanilla_unknown[22] = 75;
        assert!(reg.record(0, &remapped_1001, &vanilla_unknown));
        assert_eq!(reg.lookup(1001, &remapped_1001), Some(vanilla_1001));
        assert_eq!(reg.lookup(1002, &remapped_1001), Some(vanilla_unknown));
    }

    #[test]
    fn record_for_player_allow_unchanged_isolates_hero_mode_flair_boost() {
        unsafe extern "system" fn mock_orig_flair(
            this: *mut u8,
            _role_mask: u64,
            _pos_mask: u32,
            _pos_rating: i8,
            _arg5: i32,
            _arg6: u8,
        ) -> u8 {
            unsafe { *this.add(PLAYING_DATA_ATTRS_OFFSET + ATTR_IDX_FLAIR) }
        }

        unsafe extern "system" fn mock_base_flair(
            shadow_ptr: *mut u8,
            _role_mask: u64,
            _pos_mask: u32,
            _pos_rating: i8,
            _arg5: i32,
            _arg6: u8,
        ) -> u8 {
            let shadow = unsafe { &*(shadow_ptr as *const BasePlayingDataShadow) };
            shadow.attrs[ATTR_IDX_FLAIR]
        }

        clear_tls_cache();
        let reg = SnapshotRegistry::new();
        let mut vanilla = make_vanilla_attrs(37);
        vanilla[ATTR_IDX_FLAIR] = 20;

        // Default `record` skips unchanged blocks, whereas `record_for_player(..., true)` stores
        // the pre-match vanilla snapshot for Hero Mode targets.
        assert!(!reg.record(7001, &vanilla, &vanilla));
        assert!(reg.record_for_player(7001, &vanilla, &vanilla, true));

        // In-match, Hero Mode boosts MP+0x4A9 (byte #41 Flair) from 20 -> 98 (still <= 100!).
        let mut hero_live = vanilla;
        hero_live[ATTR_IDX_FLAIR] = 98;
        let mut this_buf = vec![0x33u8; 0x80];
        this_buf[PLAYING_DATA_ATTRS_OFFSET..PLAYING_DATA_ATTRS_OFFSET + ATTR_BLOCK_LEN]
            .copy_from_slice(&hero_live);

        let score = unsafe {
            dispatch_role_rating(
                this_buf.as_mut_ptr(),
                0x10,
                0x04,
                18,
                -1,
                1,
                false,
                false,
                mock_orig_flair as *const () as usize,
                mock_base_flair as *const () as usize,
                0x1_84EF_4B48,
                Some(&reg),
                |_| 7001,
            )
        };
        assert_eq!(
            score, 20,
            "Hero-boosted live Flair (98) must still evaluate pre-match vanilla Flair (20)"
        );
    }

    #[test]
    fn evict_and_clear_remove_stale_snapshots_without_affecting_other_uids() {
        let reg = SnapshotRegistry::with_shard_gen_capacity(2);
        let mut vanilla_a = make_vanilla_attrs(41);
        vanilla_a[22] = 60;
        let mut vanilla_b = vanilla_a;
        vanilla_b[22] = 50;
        let mut vanilla_zero = vanilla_a;
        vanilla_zero[22] = 45;
        let mut remapped = vanilla_a;
        remapped[22] = 80;

        // Record UID 1001, UID 1002, and UID 0 under the same 68B key (UID 1001 rotates to `prev`).
        assert!(reg.record(1001, &remapped, &vanilla_a));
        assert!(reg.record(1002, &remapped, &vanilla_b));
        assert!(reg.record(0, &remapped, &vanilla_zero));
        assert_eq!(reg.lookup(1001, &remapped), Some(vanilla_a));
        assert_eq!(reg.lookup(1002, &remapped), Some(vanilla_b));

        // Evicting UID 1001 removes BOTH UID 1001 (in prev) and stored_uid == 0 (in active),
        // while leaving UID 1002 completely intact.
        let removed = reg.evict(1001, &remapped);
        assert_eq!(removed, 2);
        assert_eq!(reg.lookup(1001, &remapped), None);
        assert_eq!(reg.lookup(1002, &remapped), Some(vanilla_b));

        // Evicting a key not in the shard is a zero-cost miss.
        let mut absent = remapped;
        absent[30] = absent[30].wrapping_add(1);
        assert_eq!(reg.evict(1002, &absent), 0);

        // `clear()` empties all shards and resets `has_entries()`.
        reg.clear();
        assert!(!reg.has_entries());
        assert_eq!(reg.total_entries(), 0);
        assert_eq!(reg.lookup(1002, &remapped), None);
    }

    #[test]
    fn cached_mbi_readability_guard_accepts_valid_buf_and_rejects_null_and_low_addrs() {
        clear_tls_cache();
        let buf = [0u8; 0x80];
        let attrs_addr = unsafe { buf.as_ptr().add(PLAYING_DATA_ATTRS_OFFSET) } as usize;
        assert!(is_range_readable_cached(attrs_addr, ATTR_BLOCK_LEN));
        // Repeated call hits TLS MbiCache cleanly in user space.
        assert!(is_range_readable_cached(attrs_addr, ATTR_BLOCK_LEN));
        assert!(!is_range_readable_cached(0, ATTR_BLOCK_LEN));
        assert!(!is_range_readable_cached(0x1000, ATTR_BLOCK_LEN));
        assert!(!is_range_readable_cached(usize::MAX - 8, ATTR_BLOCK_LEN));
    }

    #[test]
    fn tls_role_mbi_cache_invalidates_on_epoch_bump_and_call_budget() {
        clear_tls_cache();
        let buf = [0u8; 0x80];
        let attrs_addr = unsafe { buf.as_ptr().add(PLAYING_DATA_ATTRS_OFFSET) } as usize;

        // Drive budget & epoch transitions with controlled epochs so concurrent parallel tests
        // bumping process-global `ROLE_MBI_EPOCH` never interfere.
        assert!(is_range_readable_at_epoch(attrs_addr, ATTR_BLOCK_LEN, 1));
        let (epoch_before, budget_after_first) = TLS_ROLE_MBI_CACHE.with(|cell| {
            let st = cell.borrow();
            (st.epoch, st.remaining_budget)
        });
        assert_eq!(epoch_before, 1);
        assert_eq!(budget_after_first, ROLE_MBI_CALL_BUDGET - 1);

        // Second check within the same epoch decrements budget without resetting.
        assert!(is_range_readable_at_epoch(attrs_addr, ATTR_BLOCK_LEN, 1));
        let budget_after_second = TLS_ROLE_MBI_CACHE.with(|cell| cell.borrow().remaining_budget);
        assert_eq!(budget_after_second, ROLE_MBI_CALL_BUDGET - 2);

        // Advancing epoch resets the TLS MBI cache and replenishes the budget.
        assert!(is_range_readable_at_epoch(attrs_addr, ATTR_BLOCK_LEN, 2));
        let (epoch_after_bump, budget_after_bump) = TLS_ROLE_MBI_CACHE.with(|cell| {
            let st = cell.borrow();
            (st.epoch, st.remaining_budget)
        });
        assert_eq!(epoch_after_bump, 2);
        assert_eq!(budget_after_bump, ROLE_MBI_CALL_BUDGET - 1);

        // Exhausting the remaining call budget also forces a cache reset and budget refill.
        for _ in 0..budget_after_bump {
            assert!(is_range_readable_at_epoch(attrs_addr, ATTR_BLOCK_LEN, 2));
        }
        assert_eq!(
            TLS_ROLE_MBI_CACHE.with(|cell| cell.borrow().remaining_budget),
            0
        );
        assert!(is_range_readable_at_epoch(attrs_addr, ATTR_BLOCK_LEN, 2));
        assert_eq!(
            TLS_ROLE_MBI_CACHE.with(|cell| cell.borrow().remaining_budget),
            ROLE_MBI_CALL_BUDGET - 1
        );

        // Verify process-global `bump_role_mbi_epoch()` advances monotonically and is observed by
        // `is_range_readable_cached()`.
        let prev = ROLE_MBI_EPOCH.load(Ordering::Acquire);
        bump_role_mbi_epoch();
        let next = ROLE_MBI_EPOCH.load(Ordering::Acquire);
        assert!(next > prev);
        assert!(is_range_readable_cached(attrs_addr, ATTR_BLOCK_LEN));
        assert!(TLS_ROLE_MBI_CACHE.with(|cell| cell.borrow().epoch) >= next);

        #[cfg(windows)]
        {
            const MEM_RESERVE: u32 = 0x2000;
            const MEM_RELEASE: u32 = 0x8000;
            #[link(name = "kernel32")]
            unsafe extern "system" {
                fn VirtualAlloc(
                    lp_address: *mut std::ffi::c_void,
                    dw_size: usize,
                    fl_allocation_type: u32,
                    fl_protect: u32,
                ) -> *mut std::ffi::c_void;
                fn VirtualFree(
                    lp_address: *mut std::ffi::c_void,
                    dw_size: usize,
                    dw_free_type: u32,
                ) -> i32;
            }
            struct VirtualAllocGuard(*mut std::ffi::c_void);
            impl Drop for VirtualAllocGuard {
                fn drop(&mut self) {
                    if !self.0.is_null() {
                        unsafe {
                            let _ = VirtualFree(self.0, 0, MEM_RELEASE);
                        }
                    }
                }
            }

            let base = unsafe {
                VirtualAlloc(
                    std::ptr::null_mut(),
                    0x2000,
                    win32::MEM_COMMIT | MEM_RESERVE,
                    win32::PAGE_READWRITE,
                )
            };
            assert!(!base.is_null(), "VirtualAlloc(2 pages) must succeed");
            let _guard = VirtualAllocGuard(base);

            // Place `this` on page 1 (+0x1100) so `this - 0x428` (+0xCD8) lies on page 0.
            let this_ptr = unsafe { (base as *mut u8).add(0x1100) };
            let uid_ptr = unsafe { this_ptr.sub(MATCH_PLAYING_DATA_UID_BACK_OFFSET) as *mut u32 };
            let expected_uid: u32 = 2_000_991_234;
            unsafe {
                std::ptr::write_unaligned(uid_ptr, expected_uid);
            }

            // Populate TLS_ROLE_MBI_CACHE with the 2-page committed region.
            assert_eq!(
                unsafe { read_uid_from_match_playing_data(this_ptr) },
                expected_uid
            );

            // Re-protect page 0 to PAGE_NOACCESS, bump epoch, and confirm safe 0 return (no AV!).
            let mut old_prot: u32 = 0;
            assert_ne!(
                unsafe { win32::VirtualProtect(base, 0x1000, win32::PAGE_NOACCESS, &mut old_prot) },
                0
            );
            bump_role_mbi_epoch();
            assert_eq!(
                unsafe { read_uid_from_match_playing_data(this_ptr) },
                0,
                "epoch bump must drop stale cached region before probing re-protected page 0"
            );
            // Restore page 0 readability before VirtualFree cleanup.
            let _ = unsafe { win32::VirtualProtect(base, 0x1000, old_prot, &mut old_prot) };
        }
    }

    #[cfg(any(windows, target_os = "macos"))]
    #[test]
    fn installed_vt1_and_vt2_wrappers_divert_ip_and_oop_and_read_mp_uid() {
        static BASE_IP_CALLS: AtomicUsize = AtomicUsize::new(0);
        static BASE_OOP_CALLS: AtomicUsize = AtomicUsize::new(0);

        unsafe extern "system" fn fake_orig_ip(
            this: *mut u8,
            _role_mask: u64,
            _pos_mask: u32,
            _pos_rating: i8,
            _arg5: i32,
            _arg6: u8,
        ) -> u8 {
            unsafe { *this.add(PLAYING_DATA_ATTRS_OFFSET + 22) }
        }

        unsafe extern "system" fn fake_orig_oop(
            this: *mut u8,
            _role_mask: u64,
            _pos_mask: u32,
            _pos_rating: i8,
            _arg5: i32,
            _arg6: u8,
        ) -> u8 {
            unsafe { *this.add(PLAYING_DATA_ATTRS_OFFSET + 23) }
        }

        unsafe extern "system" fn fake_base_ip(
            shadow_ptr: *mut u8,
            _role_mask: u64,
            _pos_mask: u32,
            _pos_rating: i8,
            _arg5: i32,
            _arg6: u8,
        ) -> u8 {
            BASE_IP_CALLS.fetch_add(1, Ordering::Relaxed);
            let shadow = unsafe { &*(shadow_ptr as *const BasePlayingDataShadow) };
            shadow.attrs[22]
        }

        unsafe extern "system" fn fake_base_oop(
            shadow_ptr: *mut u8,
            _role_mask: u64,
            _pos_mask: u32,
            _pos_rating: i8,
            _arg5: i32,
            _arg6: u8,
        ) -> u8 {
            BASE_OOP_CALLS.fetch_add(1, Ordering::Relaxed);
            let shadow = unsafe { &*(shadow_ptr as *const BasePlayingDataShadow) };
            shadow.attrs[23]
        }

        clear_tls_cache();
        BASE_IP_CALLS.store(0, Ordering::Relaxed);
        BASE_OOP_CALLS.store(0, Ordering::Relaxed);

        let base_vtable = [
            0xB000_0000usize,
            fake_base_ip as *const () as usize,
            fake_base_oop as *const () as usize,
        ];
        let match_vtable = [
            AtomicUsize::new(0xA000_0000usize),
            AtomicUsize::new(fake_orig_ip as *const () as usize),
            AtomicUsize::new(fake_orig_oop as *const () as usize),
        ];

        let base_target = PlayingDataVtableTarget {
            module_base: 0x1000,
            td_rva: 0x100,
            col_rva: 0x200,
            vtable_addr: base_vtable.as_ptr() as usize,
            vt0_fn_addr: base_vtable[0],
            vt1_slot_addr: (&base_vtable[1] as *const usize) as usize,
            vt1_fn_addr: base_vtable[1],
            vt1_fn_rva: 0,
            vt2_slot_addr: (&base_vtable[2] as *const usize) as usize,
            vt2_fn_addr: base_vtable[2],
            vt2_fn_rva: 0,
            data_sections_scanned: 1,
            exec_sections_found: 1,
        };
        let match_target = PlayingDataVtableTarget {
            module_base: 0x1000,
            td_rva: 0x300,
            col_rva: 0x400,
            vtable_addr: match_vtable.as_ptr() as usize,
            vt0_fn_addr: match_vtable[0].load(Ordering::Relaxed),
            vt1_slot_addr: (&match_vtable[1] as *const AtomicUsize) as usize,
            vt1_fn_addr: match_vtable[1].load(Ordering::Relaxed),
            vt1_fn_rva: 0,
            vt2_slot_addr: (&match_vtable[2] as *const AtomicUsize) as usize,
            vt2_fn_addr: match_vtable[2].load(Ordering::Relaxed),
            vt2_fn_rva: 0,
            data_sections_scanned: 1,
            exec_sections_found: 1,
        };

        let (r1, r2) = unsafe { install_role_isolation_hooks(&base_target, &match_target) };
        r1.expect("vt[1] install must succeed");
        r2.expect("vt[2] install must succeed");
        assert_eq!(role_isolation_hooks_installed(), (true, true));
        assert_eq!(
            match_vtable[0].load(Ordering::Acquire),
            0xA000_0000,
            "vt[0] dtor must never be patched"
        );
        assert_eq!(
            match_vtable[1].load(Ordering::Acquire),
            match_playing_vt1_wrapper as *const () as usize
        );
        assert_eq!(
            match_vtable[2].load(Ordering::Acquire),
            match_playing_vt2_wrapper as *const () as usize
        );
        // Verify BASE_PLAYING_DATA vtable remained untouched.
        assert_eq!(base_vtable[1], fake_base_ip as *const () as usize);
        assert_eq!(base_vtable[2], fake_base_oop as *const () as usize);

        // Construct a synthetic MATCH_PLAYER with UID at +0x50 and MATCH_PLAYING_DATA at +0x478.
        let uid: u32 = 2_000_777_001;
        let mut mp = vec![0x5Au8; 0x1000];
        mp[0x50..0x54].copy_from_slice(&uid.to_le_bytes());

        let mut vanilla = make_vanilla_attrs(47);
        vanilla[22] = 73;
        vanilla[23] = 84;
        let mut remapped = vanilla;
        remapped[22] = (-40i8) as u8;
        remapped[23] = 125;

        assert!(record_vanilla_snapshot(uid, &remapped, &vanilla));
        assert!(has_vanilla_snapshots());

        let mpd_ptr = unsafe { mp.as_mut_ptr().add(0x478) };
        unsafe {
            std::ptr::copy_nonoverlapping(
                remapped.as_ptr(),
                mpd_ptr.add(PLAYING_DATA_ATTRS_OFFSET),
                ATTR_BLOCK_LEN,
            );
        }
        let mp_before = mp.clone();

        let vt1_fn: PlayingDataRoleRatingFn =
            unsafe { std::mem::transmute(match_vtable[1].load(Ordering::Acquire)) };
        let vt2_fn: PlayingDataRoleRatingFn =
            unsafe { std::mem::transmute(match_vtable[2].load(Ordering::Acquire)) };

        let ip_score = unsafe { vt1_fn(mpd_ptr, 0x01, 0x10, 18, -1, 1) };
        let oop_score = unsafe { vt2_fn(mpd_ptr, 0x02, 0x10, 18, -1, 0) };
        assert_eq!(ip_score, 73, "IP wrapper must evaluate vanilla attr[22]");
        assert_eq!(oop_score, 84, "OOP wrapper must evaluate vanilla attr[23]");
        assert_eq!(BASE_IP_CALLS.load(Ordering::Relaxed), 1);
        assert_eq!(BASE_OOP_CALLS.load(Ordering::Relaxed), 1);
        assert_eq!(
            mp, mp_before,
            "MATCH_PLAYER buffer must remain byte-for-byte unmutated"
        );

        // Second MATCH_PLAYER colliding on IDENTICAL remapped 68B with a different UID at MP+0x50
        // verifies live `this - 0x428` UID disambiguation in both wrappers.
        let uid_b: u32 = 2_000_777_002;
        let mut mp_b = vec![0x5Au8; 0x1000];
        mp_b[0x50..0x54].copy_from_slice(&uid_b.to_le_bytes());
        let mut vanilla_b = vanilla;
        vanilla_b[22] = 41;
        vanilla_b[23] = 52;
        assert!(record_vanilla_snapshot(uid_b, &remapped, &vanilla_b));
        let mpd_ptr_b = unsafe { mp_b.as_mut_ptr().add(0x478) };
        unsafe {
            std::ptr::copy_nonoverlapping(
                remapped.as_ptr(),
                mpd_ptr_b.add(PLAYING_DATA_ATTRS_OFFSET),
                ATTR_BLOCK_LEN,
            );
        }
        assert_eq!(unsafe { vt1_fn(mpd_ptr_b, 0x01, 0x10, 18, -1, 1) }, 41);
        assert_eq!(unsafe { vt2_fn(mpd_ptr_b, 0x02, 0x10, 18, -1, 0) }, 52);
        // Original player A still resolves to 73 / 84.
        assert_eq!(unsafe { vt1_fn(mpd_ptr, 0x01, 0x10, 18, -1, 1) }, 73);
        assert_eq!(unsafe { vt2_fn(mpd_ptr, 0x02, 0x10, 18, -1, 0) }, 84);
    }
}
