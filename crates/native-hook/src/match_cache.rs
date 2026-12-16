pub mod layout;
mod mbi;

use std::cell::RefCell;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

use fm27_tuner_core::HeroConfig;

pub use layout::{
    HeroCandidate, HeroFastContext, HeroLookupResult, MAX_HERO_FAST, MatchHeader, StarCandidate,
};
use layout::{
    MATCH_AWAY_TEAM_OFFSET, MATCH_CLOCK_OFFSET, MATCH_FINISHED_MASK, MATCH_FINISHED_OFFSET,
    MATCH_HOME_TEAM_OFFSET, MATCH_SEED_OFFSET, MATCH_TICK_OFFSET, MP_UID_OFFSET,
    SHADOW_SIM_MATCH_SEED, TEAM_COUNT_OFFSET, TEAM_GOALS_OFFSET, TEAM_PLAYERS_OFFSET,
};
pub use mbi::{
    HandledHeroes, MAX_MATCH_SLOTS, MbiCache, clear_pressing_this_cache, ptr_plausible,
    read_pressing_match_ptr,
};

const TLS_CACHE_SLOTS: usize = 4;

static SNAPSHOT_GENERATION: AtomicU64 = AtomicU64::new(0);

#[inline]
pub fn snapshot_generation() -> u64 {
    SNAPSHOT_GENERATION.load(Ordering::Acquire)
}

#[inline]
pub fn bump_snapshot_generation() {
    SNAPSHOT_GENERATION.fetch_add(1, Ordering::Release);
}

enum HeroEntryState {
    Uncached,
    NoHeroes {
        cfg: Arc<HeroConfig>,
        snapshot_gen: u64,
    },
    Candidates {
        cfg: Arc<HeroConfig>,
        snapshot_gen: u64,
        count: usize,
        cands: [HeroCandidate; MAX_HERO_FAST],
    },
}

struct MatchCacheEntry {
    match_ptr: usize,
    match_seed: u32,
    home_ptr: usize,
    away_ptr: usize,
    home_count: i8,
    away_count: i8,
    last_tick: i32,
    lru_seq: u64,
    hero: HeroEntryState,
    star_valid: bool,
    star_gen: u64,
    star_snapshot_gen: u64,
    star_len: usize,
    star_cands: [StarCandidate; MAX_MATCH_SLOTS],
}

impl MatchCacheEntry {
    const fn empty() -> Self {
        Self {
            match_ptr: 0,
            match_seed: 0,
            home_ptr: 0,
            away_ptr: 0,
            home_count: 0,
            away_count: 0,
            last_tick: 0,
            lru_seq: 0,
            hero: HeroEntryState::Uncached,
            star_valid: false,
            star_gen: 0,
            star_snapshot_gen: 0,
            star_len: 0,
            star_cands: [StarCandidate {
                team_idx: 0,
                slot_idx: 0,
                player_ptr: 0,
                uid: 0,
            }; MAX_MATCH_SLOTS],
        }
    }

    fn reset(&mut self) {
        self.match_ptr = 0;
        self.hero = HeroEntryState::Uncached;
        self.star_valid = false;
        self.star_len = 0;
        self.lru_seq = 0;
    }

    fn matches_header(&self, h: MatchHeader) -> bool {
        self.match_ptr == h.match_ptr
            && self.match_seed == h.match_seed
            && self.home_ptr == h.home_ptr
            && self.away_ptr == h.away_ptr
            && self.home_count == h.home_count
            && self.away_count == h.away_count
            && h.match_tick >= self.last_tick
    }

    fn init_header(&mut self, h: MatchHeader, seq: u64) {
        if !self.matches_header(h) {
            self.reset();
            self.match_ptr = h.match_ptr;
            self.match_seed = h.match_seed;
            self.home_ptr = h.home_ptr;
            self.away_ptr = h.away_ptr;
            self.home_count = h.home_count;
            self.away_count = h.away_count;
        }
        self.last_tick = h.match_tick;
        self.lru_seq = seq;
    }
}

struct TlsMatchCache {
    slots: [MatchCacheEntry; TLS_CACHE_SLOTS],
    seq: u64,
}

impl TlsMatchCache {
    const fn new() -> Self {
        Self {
            slots: [
                MatchCacheEntry::empty(),
                MatchCacheEntry::empty(),
                MatchCacheEntry::empty(),
                MatchCacheEntry::empty(),
            ],
            seq: 0,
        }
    }

    fn next_seq(&mut self) -> u64 {
        self.seq = self.seq.wrapping_add(1);
        self.seq
    }

    fn find_slot(&self, match_ptr: usize) -> Option<usize> {
        self.slots.iter().position(|s| s.match_ptr == match_ptr)
    }

    fn upsert_slot(&mut self, h: MatchHeader) -> usize {
        let seq = self.next_seq();
        let idx = self.find_slot(h.match_ptr).unwrap_or_else(|| {
            self.slots
                .iter()
                .enumerate()
                .min_by_key(|(_, s)| if s.match_ptr == 0 { 0 } else { s.lru_seq })
                .map(|(i, _)| i)
                .unwrap_or(0)
        });
        self.slots[idx].init_header(h, seq);
        idx
    }
}

thread_local! {
    static MATCH_CACHE: RefCell<TlsMatchCache> = const { RefCell::new(TlsMatchCache::new()) };
}

// Observe the private role epoch's bump at this call site in isolated subprocess tests.
#[cfg(test)]
pub(crate) static EVICTION_BUMPS: AtomicU64 = AtomicU64::new(0);

pub fn evict_match(match_ptr: usize) {
    crate::role_isolation::bump_role_mbi_epoch();
    #[cfg(test)]
    EVICTION_BUMPS.fetch_add(1, Ordering::Relaxed);
    let _ = MATCH_CACHE.try_with(|cell| {
        if let Ok(mut cache) = cell.try_borrow_mut() {
            if let Some(idx) = cache.find_slot(match_ptr) {
                cache.slots[idx].reset();
            }
        }
    });
}

/// A readable count byte establishes team identity even if the roster is currently empty.
#[inline]
pub(crate) fn validated_team_ptr(ptr: usize, mbi: &mut MbiCache) -> Option<usize> {
    if !ptr_plausible(ptr as *const u8) {
        return None;
    }
    let count_addr = ptr.checked_add(TEAM_COUNT_OFFSET)?;
    mbi.is_readable(count_addr, 1).then_some(ptr)
}

unsafe fn validate_entry_live(entry: &MatchCacheEntry, match_ptr: *mut u8) -> Option<(u32, i32, i32)> {
    let finished = (unsafe { *match_ptr.add(MATCH_FINISHED_OFFSET) } & MATCH_FINISHED_MASK) != 0;
    if finished {
        clear_pressing_this_cache();
        return None;
    }
    let seed = unsafe { std::ptr::read_unaligned(match_ptr.add(MATCH_SEED_OFFSET) as *const u32) };
    if seed == SHADOW_SIM_MATCH_SEED || seed != entry.match_seed {
        return None;
    }
    let tick = unsafe { std::ptr::read_unaligned(match_ptr.add(MATCH_TICK_OFFSET) as *const i32) };
    let home = unsafe { std::ptr::read_unaligned(match_ptr.add(MATCH_HOME_TEAM_OFFSET) as *const usize) };
    let away = unsafe { std::ptr::read_unaligned(match_ptr.add(MATCH_AWAY_TEAM_OFFSET) as *const usize) };
    if home != entry.home_ptr || away != entry.away_ptr || tick < entry.last_tick {
        return None;
    }
    let mut mbi = MbiCache::new();
    validated_team_ptr(home, &mut mbi)?;
    validated_team_ptr(away, &mut mbi)?;
    let home_count = unsafe { *(home as *const u8).add(TEAM_COUNT_OFFSET).cast::<i8>() };
    let away_count = unsafe { *(away as *const u8).add(TEAM_COUNT_OFFSET).cast::<i8>() };
    if home_count != entry.home_count || away_count != entry.away_count {
        return None;
    }
    let clock = unsafe { std::ptr::read_unaligned(match_ptr.add(MATCH_CLOCK_OFFSET) as *const i32) };
    Some((seed, clock, tick))
}

unsafe fn verify_slot_ptr(team_ptr: usize, slot_idx: u8, expected_ptr: usize) -> bool {
    let slot_addr = (team_ptr as *const u8).wrapping_add(
        TEAM_PLAYERS_OFFSET + (slot_idx as usize) * std::mem::size_of::<usize>(),
    );
    unsafe { std::ptr::read_unaligned(slot_addr as *const usize) == expected_ptr }
}

pub unsafe fn lookup_hero_with<R>(
    match_ptr: *mut u8,
    cfg: &Arc<HeroConfig>,
    read_cands: impl FnOnce(HeroFastContext, &[HeroCandidate]) -> R,
) -> HeroLookupResult<R> {
    let mp = match_ptr as usize;
    MATCH_CACHE
        .try_with(|cell| {
            let Ok(mut cache) = cell.try_borrow_mut() else {
                return HeroLookupResult::Miss;
            };
            let Some(idx) = cache.find_slot(mp) else {
                return HeroLookupResult::Miss;
            };
            let Some((seed, clock, tick)) =
                (unsafe { validate_entry_live(&cache.slots[idx], match_ptr) })
            else {
                cache.slots[idx].reset();
                return HeroLookupResult::Miss;
            };
            let cur_gen = snapshot_generation();
            let seq = cache.next_seq();
            let slot = &mut cache.slots[idx];
            slot.last_tick = tick;
            slot.lru_seq = seq;

            match &slot.hero {
                HeroEntryState::Uncached => HeroLookupResult::Miss,
                HeroEntryState::NoHeroes { cfg: cached, snapshot_gen } => {
                    if *snapshot_gen == cur_gen && Arc::ptr_eq(cached, cfg) {
                        HeroLookupResult::NoHeroes
                    } else {
                        slot.hero = HeroEntryState::Uncached;
                        HeroLookupResult::Miss
                    }
                }
                HeroEntryState::Candidates { cfg: cached, snapshot_gen, count, cands } => {
                    if *snapshot_gen != cur_gen || !Arc::ptr_eq(cached, cfg) {
                        slot.hero = HeroEntryState::Uncached;
                        return HeroLookupResult::Miss;
                    }
                    let teams = [slot.home_ptr, slot.away_ptr];
                    let slice = &cands[..*count];
                    for c in slice {
                        if !unsafe { verify_slot_ptr(teams[c.team_idx as usize], c.slot_idx, c.player_ptr) } {
                            slot.reset();
                            return HeroLookupResult::Miss;
                        }
                        let live_uid = unsafe {
                            std::ptr::read_unaligned(
                                (c.player_ptr as *const u8).add(MP_UID_OFFSET) as *const u32,
                            )
                        };
                        if live_uid != c.uid {
                            slot.reset();
                            return HeroLookupResult::Miss;
                        }
                    }
                    let goals = [
                        unsafe { *(slot.home_ptr as *const u8).add(TEAM_GOALS_OFFSET).cast::<i8>() },
                        unsafe { *(slot.away_ptr as *const u8).add(TEAM_GOALS_OFFSET).cast::<i8>() },
                    ];
                    let ctx = HeroFastContext {
                        home_ptr: slot.home_ptr,
                        away_ptr: slot.away_ptr,
                        snapshot_gen: cur_gen,
                        match_seed: seed,
                        match_clock: clock,
                        match_tick: tick,
                        team_goals: goals,
                    };
                    HeroLookupResult::Candidates(read_cands(ctx, slice))
                }
            }
        })
        .unwrap_or(HeroLookupResult::Miss)
}

pub fn store_hero_no_heroes(header: MatchHeader, cfg: &Arc<HeroConfig>, snapshot_gen: u64) {
    if header.match_seed == SHADOW_SIM_MATCH_SEED {
        return;
    }
    let _ = MATCH_CACHE.try_with(|cell| {
        if let Ok(mut cache) = cell.try_borrow_mut() {
            let idx = cache.upsert_slot(header);
            cache.slots[idx].hero = HeroEntryState::NoHeroes {
                cfg: Arc::clone(cfg),
                snapshot_gen,
            };
        }
    });
}

pub fn store_hero_candidates(
    header: MatchHeader,
    cfg: &Arc<HeroConfig>,
    snapshot_gen: u64,
    count: usize,
    cands: [HeroCandidate; MAX_HERO_FAST],
) {
    if header.match_seed == SHADOW_SIM_MATCH_SEED {
        return;
    }
    let _ = MATCH_CACHE.try_with(|cell| {
        if let Ok(mut cache) = cell.try_borrow_mut() {
            let idx = cache.upsert_slot(header);
            cache.slots[idx].hero = HeroEntryState::Candidates {
                cfg: Arc::clone(cfg),
                snapshot_gen,
                count,
                cands,
            };
        }
    });
}

pub unsafe fn lookup_star_with<R>(
    match_ptr: *mut u8,
    levers_gen: u64,
    eval: impl FnOnce(u32, &[StarCandidate]) -> R,
) -> Option<R> {
    if levers_gen == 0 {
        return None;
    }
    let mp = match_ptr as usize;
    MATCH_CACHE
        .try_with(|cell| {
            let mut cache = cell.try_borrow_mut().ok()?;
            let idx = cache.find_slot(mp)?;
            if !cache.slots[idx].star_valid {
                return None;
            }
            let Some((seed, _clock, tick)) =
                (unsafe { validate_entry_live(&cache.slots[idx], match_ptr) })
            else {
                cache.slots[idx].reset();
                return None;
            };
            let cur_snap = snapshot_generation();
            let seq = cache.next_seq();
            let slot = &mut cache.slots[idx];
            if slot.star_gen != levers_gen || slot.star_snapshot_gen != cur_snap {
                slot.star_valid = false;
                return None;
            }
            let teams = [slot.home_ptr, slot.away_ptr];
            let slice = &slot.star_cands[..slot.star_len];
            for c in slice {
                if !unsafe { verify_slot_ptr(teams[c.team_idx as usize], c.slot_idx, c.player_ptr) } {
                    slot.reset();
                    return None;
                }
                let live_uid = unsafe {
                    std::ptr::read_unaligned(
                        (c.player_ptr as *const u8).add(MP_UID_OFFSET) as *const u32,
                    )
                };
                if live_uid != c.uid {
                    slot.reset();
                    return None;
                }
            }
            slot.last_tick = tick;
            slot.lru_seq = seq;
            Some(eval(seed, slice))
        })
        .ok()
        .flatten()
}

pub fn store_star_candidates(
    header: MatchHeader,
    levers_gen: u64,
    snapshot_gen: u64,
    count: usize,
    cands: [StarCandidate; MAX_MATCH_SLOTS],
) {
    if header.match_seed == SHADOW_SIM_MATCH_SEED || levers_gen == 0 {
        return;
    }
    let _ = MATCH_CACHE.try_with(|cell| {
        if let Ok(mut cache) = cell.try_borrow_mut() {
            let idx = cache.upsert_slot(header);
            let slot = &mut cache.slots[idx];
            slot.star_valid = true;
            slot.star_gen = levers_gen;
            slot.star_snapshot_gen = snapshot_gen;
            slot.star_len = count;
            slot.star_cands = cands;
        }
    });
}

#[cfg(test)]
mod tests;
