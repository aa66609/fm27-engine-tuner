use std::collections::{BTreeMap, BTreeSet};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Mutex, OnceLock};

use fm27_tuner_core::{
    HERO_PPM_PMRO, HERO_ZONE_CLUTCH75, HERO_ZONE_CROWD_1VN, HERO_ZONE_TRAILING,
    MAX_SAFE_HERO_DRIB_FLOOR, MAX_SAFE_HERO_FLAIR_ROLLED, MAX_SAFE_HERO_FT_FLOOR,
    MAX_SAFE_HERO_RAW_FLAIR, ResolvedHeroSpec,
};

use crate::flair_boost::math::splitmix64;
use crate::hero_runtime::snapshot::{self, HeroSnapshot, RefreshTicks};
use crate::hero_runtime::write_log::WriteLog;
use crate::logger::{self, Logger};
use crate::match_cache;
use crate::match_cache::layout::MP_POS_BLOCK_LEN;

pub const MP_REFRESH_PENDING_TICK: i32 = -5000;
pub(crate) const MAX_SNAPSHOTS: usize = 256;
const ATTACKING_POS_INDICES: [usize; 6] = [6, 8, 9, 10, 11, 12];

pub(crate) type MatchKey = (usize, u32);
pub(crate) type PlayerSnapshotKey = (usize, u32, usize);
pub(crate) type UidLogKey = (usize, u32, u32);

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

pub(crate) static HERO_BOOSTS: AtomicU64 = AtomicU64::new(0);
pub(crate) static HERO_SALT_LOCKS: AtomicU64 = AtomicU64::new(0);
pub(crate) static HERO_RESTORES: AtomicU64 = AtomicU64::new(0);
pub(crate) static HERO_OBSERVE_HITS: AtomicU64 = AtomicU64::new(0);
pub(crate) static HERO_DUP_SKIPS: AtomicU64 = AtomicU64::new(0);
static HAS_ACTIVE_SNAPSHOTS: AtomicBool = AtomicBool::new(false);

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) struct TeamPtrPair {
    pub(crate) home: Option<usize>,
    pub(crate) away: Option<usize>,
}

impl TeamPtrPair {
    fn conflicts_with(self, current: Self) -> bool {
        self.home.zip(current.home).is_some_and(|(a, b)| a != b)
            || self.away.zip(current.away).is_some_and(|(a, b)| a != b)
    }

    fn merge(self, current: Self) -> Self {
        Self {
            home: current.home.or(self.home),
            away: current.away.or(self.away),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct MatchRunState {
    pub(crate) last_tick: i32,
    pub(crate) counted_tick: Option<i32>,
    pub(crate) teams: TeamPtrPair,
}

#[derive(Default)]
pub(crate) struct HeroRuntimeStore {
    pub snapshots: BTreeMap<PlayerSnapshotKey, HeroSnapshot>,
    pub write_log: WriteLog,
    pub match_states: BTreeMap<MatchKey, MatchRunState>,
    pub warned_duplicates: BTreeSet<UidLogKey>,
    pub logged_observe: BTreeSet<UidLogKey>,
    pub visit_counter: u64,
    pub last_seen: BTreeMap<MatchKey, u64>,
    pub publishes_flag: bool,
}

impl HeroRuntimeStore {
    pub(crate) fn sync_flag(&self) {
        if !self.publishes_flag {
            return;
        }
        HAS_ACTIVE_SNAPSHOTS.store(!self.snapshots.is_empty(), Ordering::Release);
    }

    pub(crate) fn remove_snapshot(&mut self, key: &PlayerSnapshotKey) -> Option<HeroSnapshot> {
        let removed = self.snapshots.remove(key);
        if removed.is_some() && self.publishes_flag {
            match_cache::bump_snapshot_generation();
        }
        removed
    }

    pub(crate) fn get_or_insert_snapshot(
        &mut self,
        key: PlayerSnapshotKey,
        init: HeroSnapshot,
    ) -> &mut HeroSnapshot {
        let publishes = self.publishes_flag;
        self.snapshots.entry(key).or_insert_with(|| {
            if publishes {
                match_cache::bump_snapshot_generation();
            }
            init
        })
    }

    pub(crate) fn all_match_snapshots_in(&self, match_key: MatchKey, ptrs: &[usize]) -> bool {
        let (mp, seed) = match_key;
        self.snapshots
            .range((mp, seed, 0)..=(mp, seed, usize::MAX))
            .all(|(&(_, _, p), _)| ptrs.contains(&p))
    }

    pub(crate) fn drop_snapshot_of_other_uid(&mut self, key: PlayerSnapshotKey, uid: u32) {
        if self.snapshots.get(&key).is_some_and(|snap| snap.uid != uid) {
            let _ = self.remove_snapshot(&key);
        }
    }

    /// A pooled MATCH address can switch seeds without a finished callback. Restrict
    /// the search to this base so other live matches are not scanned on every tick.
    pub(crate) fn drop_other_seeds_unrestored(&mut self, base: usize, keep_seed: u32) -> bool {
        let matches = (base, 0)..=(base, u32::MAX);
        let logs = (base, 0, 0)..=(base, u32::MAX, u32::MAX);
        let stale: BTreeSet<MatchKey> = self.snapshots
            .range((base, 0, 0)..=(base, u32::MAX, usize::MAX))
            .map(|(&(mp, seed, _), _)| (mp, seed))
            .chain(self.match_states.range(matches.clone()).map(|(&key, _)| key))
            .chain(self.last_seen.range(matches).map(|(&key, _)| key))
            .chain(
                self.warned_duplicates.range(logs.clone())
                    .chain(self.logged_observe.range(logs))
                    .map(|&(mp, seed, _)| (mp, seed)),
            )
            .filter(|&(_, seed)| seed != keep_seed)
            .collect();
        for &key in &stale {
            self.drop_match_unrestored(key);
        }
        !stale.is_empty()
    }

    /// The same address and seed can be reused by a replay without a finished callback.
    /// Never restore the previous instance's snapshots onto the new players.
    pub(crate) fn drop_if_reused(
        &mut self,
        match_key: MatchKey,
        tick: i32,
        teams: TeamPtrPair,
    ) -> bool {
        let reused = self.match_states.get(&match_key).is_some_and(|st| {
            tick < st.last_tick || st.teams.conflicts_with(teams)
        });
        if reused {
            self.drop_match_unrestored(match_key);
        }
        reused
    }

    /// Bench-only candidates need a reuse marker without consuming the active tick:
    /// another callback can promote a substitute at the very same tick.
    pub(crate) fn begin_tick(
        &mut self,
        key: MatchKey,
        tick: i32,
        teams: TeamPtrPair,
        track_reuse: bool,
        has_active_hero: bool,
    ) -> bool {
        self.drop_other_seeds_unrestored(key.0, key.1);
        self.drop_if_reused(key, tick, teams);
        let previous = self.match_states.get(&key).copied();
        let previous_counted = previous.and_then(|st| st.counted_tick);
        let is_new_tick = previous_counted != Some(tick);
        if track_reuse || has_active_hero || previous.is_some() {
            // A temporarily missing side can become readable on another visit to this tick.
            let merged_teams = previous.map(|st| st.teams.merge(teams)).unwrap_or(teams);
            let counted_tick = if has_active_hero { Some(tick) } else { previous_counted };
            self.match_states.insert(key, MatchRunState {
                last_tick: tick,
                counted_tick,
                teams: merged_teams,
            });
        }
        is_new_tick
    }

    pub(crate) fn drop_match_unrestored(&mut self, match_key: MatchKey) {
        let before = self.snapshots.len();
        self.snapshots
            .retain(|&(mp, seed, _), _| (mp, seed) != match_key);
        let removed_snapshots = self.snapshots.len() != before;
        let removed_state = self.drop_bookkeeping_inner(match_key);
        if (removed_snapshots || removed_state) && self.publishes_flag {
            match_cache::bump_snapshot_generation();
        }
        self.sync_flag();
    }

    pub(crate) fn drop_bookkeeping(&mut self, match_key: MatchKey) {
        if self.drop_bookkeeping_inner(match_key) && self.publishes_flag {
            match_cache::bump_snapshot_generation();
        }
    }

    fn drop_bookkeeping_inner(&mut self, match_key: MatchKey) -> bool {
        let had_state = self.match_states.remove(&match_key).is_some();
        self.warned_duplicates
            .retain(|&(mp, seed, _)| (mp, seed) != match_key);
        self.logged_observe
            .retain(|&(mp, seed, _)| (mp, seed) != match_key);
        self.last_seen.remove(&match_key);
        had_state
    }

    pub(crate) fn match_owns_snapshots(&self, match_key: MatchKey) -> bool {
        let (mp, seed) = match_key;
        self.snapshots
            .range((mp, seed, 0)..=(mp, seed, usize::MAX))
            .next()
            .is_some()
    }

    pub(crate) fn finish_visit(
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

    pub(crate) fn stamp_visit(&mut self, match_key: MatchKey, stamp: u64) {
        if self.match_owns_snapshots(match_key) {
            self.last_seen.insert(match_key, stamp);
        } else {
            self.last_seen.remove(&match_key);
        }
    }

    pub(crate) fn evict_least_recently_seen(&mut self, keep_match: MatchKey) {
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
        if !evicted.is_empty() && self.publishes_flag {
            match_cache::bump_snapshot_generation();
        }
        for k in &evicted {
            self.last_seen.remove(k);
            self.match_states.remove(k);
        }
        self.warned_duplicates
            .retain(|&(mp, seed, _)| !evicted.contains(&(mp, seed)));
        self.logged_observe
            .retain(|&(mp, seed, _)| !evicted.contains(&(mp, seed)));
    }

    pub(crate) fn prune_if_oversized(&mut self, keep_match: MatchKey) {
        self.evict_least_recently_seen(keep_match);
        // Snapshot owners need their reuse markers for as long as the snapshots live.
        // Only non-owners share the 32-entry bookkeeping allowance.
        if self.match_states.len() > self.last_seen.len() + 32 {
            let before_states = self.match_states.len();
            self.match_states
                .retain(|&k, _| k == keep_match || self.last_seen.contains_key(&k));
            if self.match_states.len() != before_states && self.publishes_flag {
                match_cache::bump_snapshot_generation();
            }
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

pub(crate) fn store() -> &'static Mutex<HeroRuntimeStore> {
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

pub(crate) fn emit_info(custom_logger: Option<&Logger>, msg: &str) {
    if let Some(l) = custom_logger {
        l.info(msg);
    } else {
        logger::info(msg);
    }
}

pub(crate) fn emit_warn(custom_logger: Option<&Logger>, msg: &str) {
    if let Some(l) = custom_logger {
        l.warn(msg);
    } else {
        logger::warn(msg);
    }
}

pub(crate) struct HeroEvalInput {
    pub resolved: ResolvedHeroSpec,
    pub is_gk: bool,
    pub natural_attacker: bool,
    pub cur_raw_flair: i8,
    pub cur_ppm: u64,
    pub cur_flair_rolled: i32,
    pub cur_drib_rolled: i32,
    pub cur_ft_rolled: i32,
    pub cur_salt: i32,
    pub match_seed: u32,
    pub match_tick: i32,
    pub refresh_ticks: RefreshTicks,
    pub match_clock: i32,
    pub team_goals: i8,
    pub opp_goals: i8,
    pub on_ball: bool,
    pub crowd_pressure: i32,
    pub opps_within_radius: u8,
}

pub(crate) fn eval_hero_update(
    inp: HeroEvalInput,
    snapshot: &mut HeroSnapshot,
) -> Option<HeroUpdatePlan> {
    if inp.is_gk && !inp.resolved.allow_gk {
        return None;
    }

    snapshot::sync_refresh(
        snapshot,
        inp.refresh_ticks,
        (inp.cur_flair_rolled, inp.cur_drib_rolled, inp.cur_ft_rolled, inp.cur_salt),
        MP_REFRESH_PENDING_TICK,
    );

    let zm = inp.resolved.spec.zone_mask;
    let minute = if inp.match_clock >= 0 { inp.match_clock / 240 + 1 } else { 1 };
    let trailing = (zm & HERO_ZONE_TRAILING) != 0 && inp.team_goals < inp.opp_goals;
    let clutch75 = (zm & HERO_ZONE_CLUTCH75) != 0 && minute >= 75;
    let crowd = (zm & HERO_ZONE_CROWD_1VN) != 0
        && inp.on_ball
        && (inp.crowd_pressure >= 100 || inp.opps_within_radius >= 2);
    let zone_active = trailing || clutch75 || crowd;

    let raw_floor = inp.resolved.spec.raw_flair_floor.min(MAX_SAFE_HERO_RAW_FLAIR) as i8;
    let new_raw_flair = snapshot.apply_raw(inp.cur_raw_flair, raw_floor);

    let mut desired_ppm = inp.resolved.spec.ppm_mask;
    if inp.resolved.request_carry_pmro && inp.natural_attacker {
        desired_ppm |= HERO_PPM_PMRO;
    }
    let new_ppm = snapshot.apply_ppm(inp.cur_ppm, desired_ppm);

    let (raw_lo, raw_hi) = inp.resolved.spec.effective_flair_band(zone_active);
    let hi = raw_hi.clamp(0, MAX_SAFE_HERO_FLAIR_ROLLED);
    let lo = raw_lo.clamp(0, hi);
    let new_flair_rolled = if (lo..=hi).contains(&snapshot.orig_flair_rolled) {
        snapshot.orig_flair_rolled
    } else if (lo..=hi).contains(&inp.cur_flair_rolled) {
        inp.cur_flair_rolled
    } else {
        let span = (hi - lo + 1) as u64;
        let h = splitmix64(
            ((inp.match_seed as u64) << 32)
                ^ (((inp.refresh_ticks.t3_roll as u32) as u64) << 16)
                ^ (inp.resolved.uid as u64)
                ^ 0xF1A1_0001,
        );
        lo + (h % span) as i32
    };

    let drib_floor = inp.resolved.spec.drib_rolled_floor.clamp(0, MAX_SAFE_HERO_DRIB_FLOOR);
    let ft_floor = inp.resolved.spec.ft_rolled_floor.clamp(0, MAX_SAFE_HERO_FT_FLOOR);
    let new_drib_rolled = snapshot.orig_drib_rolled.max(drib_floor);
    let new_ft_rolled = snapshot.orig_ft_rolled.max(ft_floor);

    let p_lock = inp.resolved.spec.salt_lock_probability(zone_active);
    let (new_salt, salt_locked_this_tick) = if inp.on_ball && p_lock > 0.0 {
        let h_salt = splitmix64(
            ((inp.match_seed as u64) << 32)
                ^ (((inp.match_tick as u32) as u64) << 16)
                ^ (inp.resolved.uid as u64)
                ^ 0x5A17_0001,
        );
        let u = ((h_salt >> 11) as f64) * (1.0 / ((1u64 << 53) as f64));
        if u < p_lock {
            let rem = ((inp.match_tick as i64) + (snapshot.orig_salt as i64)).rem_euclid(3);
            let delta = ((3 - rem) % 3) as i32;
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

    let any_field_changed = new_raw_flair != inp.cur_raw_flair
        || new_ppm != inp.cur_ppm
        || new_flair_rolled != inp.cur_flair_rolled
        || new_drib_rolled != inp.cur_drib_rolled
        || new_ft_rolled != inp.cur_ft_rolled
        || new_salt != inp.cur_salt;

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
