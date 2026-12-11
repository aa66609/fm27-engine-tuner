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

type MatchKey = (usize, u32);
type PlayerSnapshotKey = (usize, u32, usize); // (match_ptr, match_seed, player_ptr)
type UidLogKey = (usize, u32, u32); // (match_ptr, match_seed, uid)

/// Original vanilla fields captured before Hero Mode mutates a player, used for
/// exact restoration on hot-removal, `hero_mode off`, bench/sub-off, match end, or `DISABLED`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct HeroSnapshot {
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

#[derive(Default)]
struct HeroRuntimeStore {
    snapshots: BTreeMap<PlayerSnapshotKey, HeroSnapshot>,
    last_counted_tick: BTreeMap<MatchKey, i32>,
    warned_duplicates: BTreeSet<UidLogKey>,
    logged_observe: BTreeSet<UidLogKey>,
}

impl HeroRuntimeStore {
    fn sync_flag(&self) {
        HAS_ACTIVE_SNAPSHOTS.store(!self.snapshots.is_empty(), Ordering::Release);
    }

    fn prune_if_oversized(&mut self, keep_match: MatchKey) {
        if self.snapshots.len() > 256 {
            self.snapshots.retain(|&(mp, seed, _), _| (mp, seed) == keep_match);
        }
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

fn store() -> &'static Mutex<HeroRuntimeStore> {
    HERO_STORE.get_or_init(|| Mutex::new(HeroRuntimeStore::default()))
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

    // Detect vanilla ~480-tick refresh (0x18003dd80) and re-capture fresh vanilla Tier-3 rolls & salt!
    if snapshot.last_refresh_tick != last_refresh_tick {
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
        if cur_last_refresh_tick == snap.last_refresh_tick {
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
    if !hero_cfg.mode.is_active() && !has_active_snapshots() {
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
    let match_clock =
        unsafe { std::ptr::read_unaligned(match_ptr.add(MATCH_CLOCK_OFFSET) as *const i32) };
    let match_tick =
        unsafe { std::ptr::read_unaligned(match_ptr.add(MATCH_TICK_OFFSET) as *const i32) };
    let finished = (unsafe { *match_ptr.add(MATCH_FINISHED_OFFSET) } & MATCH_FINISHED_MASK) != 0;
    let restore_only = force_restore_only || finished || hero_cfg.mode == HeroMode::Off;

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

    let match_key: MatchKey = (base, match_seed);
    let mut guard = store().lock().unwrap_or_else(|e| e.into_inner());
    let is_new_tick = guard.last_counted_tick.get(&match_key).copied() != Some(match_tick);
    if is_new_tick {
        guard.last_counted_tick.insert(match_key, match_tick);
    }

    let mut handled_heroes = Vec::<usize>::new();

    for sp in &scanned {
        let snap_key: PlayerSnapshotKey = (base, match_seed, sp.player_ptr as usize);
        let uid_key: UidLogKey = (base, match_seed, sp.uid);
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

    // If match finished or restore_only, clear any remaining snapshots bound to this match key.
    if restore_only {
        guard
            .snapshots
            .retain(|&(mp, seed, _), _| (mp, seed) != match_key);
        guard.last_counted_tick.remove(&match_key);
    }

    guard.prune_if_oversized(match_key);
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
}
