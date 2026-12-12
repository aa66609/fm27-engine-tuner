//! Plan B Hero Mode Runtime — Per-UID ability-agnostic flair engine with
//! full snapshot/restore, on-ball `+0..+2` Mod-3 `salt` lock, and Zone awakening.
//!
//! Verified binary offsets on FM27 (`27.2.0+2531741`) `game_plugin.dll`:
//! - `MATCH + 0x20` (`u32`): `match_seed`
//! - `MATCH + 0x15390` / `+ 0x15398` (`*mut u8`): Home / Away `MATCH_TEAM*`
//! - `MATCH + 0x15474` (`i32`): `match_clock` (`minute = v / 240 + 1`)
//! - `MATCH + 0x154FC` (`i32`): `match_tick` (`0` at kickoff, incremented at `0x184804B11`)
//! - `MATCH + 0x15510` (`u8`, bit 2 `& 4`): match finished flag
//! - `MATCH_TEAM + 0x138` (`[*mut u8; 26]`): active + bench `MATCH_PLAYER*` array
//! - `MATCH_TEAM + 0x732` (`i8`): current-match goals scored (`+0x122` is prior-leg agg!)
//! - `MATCH_TEAM + 0x736` (`i8`, clamped `0..=26`): player count
//! - `MATCH_PLAYER + 0x50` (`u32`): public DB UID (`0` / `u32::MAX` = sentinel, skip!)
//! - `MATCH_PLAYER + 0x480..+0x48F` (`[u8; 15]`): position ratings (`[0]` GK, `[6,8,9,10,11,12]` attacking)
//! - `MATCH_PLAYER + 0x4A9` (`i8`): `raw_Flair` (`<= 100`)
//! - `MATCH_PLAYER + 0x1168` (`u64`): 64-bit PPM bitmask
//! - `MATCH_PLAYER + 0x1248` (`u16`): REAL CA (telemetry only in `observe` mode; NEVER gates Hero!)
//! - `MATCH_PLAYER + 0x1E68` (`i32`): `Flair_rolled` (hard-capped `<= 105`, NEVER `>= 120`!)
//! - `MATCH_PLAYER + 0x1E74` (`i32`): `Dribbling_rolled`
//! - `MATCH_PLAYER + 0x1E78` (`i32`): `FirstTouch_rolled` (NOT Passing!)
//! - `MATCH_PLAYER + 0x1EC8` (`i32`): `salt` (`0..99999`, refreshed ~every 480 ticks at `0x18003DDE9`)
//! - `MATCH_PLAYER + 0x2148` (`usize`): current ball-carrier self-pointer (`*(usize*)(p+0x2148) == p as usize`)
//! - `MATCH_PLAYER + 0x2174` (`i32`): `crowdPressure` (stale off-ball; strictly gated by on-ball check!)
//! - `MATCH_PLAYER + 0x237C` (`i32`): `last_refresh_tick`
//! - `MATCH_PLAYER + 0x23D2` (`u8`): active status (`matches!(status, 1 | 4 | 7)`)
//! - `MATCH_PLAYER + 0x23D5` (`u8`): `oppsWithinRadius` (strictly gated by on-ball check!)

use std::collections::{BTreeMap, BTreeSet};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Mutex, OnceLock};

use fm27_tuner_core::{
    HERO_PPM_PMRO, HERO_ZONE_CLUTCH75, HERO_ZONE_CROWD_1VN, HERO_ZONE_TRAILING, HeroConfig,
    HeroMode, MAX_SAFE_HERO_DRIB_FLOOR, MAX_SAFE_HERO_FLAIR_ROLLED, MAX_SAFE_HERO_FT_FLOOR,
    MAX_SAFE_HERO_RAW_FLAIR, ResolvedHeroSpec,
};

use crate::flair_boost::{
    MATCH_AWAY_TEAM_OFFSET, MATCH_FINISHED_MASK, MATCH_FINISHED_OFFSET, MATCH_HOME_TEAM_OFFSET,
    MATCH_SEED_OFFSET, MP_CA_OFFSET, MP_FLAIR_ROLLED_OFFSET, MP_FLAIR_SIGNED_OFFSET,
    MP_GK_POS_OFFSET, MP_LAST_REFRESH_TICK_OFFSET, MP_PPM_OFFSET, MP_STATUS_OFFSET, PlanBSource,
    TEAM_COUNT_OFFSET, TEAM_MAX_SLOTS, TEAM_PLAYERS_OFFSET, splitmix64,
};
use crate::logger::{self, Logger};
#[cfg(windows)]
use crate::win32;

pub const MATCH_CLOCK_OFFSET: usize = 0x15474; // i32 (minute = v / 240 + 1)
pub const MATCH_TICK_OFFSET: usize = 0x154FC; // i32 (starts at 0)
pub const TEAM_GOALS_OFFSET: usize = 0x732; // i8 (current-match goals only!)

pub const MP_UID_OFFSET: usize = 0x50; // u32
pub const MP_POS_BLOCK_LEN: usize = 15; // [u8; 15] at +0x480
pub const MP_DRIB_ROLLED_OFFSET: usize = 0x1E74; // i32
pub const MP_FT_ROLLED_OFFSET: usize = 0x1E78; // i32 (FirstTouch_rolled)
pub const MP_SALT_OFFSET: usize = 0x1EC8; // i32 (0..99999)
pub const MP_BALL_CARRIER_OFFSET: usize = 0x2148; // *const u8 (self-ptr == on-ball!)
pub const MP_CROWD_PRESSURE_OFFSET: usize = 0x2174; // i32 (valid only when on-ball)
pub const MP_OPPS_RADIUS_OFFSET: usize = 0x23D5; // u8 (valid only when on-ball)

/// Natural attacking positions eligible for opt-in `carry=1` (`PMro`, bit 51):
/// `LM (6), RM (8), LW (9), AM (10), RW (11), ST (12)`.
const ATTACKING_POS_INDICES: [usize; 6] = [6, 8, 9, 10, 11, 12];

/// `match_seed` the engine writes into the throwaway `MATCH` clones of its two shadow
/// simulators (`mov` of `0x020F933B` at `0x184C802AE` in `0x184C80240` and at `0x1832928BD`
/// in `0x183292860`). No hook sees those clones end, so Hero Mode never touches them.
/// Known limitation: Hero Mode returns an empty handled list on a shadow clone, so Star Tier
/// (Plan B) no longer excludes heroes there. This only affects the throwaway preview clone,
/// never the real match.
pub const SHADOW_SIM_MATCH_SEED: u32 = 0x020F_933B;

/// `last_refresh_tick` (`+0x237C`) value `-5000` (`0xFFFFEC78`) that the engine writes to mark a
/// pending Tier-3 / salt rebuild (`0x1800b0738`, `0x1800b0a09`, `0x18484db75`). While it is there
/// the Tier-3 caches still hold whatever was written last (often the Hero band), so it is not a
/// new refresh. The tuner only compares against this value and never writes it.
pub const MP_REFRESH_PENDING_TICK: i32 = -5000;

type MatchKey = (usize, u32);
type PlayerSnapshotKey = (usize, u32, usize); // (match_ptr, match_seed, player_ptr)
type UidLogKey = (usize, u32, u32); // (match_ptr, match_seed, uid)

/// Original vanilla fields captured before Hero Mode mutates a player, used for
/// exact restoration on hot-removal, `hero_mode off`, bench/sub-off, match end, or `DISABLED`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct HeroSnapshot {
    /// DB UID of the player the snapshot was taken from. The key is a player pointer, and the
    /// engine's `MATCH_PLAYER` pool can hand that pointer to another player, so a snapshot is
    /// only ever written back to a player with the same UID.
    pub uid: u32,
    pub orig_raw_flair: i8,
    pub orig_ppm: u64,
    pub orig_flair_rolled: i32,
    pub orig_drib_rolled: i32,
    pub orig_ft_rolled: i32,
    pub orig_salt: i32,
    pub last_refresh_tick: i32,
    pub salt_modified: bool,
}

/// Output of the pure Hero evaluator for one active player on one tick.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct HeroUpdatePlan {
    pub new_raw_flair: i8,
    pub new_ppm: u64,
    pub new_flair_rolled: i32,
    pub new_drib_rolled: i32,
    pub new_ft_rolled: i32,
    pub new_salt: i32,
    pub zone_active: bool,
    pub salt_locked_this_tick: bool,
    pub any_field_changed: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct HeroRuntimeStats {
    pub hero_boosts: u64,
    pub hero_salt_locks: u64,
    pub hero_restores: u64,
    pub observe_hits: u64,
    pub duplicate_uid_skips: u64,
}

static HERO_BOOSTS: AtomicU64 = AtomicU64::new(0);
static HERO_SALT_LOCKS: AtomicU64 = AtomicU64::new(0);
static HERO_RESTORES: AtomicU64 = AtomicU64::new(0);
static HERO_OBSERVE_HITS: AtomicU64 = AtomicU64::new(0);
static HERO_DUP_SKIPS: AtomicU64 = AtomicU64::new(0);
static HAS_ACTIVE_SNAPSHOTS: AtomicBool = AtomicBool::new(false);

/// Hard cap on stored player snapshots; over it, least-recently-seen matches are evicted.
const MAX_SNAPSHOTS: usize = 256;

#[derive(Default)]
struct HeroRuntimeStore {
    snapshots: BTreeMap<PlayerSnapshotKey, HeroSnapshot>,
    last_counted_tick: BTreeMap<MatchKey, i32>,
    warned_duplicates: BTreeSet<UidLogKey>,
    logged_observe: BTreeSet<UidLogKey>,
    /// Monotonic count of the visits that scan a match's player slots (a visit that takes the
    /// fast path does not count). It only advances when a hook runs, so an idle (paused or
    /// alt-tabbed) live match does not age while nothing else is simulated.
    visit_counter: u64,
    /// `visit_counter` at the last visit of each match key that owns snapshots.
    /// A key without a stamp counts as the oldest.
    last_seen: BTreeMap<MatchKey, u64>,
    /// Only the process store (`store()`) publishes `HAS_ACTIVE_SNAPSHOTS`.
    publishes_flag: bool,
}

impl HeroRuntimeStore {
    /// Publishes the process-wide snapshot flag from this store's contents (process store only).
    fn sync_flag(&self) {
        if !self.publishes_flag {
            return;
        }
        HAS_ACTIVE_SNAPSHOTS.store(!self.snapshots.is_empty(), Ordering::Release);
    }

    /// Drops the snapshot at `key` if it was taken from another UID. Writes to no player.
    /// The per-player loop calls this first, so every later `snapshots.remove` there can only
    /// return this player's own snapshot.
    fn drop_snapshot_of_other_uid(&mut self, key: PlayerSnapshotKey, uid: u32) {
        if self.snapshots.get(&key).is_some_and(|snap| snap.uid != uid) {
            self.snapshots.remove(&key);
        }
    }

    /// Forgets everything bound to `match_key` without writing to any player.
    fn drop_match_unrestored(&mut self, match_key: MatchKey) {
        self.snapshots
            .retain(|&(mp, seed, _), _| (mp, seed) != match_key);
        self.drop_bookkeeping(match_key);
        self.sync_flag();
    }

    /// Forgets the tick counter, stamp and log entries of `match_key`. Never touches snapshots.
    fn drop_bookkeeping(&mut self, match_key: MatchKey) {
        self.last_counted_tick.remove(&match_key);
        self.warned_duplicates
            .retain(|&(mp, seed, _)| (mp, seed) != match_key);
        self.logged_observe
            .retain(|&(mp, seed, _)| (mp, seed) != match_key);
        self.last_seen.remove(&match_key);
    }

    fn match_owns_snapshots(&self, match_key: MatchKey) -> bool {
        let (mp, seed) = match_key;
        self.snapshots
            .range((mp, seed, 0)..=(mp, seed, usize::MAX))
            .next()
            .is_some()
    }

    /// End of a visit that scanned `match_key`. A restore-only visit forgets the whole key
    /// (snapshots of players not seen this visit included). Otherwise, while the runtime is not
    /// active, a key that owns no snapshot any more loses its bookkeeping; snapshots of players
    /// not seen this visit stay until their player is seen again.
    fn finish_visit(
        &mut self,
        match_key: MatchKey,
        restore_only: bool,
        runtime_active: bool,
        stamp: u64,
    ) {
        if restore_only {
            self.drop_match_unrestored(match_key);
        } else if !runtime_active && !self.match_owns_snapshots(match_key) {
            self.drop_bookkeeping(match_key);
        }
        self.stamp_visit(match_key, stamp);
        self.prune_if_oversized(match_key);
    }

    /// Stamps `match_key` with this visit while it owns snapshots, so `last_seen` holds
    /// exactly the keys that own snapshots and stays bounded by `MAX_SNAPSHOTS`.
    fn stamp_visit(&mut self, match_key: MatchKey, stamp: u64) {
        if self.match_owns_snapshots(match_key) {
            self.last_seen.insert(match_key, stamp);
        } else {
            self.last_seen.remove(&match_key);
        }
    }

    /// Over `MAX_SNAPSHOTS`, drops whole matches, least recently seen first, until at or under
    /// the cap. `keep_match` is never evicted. Evicted snapshots are dropped, never restored:
    /// their player pointers may be stale. An evicted match also loses its stamp, tick counter
    /// and log entries.
    fn evict_least_recently_seen(&mut self, keep_match: MatchKey) {
        if self.snapshots.len() <= MAX_SNAPSHOTS {
            return;
        }
        let mut per_match = BTreeMap::<MatchKey, usize>::new();
        for &(mp, seed, _) in self.snapshots.keys() {
            *per_match.entry((mp, seed)).or_insert(0) += 1;
        }
        let mut by_age: Vec<(u64, MatchKey, usize)> = per_match
            .into_iter()
            .filter(|&(k, _)| k != keep_match)
            .map(|(k, n)| (self.last_seen.get(&k).copied().unwrap_or(0), k, n))
            .collect();
        by_age.sort_unstable();
        let mut remaining = self.snapshots.len();
        let mut evicted = BTreeSet::<MatchKey>::new();
        for (_, k, n) in by_age {
            if remaining <= MAX_SNAPSHOTS {
                break;
            }
            remaining -= n;
            evicted.insert(k);
        }
        self.snapshots
            .retain(|&(mp, seed, _), _| !evicted.contains(&(mp, seed)));
        for k in &evicted {
            self.last_seen.remove(k);
            self.last_counted_tick.remove(k);
        }
        self.warned_duplicates
            .retain(|&(mp, seed, _)| !evicted.contains(&(mp, seed)));
        self.logged_observe
            .retain(|&(mp, seed, _)| !evicted.contains(&(mp, seed)));
    }

    fn prune_if_oversized(&mut self, keep_match: MatchKey) {
        self.evict_least_recently_seen(keep_match);
        if self.last_counted_tick.len() > 32 {
            self.last_counted_tick.retain(|&k, _| k == keep_match);
        }
        if self.warned_duplicates.len() > 128 {
            self.warned_duplicates
                .retain(|&(mp, seed, _)| (mp, seed) == keep_match);
        }
        if self.logged_observe.len() > 128 {
            self.logged_observe
                .retain(|&(mp, seed, _)| (mp, seed) == keep_match);
        }
        self.sync_flag();
    }
}

static HERO_STORE: OnceLock<Mutex<HeroRuntimeStore>> = OnceLock::new();

/// Test-only record of what the visits on the current thread did. Every test runs on its own
/// thread, so parallel tests never see each other's visits. Production never reads it.
#[cfg(test)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct VisitProbe {
    /// Visits that went past the fast path and scanned the player slots of a match.
    scans: u32,
    /// The scanned match's `last_counted_tick` entry, read back from the store right after the
    /// counting step of the last scan (`None` when the store has no entry for that match).
    tick_counter_after_count: Option<(MatchKey, i32)>,
}

#[cfg(test)]
thread_local! {
    static VISIT_PROBE: std::cell::Cell<VisitProbe> = const {
        std::cell::Cell::new(VisitProbe {
            scans: 0,
            tick_counter_after_count: None,
        })
    };
}

fn store() -> &'static Mutex<HeroRuntimeStore> {
    HERO_STORE.get_or_init(|| {
        Mutex::new(HeroRuntimeStore {
            publishes_flag: true,
            ..HeroRuntimeStore::default()
        })
    })
}

#[inline]
pub fn has_active_snapshots() -> bool {
    HAS_ACTIVE_SNAPSHOTS.load(Ordering::Acquire)
}

#[inline]
pub fn hero_boosts() -> u64 {
    HERO_BOOSTS.load(Ordering::Relaxed)
}

pub fn hero_stats() -> HeroRuntimeStats {
    HeroRuntimeStats {
        hero_boosts: HERO_BOOSTS.load(Ordering::Relaxed),
        hero_salt_locks: HERO_SALT_LOCKS.load(Ordering::Relaxed),
        hero_restores: HERO_RESTORES.load(Ordering::Relaxed),
        observe_hits: HERO_OBSERVE_HITS.load(Ordering::Relaxed),
        duplicate_uid_skips: HERO_DUP_SKIPS.load(Ordering::Relaxed),
    }
}

#[inline]
pub fn is_natural_attacker(pos_block: &[u8; MP_POS_BLOCK_LEN]) -> bool {
    ATTACKING_POS_INDICES.iter().any(|&i| pos_block[i] >= 15)
}

/// Pure, deterministic Hero Mode per-player evaluator (zero raw pointers, 100% unit-testable).
#[allow(clippy::too_many_arguments)]
pub fn compute_hero_update(
    resolved: ResolvedHeroSpec,
    is_gk: bool,
    natural_attacker: bool,
    cur_raw_flair: i8,
    cur_ppm: u64,
    cur_flair_rolled: i32,
    cur_drib_rolled: i32,
    cur_ft_rolled: i32,
    cur_salt: i32,
    snapshot: &mut HeroSnapshot,
    match_seed: u32,
    match_tick: i32,
    last_refresh_tick: i32,
    match_clock: i32,
    team_goals: i8,
    opp_goals: i8,
    on_ball: bool,
    crowd_pressure: i32,
    opps_within_radius: u8,
) -> Option<HeroUpdatePlan> {
    if is_gk && !resolved.allow_gk {
        return None;
    }

    // Detect vanilla ~480-tick refresh (0x18003dd80) and re-capture fresh vanilla Tier-3 rolls & salt.
    // A pending refresh (-5000) is not a refresh: the caches still hold the last written values,
    // so the baseline and its tick stay as captured until the next real tick shows up.
    if last_refresh_tick != MP_REFRESH_PENDING_TICK
        && snapshot.last_refresh_tick != last_refresh_tick
    {
        snapshot.orig_flair_rolled = cur_flair_rolled;
        snapshot.orig_drib_rolled = cur_drib_rolled;
        snapshot.orig_ft_rolled = cur_ft_rolled;
        snapshot.orig_salt = cur_salt;
        snapshot.last_refresh_tick = last_refresh_tick;
        snapshot.salt_modified = false;
    }

    // Zone awakening (strictly on-ball gated for crowd_1vn to avoid stale off-ball pressure)
    let zm = resolved.spec.zone_mask;
    let minute = if match_clock >= 0 {
        match_clock / 240 + 1
    } else {
        1
    };
    let trailing = (zm & HERO_ZONE_TRAILING) != 0 && team_goals < opp_goals;
    let clutch75 = (zm & HERO_ZONE_CLUTCH75) != 0 && minute >= 75;
    let crowd = (zm & HERO_ZONE_CROWD_1VN) != 0
        && on_ball
        && (crowd_pressure >= 100 || opps_within_radius >= 2);
    let zone_active = trailing || clutch75 || crowd;

    // 1. raw_Flair (+0x4A9): use snapshot.orig_raw_flair.max(floor) so hot-downgrade works cleanly
    let raw_floor = resolved.spec.raw_flair_floor.min(MAX_SAFE_HERO_RAW_FLAIR) as i8;
    let new_raw_flair = if raw_floor > 0 {
        snapshot.orig_raw_flair.max(raw_floor)
    } else {
        snapshot.orig_raw_flair
    };

    // 2. PPM (+0x1168): snapshot.orig_ppm | desired_mask so archetype/carry hot-switches stay exact
    let mut desired_ppm = resolved.spec.ppm_mask;
    if resolved.request_carry_pmro && natural_attacker {
        desired_ppm |= HERO_PPM_PMRO;
    }
    let new_ppm = snapshot.orig_ppm | desired_ppm;

    // 3. Flair_rolled (+0x1E68): restore orig_flair_rolled if already inside [lo..=hi] (clean hot-downgrade),
    //    keep cur_flair_rolled if already inside [lo..=hi] (idempotent), else deterministic splitmix64 remap.
    let (raw_lo, raw_hi) = resolved.spec.effective_flair_band(zone_active);
    let hi = raw_hi.clamp(0, MAX_SAFE_HERO_FLAIR_ROLLED);
    let lo = raw_lo.clamp(0, hi);
    let new_flair_rolled = if (lo..=hi).contains(&snapshot.orig_flair_rolled) {
        snapshot.orig_flair_rolled
    } else if (lo..=hi).contains(&cur_flair_rolled) {
        cur_flair_rolled
    } else {
        let span = (hi - lo + 1) as u64;
        let h = splitmix64(
            ((match_seed as u64) << 32)
                ^ (((last_refresh_tick as u32) as u64) << 16)
                ^ (resolved.uid as u64)
                ^ 0xF1A1_0001,
        );
        lo + (h % span) as i32
    };

    // 4. Dribbling_rolled (+0x1E74) & FirstTouch_rolled (+0x1E78): floor from snapshot orig so hot-downgrade
    //    drops cleanly (e.g. Overload 30 -> Steady 6) while never weakening naturally strong players.
    let drib_floor = resolved
        .spec
        .drib_rolled_floor
        .clamp(0, MAX_SAFE_HERO_DRIB_FLOOR);
    let ft_floor = resolved
        .spec
        .ft_rolled_floor
        .clamp(0, MAX_SAFE_HERO_FT_FLOOR);
    let new_drib_rolled = snapshot.orig_drib_rolled.max(drib_floor);
    let new_ft_rolled = snapshot.orig_ft_rolled.max(ft_floor);

    // 5. Minimal-perturbation on-ball +0..+2 Mod-3 salt lock (immediate restore when off-ball!)
    let p_lock = resolved.spec.salt_lock_probability(zone_active);
    let (new_salt, salt_locked_this_tick) = if on_ball && p_lock > 0.0 {
        let h_salt = splitmix64(
            ((match_seed as u64) << 32)
                ^ (((match_tick as u32) as u64) << 16)
                ^ (resolved.uid as u64)
                ^ 0x5A17_0001,
        );
        let u = ((h_salt >> 11) as f64) * (1.0 / ((1u64 << 53) as f64));
        if u < p_lock {
            let rem = ((match_tick as i64) + (snapshot.orig_salt as i64)).rem_euclid(3);
            let delta = ((3 - rem) % 3) as i32; // strictly 0, 1, or 2
            let target = snapshot.orig_salt.saturating_add(delta);
            snapshot.salt_modified = target != snapshot.orig_salt;
            (target, true)
        } else {
            snapshot.salt_modified = false;
            (snapshot.orig_salt, false)
        }
    } else {
        snapshot.salt_modified = false;
        (snapshot.orig_salt, false)
    };

    let any_field_changed = new_raw_flair != cur_raw_flair
        || new_ppm != cur_ppm
        || new_flair_rolled != cur_flair_rolled
        || new_drib_rolled != cur_drib_rolled
        || new_ft_rolled != cur_ft_rolled
        || new_salt != cur_salt;

    Some(HeroUpdatePlan {
        new_raw_flair,
        new_ppm,
        new_flair_rolled,
        new_drib_rolled,
        new_ft_rolled,
        new_salt,
        zone_active,
        salt_locked_this_tick,
        any_field_changed,
    })
}

#[inline]
fn ptr_plausible(p: *const u8) -> bool {
    !p.is_null() && (p as usize) >= 0x10000
}

#[inline]
fn range_readable(addr: usize, len: usize) -> bool {
    #[cfg(windows)]
    {
        win32::is_range_readable(addr, len)
    }
    #[cfg(not(windows))]
    {
        addr >= 0x10000 && len > 0
    }
}

#[inline]
fn range_writable(addr: usize, len: usize) -> bool {
    #[cfg(windows)]
    {
        win32::is_range_writable(addr, len)
    }
    #[cfg(not(windows))]
    {
        addr >= 0x10000 && len > 0
    }
}

unsafe fn restore_player_from_snapshot(player_ptr: *mut u8, snap: HeroSnapshot) -> bool {
    let p_addr = player_ptr as usize;
    if !range_writable(p_addr + MP_FLAIR_SIGNED_OFFSET, 1)
        || !range_writable(p_addr + MP_PPM_OFFSET, 8)
        || !range_readable(p_addr + MP_LAST_REFRESH_TICK_OFFSET, 4)
        || !range_writable(p_addr + MP_FLAIR_ROLLED_OFFSET, 4)
        || !range_writable(p_addr + MP_DRIB_ROLLED_OFFSET, 8)
        || !range_writable(p_addr + MP_SALT_OFFSET, 4)
    {
        return false;
    }
    let cur_last_refresh_tick = unsafe {
        std::ptr::read_unaligned(player_ptr.add(MP_LAST_REFRESH_TICK_OFFSET) as *const i32)
    };
    unsafe {
        *(player_ptr.add(MP_FLAIR_SIGNED_OFFSET) as *mut i8) = snap.orig_raw_flair;
        std::ptr::write_unaligned(player_ptr.add(MP_PPM_OFFSET) as *mut u64, snap.orig_ppm);
        // Only restore Tier-3 rolled caches and salt if vanilla 0x18003dd80 has not rotated
        // to a newer 480-tick refresh cycle; otherwise preserve the fresh vanilla values.
        // Inside a pending-refresh window (-5000) the caches still hold the Hero values, so the
        // last real capture is written back. Every value written here was read from this
        // player's own fields earlier; +0x237C itself is never written.
        if cur_last_refresh_tick == snap.last_refresh_tick
            || cur_last_refresh_tick == MP_REFRESH_PENDING_TICK
        {
            std::ptr::write_unaligned(
                player_ptr.add(MP_FLAIR_ROLLED_OFFSET) as *mut i32,
                snap.orig_flair_rolled,
            );
            std::ptr::write_unaligned(
                player_ptr.add(MP_DRIB_ROLLED_OFFSET) as *mut i32,
                snap.orig_drib_rolled,
            );
            std::ptr::write_unaligned(
                player_ptr.add(MP_FT_ROLLED_OFFSET) as *mut i32,
                snap.orig_ft_rolled,
            );
            if snap.salt_modified {
                std::ptr::write_unaligned(
                    player_ptr.add(MP_SALT_OFFSET) as *mut i32,
                    snap.orig_salt,
                );
            }
        }
    }
    HERO_RESTORES.fetch_add(1, Ordering::Relaxed);
    true
}

/// Restores all snapshotted heroes inside `match_ptr` (called when `DISABLED` latches,
/// match finishes, or `hero_mode` switches to `off`).
///
/// # Safety
/// Every memory access is validated with `VirtualQuery` (`range_readable` / `range_writable`).
pub unsafe fn restore_match_if_needed(match_ptr: *mut u8, custom_logger: Option<&Logger>) -> usize {
    if !has_active_snapshots() || !ptr_plausible(match_ptr) {
        return 0;
    }
    let off_cfg = HeroConfig::default();
    let mut restored = 0usize;
    let _ = unsafe {
        apply_hero_mode_to_match_inner(
            match_ptr,
            &off_cfg,
            PlanBSource::B2Pressing,
            true,
            &mut restored,
            custom_logger,
        )
    };
    restored
}

/// Executes Hero Mode (`observe` / `on`) and/or snapshot restoration on one `MATCH*`.
///
/// Returns the list of `MATCH_PLAYER*` addresses actively handled by Hero Mode (`HeroMode::On`)
/// so Plan B Star Tiers (`flair_boost.rs`) skip those players and never overwrite or fight Hero Mode.
/// In `HeroMode::Observe` or `HeroMode::Off`, returns an empty `Vec` so Star Tiers run normally!
///
/// # Safety
/// Every pointer and field read/write is guarded by `VirtualQuery` (`range_readable` / `range_writable`).
pub unsafe fn apply_hero_mode_to_match(
    match_ptr: *mut u8,
    hero_cfg: &HeroConfig,
    source: PlanBSource,
    custom_logger: Option<&Logger>,
) -> Vec<usize> {
    // A run can leave tick or log entries without a snapshot (Observe, duplicate UIDs,
    // an excluded goalkeeper or a failed writable-range check). With no snapshots anywhere,
    // clearing the list or switching off leaves those entries until a later store visit or
    // size-based pruning.
    if !hero_cfg.is_runtime_active() && !has_active_snapshots() {
        return Vec::new();
    }
    let mut _restored = 0usize;
    unsafe {
        apply_hero_mode_to_match_inner(
            match_ptr,
            hero_cfg,
            source,
            false,
            &mut _restored,
            custom_logger,
        )
    }
}

struct ScannedPlayer {
    team_idx: usize,
    player_ptr: *mut u8,
    uid: u32,
    status: u8,
}

unsafe fn apply_hero_mode_to_match_inner(
    match_ptr: *mut u8,
    hero_cfg: &HeroConfig,
    source: PlanBSource,
    force_restore_only: bool,
    restored_out: &mut usize,
    custom_logger: Option<&Logger>,
) -> Vec<usize> {
    if !ptr_plausible(match_ptr) {
        return Vec::new();
    }
    let base = match_ptr as usize;
    if !range_readable(base + MATCH_SEED_OFFSET, 4)
        || !range_readable(base + MATCH_HOME_TEAM_OFFSET, 16)
        || !range_readable(base + MATCH_CLOCK_OFFSET, 4)
        || !range_readable(base + MATCH_TICK_OFFSET, 4)
        || !range_readable(base + MATCH_FINISHED_OFFSET, 1)
    {
        return Vec::new();
    }

    let match_seed =
        unsafe { std::ptr::read_unaligned(match_ptr.add(MATCH_SEED_OFFSET) as *const u32) };
    if match_seed == SHADOW_SIM_MATCH_SEED {
        // Shadow-simulator clone: no snapshot, no write; drop (never restore) anything left
        // for this key, because the clone's player pointers may already belong to others.
        // This branch returns before any store entry (snapshot, tick counter, log entry, stamp)
        // is created, so only a snapshot left under this key by an earlier run can be bound to
        // it; dropping the key drops that snapshot together with anything else left with it.
        // With no snapshot anywhere there is nothing to drop and the lock is skipped.
        if has_active_snapshots() {
            store()
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .drop_match_unrestored((base, match_seed));
        }
        return Vec::new();
    }
    let match_clock =
        unsafe { std::ptr::read_unaligned(match_ptr.add(MATCH_CLOCK_OFFSET) as *const i32) };
    let match_tick =
        unsafe { std::ptr::read_unaligned(match_ptr.add(MATCH_TICK_OFFSET) as *const i32) };
    let finished = (unsafe { *match_ptr.add(MATCH_FINISHED_OFFSET) } & MATCH_FINISHED_MASK) != 0;
    // Restore-only (forced, finished, or `hero_mode off`): restore the players seen this visit,
    // then forget the whole match key. With `on` / `observe` and an emptied list the visit is not
    // restore-only: removed heroes are restored when seen, and snapshots of players not seen
    // this visit stay until their player is seen again.
    let restore_only = force_restore_only || finished || hero_cfg.mode == HeroMode::Off;
    let runtime_active = hero_cfg.is_runtime_active();

    let match_key: MatchKey = (base, match_seed);
    let mut guard = store().lock().unwrap_or_else(|e| e.into_inner());
    let owns_snapshots = guard.match_owns_snapshots(match_key);
    // No configured hero and nothing to restore here. Clear any bookkeeping left by an
    // earlier visit without scanning player slots.
    if !runtime_active && !owns_snapshots {
        guard.drop_bookkeeping(match_key);
        return Vec::new();
    }
    #[cfg(test)]
    VISIT_PROBE.with(|p| {
        p.set(VisitProbe {
            scans: p.get().scans + 1,
            ..p.get()
        })
    });

    let team_ptrs = [
        unsafe {
            std::ptr::read_unaligned(match_ptr.add(MATCH_HOME_TEAM_OFFSET) as *const usize)
                as *mut u8
        },
        unsafe {
            std::ptr::read_unaligned(match_ptr.add(MATCH_AWAY_TEAM_OFFSET) as *const usize)
                as *mut u8
        },
    ];

    let mut team_goals = [0i8; 2];
    let mut scanned = Vec::<ScannedPlayer>::with_capacity(52);

    for (team_idx, team_ptr) in team_ptrs.into_iter().enumerate() {
        if !ptr_plausible(team_ptr) {
            continue;
        }
        let tbase = team_ptr as usize;
        if !range_readable(tbase + TEAM_GOALS_OFFSET, 1)
            || !range_readable(tbase + TEAM_COUNT_OFFSET, 1)
        {
            continue;
        }
        team_goals[team_idx] = unsafe { *(team_ptr.add(TEAM_GOALS_OFFSET) as *const i8) };
        let raw_count = unsafe { *(team_ptr.add(TEAM_COUNT_OFFSET) as *const i8) };
        let count = (raw_count.clamp(0, TEAM_MAX_SLOTS as i8)) as usize;
        if count == 0
            || !range_readable(
                tbase + TEAM_PLAYERS_OFFSET,
                count * std::mem::size_of::<usize>(),
            )
        {
            continue;
        }

        for slot_idx in 0..count {
            let p_addr = unsafe {
                std::ptr::read_unaligned(
                    team_ptr.add(TEAM_PLAYERS_OFFSET + slot_idx * std::mem::size_of::<usize>())
                        as *const usize,
                )
            };
            let player_ptr = p_addr as *mut u8;
            if !ptr_plausible(player_ptr) {
                continue;
            }
            if !range_readable(p_addr + MP_UID_OFFSET, 4)
                || !range_readable(p_addr + MP_STATUS_OFFSET, 1)
            {
                continue;
            }
            let uid =
                unsafe { std::ptr::read_unaligned(player_ptr.add(MP_UID_OFFSET) as *const u32) };
            // Skip sentinel UIDs cleanly without disabling Hero Mode
            if uid == 0 || uid == u32::MAX {
                continue;
            }
            let status = unsafe { *player_ptr.add(MP_STATUS_OFFSET) };
            scanned.push(ScannedPlayer {
                team_idx,
                player_ptr,
                uid,
                status,
            });
        }
    }

    // Count active occurrences of configured Hero UIDs to isolate duplicate-UID conflicts per scan.
    let mut active_hero_uid_counts = BTreeMap::<u32, usize>::new();
    if !restore_only && hero_cfg.mode.is_active() {
        for sp in &scanned {
            if matches!(sp.status, 1 | 4 | 7) && hero_cfg.find_player(sp.uid).is_some() {
                *active_hero_uid_counts.entry(sp.uid).or_insert(0) += 1;
            }
        }
    }

    guard.visit_counter += 1;
    let visit_stamp = guard.visit_counter;
    let is_new_tick = guard.last_counted_tick.get(&match_key).copied() != Some(match_tick);
    // Only a configured hero in play uses the tick counter to pace counters and logs.
    if is_new_tick && !active_hero_uid_counts.is_empty() {
        guard.last_counted_tick.insert(match_key, match_tick);
    }
    #[cfg(test)]
    {
        let counted = guard.last_counted_tick.get(&match_key).map(|&t| (match_key, t));
        VISIT_PROBE.with(|p| {
            p.set(VisitProbe {
                tick_counter_after_count: counted,
                ..p.get()
            })
        });
    }

    let mut handled_heroes = Vec::<usize>::new();

    for sp in &scanned {
        let snap_key: PlayerSnapshotKey = (base, match_seed, sp.player_ptr as usize);
        let uid_key: UidLogKey = (base, match_seed, sp.uid);
        // A snapshot left at this pointer by another UID is not this player's baseline: drop it
        // before any check below can skip the player.
        guard.drop_snapshot_of_other_uid(snap_key, sp.uid);
        let is_active = matches!(sp.status, 1 | 4 | 7);
        let resolved_opt = if restore_only {
            None
        } else {
            hero_cfg.resolve_player(sp.uid)
        };

        // Check per-scan duplicate active UID conflict (skip BOTH instances; other UIDs keep running!)
        let is_dup_conflict = resolved_opt.is_some()
            && is_active
            && active_hero_uid_counts.get(&sp.uid).copied().unwrap_or(0) > 1;
        if is_dup_conflict {
            if guard.warned_duplicates.insert(uid_key) {
                let msg = format!(
                    "Hero Mode skipped duplicate active UID {} in match (other hero UIDs unaffected)",
                    sp.uid
                );
                emit_warn(custom_logger, &msg);
            }
            if is_new_tick {
                HERO_DUP_SKIPS.fetch_add(1, Ordering::Relaxed);
            }
        }

        // Restore if: restore_only, not active (bench/subbed-off), removed from config, observe mode, or dup conflict
        let should_apply_on =
            !restore_only && hero_cfg.mode == HeroMode::On && is_active && resolved_opt.is_some() && !is_dup_conflict;

        if !should_apply_on {
            if let Some(snap) = guard.snapshots.remove(&snap_key) {
                if unsafe { restore_player_from_snapshot(sp.player_ptr, snap) } {
                    *restored_out += 1;
                }
            }
        }

        // Handle Observe mode telemetry (strictly read-only; returns empty handled_heroes so Star Tiers still run!)
        if !restore_only
            && hero_cfg.mode == HeroMode::Observe
            && is_active
            && !is_dup_conflict
            && let Some(resolved) = resolved_opt
        {
            if is_new_tick {
                HERO_OBSERVE_HITS.fetch_add(1, Ordering::Relaxed);
            }
            if guard.logged_observe.insert(uid_key) {
                let p_addr = sp.player_ptr as usize;
                let ca = if range_readable(p_addr + MP_CA_OFFSET, 2) {
                    unsafe {
                        std::ptr::read_unaligned(sp.player_ptr.add(MP_CA_OFFSET) as *const u16)
                    }
                } else {
                    0
                };
                let on_ball = if range_readable(p_addr + MP_BALL_CARRIER_OFFSET, std::mem::size_of::<usize>()) {
                    unsafe {
                        std::ptr::read_unaligned(
                            sp.player_ptr.add(MP_BALL_CARRIER_OFFSET) as *const usize,
                        ) == p_addr
                    }
                } else {
                    false
                };
                let msg = format!(
                    "Hero Observe [{}] matched UID {} (preset={}, CA={}, status={}, on_ball={}, tick={}) — dry-run, 0 bytes written",
                    source.as_str(),
                    sp.uid,
                    resolved.preset.as_str(),
                    ca,
                    sp.status,
                    on_ball,
                    match_tick
                );
                emit_info(custom_logger, &msg);
            }
            continue;
        }

        if !should_apply_on {
            continue;
        }

        let resolved = resolved_opt.unwrap();
        let p_addr = sp.player_ptr as usize;
        if !range_readable(p_addr + MP_GK_POS_OFFSET, MP_POS_BLOCK_LEN)
            || !range_readable(p_addr + MP_FLAIR_SIGNED_OFFSET, 1)
            || !range_readable(p_addr + MP_PPM_OFFSET, 8)
            || !range_readable(p_addr + MP_FLAIR_ROLLED_OFFSET, 4)
            || !range_readable(p_addr + MP_DRIB_ROLLED_OFFSET, 8)
            || !range_readable(p_addr + MP_SALT_OFFSET, 4)
            || !range_readable(p_addr + MP_BALL_CARRIER_OFFSET, std::mem::size_of::<usize>())
            || !range_readable(p_addr + MP_CROWD_PRESSURE_OFFSET, 4)
            || !range_readable(p_addr + MP_LAST_REFRESH_TICK_OFFSET, 4)
            || !range_readable(p_addr + MP_OPPS_RADIUS_OFFSET, 1)
            || !range_writable(p_addr + MP_FLAIR_SIGNED_OFFSET, 1)
            || !range_writable(p_addr + MP_PPM_OFFSET, 8)
            || !range_writable(p_addr + MP_FLAIR_ROLLED_OFFSET, 4)
            || !range_writable(p_addr + MP_DRIB_ROLLED_OFFSET, 8)
            || !range_writable(p_addr + MP_SALT_OFFSET, 4)
        {
            continue;
        }

        let mut pos_block = [0u8; MP_POS_BLOCK_LEN];
        unsafe {
            std::ptr::copy_nonoverlapping(
                sp.player_ptr.add(MP_GK_POS_OFFSET),
                pos_block.as_mut_ptr(),
                MP_POS_BLOCK_LEN,
            );
        }
        let is_gk = pos_block[0] >= 15;
        if is_gk && !resolved.allow_gk {
            if let Some(snap) = guard.snapshots.remove(&snap_key) {
                if unsafe { restore_player_from_snapshot(sp.player_ptr, snap) } {
                    *restored_out += 1;
                }
            }
            continue;
        }

        // Valid Hero in HeroMode::On takes precedence over Plan B Star Tiers even if 0 bytes change this tick!
        handled_heroes.push(p_addr);

        let cur_raw_flair = unsafe { *(sp.player_ptr.add(MP_FLAIR_SIGNED_OFFSET) as *const i8) };
        let cur_ppm =
            unsafe { std::ptr::read_unaligned(sp.player_ptr.add(MP_PPM_OFFSET) as *const u64) };
        let cur_flair_rolled = unsafe {
            std::ptr::read_unaligned(sp.player_ptr.add(MP_FLAIR_ROLLED_OFFSET) as *const i32)
        };
        let cur_drib_rolled = unsafe {
            std::ptr::read_unaligned(sp.player_ptr.add(MP_DRIB_ROLLED_OFFSET) as *const i32)
        };
        let cur_ft_rolled = unsafe {
            std::ptr::read_unaligned(sp.player_ptr.add(MP_FT_ROLLED_OFFSET) as *const i32)
        };
        let cur_salt =
            unsafe { std::ptr::read_unaligned(sp.player_ptr.add(MP_SALT_OFFSET) as *const i32) };
        let carrier_ptr = unsafe {
            std::ptr::read_unaligned(sp.player_ptr.add(MP_BALL_CARRIER_OFFSET) as *const usize)
        };
        let on_ball = carrier_ptr == p_addr;
        let crowd_pressure = if on_ball {
            unsafe {
                std::ptr::read_unaligned(sp.player_ptr.add(MP_CROWD_PRESSURE_OFFSET) as *const i32)
            }
        } else {
            0
        };
        let opps_within_radius = if on_ball {
            unsafe { *sp.player_ptr.add(MP_OPPS_RADIUS_OFFSET) }
        } else {
            0
        };
        let last_refresh_tick = unsafe {
            std::ptr::read_unaligned(sp.player_ptr.add(MP_LAST_REFRESH_TICK_OFFSET) as *const i32)
        };

        let snapshot = guard.snapshots.entry(snap_key).or_insert(HeroSnapshot {
            uid: sp.uid,
            orig_raw_flair: cur_raw_flair,
            orig_ppm: cur_ppm,
            orig_flair_rolled: cur_flair_rolled,
            orig_drib_rolled: cur_drib_rolled,
            orig_ft_rolled: cur_ft_rolled,
            orig_salt: cur_salt,
            last_refresh_tick,
            salt_modified: false,
        });

        let my_goals = team_goals[sp.team_idx];
        let opp_goals = team_goals[1 - sp.team_idx];

        if let Some(plan) = compute_hero_update(
            resolved,
            is_gk,
            is_natural_attacker(&pos_block),
            cur_raw_flair,
            cur_ppm,
            cur_flair_rolled,
            cur_drib_rolled,
            cur_ft_rolled,
            cur_salt,
            snapshot,
            match_seed,
            match_tick,
            last_refresh_tick,
            match_clock,
            my_goals,
            opp_goals,
            on_ball,
            crowd_pressure,
            opps_within_radius,
        ) {
            if plan.new_raw_flair != cur_raw_flair {
                unsafe {
                    *(sp.player_ptr.add(MP_FLAIR_SIGNED_OFFSET) as *mut i8) = plan.new_raw_flair;
                }
            }
            if plan.new_ppm != cur_ppm {
                unsafe {
                    std::ptr::write_unaligned(
                        sp.player_ptr.add(MP_PPM_OFFSET) as *mut u64,
                        plan.new_ppm,
                    );
                }
            }
            if plan.new_flair_rolled != cur_flair_rolled {
                unsafe {
                    std::ptr::write_unaligned(
                        sp.player_ptr.add(MP_FLAIR_ROLLED_OFFSET) as *mut i32,
                        plan.new_flair_rolled,
                    );
                }
            }
            if plan.new_drib_rolled != cur_drib_rolled {
                unsafe {
                    std::ptr::write_unaligned(
                        sp.player_ptr.add(MP_DRIB_ROLLED_OFFSET) as *mut i32,
                        plan.new_drib_rolled,
                    );
                }
            }
            if plan.new_ft_rolled != cur_ft_rolled {
                unsafe {
                    std::ptr::write_unaligned(
                        sp.player_ptr.add(MP_FT_ROLLED_OFFSET) as *mut i32,
                        plan.new_ft_rolled,
                    );
                }
            }
            if plan.new_salt != cur_salt {
                unsafe {
                    std::ptr::write_unaligned(
                        sp.player_ptr.add(MP_SALT_OFFSET) as *mut i32,
                        plan.new_salt,
                    );
                }
            }

            if plan.any_field_changed && is_new_tick {
                let total = HERO_BOOSTS.fetch_add(1, Ordering::Relaxed) + 1;
                if plan.salt_locked_this_tick {
                    HERO_SALT_LOCKS.fetch_add(1, Ordering::Relaxed);
                }
                if total == 1 || total % 200 == 0 {
                    let msg = format!(
                        "Hero Mode [{}] UID {} ({}) rolled={} drib={} ft={} raw_flair={} zone={} on_ball={} salt_lock={} (total_hero_boosts={total})",
                        source.as_str(),
                        sp.uid,
                        resolved.preset.as_str(),
                        plan.new_flair_rolled,
                        plan.new_drib_rolled,
                        plan.new_ft_rolled,
                        plan.new_raw_flair,
                        plan.zone_active,
                        on_ball,
                        plan.salt_locked_this_tick
                    );
                    emit_info(custom_logger, &msg);
                }
            }
        }
    }

    guard.finish_visit(match_key, restore_only, runtime_active, visit_stamp);
    handled_heroes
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::flair_boost::{MP_CURRENT_REP_OFFSET, MP_EFF_FLAIR_OFFSET, MP_PA_OFFSET};
    use fm27_tuner_core::{
        HERO_PPM_PMBM, HERO_PPM_PMOO, HERO_PPM_PMPO, HERO_PPM_PMTT, HeroArchetype, HeroPlayerEntry,
        HeroPresetKind,
    };

    fn make_hero_player(
        uid: u32,
        status: u8,
        gk_pos: u8,
        lw_pos: u8,
        raw_flair: i8,
        ppm: u64,
        ca: u16,
        flair_rolled: i32,
        drib_rolled: i32,
        ft_rolled: i32,
        salt: i32,
    ) -> Vec<u8> {
        let mut p = vec![0u8; 0x2400];
        p[MP_UID_OFFSET..MP_UID_OFFSET + 4].copy_from_slice(&uid.to_le_bytes());
        p[MP_GK_POS_OFFSET] = gk_pos;
        p[MP_GK_POS_OFFSET + 9] = lw_pos; // LW slot
        p[MP_FLAIR_SIGNED_OFFSET] = raw_flair as u8;
        p[MP_PPM_OFFSET..MP_PPM_OFFSET + 8].copy_from_slice(&ppm.to_le_bytes());
        p[MP_PA_OFFSET..MP_PA_OFFSET + 2].copy_from_slice(&200u16.to_le_bytes());
        p[MP_CURRENT_REP_OFFSET..MP_CURRENT_REP_OFFSET + 2].copy_from_slice(&5000u16.to_le_bytes());
        p[MP_CA_OFFSET..MP_CA_OFFSET + 2].copy_from_slice(&ca.to_le_bytes());
        p[MP_FLAIR_ROLLED_OFFSET..MP_FLAIR_ROLLED_OFFSET + 4]
            .copy_from_slice(&flair_rolled.to_le_bytes());
        p[MP_DRIB_ROLLED_OFFSET..MP_DRIB_ROLLED_OFFSET + 4]
            .copy_from_slice(&drib_rolled.to_le_bytes());
        p[MP_FT_ROLLED_OFFSET..MP_FT_ROLLED_OFFSET + 4].copy_from_slice(&ft_rolled.to_le_bytes());
        p[MP_SALT_OFFSET..MP_SALT_OFFSET + 4].copy_from_slice(&salt.to_le_bytes());
        p[MP_EFF_FLAIR_OFFSET..MP_EFF_FLAIR_OFFSET + 4].copy_from_slice(&15i32.to_le_bytes());
        p[MP_LAST_REFRESH_TICK_OFFSET..MP_LAST_REFRESH_TICK_OFFSET + 4]
            .copy_from_slice(&480i32.to_le_bytes());
        p[MP_STATUS_OFFSET] = status;
        p
    }

    fn set_on_ball(p: &mut [u8], on_ball: bool) {
        let ptr_val = if on_ball { p.as_ptr() as usize } else { 0usize };
        p[MP_BALL_CARRIER_OFFSET..MP_BALL_CARRIER_OFFSET + std::mem::size_of::<usize>()]
            .copy_from_slice(&ptr_val.to_ne_bytes());
    }

    fn read_i32(buf: &[u8], off: usize) -> i32 {
        i32::from_le_bytes(buf[off..off + 4].try_into().unwrap())
    }

    fn read_u64(buf: &[u8], off: usize) -> u64 {
        u64::from_le_bytes(buf[off..off + 8].try_into().unwrap())
    }

    fn make_team_and_match(
        home_players: &mut [Vec<u8>],
        home_goals: i8,
        away_goals: i8,
        seed: u32,
        tick: i32,
        clock: i32,
    ) -> (Vec<u8>, Vec<u8>, Vec<u8>) {
        let mut home = vec![0u8; 0x800];
        let mut away = vec![0u8; 0x800];
        home[TEAM_GOALS_OFFSET] = home_goals as u8;
        away[TEAM_GOALS_OFFSET] = away_goals as u8;
        home[TEAM_COUNT_OFFSET] = home_players.len() as u8;
        for (i, p) in home_players.iter_mut().enumerate() {
            let ptr = p.as_mut_ptr() as usize;
            let off = TEAM_PLAYERS_OFFSET + i * std::mem::size_of::<usize>();
            home[off..off + std::mem::size_of::<usize>()].copy_from_slice(&ptr.to_ne_bytes());
        }
        let mut m = vec![0u8; 0x15600];
        m[MATCH_SEED_OFFSET..MATCH_SEED_OFFSET + 4].copy_from_slice(&seed.to_le_bytes());
        m[MATCH_CLOCK_OFFSET..MATCH_CLOCK_OFFSET + 4].copy_from_slice(&clock.to_le_bytes());
        m[MATCH_TICK_OFFSET..MATCH_TICK_OFFSET + 4].copy_from_slice(&tick.to_le_bytes());
        let hp = home.as_mut_ptr() as usize;
        let ap = away.as_mut_ptr() as usize;
        m[MATCH_HOME_TEAM_OFFSET..MATCH_HOME_TEAM_OFFSET + std::mem::size_of::<usize>()]
            .copy_from_slice(&hp.to_ne_bytes());
        m[MATCH_AWAY_TEAM_OFFSET..MATCH_AWAY_TEAM_OFFSET + std::mem::size_of::<usize>()]
            .copy_from_slice(&ap.to_ne_bytes());
        (home, away, m)
    }

    #[test]
    fn low_ca_hero_lifts_above_t3_locks_salt_only_on_ball_and_restores_cleanly() {
        // CA 70, Flair 20 (FM 4), Drib 3, FT 2, salt 10001
        let mut players = vec![
            make_hero_player(2000777001, 1, 1, 20, 20, HERO_PPM_PMOO, 70, 8, 3, 2, 10001),
            // Non-hero average player
            make_hero_player(2000777002, 1, 1, 20, 20, 0, 70, 8, 3, 2, 10002),
        ];
        set_on_ball(&mut players[0], true);
        let (_home, _away, mut m) = make_team_and_match(&mut players, 0, 1, 0xA1B2_C3D4, 0, 200);

        let mut cfg = HeroConfig {
            mode: HeroMode::On,
            ..HeroConfig::default()
        };
        let mut entry = HeroPlayerEntry::new(2000777001, HeroPresetKind::Overload);
        entry.archetype = HeroArchetype::Street;
        entry.carry = true;
        entry.rare_prob_override = Some(100); // p_lock = 1.0 deterministic lock test!
        cfg.players.push(entry);

        // 1. Tick 0 (verifies tick==0 is NOT eaten!), trailing 0-1 (Zone active!), on-ball:
        let handled = unsafe {
            apply_hero_mode_to_match(m.as_mut_ptr(), &cfg, PlanBSource::B2Pressing, None)
        };
        assert_eq!(handled, vec![players[0].as_ptr() as usize]);
        assert_eq!(players[0][MP_FLAIR_SIGNED_OFFSET] as i8, 98);
        let rolled = read_i32(&players[0], MP_FLAIR_ROLLED_OFFSET);
        assert!(
            (100..=105).contains(&rolled),
            "overload + trailing Zone must land in [100..=105], got {rolled}"
        );
        assert_eq!(read_i32(&players[0], MP_DRIB_ROLLED_OFFSET), 30);
        assert_eq!(read_i32(&players[0], MP_FT_ROLLED_OFFSET), 6);
        let salt_on_ball = read_i32(&players[0], MP_SALT_OFFSET);
        assert!((10001..=10003).contains(&salt_on_ball));
        assert_eq!((0 + salt_on_ball).rem_euclid(3), 0);
        // Preserves vanilla PMoo + adds Street (PMtt|PMBM|PMpo) + carry PMro (LW=20 >= 15)
        let ppm = read_u64(&players[0], MP_PPM_OFFSET);
        assert_eq!(
            ppm,
            HERO_PPM_PMOO | HERO_PPM_PMTT | HERO_PPM_PMBM | HERO_PPM_PMPO | HERO_PPM_PMRO
        );
        // Non-hero player untouched!
        assert_eq!(players[1][MP_FLAIR_SIGNED_OFFSET] as i8, 20);
        assert_eq!(read_i32(&players[1], MP_FLAIR_ROLLED_OFFSET), 8);

        // 2. Player loses possession -> salt immediately restored to exact 10001!
        set_on_ball(&mut players[0], false);
        m[MATCH_TICK_OFFSET..MATCH_TICK_OFFSET + 4].copy_from_slice(&1i32.to_le_bytes());
        let _ = unsafe {
            apply_hero_mode_to_match(m.as_mut_ptr(), &cfg, PlanBSource::B2Pressing, None)
        };
        assert_eq!(read_i32(&players[0], MP_SALT_OFFSET), 10001);

        // 3. Hot-downgrade to Steady ([64..=80], drib=6, ft=6, ppm=0) -> drib drops 30->6 & PPMs shrink to vanilla!
        cfg.players[0] = HeroPlayerEntry::new(2000777001, HeroPresetKind::Steady);
        m[MATCH_TICK_OFFSET..MATCH_TICK_OFFSET + 4].copy_from_slice(&2i32.to_le_bytes());
        let _ = unsafe {
            apply_hero_mode_to_match(m.as_mut_ptr(), &cfg, PlanBSource::B2Pressing, None)
        };
        let downgraded_rolled = read_i32(&players[0], MP_FLAIR_ROLLED_OFFSET);
        assert!(
            (64..=80).contains(&downgraded_rolled),
            "hot-downgrade must remap into [64..=80], got {downgraded_rolled}"
        );
        assert_eq!(read_i32(&players[0], MP_DRIB_ROLLED_OFFSET), 6);
        assert_eq!(read_i32(&players[0], MP_FT_ROLLED_OFFSET), 6);
        assert_eq!(read_u64(&players[0], MP_PPM_OFFSET), HERO_PPM_PMOO);

        // 4. Switch HeroMode::Off -> full restore of raw_flair (20), ppm (PMoo), Tier-3 rolled (8,3,2), salt (10001)!
        cfg.mode = HeroMode::Off;
        m[MATCH_TICK_OFFSET..MATCH_TICK_OFFSET + 4].copy_from_slice(&3i32.to_le_bytes());
        let handled_off = unsafe {
            apply_hero_mode_to_match(m.as_mut_ptr(), &cfg, PlanBSource::B2Pressing, None)
        };
        assert!(handled_off.is_empty());
        assert_eq!(players[0][MP_FLAIR_SIGNED_OFFSET] as i8, 20);
        assert_eq!(read_u64(&players[0], MP_PPM_OFFSET), HERO_PPM_PMOO);
        assert_eq!(read_i32(&players[0], MP_FLAIR_ROLLED_OFFSET), 8);
        assert_eq!(read_i32(&players[0], MP_DRIB_ROLLED_OFFSET), 3);
        assert_eq!(read_i32(&players[0], MP_FT_ROLLED_OFFSET), 2);
        assert_eq!(read_i32(&players[0], MP_SALT_OFFSET), 10001);
    }

    #[test]
    fn observe_mode_is_readonly_and_duplicate_uid_isolates_only_conflicting_uid() {
        let mut players = vec![
            make_hero_player(2000888001, 1, 1, 20, 30, 0, 80, 10, 4, 3, 500),
            make_hero_player(2000888001, 1, 1, 20, 30, 0, 80, 10, 4, 3, 501), // dup UID!
            make_hero_player(2000888002, 1, 1, 5, 30, 0, 80, 10, 4, 3, 502),  // distinct valid hero (CB: lw=5!)
        ];
        let (_home, _away, mut m) = make_team_and_match(&mut players, 0, 0, 0xCAFE_1111, 10, 1000);

        // Observe mode: zero mutations, empty handled list
        let mut cfg = HeroConfig {
            mode: HeroMode::Observe,
            ..HeroConfig::default()
        };
        cfg.players
            .push(HeroPlayerEntry::new(2000888001, HeroPresetKind::Showman));
        let mut p2 = HeroPlayerEntry::new(2000888002, HeroPresetKind::Showman);
        p2.carry = true; // non-attacker -> PMro must NOT be applied!
        cfg.players.push(p2);

        let handled_obs = unsafe {
            apply_hero_mode_to_match(m.as_mut_ptr(), &cfg, PlanBSource::B2Pressing, None)
        };
        assert!(handled_obs.is_empty());
        assert_eq!(read_i32(&players[2], MP_FLAIR_ROLLED_OFFSET), 10);

        // On mode: dup UID 2000888001 skipped on BOTH players, while UID 2000888002 succeeds!
        cfg.mode = HeroMode::On;
        m[MATCH_TICK_OFFSET..MATCH_TICK_OFFSET + 4].copy_from_slice(&11i32.to_le_bytes());
        let handled_on = unsafe {
            apply_hero_mode_to_match(m.as_mut_ptr(), &cfg, PlanBSource::B2Pressing, None)
        };
        assert_eq!(handled_on, vec![players[2].as_ptr() as usize]);
        assert_eq!(read_i32(&players[0], MP_FLAIR_ROLLED_OFFSET), 10);
        assert_eq!(read_i32(&players[1], MP_FLAIR_ROLLED_OFFSET), 10);
        let p2_rolled = read_i32(&players[2], MP_FLAIR_ROLLED_OFFSET);
        assert!((85..=100).contains(&p2_rolled));
        // CB (lw=5 < 15) must NOT receive PMro even with carry=1!
        assert_eq!(read_u64(&players[2], MP_PPM_OFFSET) & HERO_PPM_PMRO, 0);

        // Clean up snapshots at match finish
        m[MATCH_FINISHED_OFFSET] = MATCH_FINISHED_MASK;
        let _ = unsafe {
            apply_hero_mode_to_match(m.as_mut_ptr(), &cfg, PlanBSource::B2Pressing, None)
        };
        assert_eq!(players[2][MP_FLAIR_SIGNED_OFFSET] as i8, 30);
    }

    #[test]
    fn off_ball_crowd_pressure_never_triggers_zone_and_gk_requires_opt_in() {
        let mut snap = HeroSnapshot {
            uid: 9999,
            orig_raw_flair: 30,
            orig_ppm: 0,
            orig_flair_rolled: 10,
            orig_drib_rolled: 4,
            orig_ft_rolled: 4,
            orig_salt: 1234,
            last_refresh_tick: 480,
            salt_modified: false,
        };
        let mut cfg = HeroConfig {
            mode: HeroMode::On,
            ..HeroConfig::default()
        };
        cfg.players
            .push(HeroPlayerEntry::new(9999, HeroPresetKind::Overload));
        let resolved = cfg.resolve_player(9999).unwrap();

        // GK excluded by default
        assert!(compute_hero_update(
            resolved, true, false, 30, 0, 10, 4, 4, 1234, &mut snap, 1, 50, 480, 100, 0, 0, true,
            200, 3
        )
        .is_none());

        // Off-ball stale crowd=200 & opps=3 must NOT trigger Zone!
        let plan = compute_hero_update(
            resolved, false, true, 30, 0, 10, 4, 4, 1234, &mut snap, 1, 50, 480, 100, 0, 0, false,
            200, 3,
        )
        .unwrap();
        assert!(!plan.zone_active);
        assert_eq!(plan.new_salt, 1234);

        // On-ball crowd=137 triggers Zone cleanly!
        let plan_on = compute_hero_update(
            resolved, false, true, 30, 0, 10, 4, 4, 1234, &mut snap, 1, 50, 480, 100, 0, 0, true,
            137, 2,
        )
        .unwrap();
        assert!(plan_on.zone_active);
    }

    #[test]
    fn duplicate_uid_active_and_bench_snapshots_stay_isolated_per_player_ptr() {
        // Player A (active) and Player B (bench, status=0) share the same UID 2000999001!
        let mut players = vec![
            make_hero_player(2000999001, 1, 1, 20, 25, HERO_PPM_PMOO, 75, 12, 4, 3, 2001),
            make_hero_player(2000999001, 0, 1, 20, 55, HERO_PPM_PMBM, 120, 44, 19, 15, 3001),
        ];
        let (_home, _away, mut m) = make_team_and_match(&mut players, 0, 0, 0xDEAD_BEEF, 1, 100);

        let mut cfg = HeroConfig {
            mode: HeroMode::On,
            ..HeroConfig::default()
        };
        cfg.players
            .push(HeroPlayerEntry::new(2000999001, HeroPresetKind::Showman));

        // Tick 1: A is active -> boosted; B is bench -> untouched and MUST NOT pop A's snapshot!
        let handled = unsafe {
            apply_hero_mode_to_match(m.as_mut_ptr(), &cfg, PlanBSource::B2Pressing, None)
        };
        assert_eq!(handled, vec![players[0].as_ptr() as usize]);
        assert_eq!(players[0][MP_FLAIR_SIGNED_OFFSET] as i8, 98);
        assert_eq!(players[1][MP_FLAIR_SIGNED_OFFSET] as i8, 55);
        assert_eq!(read_u64(&players[1], MP_PPM_OFFSET), HERO_PPM_PMBM);

        // Tick 2: B comes on (status=1) -> duplicate active conflict! A must restore its OWN vanilla 25/PMoo,
        // and B must stay at its OWN vanilla 55/PMBM.
        players[1][MP_STATUS_OFFSET] = 1;
        m[MATCH_TICK_OFFSET..MATCH_TICK_OFFSET + 4].copy_from_slice(&2i32.to_le_bytes());
        let handled_dup = unsafe {
            apply_hero_mode_to_match(m.as_mut_ptr(), &cfg, PlanBSource::B2Pressing, None)
        };
        assert!(handled_dup.is_empty());
        assert_eq!(players[0][MP_FLAIR_SIGNED_OFFSET] as i8, 25);
        assert_eq!(read_u64(&players[0], MP_PPM_OFFSET), HERO_PPM_PMOO);
        assert_eq!(read_i32(&players[0], MP_FLAIR_ROLLED_OFFSET), 12);
        assert_eq!(read_i32(&players[0], MP_DRIB_ROLLED_OFFSET), 4);
        assert_eq!(players[1][MP_FLAIR_SIGNED_OFFSET] as i8, 55);
        assert_eq!(read_u64(&players[1], MP_PPM_OFFSET), HERO_PPM_PMBM);
        assert_eq!(read_i32(&players[1], MP_FLAIR_ROLLED_OFFSET), 44);
    }

    #[test]
    fn cross_refresh_restore_preserves_fresh_vanilla_salt_and_rolls_and_rare100_never_downgrades() {
        let mut players = vec![make_hero_player(
            2000999002,
            1,
            1,
            20,
            20,
            HERO_PPM_PMOO,
            70,
            70,
            5,
            3,
            10001,
        )];
        set_on_ball(&mut players[0], true);
        let (_home, _away, mut m) = make_team_and_match(&mut players, 0, 2, 0xA1B2_C3D4, 2, 200);

        let mut cfg = HeroConfig {
            mode: HeroMode::On,
            ..HeroConfig::default()
        };
        let mut entry = HeroPlayerEntry::new(2000999002, HeroPresetKind::Overload);
        entry.rare_prob_override = Some(100); // p_lock MUST stay 1.0 even under Zone!
        cfg.players.push(entry);

        // Tick 2 with trailing Zone active: must deterministically lock salt (p_lock = 1.0, never downgraded to 0.925!)
        let _ = unsafe {
            apply_hero_mode_to_match(m.as_mut_ptr(), &cfg, PlanBSource::B2Pressing, None)
        };
        let locked_salt = read_i32(&players[0], MP_SALT_OFFSET);
        assert_eq!((2 + locked_salt).rem_euclid(3), 0);

        // Hot-downgrade to Steady ([64..=80], drib=6, ft_override=4): orig_flair_rolled=70 restores exact 70,
        // and both drib (30->6) and ft (6->4) drop cleanly!
        let mut steady = HeroPlayerEntry::new(2000999002, HeroPresetKind::Steady);
        steady.ft_floor_override = Some(4);
        cfg.players[0] = steady;
        m[MATCH_TICK_OFFSET..MATCH_TICK_OFFSET + 4].copy_from_slice(&3i32.to_le_bytes());
        let _ = unsafe {
            apply_hero_mode_to_match(m.as_mut_ptr(), &cfg, PlanBSource::B2Pressing, None)
        };
        assert_eq!(read_i32(&players[0], MP_FLAIR_ROLLED_OFFSET), 70);
        assert_eq!(read_i32(&players[0], MP_DRIB_ROLLED_OFFSET), 6);
        assert_eq!(read_i32(&players[0], MP_FT_ROLLED_OFFSET), 4);

        // Re-boost with Overload and lock salt again
        cfg.players[0] = HeroPlayerEntry::new(2000999002, HeroPresetKind::Overload);
        cfg.players[0].rare_prob_override = Some(100);
        m[MATCH_TICK_OFFSET..MATCH_TICK_OFFSET + 4].copy_from_slice(&4i32.to_le_bytes());
        let _ = unsafe {
            apply_hero_mode_to_match(m.as_mut_ptr(), &cfg, PlanBSource::B2Pressing, None)
        };

        // Simulate vanilla 480-tick refresh (last_refresh_tick 480 -> 960) with brand-new salt & Tier-3 rolls,
        // immediately followed by HeroMode::Off restore: MUST restore raw_flair & ppm, MUST NOT clobber fresh 960 rolls/salt!
        players[0][MP_LAST_REFRESH_TICK_OFFSET..MP_LAST_REFRESH_TICK_OFFSET + 4]
            .copy_from_slice(&960i32.to_le_bytes());
        players[0][MP_FLAIR_ROLLED_OFFSET..MP_FLAIR_ROLLED_OFFSET + 4]
            .copy_from_slice(&33i32.to_le_bytes());
        players[0][MP_DRIB_ROLLED_OFFSET..MP_DRIB_ROLLED_OFFSET + 4]
            .copy_from_slice(&14i32.to_le_bytes());
        players[0][MP_FT_ROLLED_OFFSET..MP_FT_ROLLED_OFFSET + 4]
            .copy_from_slice(&11i32.to_le_bytes());
        players[0][MP_SALT_OFFSET..MP_SALT_OFFSET + 4].copy_from_slice(&55555i32.to_le_bytes());

        cfg.mode = HeroMode::Off;
        m[MATCH_TICK_OFFSET..MATCH_TICK_OFFSET + 4].copy_from_slice(&5i32.to_le_bytes());
        let _ = unsafe {
            apply_hero_mode_to_match(m.as_mut_ptr(), &cfg, PlanBSource::B2Pressing, None)
        };
        assert_eq!(players[0][MP_FLAIR_SIGNED_OFFSET] as i8, 20);
        assert_eq!(read_u64(&players[0], MP_PPM_OFFSET), HERO_PPM_PMOO);
        assert_eq!(read_i32(&players[0], MP_FLAIR_ROLLED_OFFSET), 33);
        assert_eq!(read_i32(&players[0], MP_DRIB_ROLLED_OFFSET), 14);
        assert_eq!(read_i32(&players[0], MP_FT_ROLLED_OFFSET), 11);
        assert_eq!(read_i32(&players[0], MP_SALT_OFFSET), 55555);
    }

    fn hero_on_cfg(uids: &[u32]) -> HeroConfig {
        let mut cfg = HeroConfig {
            mode: HeroMode::On,
            ..HeroConfig::default()
        };
        for &uid in uids {
            cfg.players
                .push(HeroPlayerEntry::new(uid, HeroPresetKind::Showman));
        }
        cfg
    }

    fn set_tick(m: &mut [u8], tick: i32) {
        m[MATCH_TICK_OFFSET..MATCH_TICK_OFFSET + 4].copy_from_slice(&tick.to_le_bytes());
    }

    fn match_has_snapshots(match_key: MatchKey) -> bool {
        let guard = store().lock().unwrap_or_else(|e| e.into_inner());
        guard
            .snapshots
            .keys()
            .any(|&(mp, seed, _)| (mp, seed) == match_key)
    }

    /// The global store's snapshot at `key`, if any.
    fn snapshot_at(key: PlayerSnapshotKey) -> Option<HeroSnapshot> {
        store()
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .snapshots
            .get(&key)
            .copied()
    }

    /// Snapshot key of the first player of a match built by `make_team_and_match`.
    fn first_player_key(m: &[u8], seed: u32, players: &[Vec<u8>]) -> PlayerSnapshotKey {
        (m.as_ptr() as usize, seed, players[0].as_ptr() as usize)
    }

    #[test]
    fn reused_player_buffer_with_non_hero_uid_is_never_written_from_stale_snapshot() {
        // Hero A sits at buffer P and gets a snapshot (orig raw_flair 40, PMoo).
        let mut players = vec![make_hero_player(
            2001000001,
            1,
            1,
            20,
            40,
            HERO_PPM_PMOO,
            80,
            10,
            4,
            3,
            700,
        )];
        let (_home, _away, mut m) = make_team_and_match(&mut players, 0, 0, 0x0B50_0001, 1, 100);
        let cfg = hero_on_cfg(&[2001000001]);
        let _ = unsafe {
            apply_hero_mode_to_match(m.as_mut_ptr(), &cfg, PlanBSource::B2Pressing, None)
        };
        assert_eq!(players[0][MP_FLAIR_SIGNED_OFFSET] as i8, 98);
        let p_key = first_player_key(&m, 0x0B50_0001, &players);
        assert_eq!(
            snapshot_at(p_key).map(|s| s.uid),
            Some(2001000001),
            "A's snapshot must exist at P before P is reused"
        );

        // The pool hands P to non-hero B (raw_flair 70, PMBM) without any restore in between.
        let reused = make_hero_player(2001000002, 1, 1, 20, 70, HERO_PPM_PMBM, 80, 10, 4, 3, 701);
        let p_before = players[0].as_ptr();
        players[0].copy_from_slice(&reused);
        assert_eq!(players[0].as_ptr(), p_before);

        set_tick(&mut m, 2);
        let _ = unsafe {
            apply_hero_mode_to_match(m.as_mut_ptr(), &cfg, PlanBSource::B2Pressing, None)
        };
        assert_eq!(players[0][MP_FLAIR_SIGNED_OFFSET] as i8, 70);
        assert_eq!(read_u64(&players[0], MP_PPM_OFFSET), HERO_PPM_PMBM);
        assert!(players[0] == reused, "B's buffer must stay byte-for-byte untouched");
        assert!(!match_has_snapshots((m.as_ptr() as usize, 0x0B50_0001)));
    }

    #[test]
    fn reused_player_buffer_with_other_hero_uid_captures_its_own_vanilla_baseline() {
        // Hero A (raw_flair 40, PMoo) is boosted at buffer P.
        let mut players = vec![make_hero_player(
            2001000011,
            1,
            1,
            20,
            40,
            HERO_PPM_PMOO,
            80,
            10,
            4,
            3,
            710,
        )];
        let (_home, _away, mut m) = make_team_and_match(&mut players, 0, 0, 0x0B50_0002, 1, 100);
        let mut cfg = hero_on_cfg(&[2001000011, 2001000012]);
        let _ = unsafe {
            apply_hero_mode_to_match(m.as_mut_ptr(), &cfg, PlanBSource::B2Pressing, None)
        };
        assert_eq!(players[0][MP_FLAIR_SIGNED_OFFSET] as i8, 98);

        // P is reused by hero C (raw_flair 70, PMBM, rolled 20/7/5 unlike A's 10/4/3); C is
        // boosted, then Hero Mode goes off.
        let reused = make_hero_player(2001000012, 1, 1, 20, 70, HERO_PPM_PMBM, 80, 20, 7, 5, 711);
        players[0].copy_from_slice(&reused);
        set_tick(&mut m, 2);
        let _ = unsafe {
            apply_hero_mode_to_match(m.as_mut_ptr(), &cfg, PlanBSource::B2Pressing, None)
        };
        assert_eq!(read_u64(&players[0], MP_PPM_OFFSET) & HERO_PPM_PMOO, 0);
        // C itself is lifted to the Showman floor from its own vanilla baseline.
        assert_eq!(players[0][MP_FLAIR_SIGNED_OFFSET] as i8, 98, "hero C must be boosted");
        let c_snap = snapshot_at(first_player_key(&m, 0x0B50_0002, &players))
            .expect("hero C must own the snapshot at P");
        assert_eq!(c_snap.uid, 2001000012);
        assert_eq!(c_snap.orig_raw_flair, 70);
        assert_eq!(c_snap.orig_ppm, HERO_PPM_PMBM);

        cfg.mode = HeroMode::Off;
        set_tick(&mut m, 3);
        let _ = unsafe {
            apply_hero_mode_to_match(m.as_mut_ptr(), &cfg, PlanBSource::B2Pressing, None)
        };
        assert_eq!(players[0][MP_FLAIR_SIGNED_OFFSET] as i8, 70);
        assert_eq!(read_u64(&players[0], MP_PPM_OFFSET), HERO_PPM_PMBM);
        assert!(players[0] == reused, "C's buffer must be restored byte-for-byte");
    }

    /// Restores `PAGE_READWRITE` on one page when dropped, so a failed assert cannot leave a
    /// read-only page inside a heap allocation.
    #[cfg(windows)]
    struct ReadOnlyPage(usize);

    #[cfg(windows)]
    impl ReadOnlyPage {
        fn protect(addr: usize) -> Self {
            let mut old = 0u32;
            let ok = unsafe {
                win32::VirtualProtect(addr as *mut _, 0x1000, win32::PAGE_READONLY, &mut old)
            };
            assert!(ok != 0, "VirtualProtect(PAGE_READONLY) failed");
            Self(addr)
        }
    }

    #[cfg(windows)]
    impl Drop for ReadOnlyPage {
        fn drop(&mut self) {
            let mut old = 0u32;
            let ok = unsafe {
                win32::VirtualProtect(self.0 as *mut _, 0x1000, win32::PAGE_READWRITE, &mut old)
            };
            assert!(ok != 0, "VirtualProtect(PAGE_READWRITE) failed");
        }
    }

    #[cfg(windows)]
    #[test]
    fn reused_player_buffer_with_other_hero_failing_apply_checks_drops_stale_snapshot() {
        const SEED: u32 = 0x0B50_000A;
        const LEN: usize = 0x2400;
        // P is page-aligned inside a larger buffer, so the page holding PPM can be made
        // read-only while UID (page 0) and status (page 2) stay readable.
        let mut backing = vec![0u8; LEN + 0x1000];
        let p = (backing.as_mut_ptr() as usize + 0xFFF) & !0xFFF;
        let player = unsafe { std::slice::from_raw_parts_mut(p as *mut u8, LEN) };

        // Hero A (raw_flair 40, PMoo) is boosted at P and owns the snapshot there.
        let a = make_hero_player(2001000071, 1, 1, 20, 40, HERO_PPM_PMOO, 80, 10, 4, 3, 780);
        player.copy_from_slice(&a);
        let mut placeholder = vec![a];
        let (mut home, _away, mut m) = make_team_and_match(&mut placeholder, 0, 0, SEED, 1, 100);
        home[TEAM_PLAYERS_OFFSET..TEAM_PLAYERS_OFFSET + std::mem::size_of::<usize>()]
            .copy_from_slice(&p.to_ne_bytes());
        let p_key: PlayerSnapshotKey = (m.as_ptr() as usize, SEED, p);
        let cfg = hero_on_cfg(&[2001000071, 2001000072]);
        let _ = unsafe {
            apply_hero_mode_to_match(m.as_mut_ptr(), &cfg, PlanBSource::B2Pressing, None)
        };
        let a_boosted = player[MP_FLAIR_SIGNED_OFFSET] as i8;
        let a_snap_uid = snapshot_at(p_key).map(|s| s.uid);

        // The pool hands P to active configured hero B, but B's PPM page is read-only, so the
        // apply checks skip B before any write.
        let reused = make_hero_player(2001000072, 1, 1, 20, 70, HERO_PPM_PMBM, 80, 20, 7, 5, 781);
        player.copy_from_slice(&reused);
        let (checks_fail, handled, snap_after, untouched) = {
            let _ro = ReadOnlyPage::protect(p + 0x1000);
            let checks_fail = range_readable(p + MP_UID_OFFSET, 4)
                && range_readable(p + MP_STATUS_OFFSET, 1)
                && !range_writable(p + MP_PPM_OFFSET, 8);
            set_tick(&mut m, 2);
            let handled = unsafe {
                apply_hero_mode_to_match(m.as_mut_ptr(), &cfg, PlanBSource::B2Pressing, None)
            };
            (checks_fail, handled, snapshot_at(p_key), player[..] == reused[..])
        };

        // Cleanup: the finished match drops whatever is left for this key.
        m[MATCH_FINISHED_OFFSET] = MATCH_FINISHED_MASK;
        set_tick(&mut m, 3);
        let _ = unsafe {
            apply_hero_mode_to_match(m.as_mut_ptr(), &cfg, PlanBSource::B2Pressing, None)
        };
        let leftover = snapshot_at(p_key);
        drop(backing);

        assert_eq!(a_boosted, 98, "hero A must be boosted at P");
        assert_eq!(a_snap_uid, Some(2001000071), "A's snapshot must exist at P before reuse");
        assert!(checks_fail, "UID and status readable, PPM not writable");
        assert!(handled.is_empty(), "B fails the apply checks, so it is not handled");
        assert!(untouched, "B's buffer must stay byte-for-byte untouched");
        assert_eq!(
            snap_after.map(|s| s.uid),
            None,
            "A's snapshot must be dropped as soon as P holds UID B"
        );
        assert_eq!(leftover, None);
    }

    #[test]
    fn reused_player_buffer_with_other_uid_goalkeeper_is_never_written_from_stale_snapshot() {
        // Outfield hero A (raw_flair 40, PMoo) is boosted at buffer P.
        let mut players = vec![make_hero_player(
            2001000051,
            1,
            1,
            20,
            40,
            HERO_PPM_PMOO,
            80,
            10,
            4,
            3,
            760,
        )];
        let (_home, _away, mut m) = make_team_and_match(&mut players, 0, 0, 0x0B50_0007, 1, 100);
        // G is a configured hero too, but a goalkeeper without the `gk` opt-in.
        let cfg = hero_on_cfg(&[2001000051, 2001000052]);
        assert!(!cfg.resolve_player(2001000052).unwrap().allow_gk);
        let _ = unsafe {
            apply_hero_mode_to_match(m.as_mut_ptr(), &cfg, PlanBSource::B2Pressing, None)
        };
        assert_eq!(players[0][MP_FLAIR_SIGNED_OFFSET] as i8, 98);
        let p_key = first_player_key(&m, 0x0B50_0007, &players);
        assert_eq!(snapshot_at(p_key).map(|s| s.uid), Some(2001000051));

        // The pool hands P to goalkeeper G (GK position 20, raw_flair 70, PMBM). G takes the
        // goalkeeper branch, which must not write A's baseline onto G.
        let reused = make_hero_player(2001000052, 1, 20, 1, 70, HERO_PPM_PMBM, 80, 10, 4, 3, 761);
        players[0].copy_from_slice(&reused);
        set_tick(&mut m, 2);
        let handled = unsafe {
            apply_hero_mode_to_match(m.as_mut_ptr(), &cfg, PlanBSource::B2Pressing, None)
        };
        assert!(handled.is_empty(), "a goalkeeper without opt-in is not handled");
        assert!(players[0] == reused, "G's buffer must stay byte-for-byte untouched");
        assert!(!match_has_snapshots((m.as_ptr() as usize, 0x0B50_0007)));
    }

    fn synthetic_snapshot(uid: u32, orig_raw_flair: i8) -> HeroSnapshot {
        HeroSnapshot {
            uid,
            orig_raw_flair,
            orig_ppm: 0,
            orig_flair_rolled: 1,
            orig_drib_rolled: 1,
            orig_ft_rolled: 1,
            orig_salt: 1,
            last_refresh_tick: 480,
            salt_modified: true,
        }
    }

    #[test]
    fn shadow_simulator_seed_never_writes_and_drops_its_snapshots_unrestored() {
        const SHADOW_SEED: u32 = 0x020f_933b;
        assert_eq!(SHADOW_SIM_MATCH_SEED, SHADOW_SEED);
        let mut players = vec![make_hero_player(
            2001000021,
            1,
            1,
            20,
            40,
            HERO_PPM_PMOO,
            80,
            10,
            4,
            3,
            720,
        )];
        let (_home, _away, mut m) = make_team_and_match(&mut players, 0, 0, SHADOW_SEED, 1, 100);
        let vanilla = players[0].clone();
        let match_key: MatchKey = (m.as_ptr() as usize, SHADOW_SEED);
        let mut cfg = hero_on_cfg(&[2001000021]);

        // 1. Mode on with a configured hero present: no write, no snapshot, not handled.
        let handled = unsafe {
            apply_hero_mode_to_match(m.as_mut_ptr(), &cfg, PlanBSource::B2Pressing, None)
        };
        assert!(handled.is_empty());
        assert!(players[0] == vanilla, "shadow-sim hero must stay untouched");
        assert!(!match_has_snapshots(match_key));

        // 2. A snapshot already bound to this shadow key (leaked by an earlier run) is dropped,
        //    never restored: mode on, mode off, and mode off with the finished bit. Mode on with
        //    the finished bit and `restore_match_if_needed` have their own tests below, so each
        //    path fails on its own. `drop_match_unrestored` itself is covered on a local store.
        let p_key: PlayerSnapshotKey = (match_key.0, match_key.1, players[0].as_ptr() as usize);
        for (step, (mode, finished)) in [
            (HeroMode::On, false),
            (HeroMode::Off, false),
            (HeroMode::Off, true),
        ]
        .into_iter()
        .enumerate()
        {
            plant_leaked_shadow_snapshot(p_key, 2001000021);
            cfg.mode = mode;
            m[MATCH_FINISHED_OFFSET] = if finished { MATCH_FINISHED_MASK } else { 0 };
            set_tick(&mut m, 2 + step as i32);
            let _ = unsafe {
                apply_hero_mode_to_match(m.as_mut_ptr(), &cfg, PlanBSource::B2Pressing, None)
            };
            assert!(players[0] == vanilla, "step {step}: leaked snapshot must not be written");
            assert!(
                shadow_key_is_clean(match_key),
                "step {step}: snapshot and stamp must be dropped"
            );
        }
    }

    /// Plants a snapshot (vanilla raw_flair 5) for `uid` at a shadow-simulator key, as if an
    /// earlier run leaked it. The key gets the newest possible stamp, so a parallel test's
    /// prune evicts it last and never before the visit under test (that would let the
    /// "dropped" check pass without a drop).
    fn plant_leaked_shadow_snapshot(p_key: PlayerSnapshotKey, uid: u32) {
        let mut guard = store().lock().unwrap_or_else(|e| e.into_inner());
        guard.snapshots.insert(p_key, synthetic_snapshot(uid, 5));
        guard.last_seen.insert((p_key.0, p_key.1), u64::MAX);
        guard.sync_flag();
    }

    /// The match key owns no snapshot and has no stamp in the global store.
    fn shadow_key_is_clean(match_key: MatchKey) -> bool {
        let guard = store().lock().unwrap_or_else(|e| e.into_inner());
        !guard.match_owns_snapshots(match_key) && !guard.last_seen.contains_key(&match_key)
    }

    #[test]
    fn shadow_simulator_seed_finished_with_mode_on_never_writes_and_drops_its_snapshots() {
        let mut players = vec![make_hero_player(
            2001000022,
            1,
            1,
            20,
            40,
            HERO_PPM_PMOO,
            80,
            10,
            4,
            3,
            721,
        )];
        let (_home, _away, mut m) =
            make_team_and_match(&mut players, 0, 0, SHADOW_SIM_MATCH_SEED, 2, 100);
        let vanilla = players[0].clone();
        let match_key: MatchKey = (m.as_ptr() as usize, SHADOW_SIM_MATCH_SEED);
        let cfg = hero_on_cfg(&[2001000022]);
        let p_key = first_player_key(&m, SHADOW_SIM_MATCH_SEED, &players);
        plant_leaked_shadow_snapshot(p_key, 2001000022);

        m[MATCH_FINISHED_OFFSET] = MATCH_FINISHED_MASK;
        let handled = unsafe {
            apply_hero_mode_to_match(m.as_mut_ptr(), &cfg, PlanBSource::B2Pressing, None)
        };
        assert!(handled.is_empty());
        assert!(players[0] == vanilla, "leaked snapshot must not be written");
        assert!(shadow_key_is_clean(match_key), "snapshot and stamp must be dropped");
    }

    #[test]
    fn shadow_simulator_seed_restore_match_if_needed_never_writes_and_drops_its_snapshots() {
        let mut players = vec![make_hero_player(
            2001000023,
            1,
            1,
            20,
            40,
            HERO_PPM_PMOO,
            80,
            10,
            4,
            3,
            722,
        )];
        let (_home, _away, mut m) =
            make_team_and_match(&mut players, 0, 0, SHADOW_SIM_MATCH_SEED, 2, 100);
        let vanilla = players[0].clone();
        let match_key: MatchKey = (m.as_ptr() as usize, SHADOW_SIM_MATCH_SEED);
        let p_key = first_player_key(&m, SHADOW_SIM_MATCH_SEED, &players);
        plant_leaked_shadow_snapshot(p_key, 2001000023);

        let restored = unsafe { restore_match_if_needed(m.as_mut_ptr(), None) };
        assert_eq!(restored, 0);
        assert!(players[0] == vanilla, "leaked snapshot must not be written");
        assert!(shadow_key_is_clean(match_key), "snapshot and stamp must be dropped");
    }

    /// Inserts `count` snapshots bound to `match_key` into a local store.
    fn fill_match(s: &mut HeroRuntimeStore, match_key: MatchKey, count: usize) {
        for i in 0..count {
            s.snapshots
                .insert((match_key.0, match_key.1, 0x20_0000 + i), synthetic_snapshot(1, 1));
        }
    }

    fn owned_match_keys(s: &HeroRuntimeStore) -> BTreeSet<MatchKey> {
        s.snapshots.keys().map(|&(mp, seed, _)| (mp, seed)).collect()
    }

    // The tests below use a local `HeroRuntimeStore`, not `HERO_STORE`, so parallel tests cannot
    // change their contents. A local store never publishes the process-wide flag
    // (`publishes_flag` is false), so it cannot make a parallel global-store test skip a visit.

    /// Six matches of 52 snapshots (312) over the cap of 256. The `BTreeMap` key order is
    /// k6 < k5 < ... < k1, the reverse of the stamp order, so a key-order tiebreak cannot pass.
    fn six_full_matches() -> (HeroRuntimeStore, [MatchKey; 6]) {
        let keys: [MatchKey; 6] = std::array::from_fn(|i| (0xA000 - 0x100 * i, 0x0C00_0000));
        let mut s = HeroRuntimeStore::default();
        for &k in &keys {
            fill_match(&mut s, k, 52);
        }
        assert_eq!(s.snapshots.len(), 312);
        (s, keys)
    }

    #[test]
    fn eviction_drops_least_recently_seen_and_keeps_restamped_match() {
        let (mut s, [k1, k2, k3, k4, k5, k6]) = six_full_matches();
        for (stamp, &k) in [k1, k2, k3, k4, k5, k6].iter().enumerate() {
            s.stamp_visit(k, stamp as u64 + 1);
        }
        s.stamp_visit(k1, 7); // k1 is seen again: now the most recent but k6 is current.

        s.prune_if_oversized(k6);

        assert!(s.snapshots.len() <= MAX_SNAPSHOTS, "len {}", s.snapshots.len());
        // 312 - 52 = 260 is still over the cap, so the two oldest go: k2 then k3.
        let expected: BTreeSet<MatchKey> = [k1, k4, k5, k6].into_iter().collect();
        assert_eq!(owned_match_keys(&s), expected);
        assert_eq!(s.snapshots.len(), 4 * 52);
        assert_eq!(s.last_seen.keys().copied().collect::<BTreeSet<_>>(), expected);
        assert_eq!(s.last_seen.get(&k1), Some(&7));
    }

    #[test]
    fn eviction_never_drops_current_match_even_when_its_stamp_is_oldest() {
        let (mut s, [k1, k2, k3, k4, k5, k6]) = six_full_matches();
        // The current match k6 was stamped first, so it is the least recently seen.
        for (stamp, &k) in [k6, k1, k2, k3, k4, k5].iter().enumerate() {
            s.stamp_visit(k, stamp as u64 + 1);
        }

        s.prune_if_oversized(k6);

        assert!(s.snapshots.len() <= MAX_SNAPSHOTS, "len {}", s.snapshots.len());
        let expected: BTreeSet<MatchKey> = [k3, k4, k5, k6].into_iter().collect();
        assert_eq!(owned_match_keys(&s), expected);
        assert_eq!(s.last_seen.keys().copied().collect::<BTreeSet<_>>(), expected);
    }

    #[test]
    fn drop_match_unrestored_forgets_only_that_match() {
        let target: MatchKey = (0xB000, SHADOW_SIM_MATCH_SEED);
        let other: MatchKey = (0xC000, 0x0C00_0001);
        let mut s = HeroRuntimeStore::default();
        for &(mp, seed) in &[target, other] {
            fill_match(&mut s, (mp, seed), 3);
            s.last_counted_tick.insert((mp, seed), 9);
            s.warned_duplicates.insert((mp, seed, 77));
            s.logged_observe.insert((mp, seed, 77));
            s.stamp_visit((mp, seed), 5);
        }

        s.drop_match_unrestored(target);

        let (tm, ts) = target;
        let (om, os) = other;
        assert!(!s.match_owns_snapshots(target));
        assert!(!s.last_counted_tick.contains_key(&target));
        assert!(!s.warned_duplicates.contains(&(tm, ts, 77)));
        assert!(!s.logged_observe.contains(&(tm, ts, 77)));
        assert!(!s.last_seen.contains_key(&target));
        assert_eq!(owned_match_keys(&s), [other].into_iter().collect());
        assert_eq!(s.snapshots.len(), 3);
        assert_eq!(s.last_counted_tick.get(&other), Some(&9));
        assert!(s.warned_duplicates.contains(&(om, os, 77)));
        assert!(s.logged_observe.contains(&(om, os, 77)));
        assert_eq!(s.last_seen.get(&other), Some(&5));
    }

    /// Injects `count` snapshots, one per synthetic match key, that no visit ever stamped.
    /// These match and player addresses are never dereferenced.
    fn inject_unseen_snapshots(seed: u32, count: usize) -> Vec<PlayerSnapshotKey> {
        let keys: Vec<PlayerSnapshotKey> = (0..count)
            .map(|i| (0xDEAD_0000_0000usize + i, seed, 0x10_0000usize + i))
            .collect();
        let mut guard = store().lock().unwrap_or_else(|e| e.into_inner());
        for &k in &keys {
            guard.snapshots.insert(k, synthetic_snapshot(1, 1));
        }
        guard.sync_flag();
        keys
    }

    fn remove_injected(keys: &[PlayerSnapshotKey]) {
        let mut guard = store().lock().unwrap_or_else(|e| e.into_inner());
        for k in keys {
            guard.snapshots.remove(k);
        }
        guard.sync_flag();
    }

    /// How many of `keys` the store still holds. Only eviction removes injected keys before
    /// `remove_injected`, so a count below `keys.len()` means eviction dropped some.
    fn count_present(guard: &HeroRuntimeStore, keys: &[PlayerSnapshotKey]) -> usize {
        keys.iter().filter(|k| guard.snapshots.contains_key(k)).count()
    }

    // Cap checks on the global store: after a visit's prune the whole store is at or under
    // `MAX_SNAPSHOTS`, so this test's own keys are too. Parallel tests can only add their own
    // keys or evict this test's keys afterwards, so "own keys <= MAX_SNAPSHOTS" still holds
    // when it is read, and a no-op eviction leaves every injected key in place.

    #[test]
    fn eviction_over_cap_keeps_recently_seen_live_match_baseline() {
        // Live match L: hero vanilla raw_flair 40 boosted to the Showman floor 98.
        let mut l_players = vec![make_hero_player(
            2001000031,
            1,
            1,
            20,
            40,
            HERO_PPM_PMOO,
            80,
            10,
            4,
            3,
            730,
        )];
        let (_lh, _la, mut l_m) = make_team_and_match(&mut l_players, 0, 0, 0x0B50_0004, 1, 100);
        let mut cfg = hero_on_cfg(&[2001000031]);
        let _ = unsafe {
            apply_hero_mode_to_match(l_m.as_mut_ptr(), &cfg, PlanBSource::B2Pressing, None)
        };
        assert_eq!(l_players[0][MP_FLAIR_SIGNED_OFFSET] as i8, 98);

        let l_key = first_player_key(&l_m, 0x0B50_0004, &l_players);

        // Never-stamped snapshots for other match keys (older than every visited match) push
        // the store over the cap by a margin: L plus these alone are cap + 9.
        let injected = inject_unseen_snapshots(0x0B5E_0004, MAX_SNAPSHOTS + 8);

        // A visit to another match X triggers the prune (X's player is not a hero).
        let mut x_players = vec![make_hero_player(2001000032, 1, 1, 20, 40, 0, 80, 10, 4, 3, 731)];
        let (_xh, _xa, mut x_m) = make_team_and_match(&mut x_players, 0, 0, 0x0B50_0005, 1, 100);
        let _ = unsafe {
            apply_hero_mode_to_match(x_m.as_mut_ptr(), &cfg, PlanBSource::B2Pressing, None)
        };
        let (injected_left, l_uid) = {
            let guard = store().lock().unwrap_or_else(|e| e.into_inner());
            (count_present(&guard, &injected), guard.snapshots.get(&l_key).map(|s| s.uid))
        };

        // L's next tick, then Hero Mode off: L's hero must return to its true vanilla 40.
        set_tick(&mut l_m, 2);
        let _ = unsafe {
            apply_hero_mode_to_match(l_m.as_mut_ptr(), &cfg, PlanBSource::B2Pressing, None)
        };
        cfg.mode = HeroMode::Off;
        set_tick(&mut l_m, 3);
        let _ = unsafe {
            apply_hero_mode_to_match(l_m.as_mut_ptr(), &cfg, PlanBSource::B2Pressing, None)
        };
        remove_injected(&injected);
        assert!(
            injected_left < injected.len(),
            "eviction must drop never-stamped keys ({injected_left} of {} left)",
            injected.len()
        );
        // Own keys after the prune are L plus the injected keys left.
        assert!(
            injected_left < MAX_SNAPSHOTS,
            "own keys after the prune: 1 + {injected_left} > cap"
        );
        assert_eq!(l_uid, Some(2001000031), "L's baseline must survive the prune");
        assert_eq!(l_players[0][MP_FLAIR_SIGNED_OFFSET] as i8, 40);
        assert_eq!(read_u64(&l_players[0], MP_PPM_OFFSET), HERO_PPM_PMOO);
    }

    #[test]
    fn eviction_idle_match_is_not_dead_while_other_matches_run_many_visits() {
        // Live match L is visited once and goes idle; stale keys (never stamped, so older
        // than every visited match) are injected after that visit.
        let mut l_players = vec![make_hero_player(
            2001000041,
            1,
            1,
            20,
            40,
            HERO_PPM_PMOO,
            80,
            10,
            4,
            3,
            740,
        )];
        let (_lh, _la, mut l_m) = make_team_and_match(&mut l_players, 0, 0, 0x0B50_0006, 1, 100);
        let cfg = hero_on_cfg(&[2001000041, 2001000042]);
        let _ = unsafe {
            apply_hero_mode_to_match(l_m.as_mut_ptr(), &cfg, PlanBSource::B2Pressing, None)
        };
        assert_eq!(l_players[0][MP_FLAIR_SIGNED_OFFSET] as i8, 98);
        let l_key = first_player_key(&l_m, 0x0B50_0006, &l_players);
        const INJECTED: usize = 250;
        let injected = inject_unseen_snapshots(0x0B5E_0006, INJECTED);

        // While L is idle, one new live match with a hero joins per round and every live one is
        // visited again, so each competitor is stamped after L and L ages by thousands of
        // visits. Each new hero snapshot pushes this test's own keys (L + 250 injected + one per
        // competitor, 351 at the end) over the cap again: 95 rounds overflow in isolation. L
        // survives only because the never-stamped keys are older and go first; the control
        // case `eviction_drops_idle_match_once_no_older_key_is_left` pins what happens once
        // they run out. Failures are collected so the store is cleaned before any assert.
        const ROUNDS: usize = 100;
        // (players, home team, away team, match, seed): the buffers must outlive every visit.
        type FakeMatch = (Vec<Vec<u8>>, Vec<u8>, Vec<u8>, Vec<u8>, u32);
        let mut others: Vec<FakeMatch> = Vec::with_capacity(ROUNDS);
        let mut failures = Vec::<String>::new();
        let mut injected_left = INJECTED;
        for round in 0..ROUNDS {
            let seed = 0x0B50_0100 + round as u32;
            let mut ps = vec![make_hero_player(
                2001000042,
                1,
                1,
                20,
                40,
                0,
                80,
                10,
                4,
                3,
                750 + round as i32,
            )];
            let (h, a, m) = make_team_and_match(&mut ps, 0, 0, seed, 1, 100);
            others.push((ps, h, a, m, seed));
            for (_ps, _h, _a, m, _seed) in others.iter_mut() {
                set_tick(m, 1 + round as i32);
                let _ = unsafe {
                    apply_hero_mode_to_match(m.as_mut_ptr(), &cfg, PlanBSource::B2Pressing, None)
                };
            }

            let guard = store().lock().unwrap_or_else(|e| e.into_inner());
            injected_left = count_present(&guard, &injected);
            let own_keys = 1 + injected_left + others.len();
            let l_alive = guard.snapshots.get(&l_key).map(|s| s.uid) == Some(2001000041);
            let others_alive = others
                .iter()
                .all(|(_, _, _, m, seed)| guard.match_owns_snapshots((m.as_ptr() as usize, *seed)));
            if own_keys > MAX_SNAPSHOTS || !l_alive || !others_alive {
                failures.push(format!(
                    "round {round}: own keys {own_keys}, L alive {l_alive}, \
                     competitors alive {others_alive}"
                ));
            }
        }

        // L wakes up and its match finishes: the hero must return to its true vanilla 40.
        set_tick(&mut l_m, 2);
        l_m[MATCH_FINISHED_OFFSET] = MATCH_FINISHED_MASK;
        let _ = unsafe {
            apply_hero_mode_to_match(l_m.as_mut_ptr(), &cfg, PlanBSource::B2Pressing, None)
        };
        for (_ps, _h, _a, m, _seed) in others.iter_mut() {
            m[MATCH_FINISHED_OFFSET] = MATCH_FINISHED_MASK;
            let _ = unsafe {
                apply_hero_mode_to_match(m.as_mut_ptr(), &cfg, PlanBSource::B2Pressing, None)
            };
        }
        remove_injected(&injected);
        assert!(failures.is_empty(), "{failures:#?}");
        // L and every competitor stayed, so all evicted own keys were never-stamped ones.
        assert!(
            INJECTED - injected_left >= 1 + INJECTED + ROUNDS - MAX_SNAPSHOTS,
            "only {} never-stamped keys evicted",
            INJECTED - injected_left
        );
        assert_eq!(l_players[0][MP_FLAIR_SIGNED_OFFSET] as i8, 40);
        assert_eq!(read_u64(&l_players[0], MP_PPM_OFFSET), HERO_PPM_PMOO);
    }

    // The hook's stamps are read under one lock and the over-cap step runs on a local copy of
    // A's and B's entries: overflowing the global store would also evict parallel tests' live
    // matches stamped before B, and their restore checks would fail.
    #[test]
    fn hook_visits_a_b_a_stamp_b_older_so_eviction_drops_b_before_a() {
        let mut x_players = vec![make_hero_player(
            2001000061,
            1,
            1,
            20,
            40,
            HERO_PPM_PMOO,
            80,
            10,
            4,
            3,
            770,
        )];
        let mut y_players = vec![make_hero_player(
            2001000062,
            1,
            1,
            20,
            40,
            HERO_PPM_PMOO,
            80,
            10,
            4,
            3,
            771,
        )];
        let (_xh, _xa, mut x_m) = make_team_and_match(&mut x_players, 0, 0, 0x0B50_0008, 1, 100);
        let (_yh, _ya, mut y_m) = make_team_and_match(&mut y_players, 0, 0, 0x0B50_0009, 1, 100);
        let x_key: MatchKey = (x_m.as_ptr() as usize, 0x0B50_0008);
        let y_key: MatchKey = (y_m.as_ptr() as usize, 0x0B50_0009);
        let x_pkey = first_player_key(&x_m, 0x0B50_0008, &x_players);
        let y_pkey = first_player_key(&y_m, 0x0B50_0009, &y_players);
        // A is the lower match key, so if both stamps were equal the key-order tiebreak would
        // evict A first and the eviction check fails on its own.
        let (a_m, a_key, a_pkey, b_m, b_key, b_pkey) = if x_key < y_key {
            (&mut x_m, x_key, x_pkey, &mut y_m, y_key, y_pkey)
        } else {
            (&mut y_m, y_key, y_pkey, &mut x_m, x_key, x_pkey)
        };
        let cfg = hero_on_cfg(&[2001000061, 2001000062]);
        let visit = |m: &mut Vec<u8>, tick: i32| {
            set_tick(m, tick);
            let _ = unsafe {
                apply_hero_mode_to_match(m.as_mut_ptr(), &cfg, PlanBSource::B2Pressing, None)
            };
        };
        let stamp_of = |k: MatchKey| {
            let guard = store().lock().unwrap_or_else(|e| e.into_inner());
            guard.last_seen.get(&k).copied()
        };

        visit(a_m, 1);
        let a_first = stamp_of(a_key);
        visit(b_m, 1);
        visit(a_m, 2);
        let (a_stamp, b_stamp, survivors) = {
            let guard = store().lock().unwrap_or_else(|e| e.into_inner());
            let a_stamp = guard.last_seen.get(&a_key).copied();
            let b_stamp = guard.last_seen.get(&b_key).copied();
            // Over-cap step: A and B with their hook stamps plus a newest kept match of
            // cap - 1 snapshots, so exactly one of A and B must go.
            let mut local = HeroRuntimeStore::default();
            for (pkey, mkey, stamp) in [(a_pkey, a_key, a_stamp), (b_pkey, b_key, b_stamp)] {
                if let (Some(snap), Some(stamp)) = (guard.snapshots.get(&pkey), stamp) {
                    local.snapshots.insert(pkey, *snap);
                    local.last_seen.insert(mkey, stamp);
                }
            }
            drop(guard);
            let keep: MatchKey = (0xF000, 0x0C00_0001);
            fill_match(&mut local, keep, MAX_SNAPSHOTS - 1);
            local.last_seen.insert(keep, u64::MAX);
            let before = owned_match_keys(&local);
            local.evict_least_recently_seen(keep);
            (a_stamp, b_stamp, (before, owned_match_keys(&local)))
        };

        // Cleanup: both matches finish and restore their heroes.
        for m in [a_m, b_m] {
            m[MATCH_FINISHED_OFFSET] = MATCH_FINISHED_MASK;
            visit(m, 3);
        }

        let (Some(a_first), Some(a_stamp), Some(b_stamp)) = (a_first, a_stamp, b_stamp) else {
            panic!("A and B must both be stamped: {a_first:?} {a_stamp:?} {b_stamp:?}");
        };
        assert!(
            0 < a_first && a_first < b_stamp && b_stamp < a_stamp,
            "stamps must follow the visit order A, B, A: {a_first} {b_stamp} {a_stamp}"
        );
        let (before, after) = survivors;
        assert!(
            before.contains(&a_key) && before.contains(&b_key),
            "A and B must both own snapshots before the over-cap step"
        );
        assert!(after.contains(&a_key), "the re-visited match A must survive");
        assert!(!after.contains(&b_key), "B, seen before A's last visit, must go first");
        assert_eq!(x_players[0][MP_FLAIR_SIGNED_OFFSET] as i8, 40);
        assert_eq!(y_players[0][MP_FLAIR_SIGNED_OFFSET] as i8, 40);
    }

    #[test]
    fn eviction_drops_idle_match_once_no_older_key_is_left() {
        // Known limitation, pinned on a local store: an idle match L survives an overflow only
        // while an older key (never stamped, or stamped before L) can go first. Once L is the
        // least recently seen key and not the current one, the next overflow evicts it.
        let seed = 0x0C00_0002;
        let stale: MatchKey = (0xE200_0000, seed); // never stamped: counts as the oldest
        let older: MatchKey = (0xE100_0000, seed); // stamped just before L
        let l: MatchKey = (0xE000_0000, seed);
        let mut s = HeroRuntimeStore::default();
        for &k in &[stale, older, l] {
            fill_match(&mut s, k, 1);
        }
        s.stamp_visit(older, 1);
        s.stamp_visit(l, 2);
        // Newer matches, one snapshot each and stamped after L, fill the store to the cap.
        // Their keys sort below L's, so a key-order tiebreak would pick them, not L.
        let mut newer: Vec<MatchKey> = (0..MAX_SNAPSHOTS - 3)
            .map(|i| (0x1000 + 0x100 * i, seed))
            .collect();
        for (i, &k) in newer.iter().enumerate() {
            fill_match(&mut s, k, 1);
            s.stamp_visit(k, 3 + i as u64);
        }
        assert_eq!(s.snapshots.len(), MAX_SNAPSHOTS);

        // Each step: a new current match joins with one snapshot, one over the cap.
        let mut stamp = 3 + newer.len() as u64;
        let mut overflow = |s: &mut HeroRuntimeStore, newer: &mut Vec<MatchKey>| {
            let current: MatchKey = (0xF000_0000 + 0x100 * newer.len(), seed);
            fill_match(s, current, 1);
            s.stamp_visit(current, stamp);
            stamp += 1;
            s.prune_if_oversized(current);
            newer.push(current);
            assert_eq!(s.snapshots.len(), MAX_SNAPSHOTS);
            assert!(newer.iter().all(|&k| s.match_owns_snapshots(k)));
        };

        overflow(&mut s, &mut newer);
        assert!(!s.match_owns_snapshots(stale), "the never-stamped key goes first");
        assert!(s.match_owns_snapshots(older) && s.match_owns_snapshots(l));

        overflow(&mut s, &mut newer);
        assert!(!s.match_owns_snapshots(older), "then the key stamped before L");
        assert!(s.match_owns_snapshots(l));

        overflow(&mut s, &mut newer);
        assert!(!s.match_owns_snapshots(l), "then the idle L, now the least recently seen");
        assert!(!s.last_seen.contains_key(&l));
    }

    // ---- -5000 refresh-pending window (WP-1 A) ----

    fn overload_spec(uid: u32) -> ResolvedHeroSpec {
        let mut cfg = HeroConfig {
            mode: HeroMode::On,
            ..HeroConfig::default()
        };
        cfg.players
            .push(HeroPlayerEntry::new(uid, HeroPresetKind::Overload));
        cfg.resolve_player(uid).unwrap()
    }

    fn snapshot_captured_at_480() -> HeroSnapshot {
        HeroSnapshot {
            uid: 9998,
            orig_raw_flair: 30,
            orig_ppm: 0,
            orig_flair_rolled: 10,
            orig_drib_rolled: 4,
            orig_ft_rolled: 4,
            orig_salt: 1234,
            last_refresh_tick: 480,
            salt_modified: false,
        }
    }

    #[test]
    fn recapture_is_skipped_while_refresh_pending() {
        let resolved = overload_spec(9998);
        let mut snap = snapshot_captured_at_480();
        // +0x237C reads -5000 while the Tier-3 caches still hold the Hero band values and the
        // salt still holds the Hero lock (1236, not the captured 1234).
        let _ = compute_hero_update(
            resolved,
            false,
            false,
            98,
            0,
            101,
            30,
            6,
            1236,
            &mut snap,
            1,
            600,
            MP_REFRESH_PENDING_TICK,
            100,
            0,
            0,
            false,
            0,
            0,
        )
        .unwrap();
        assert_eq!(snap.orig_flair_rolled, 10, "band value must not become the baseline");
        assert_eq!(snap.orig_drib_rolled, 4);
        assert_eq!(snap.orig_ft_rolled, 4);
        assert_eq!(snap.orig_salt, 1234);
        assert_eq!(snap.last_refresh_tick, 480);
    }

    #[test]
    fn pending_window_ends_then_recapture_resumes() {
        let resolved = overload_spec(9998);
        let mut snap = snapshot_captured_at_480();
        let mut visit = |last_refresh_tick: i32, rolled: i32, drib: i32, ft: i32, salt: i32| {
            let _ = compute_hero_update(
                resolved,
                false,
                false,
                98,
                0,
                rolled,
                drib,
                ft,
                salt,
                &mut snap,
                1,
                600,
                last_refresh_tick,
                100,
                0,
                0,
                false,
                0,
                0,
            )
            .unwrap();
        };
        visit(MP_REFRESH_PENDING_TICK, 101, 30, 6, 1234);
        // The engine rebuilds: a real tick with fresh vanilla rolls and salt.
        visit(960, 33, 14, 11, 55555);
        assert_eq!(snap.orig_flair_rolled, 33);
        assert_eq!(snap.orig_drib_rolled, 14);
        assert_eq!(snap.orig_ft_rolled, 11);
        assert_eq!(snap.orig_salt, 55555);
        assert_eq!(snap.last_refresh_tick, 960);
    }

    fn set_last_refresh_tick(p: &mut [u8], tick: i32) {
        p[MP_LAST_REFRESH_TICK_OFFSET..MP_LAST_REFRESH_TICK_OFFSET + 4]
            .copy_from_slice(&tick.to_le_bytes());
    }

    #[test]
    fn restore_inside_pending_window_writes_last_real_capture() {
        // Vanilla: raw_flair 20, PMoo, Tier-3 rolls 8 / 3 / 2 (all below the Overload floors).
        let mut players = vec![make_hero_player(
            2001000071,
            1,
            1,
            20,
            20,
            HERO_PPM_PMOO,
            70,
            8,
            3,
            2,
            10001,
        )];
        let seed = 0x0B50_0071;
        let (_home, _away, mut m) = make_team_and_match(&mut players, 0, 0, seed, 1, 100);
        let mut cfg = HeroConfig {
            mode: HeroMode::On,
            ..HeroConfig::default()
        };
        cfg.players
            .push(HeroPlayerEntry::new(2001000071, HeroPresetKind::Overload));

        // Real tick T = 480: capture, then the Hero band is written.
        let _ = unsafe {
            apply_hero_mode_to_match(m.as_mut_ptr(), &cfg, PlanBSource::B2Pressing, None)
        };
        let band_rolled = read_i32(&players[0], MP_FLAIR_ROLLED_OFFSET);
        assert!(band_rolled > 8, "Hero must have lifted Flair_rolled, got {band_rolled}");
        assert_eq!(read_i32(&players[0], MP_DRIB_ROLLED_OFFSET), 30);
        assert_eq!(read_i32(&players[0], MP_FT_ROLLED_OFFSET), 6);

        // The engine marks a pending refresh; Hero runs once more inside the window.
        set_last_refresh_tick(&mut players[0], MP_REFRESH_PENDING_TICK);
        set_tick(&mut m, 2);
        let _ = unsafe {
            apply_hero_mode_to_match(m.as_mut_ptr(), &cfg, PlanBSource::B2Pressing, None)
        };

        cfg.mode = HeroMode::Off;
        set_tick(&mut m, 3);
        let _ = unsafe {
            apply_hero_mode_to_match(m.as_mut_ptr(), &cfg, PlanBSource::B2Pressing, None)
        };
        assert_eq!(read_i32(&players[0], MP_FLAIR_ROLLED_OFFSET), 8);
        assert_eq!(read_i32(&players[0], MP_DRIB_ROLLED_OFFSET), 3);
        assert_eq!(read_i32(&players[0], MP_FT_ROLLED_OFFSET), 2);
        assert_eq!(read_i32(&players[0], MP_SALT_OFFSET), 10001);
        assert_eq!(players[0][MP_FLAIR_SIGNED_OFFSET] as i8, 20);
        assert_eq!(read_u64(&players[0], MP_PPM_OFFSET), HERO_PPM_PMOO);
        assert_eq!(
            read_i32(&players[0], MP_LAST_REFRESH_TICK_OFFSET),
            MP_REFRESH_PENDING_TICK
        );
    }

    #[test]
    fn restore_never_writes_last_refresh_tick() {
        for (i, cur_tick) in [480, MP_REFRESH_PENDING_TICK, 960].into_iter().enumerate() {
            let uid = 2001000072 + i as u32;
            let seed = 0x0B50_0072 + i as u32;
            let mut players = vec![make_hero_player(
                uid,
                1,
                1,
                20,
                20,
                HERO_PPM_PMOO,
                70,
                8,
                3,
                2,
                10001,
            )];
            let (_home, _away, mut m) = make_team_and_match(&mut players, 0, 0, seed, 1, 100);
            let mut cfg = hero_on_cfg(&[uid]);
            let p_key = first_player_key(&m, seed, &players);
            let _ = unsafe {
                apply_hero_mode_to_match(m.as_mut_ptr(), &cfg, PlanBSource::B2Pressing, None)
            };
            assert_eq!(players[0][MP_FLAIR_SIGNED_OFFSET] as i8, 98, "cur_tick {cur_tick}: raised");
            assert!(snapshot_at(p_key).is_some(), "cur_tick {cur_tick}: snapshot taken");
            set_last_refresh_tick(&mut players[0], cur_tick);
            cfg.mode = HeroMode::Off;
            set_tick(&mut m, 2);
            let _ = unsafe {
                apply_hero_mode_to_match(m.as_mut_ptr(), &cfg, PlanBSource::B2Pressing, None)
            };
            assert!(snapshot_at(p_key).is_none(), "cur_tick {cur_tick}: snapshot gone");
            assert_eq!(players[0][MP_FLAIR_SIGNED_OFFSET] as i8, 20, "cur_tick {cur_tick}");
            assert_eq!(
                read_i32(&players[0], MP_LAST_REFRESH_TICK_OFFSET),
                cur_tick,
                "restore must leave +0x237C alone"
            );
        }
    }

    #[test]
    fn refresh_pending_value_is_the_engine_protocol_literal() {
        // The engine writes 0xFFFFEC78 into +0x237C; the constant must not drift from it.
        assert_eq!(MP_REFRESH_PENDING_TICK, -5000);
        assert_eq!(MP_REFRESH_PENDING_TICK as u32, 0xFFFF_EC78);
    }

    /// Writes the engine's refresh-pending marker into +0x237C as raw bytes, independent of
    /// `MP_REFRESH_PENDING_TICK`.
    fn mark_refresh_pending_raw(p: &mut [u8]) {
        p[MP_LAST_REFRESH_TICK_OFFSET..MP_LAST_REFRESH_TICK_OFFSET + 4]
            .copy_from_slice(&0xFFFF_EC78u32.to_le_bytes());
    }

    #[test]
    fn on_ball_salt_lock_then_pending_window_then_off_restores_the_real_capture() {
        // Vanilla at real tick 480: raw_flair 20, PMoo, Tier-3 rolls 8 / 3 / 2, salt 10000.
        let uid = 2001000073;
        let mut players = vec![make_hero_player(
            uid,
            1,
            1,
            20,
            20,
            HERO_PPM_PMOO,
            70,
            8,
            3,
            2,
            10000,
        )];
        set_on_ball(&mut players[0], true);
        let seed = 0x0B50_0073;
        let (_home, _away, mut m) = make_team_and_match(&mut players, 0, 0, seed, 1, 100);
        let p_key = first_player_key(&m, seed, &players);
        let mut cfg = HeroConfig {
            mode: HeroMode::On,
            ..HeroConfig::default()
        };
        let mut entry = HeroPlayerEntry::new(uid, HeroPresetKind::Overload);
        entry.rare_prob_override = Some(100); // the salt lock always fires on the ball
        cfg.players.push(entry);

        // Tick 1: (1 + 10000) % 3 == 2, so the lock moves the salt by +1.
        let _ = unsafe {
            apply_hero_mode_to_match(m.as_mut_ptr(), &cfg, PlanBSource::B2Pressing, None)
        };
        assert_eq!(read_i32(&players[0], MP_SALT_OFFSET), 10001, "salt locked at tick 1");
        assert!(read_i32(&players[0], MP_FLAIR_ROLLED_OFFSET) > 8, "band written");

        // The engine marks a pending refresh; at tick 3 the lock moves the salt by +2.
        mark_refresh_pending_raw(&mut players[0]);
        set_tick(&mut m, 3);
        let _ = unsafe {
            apply_hero_mode_to_match(m.as_mut_ptr(), &cfg, PlanBSource::B2Pressing, None)
        };
        assert_eq!(read_i32(&players[0], MP_SALT_OFFSET), 10002, "salt locked inside the window");
        let snap = snapshot_at(p_key).expect("snapshot kept inside the window");
        assert_eq!(
            (snap.orig_flair_rolled, snap.orig_drib_rolled, snap.orig_ft_rolled, snap.orig_salt),
            (8, 3, 2, 10000),
            "the raw 0xFFFFEC78 marker must not re-capture the baseline"
        );
        assert_eq!(snap.last_refresh_tick, 480);

        cfg.mode = HeroMode::Off;
        set_tick(&mut m, 4);
        let _ = unsafe {
            apply_hero_mode_to_match(m.as_mut_ptr(), &cfg, PlanBSource::B2Pressing, None)
        };
        assert_eq!(read_i32(&players[0], MP_SALT_OFFSET), 10000);
        assert_eq!(read_i32(&players[0], MP_FLAIR_ROLLED_OFFSET), 8);
        assert_eq!(read_i32(&players[0], MP_DRIB_ROLLED_OFFSET), 3);
        assert_eq!(read_i32(&players[0], MP_FT_ROLLED_OFFSET), 2);
        assert_eq!(players[0][MP_FLAIR_SIGNED_OFFSET] as i8, 20);
        assert_eq!(read_u64(&players[0], MP_PPM_OFFSET), HERO_PPM_PMOO);
        assert_eq!(
            read_i32(&players[0], MP_LAST_REFRESH_TICK_OFFSET) as u32,
            0xFFFF_EC78,
            "+0x237C is never written"
        );
    }

    /// Hero player whose first capture happens while +0x237C already reads -5000.
    /// Vanilla: raw_flair 20, PMoo, Tier-3 rolls 8 / 3 / 2, salt 10001, off the ball.
    fn pending_at_first_capture(uid: u32, seed: u32) -> (Vec<Vec<u8>>, Vec<u8>, Vec<u8>, Vec<u8>) {
        let mut players = vec![make_hero_player(
            uid,
            1,
            1,
            20,
            20,
            HERO_PPM_PMOO,
            70,
            8,
            3,
            2,
            10001,
        )];
        mark_refresh_pending_raw(&mut players[0]);
        let (home, away, m) = make_team_and_match(&mut players, 0, 0, seed, 1, 100);
        (players, home, away, m)
    }

    /// The engine's real refresh at `tick`: fresh Tier-3 rolls and salt.
    fn engine_refresh(p: &mut [u8], tick: i32) {
        p[MP_FLAIR_ROLLED_OFFSET..MP_FLAIR_ROLLED_OFFSET + 4].copy_from_slice(&33i32.to_le_bytes());
        p[MP_DRIB_ROLLED_OFFSET..MP_DRIB_ROLLED_OFFSET + 4].copy_from_slice(&14i32.to_le_bytes());
        p[MP_FT_ROLLED_OFFSET..MP_FT_ROLLED_OFFSET + 4].copy_from_slice(&11i32.to_le_bytes());
        p[MP_SALT_OFFSET..MP_SALT_OFFSET + 4].copy_from_slice(&55555i32.to_le_bytes());
        set_last_refresh_tick(p, tick);
    }

    fn overload_on_cfg(uid: u32) -> HeroConfig {
        let mut cfg = HeroConfig {
            mode: HeroMode::On,
            ..HeroConfig::default()
        };
        cfg.players.push(HeroPlayerEntry::new(uid, HeroPresetKind::Overload));
        cfg
    }

    #[test]
    fn first_capture_inside_pending_window_then_real_tick_and_hero_visit_recaptures() {
        let (uid, seed) = (2001000074, 0x0B50_0074);
        let (mut players, _home, _away, mut m) = pending_at_first_capture(uid, seed);
        let p_key = first_player_key(&m, seed, &players);
        let mut cfg = overload_on_cfg(uid);
        let _ = unsafe {
            apply_hero_mode_to_match(m.as_mut_ptr(), &cfg, PlanBSource::B2Pressing, None)
        };
        let first = snapshot_at(p_key).expect("first capture");
        assert_eq!(first.last_refresh_tick, MP_REFRESH_PENDING_TICK);
        assert_eq!((first.orig_flair_rolled, first.orig_drib_rolled), (8, 3));

        // Real refresh at T2 = 960, then a Hero visit: the baseline is the T2 roll.
        engine_refresh(&mut players[0], 960);
        set_tick(&mut m, 2);
        let _ = unsafe {
            apply_hero_mode_to_match(m.as_mut_ptr(), &cfg, PlanBSource::B2Pressing, None)
        };
        let second = snapshot_at(p_key).expect("snapshot kept");
        assert_eq!(
            (
                second.orig_flair_rolled,
                second.orig_drib_rolled,
                second.orig_ft_rolled,
                second.orig_salt,
                second.last_refresh_tick
            ),
            (33, 14, 11, 55555, 960),
            "T2 must be re-captured"
        );

        cfg.mode = HeroMode::Off;
        set_tick(&mut m, 3);
        let _ = unsafe {
            apply_hero_mode_to_match(m.as_mut_ptr(), &cfg, PlanBSource::B2Pressing, None)
        };
        assert_eq!(read_i32(&players[0], MP_FLAIR_ROLLED_OFFSET), 33);
        assert_eq!(read_i32(&players[0], MP_DRIB_ROLLED_OFFSET), 14);
        assert_eq!(read_i32(&players[0], MP_FT_ROLLED_OFFSET), 11);
        assert_eq!(read_i32(&players[0], MP_SALT_OFFSET), 55555);
        assert_eq!(players[0][MP_FLAIR_SIGNED_OFFSET] as i8, 20);
    }

    #[test]
    fn first_capture_inside_pending_window_then_real_tick_and_off_keeps_engine_values() {
        let (uid, seed) = (2001000075, 0x0B50_0075);
        let (mut players, _home, _away, mut m) = pending_at_first_capture(uid, seed);
        let mut cfg = overload_on_cfg(uid);
        let _ = unsafe {
            apply_hero_mode_to_match(m.as_mut_ptr(), &cfg, PlanBSource::B2Pressing, None)
        };
        assert_eq!(players[0][MP_FLAIR_SIGNED_OFFSET] as i8, 98, "boosted first");

        // Real refresh at T2 = 960, then the mode goes off with no Hero visit in between.
        engine_refresh(&mut players[0], 960);
        cfg.mode = HeroMode::Off;
        set_tick(&mut m, 2);
        let _ = unsafe {
            apply_hero_mode_to_match(m.as_mut_ptr(), &cfg, PlanBSource::B2Pressing, None)
        };
        assert_eq!(read_i32(&players[0], MP_FLAIR_ROLLED_OFFSET), 33, "engine's T2 roll stays");
        assert_eq!(read_i32(&players[0], MP_DRIB_ROLLED_OFFSET), 14);
        assert_eq!(read_i32(&players[0], MP_FT_ROLLED_OFFSET), 11);
        assert_eq!(read_i32(&players[0], MP_SALT_OFFSET), 55555);
        assert_eq!(players[0][MP_FLAIR_SIGNED_OFFSET] as i8, 20);
        assert_eq!(read_u64(&players[0], MP_PPM_OFFSET), HERO_PPM_PMOO);
    }

    // ---- Hero fast path and store hygiene (WP-1 B, F4-B3) ----

    fn tick_counter_of(match_key: MatchKey) -> Option<i32> {
        store()
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .last_counted_tick
            .get(&match_key)
            .copied()
    }

    fn stamp_of(match_key: MatchKey) -> Option<u64> {
        store()
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .last_seen
            .get(&match_key)
            .copied()
    }

    /// Plants a snapshot at a synthetic key that no visit dereferences, as if a match leaked it.
    /// The newest possible stamp keeps parallel tests' prunes from evicting it first.
    fn plant_leaked_snapshot(p_key: PlayerSnapshotKey) {
        let mut guard = store().lock().unwrap_or_else(|e| e.into_inner());
        guard.snapshots.insert(p_key, synthetic_snapshot(1, 5));
        guard.last_seen.insert((p_key.0, p_key.1), u64::MAX);
        guard.sync_flag();
    }

    fn remove_planted(p_key: PlayerSnapshotKey) {
        store()
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .drop_match_unrestored((p_key.0, p_key.1));
    }

    /// Returns what the visits on this thread recorded so far and starts a fresh record.
    fn take_probe() -> VisitProbe {
        VISIT_PROBE.with(|p| {
            p.replace(VisitProbe {
                scans: 0,
                tick_counter_after_count: None,
            })
        })
    }

    #[test]
    fn mode_on_with_zero_heroes_takes_fast_path() {
        let mut players = vec![make_hero_player(2001000081, 1, 1, 20, 40, 0, 80, 10, 4, 3, 781)];
        let seed = 0x0B50_0081;
        let (_home, _away, mut m) = make_team_and_match(&mut players, 0, 0, seed, 1, 100);
        let vanilla = players[0].clone();
        let match_key: MatchKey = (m.as_ptr() as usize, seed);
        let cfg = hero_on_cfg(&[]);
        take_probe();

        let handled = unsafe {
            apply_hero_mode_to_match(m.as_mut_ptr(), &cfg, PlanBSource::B2Pressing, None)
        };
        assert_eq!(take_probe().scans, 0, "no player scan");
        assert!(handled.is_empty());
        assert!(players[0] == vanilla);
        assert_eq!(tick_counter_of(match_key), None, "no last_counted_tick key");
        assert_eq!(stamp_of(match_key), None, "no last_seen key");
    }

    #[test]
    fn leaked_key_then_mode_off_visit_to_other_match_does_nothing() {
        let k1_pkey: PlayerSnapshotKey = (0xDEAD_1000_0000, 0x0B5E_0082, 0x30_0000);
        plant_leaked_snapshot(k1_pkey);
        let mut players = vec![make_hero_player(
            2001000082,
            1,
            1,
            20,
            40,
            HERO_PPM_PMOO,
            80,
            10,
            4,
            3,
            782,
        )];
        let seed = 0x0B50_0082;
        let (_home, _away, mut m) = make_team_and_match(&mut players, 0, 0, seed, 1, 100);
        let vanilla = players[0].clone();
        let k2: MatchKey = (m.as_ptr() as usize, seed);
        let mut cfg = hero_on_cfg(&[2001000082]);
        cfg.mode = HeroMode::Off;
        take_probe();

        let _ = unsafe {
            apply_hero_mode_to_match(m.as_mut_ptr(), &cfg, PlanBSource::B2Pressing, None)
        };
        let scans = take_probe().scans;
        let k2_counter = tick_counter_of(k2);
        let k1_left = snapshot_at(k1_pkey).is_some();
        remove_planted(k1_pkey);
        assert_eq!(scans, 0, "K2 owns nothing: no player scan");
        assert!(players[0] == vanilla, "K2's player bytes must not change");
        assert_eq!(k2_counter, None, "no last_counted_tick[K2]");
        assert!(k1_left, "K1's snapshot must stay");
    }

    #[test]
    fn leaked_key_then_mode_on_without_heroes_visit_to_other_match_does_nothing() {
        // The planted key keeps `HAS_ACTIVE_SNAPSHOTS` true, so the visit reaches the inner path.
        let k1_pkey: PlayerSnapshotKey = (0xDEAD_1100_0000, 0x0B5E_0083, 0x30_0000);
        plant_leaked_snapshot(k1_pkey);
        let mut players = vec![make_hero_player(2001000083, 1, 1, 20, 40, 0, 80, 10, 4, 3, 783)];
        let seed = 0x0B50_0083;
        let (_home, _away, mut m) = make_team_and_match(&mut players, 0, 0, seed, 1, 100);
        let vanilla = players[0].clone();
        let k2: MatchKey = (m.as_ptr() as usize, seed);
        let cfg = hero_on_cfg(&[]);
        take_probe();

        let _ = unsafe {
            apply_hero_mode_to_match(m.as_mut_ptr(), &cfg, PlanBSource::B2Pressing, None)
        };
        let scans = take_probe().scans;
        let k2_counter = tick_counter_of(k2);
        let k1_left = snapshot_at(k1_pkey).is_some();
        remove_planted(k1_pkey);
        assert_eq!(scans, 0, "K2 owns nothing: no player scan");
        assert!(players[0] == vanilla, "K2's player bytes must not change");
        assert_eq!(k2_counter, None, "no last_counted_tick[K2]");
        assert!(k1_left, "K1's snapshot must stay");
    }

    #[test]
    fn emptied_observe_list_clears_only_this_match_without_scanning() {
        let (uid, seed1, seed2) = (2001000094, 0x0B50_0094, 0x0B50_0095);
        let mut p1 = vec![make_hero_player(uid, 1, 1, 20, 40, 0, 80, 10, 4, 3, 794)];
        let mut p2 = p1.clone();
        let (_h1, _a1, mut m1) = make_team_and_match(&mut p1, 0, 0, seed1, 1, 100);
        let (_h2, _a2, mut m2) = make_team_and_match(&mut p2, 0, 0, seed2, 1, 100);
        let k1 = first_player_key(&m1, seed1, &p1);
        let k2 = (m2.as_ptr() as usize, seed2);
        let mut cfg = hero_on_cfg(&[uid]);
        unsafe {
            apply_hero_mode_to_match(m1.as_mut_ptr(), &cfg, PlanBSource::B2Pressing, None);
        }
        let snapshot = snapshot_at(k1).expect("K1 keeps the outer gate open");
        let boosted = p1[0].clone();

        cfg.mode = HeroMode::Observe;
        unsafe {
            apply_hero_mode_to_match(m2.as_mut_ptr(), &cfg, PlanBSource::B2Pressing, None);
        }
        assert_eq!(take_probe().tick_counter_after_count, Some((k2, 1)));
        assert_eq!(entries_of(k2).3, 1, "K2 logged the observed hero");

        cfg.players.clear();
        unsafe {
            apply_hero_mode_to_match(m2.as_mut_ptr(), &cfg, PlanBSource::B2Pressing, None);
        }
        let remaining = snapshot_at(k1);
        remove_planted(k1);
        assert_eq!(take_probe().scans, 0);
        assert_eq!(entries_of(k2), NOTHING_LEFT);
        assert_eq!(remaining, Some(snapshot));
        assert!(p1[0] == boosted, "K1's player bytes must not change");
    }

    #[test]
    fn match_without_configured_hero_in_play_gets_no_tick_counter() {
        // A configured hero sits on the bench (status 0) next to a non-hero player.
        let mut players = vec![
            make_hero_player(2001000084, 0, 1, 20, 40, HERO_PPM_PMOO, 80, 10, 4, 3, 784),
            make_hero_player(2001000085, 1, 1, 20, 40, 0, 80, 10, 4, 3, 785),
        ];
        let seed = 0x0B50_0084;
        let (_home, _away, mut m) = make_team_and_match(&mut players, 0, 0, seed, 1, 100);
        let vanilla = players.clone();
        let match_key: MatchKey = (m.as_ptr() as usize, seed);
        let cfg = hero_on_cfg(&[2001000084]);
        take_probe();

        // The visits on this thread are recorded in `VISIT_PROBE`, so parallel tests that prune
        // the global tick counters cannot change what this test sees.
        let _ = unsafe {
            apply_hero_mode_to_match(m.as_mut_ptr(), &cfg, PlanBSource::B2Pressing, None)
        };
        let first = take_probe();
        assert!(players == vanilla, "no player may change");
        assert_eq!(first.scans, 1, "a configured hero is listed: the match is scanned");
        assert_eq!(first.tick_counter_after_count, None, "no hero in play: no tick counter");

        // The hero comes on: now the match is counted.
        players[0][MP_STATUS_OFFSET] = 1;
        set_tick(&mut m, 2);
        let _ = unsafe {
            apply_hero_mode_to_match(m.as_mut_ptr(), &cfg, PlanBSource::B2Pressing, None)
        };
        let counted = take_probe().tick_counter_after_count;
        m[MATCH_FINISHED_OFFSET] = MATCH_FINISHED_MASK;
        set_tick(&mut m, 3);
        let _ = unsafe {
            apply_hero_mode_to_match(m.as_mut_ptr(), &cfg, PlanBSource::B2Pressing, None)
        };
        assert_eq!(counted, Some((match_key, 2)));
        assert_eq!(players[0][MP_FLAIR_SIGNED_OFFSET] as i8, 40);
    }

    #[test]
    fn restore_only_clears_log_sets_of_that_match_only() {
        let mut players = vec![make_hero_player(
            2001000086,
            1,
            1,
            20,
            40,
            HERO_PPM_PMOO,
            80,
            10,
            4,
            3,
            786,
        )];
        let seed = 0x0B50_0086;
        let (_home, _away, mut m) = make_team_and_match(&mut players, 0, 0, seed, 1, 100);
        let k1: MatchKey = (m.as_ptr() as usize, seed);
        let k2: MatchKey = (0xDEAD_1200_0000, 0x0B5E_0086);
        let cfg = hero_on_cfg(&[2001000086]);
        let _ = unsafe {
            apply_hero_mode_to_match(m.as_mut_ptr(), &cfg, PlanBSource::B2Pressing, None)
        };
        {
            let mut guard = store().lock().unwrap_or_else(|e| e.into_inner());
            for (mp, s) in [k1, k2] {
                guard.warned_duplicates.insert((mp, s, 77));
                guard.logged_observe.insert((mp, s, 77));
            }
        }

        m[MATCH_FINISHED_OFFSET] = MATCH_FINISHED_MASK;
        set_tick(&mut m, 2);
        let _ = unsafe {
            apply_hero_mode_to_match(m.as_mut_ptr(), &cfg, PlanBSource::B2Pressing, None)
        };
        let (k1_dup, k1_obs, k2_dup, k2_obs) = {
            let mut guard = store().lock().unwrap_or_else(|e| e.into_inner());
            (
                guard.warned_duplicates.contains(&(k1.0, k1.1, 77)),
                guard.logged_observe.contains(&(k1.0, k1.1, 77)),
                guard.warned_duplicates.remove(&(k2.0, k2.1, 77)),
                guard.logged_observe.remove(&(k2.0, k2.1, 77)),
            )
        };
        assert_eq!(players[0][MP_FLAIR_SIGNED_OFFSET] as i8, 40);
        assert!(!k1_dup && !k1_obs, "K1's log entries must go at its final visit");
        assert!(k2_dup && k2_obs, "K2's log entries must stay");
    }

    #[test]
    fn eviction_clears_log_sets_of_evicted_keys() {
        let (mut s, keys) = six_full_matches();
        for (stamp, &k) in keys.iter().enumerate() {
            s.stamp_visit(k, stamp as u64 + 1);
            s.last_counted_tick.insert(k, 9);
            s.warned_duplicates.insert((k.0, k.1, 77));
            s.logged_observe.insert((k.0, k.1, 77));
        }
        let [k1, k2, k3, k4, k5, k6] = keys;

        s.prune_if_oversized(k6);

        assert_eq!(owned_match_keys(&s), [k3, k4, k5, k6].into_iter().collect());
        for k in [k1, k2] {
            assert!(!s.last_counted_tick.contains_key(&k), "evicted {k:?} tick counter");
            assert!(!s.warned_duplicates.contains(&(k.0, k.1, 77)), "evicted {k:?} dup log");
            assert!(!s.logged_observe.contains(&(k.0, k.1, 77)), "evicted {k:?} observe log");
        }
        for k in [k3, k4, k5, k6] {
            assert_eq!(s.last_counted_tick.get(&k), Some(&9));
            assert!(s.warned_duplicates.contains(&(k.0, k.1, 77)));
            assert!(s.logged_observe.contains(&(k.0, k.1, 77)));
        }
    }

    #[test]
    fn mode_off_visit_to_match_owning_snapshots_restores_and_clears_the_key() {
        let mut players = vec![make_hero_player(
            2001000087,
            1,
            1,
            20,
            40,
            HERO_PPM_PMOO,
            80,
            10,
            4,
            3,
            787,
        )];
        let seed = 0x0B50_0087;
        let (_home, _away, mut m) = make_team_and_match(&mut players, 0, 0, seed, 1, 100);
        let match_key: MatchKey = (m.as_ptr() as usize, seed);
        let mut cfg = hero_on_cfg(&[2001000087]);
        let _ = unsafe {
            apply_hero_mode_to_match(m.as_mut_ptr(), &cfg, PlanBSource::B2Pressing, None)
        };
        assert_eq!(players[0][MP_FLAIR_SIGNED_OFFSET] as i8, 98);

        cfg.mode = HeroMode::Off;
        set_tick(&mut m, 2);
        let _ = unsafe {
            apply_hero_mode_to_match(m.as_mut_ptr(), &cfg, PlanBSource::B2Pressing, None)
        };
        assert_eq!(players[0][MP_FLAIR_SIGNED_OFFSET] as i8, 40);
        assert_eq!(read_u64(&players[0], MP_PPM_OFFSET), HERO_PPM_PMOO);
        assert!(!match_has_snapshots(match_key));
        assert_eq!(tick_counter_of(match_key), None);
        assert_eq!(stamp_of(match_key), None);
    }

    // ---- Runtime not active: snapshots stay until their player is seen; bookkeeping goes ----

    /// Entries the global store holds for `match_key`:
    /// (snapshots, tick counter, duplicate-UID log entries, observe log entries, stamp).
    fn entries_of(match_key: MatchKey) -> (usize, bool, usize, usize, bool) {
        let guard = store().lock().unwrap_or_else(|e| e.into_inner());
        let of_key = |&(mp, seed, _): &(usize, u32, usize)| (mp, seed) == match_key;
        let log_of_key = |&&(mp, seed, _): &&UidLogKey| (mp, seed) == match_key;
        (
            guard.snapshots.keys().copied().filter(|k| of_key(k)).count(),
            guard.last_counted_tick.contains_key(&match_key),
            guard.warned_duplicates.iter().filter(log_of_key).count(),
            guard.logged_observe.iter().filter(log_of_key).count(),
            guard.last_seen.contains_key(&match_key),
        )
    }

    const NOTHING_LEFT: (usize, bool, usize, usize, bool) = (0, false, 0, 0, false);

    /// Hides every home player from the scan (team count 0) or shows them again.
    fn set_home_visible(home: &mut [u8], players: usize, visible: bool) {
        home[TEAM_COUNT_OFFSET] = if visible { players as u8 } else { 0 };
    }

    #[test]
    fn emptied_list_keeps_unseen_hero_snapshot_and_restores_him_when_he_is_seen_again() {
        for (i, inactive_mode) in [HeroMode::On, HeroMode::Observe].into_iter().enumerate() {
            let uid = 2001000091 + i as u32;
            let seed = 0x0B50_0091 + i as u32;
            let mut players = vec![make_hero_player(
                uid,
                1,
                1,
                20,
                40,
                HERO_PPM_PMOO,
                80,
                10,
                4,
                3,
                791,
            )];
            let (mut home, _away, mut m) = make_team_and_match(&mut players, 0, 0, seed, 1, 100);
            let vanilla = players[0].clone();
            let match_key: MatchKey = (m.as_ptr() as usize, seed);
            let mut cfg = hero_on_cfg(&[uid]);
            let _ = unsafe {
                apply_hero_mode_to_match(m.as_mut_ptr(), &cfg, PlanBSource::B2Pressing, None)
            };
            assert_eq!(players[0][MP_FLAIR_SIGNED_OFFSET] as i8, 98, "{inactive_mode:?}: boost first");
            let boosted = players[0].clone();

            // A is not in the scanned slots on the visit where the list is emptied.
            set_home_visible(&mut home, 1, false);
            cfg.players.clear();
            cfg.mode = inactive_mode;
            set_tick(&mut m, 2);
            let handled = unsafe {
                apply_hero_mode_to_match(m.as_mut_ptr(), &cfg, PlanBSource::B2Pressing, None)
            };
            let snapshots_while_unseen = entries_of(match_key).0;
            assert!(handled.is_empty());
            assert!(players[0] == boosted, "{inactive_mode:?}: an unseen player is never written");
            assert_eq!(snapshots_while_unseen, 1, "{inactive_mode:?}: A's snapshot must survive");

            // A is seen again at the same pointer with the same UID.
            set_home_visible(&mut home, 1, true);
            set_tick(&mut m, 3);
            let handled = unsafe {
                apply_hero_mode_to_match(m.as_mut_ptr(), &cfg, PlanBSource::B2Pressing, None)
            };
            let left = entries_of(match_key);
            assert!(handled.is_empty());
            assert!(players[0] == vanilla, "{inactive_mode:?}: A gets the engine values back");
            assert_eq!(left, NOTHING_LEFT, "{inactive_mode:?}: nothing of the match may remain");
        }
    }

    #[test]
    fn emptied_list_then_other_uid_at_the_unseen_pointer_is_never_written() {
        let uid = 2001000096;
        let other_uid: u32 = 2001000097;
        let seed = 0x0B50_0096;
        let mut players = vec![make_hero_player(uid, 1, 1, 20, 40, HERO_PPM_PMOO, 80, 10, 4, 3, 796)];
        let (mut home, _away, mut m) = make_team_and_match(&mut players, 0, 0, seed, 1, 100);
        let match_key: MatchKey = (m.as_ptr() as usize, seed);
        let mut cfg = hero_on_cfg(&[uid]);
        let _ = unsafe {
            apply_hero_mode_to_match(m.as_mut_ptr(), &cfg, PlanBSource::B2Pressing, None)
        };
        assert_eq!(players[0][MP_FLAIR_SIGNED_OFFSET] as i8, 98, "boost first");

        set_home_visible(&mut home, 1, false);
        cfg.players.clear();
        set_tick(&mut m, 2);
        let _ = unsafe {
            apply_hero_mode_to_match(m.as_mut_ptr(), &cfg, PlanBSource::B2Pressing, None)
        };
        assert_eq!(entries_of(match_key).0, 1, "A's snapshot survives the unseen visit");

        // The engine reused the buffer for another player before it is seen again.
        players[0][MP_UID_OFFSET..MP_UID_OFFSET + 4].copy_from_slice(&other_uid.to_le_bytes());
        let reused = players[0].clone();
        set_home_visible(&mut home, 1, true);
        set_tick(&mut m, 3);
        let _ = unsafe {
            apply_hero_mode_to_match(m.as_mut_ptr(), &cfg, PlanBSource::B2Pressing, None)
        };
        let left = entries_of(match_key);
        assert!(players[0] == reused, "another UID's buffer is never written from A's snapshot");
        assert_eq!(left, NOTHING_LEFT, "A's snapshot is dropped and nothing of the match remains");
    }

    #[test]
    fn mode_off_restores_seen_players_and_drops_unseen_snapshots_unrestored() {
        let uid = 2001000098;
        let seed = 0x0B50_0098;
        let mut players = vec![make_hero_player(uid, 1, 1, 20, 40, HERO_PPM_PMOO, 80, 10, 4, 3, 798)];
        let (_home, _away, mut m) = make_team_and_match(&mut players, 0, 0, seed, 1, 100);
        let vanilla = players[0].clone();
        let match_key: MatchKey = (m.as_ptr() as usize, seed);
        let mut cfg = hero_on_cfg(&[uid]);
        let _ = unsafe {
            apply_hero_mode_to_match(m.as_mut_ptr(), &cfg, PlanBSource::B2Pressing, None)
        };
        assert_eq!(players[0][MP_FLAIR_SIGNED_OFFSET] as i8, 98, "boost first");

        // A second hero of this match left the 26 slots; his snapshot stays behind.
        let mut unseen = make_hero_player(uid + 10, 1, 1, 20, 98, 0, 80, 10, 4, 3, 799);
        let unseen_before = unseen.clone();
        {
            let mut guard = store().lock().unwrap_or_else(|e| e.into_inner());
            guard.snapshots.insert(
                (match_key.0, match_key.1, unseen.as_mut_ptr() as usize),
                synthetic_snapshot(uid + 10, 5),
            );
            guard.warned_duplicates.insert((match_key.0, match_key.1, 77));
            guard.logged_observe.insert((match_key.0, match_key.1, 77));
            guard.sync_flag();
        }

        cfg.mode = HeroMode::Off;
        set_tick(&mut m, 2);
        let _ = unsafe {
            apply_hero_mode_to_match(m.as_mut_ptr(), &cfg, PlanBSource::B2Pressing, None)
        };
        let left = entries_of(match_key);
        assert!(players[0] == vanilla, "the seen hero is restored");
        assert!(unseen == unseen_before, "an unseen player is never written");
        assert_eq!(left, NOTHING_LEFT, "mode off drops the unseen snapshot and the bookkeeping");
    }

    #[test]
    fn prune_caps_bound_bookkeeping_maps_and_keep_the_current_match() {
        // A local store never writes the process-wide flag, so parallel tests are not affected.
        let mut s = HeroRuntimeStore::default();
        let keep: MatchKey = (0x1000, 1);
        for i in 0..40usize {
            s.last_counted_tick.insert((0x2000 + i, 2), 1);
        }
        for i in 0..200u32 {
            s.logged_observe.insert((0x3000, 3, i));
            s.warned_duplicates.insert((0x3000, 3, i));
        }
        s.last_counted_tick.insert(keep, 7);
        s.logged_observe.insert((keep.0, keep.1, 9));
        s.warned_duplicates.insert((keep.0, keep.1, 9));
        s.prune_if_oversized(keep);
        assert!(s.last_counted_tick.len() <= 32);
        assert!(s.logged_observe.len() <= 128);
        assert!(s.warned_duplicates.len() <= 128);
        assert_eq!(s.last_counted_tick.get(&keep), Some(&7));
        assert!(s.logged_observe.contains(&(keep.0, keep.1, 9)));
        assert!(s.warned_duplicates.contains(&(keep.0, keep.1, 9)));
    }

    #[test]
    fn local_stores_never_write_process_wide_flag() {
        // Holding the global guard keeps every other writer of the snapshot flag out.
        let planted: PlayerSnapshotKey = (0xDEAD_1400_0000, 0x0B5E_0099, 0x30_0000);
        let mut guard = store().lock().unwrap_or_else(|e| e.into_inner());
        guard.snapshots.insert(planted, synthetic_snapshot(1, 5));
        guard.sync_flag();
        let before = has_active_snapshots();

        // Publishing from an empty local store would clear the snapshot flag.
        let mut local = HeroRuntimeStore::default();
        local.prune_if_oversized((0x1000, 1));
        local.drop_match_unrestored((0x1000, 1));
        local.finish_visit((0x1000, 1), false, false, 1);
        local.finish_visit((0x1000, 1), true, false, 2);
        let after = has_active_snapshots();

        guard.drop_match_unrestored((planted.0, planted.1));
        drop(guard);
        assert!(before, "the planted snapshot sets the flag");
        assert!(after, "a local store must not clear the snapshot flag");
    }

    /// A local store holding exactly one bookkeeping entry for `key`, in the map named by `which`.
    fn store_with_one_entry(which: usize, key: MatchKey) -> HeroRuntimeStore {
        let mut s = HeroRuntimeStore::default();
        match which {
            0 => {
                s.last_counted_tick.insert(key, 1);
            }
            1 => {
                s.last_seen.insert(key, 1);
            }
            2 => {
                s.warned_duplicates.insert((key.0, key.1, 7));
            }
            _ => {
                s.logged_observe.insert((key.0, key.1, 7));
            }
        }
        s
    }

    const BOOKKEEPING_MAPS: [&str; 4] =
        ["last_counted_tick", "last_seen", "warned_duplicates", "logged_observe"];

    #[test]
    fn inactive_visit_end_drops_each_bookkeeping_map_of_a_match_without_snapshots() {
        let key: MatchKey = (0x4000, 4);
        for (which, name) in BOOKKEEPING_MAPS.into_iter().enumerate() {
            let mut s = store_with_one_entry(which, key);
            s.finish_visit(key, false, false, 9);
            assert!(s.last_counted_tick.is_empty(), "{name}: tick counter must go");
            assert!(s.last_seen.is_empty(), "{name}: stamp must go");
            assert!(s.warned_duplicates.is_empty(), "{name}: duplicate log must go");
            assert!(s.logged_observe.is_empty(), "{name}: observe log must go");
        }
    }

    #[test]
    fn visit_end_keeps_bookkeeping_while_the_match_owns_a_snapshot_or_the_runtime_is_active() {
        let key: MatchKey = (0x4000, 4);
        // Runtime not active, but the match still owns a snapshot (its player was not seen).
        let mut s = store_with_one_entry(0, key);
        fill_match(&mut s, key, 1);
        s.finish_visit(key, false, false, 9);
        assert_eq!(s.snapshots.len(), 1, "the unseen player's snapshot stays");
        assert_eq!(s.last_counted_tick.get(&key), Some(&1), "owner keeps its tick counter");
        assert_eq!(s.last_seen.get(&key), Some(&9), "owner is stamped");
        // Runtime active, no snapshot (e.g. observe): the bookkeeping paces logs and stays.
        let mut s = store_with_one_entry(3, key);
        s.last_counted_tick.insert(key, 1);
        s.finish_visit(key, false, true, 9);
        assert_eq!(s.last_counted_tick.get(&key), Some(&1));
        assert!(s.logged_observe.contains(&(key.0, key.1, 7)));
    }

    #[test]
    fn one_hero_removed_while_others_remain_restores_only_that_hero() {
        let (uid_a, uid_b) = (2001000094, 2001000095);
        let mut players = vec![
            make_hero_player(uid_a, 1, 1, 20, 40, HERO_PPM_PMOO, 80, 10, 4, 3, 794),
            make_hero_player(uid_b, 1, 1, 20, 40, HERO_PPM_PMOO, 80, 10, 4, 3, 795),
        ];
        let seed = 0x0B50_0094;
        let (_home, _away, mut m) = make_team_and_match(&mut players, 0, 0, seed, 1, 100);
        let vanilla = players.clone();
        let mut cfg = hero_on_cfg(&[uid_a, uid_b]);
        let _ = unsafe {
            apply_hero_mode_to_match(m.as_mut_ptr(), &cfg, PlanBSource::B2Pressing, None)
        };
        assert_eq!(players[0][MP_FLAIR_SIGNED_OFFSET] as i8, 98);
        assert_eq!(players[1][MP_FLAIR_SIGNED_OFFSET] as i8, 98);

        // B leaves heroes.cfg, A stays, mode stays on.
        cfg.players.retain(|p| p.uid == uid_a);
        set_tick(&mut m, 2);
        let handled = unsafe {
            apply_hero_mode_to_match(m.as_mut_ptr(), &cfg, PlanBSource::B2Pressing, None)
        };
        assert_eq!(handled, vec![players[0].as_ptr() as usize]);
        assert!(players[1] == vanilla[1], "the removed hero is restored");
        assert_eq!(players[0][MP_FLAIR_SIGNED_OFFSET] as i8, 98, "the remaining hero stays boosted");

        // A's snapshot was kept: switching off gives A's vanilla bytes back.
        cfg.mode = HeroMode::Off;
        set_tick(&mut m, 3);
        let _ = unsafe {
            apply_hero_mode_to_match(m.as_mut_ptr(), &cfg, PlanBSource::B2Pressing, None)
        };
        assert!(players[0] == vanilla[0], "the remaining hero's snapshot was kept");
    }
}
