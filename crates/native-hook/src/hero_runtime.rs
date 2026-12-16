//! In-match Hero Mode Runtime — Per-UID ability-agnostic flair engine with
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
//! - `MATCH_PLAYER + 0x2378` (`i32`): `last_t3_roll_tick` (`0x18003dd80 @ 0x180040f07`; updated by PK shootouts `0x182938be0` too, never `-5000`)
//! - `MATCH_PLAYER + 0x237C` (`i32`): `last_refresh_tick` (`0x180033810`; `-5000` written by `0x1800b0550`)
//! - `MATCH_PLAYER + 0x23D2` (`u8`): active status (`matches!(status, 1 | 4 | 7)`)
//! - `MATCH_PLAYER + 0x23D5` (`u8`): `oppsWithinRadius` (strictly gated by on-ball check!)

use std::sync::Arc;
use std::sync::atomic::Ordering;

use fm27_tuner_core::{HeroConfig, HeroMode, ResolvedHeroSpec};

use crate::match_cache::layout::{
    ExtendedOffsets, MATCH_AWAY_TEAM_OFFSET, MATCH_FINISHED_MASK, MATCH_FINISHED_OFFSET,
    MATCH_HOME_TEAM_OFFSET, MATCH_SEED_OFFSET, MP_FLAIR_SIGNED_OFFSET, MP_GK_POS_OFFSET,
    MatchTickSource,
};
use crate::logger::Logger;
use crate::match_cache::{self, HandledHeroes, MbiCache, ptr_plausible};

pub use crate::match_cache::layout::{MATCH_CLOCK_OFFSET, MATCH_TICK_OFFSET, MP_POS_BLOCK_LEN};

/// `match_seed` the engine writes into the throwaway `MATCH` clones of its two shadow
/// simulators (`mov` of `0x020F933B` at `0x184C802AE` in `0x184C80240` and at `0x1832928BD`
/// in `0x183292860`). Hero Mode and Star Boost both skip these clones. Hero Mode still
/// discards any leaked shadow snapshots without writing to the clone.
pub use crate::match_cache::layout::SHADOW_SIM_MATCH_SEED;

mod fast_path;
mod probe;
mod scan;
mod snapshot;
mod state;
mod write_log;

pub use scan::{MP_UID_OFFSET, TEAM_GOALS_OFFSET};
pub(crate) use scan::collect_readonly_hero_exclusions;
use scan::{Teams, check_hero_player_rw, collect_hero_candidates};
pub use snapshot::{HeroSnapshot, RefreshTicks};
pub use state::{
    HeroRuntimeStats, HeroUpdatePlan, MP_REFRESH_PENDING_TICK, has_active_snapshots, hero_boosts,
    hero_stats, is_natural_attacker,
};
use state::{
    HERO_BOOSTS, HERO_DUP_SKIPS, HERO_OBSERVE_HITS, HERO_SALT_LOCKS, HeroEvalInput,
    MatchKey, PlayerSnapshotKey, TeamPtrPair, UidLogKey, emit_info, emit_warn, eval_hero_update, store,
};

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
    refresh_ticks: RefreshTicks,
    match_clock: i32,
    team_goals: i8,
    opp_goals: i8,
    on_ball: bool,
    crowd_pressure: i32,
    opps_within_radius: u8,
) -> Option<HeroUpdatePlan> {
    eval_hero_update(
        HeroEvalInput {
            resolved,
            is_gk,
            natural_attacker,
            cur_raw_flair,
            cur_ppm,
            cur_flair_rolled,
            cur_drib_rolled,
            cur_ft_rolled,
            cur_salt,
            match_seed,
            match_tick,
            refresh_ticks,
            match_clock,
            team_goals,
            opp_goals,
            on_ball,
            crowd_pressure,
            opps_within_radius,
        },
        snapshot,
    )
}

unsafe fn restore_player_from_snapshot(
    player_ptr: *mut u8,
    snap: HeroSnapshot,
    mbi: &mut MbiCache,
    ext: ExtendedOffsets,
) -> bool {
    let p_addr = player_ptr as usize;
    if !mbi.is_writable(p_addr + MP_FLAIR_SIGNED_OFFSET, 1)
        || !mbi.is_writable(p_addr + ext.mp_ppm, 8)
        || !mbi.is_readable(p_addr + ext.mp_last_t3_roll_tick, 8)
        || !mbi.is_writable(p_addr + ext.mp_flair_rolled, 4)
        || !mbi.is_writable(p_addr + ext.mp_drib_rolled, 8)
        || !mbi.is_writable(p_addr + ext.mp_salt, 4)
    {
        return false;
    }
    unsafe { fast_path::restore_verified_player(player_ptr, snap, ext) };
    true
}

struct HeroMatchHeader {
    match_seed: u32,
    match_clock: i32,
    match_tick: i32,
    finished: bool,
    home_ptr: usize,
    away_ptr: usize,
}

impl HeroMatchHeader {
    // Defer even the count-page queries until the caller has ruled out shadow clones.
    fn validated_teams(&self, mbi: &mut MbiCache) -> TeamPtrPair {
        TeamPtrPair {
            home: match_cache::validated_team_ptr(self.home_ptr, mbi),
            away: match_cache::validated_team_ptr(self.away_ptr, mbi),
        }
    }
}

unsafe fn read_match_header(match_ptr: *mut u8, mbi: &mut MbiCache) -> Option<HeroMatchHeader> {
    let base = match_ptr as usize;
    if !mbi.is_readable(base.checked_add(MATCH_SEED_OFFSET)?, 4)
        || !mbi.is_readable(base.checked_add(MATCH_HOME_TEAM_OFFSET)?, 16)
        || !mbi.is_readable(base.checked_add(MATCH_CLOCK_OFFSET)?, 4)
        || !mbi.is_readable(base.checked_add(MATCH_TICK_OFFSET)?, 4)
        || !mbi.is_readable(base.checked_add(MATCH_FINISHED_OFFSET)?, 1)
    {
        return None;
    }
    unsafe {
        Some(HeroMatchHeader {
            match_seed: match_ptr.add(MATCH_SEED_OFFSET).cast::<u32>().read_unaligned(),
            match_clock: match_ptr.add(MATCH_CLOCK_OFFSET).cast::<i32>().read_unaligned(),
            match_tick: match_ptr.add(MATCH_TICK_OFFSET).cast::<i32>().read_unaligned(),
            finished: *match_ptr.add(MATCH_FINISHED_OFFSET) & MATCH_FINISHED_MASK != 0,
            home_ptr: match_ptr.add(MATCH_HOME_TEAM_OFFSET).cast::<usize>().read_unaligned(),
            away_ptr: match_ptr.add(MATCH_AWAY_TEAM_OFFSET).cast::<usize>().read_unaligned(),
        })
    }
}

/// Restores all snapshotted heroes inside `match_ptr` (called when `DISABLED` latches,
/// match finishes, or `hero_mode` switches to `off`).
///
/// # Safety
/// Every memory access is validated with `VirtualQuery` (`range_readable` / `range_writable`).
pub unsafe fn restore_match_if_needed(match_ptr: *mut u8, custom_logger: Option<&Logger>) -> usize {
    if crate::match_cache::layout::active_extended_offsets().is_none() {
        return 0;
    }
    if !has_active_snapshots() || !ptr_plausible(match_ptr) {
        return 0;
    }
    let off_cfg = HeroConfig::default();
    let mut restored = 0usize;
    let _ = unsafe {
        apply_hero_mode_to_match_inner(
            match_ptr,
            &off_cfg,
            None,
            MatchTickSource::Pressing,
            true,
            &mut restored,
            custom_logger,
        )
    };
    restored
}

pub(crate) unsafe fn apply_in_match_heroes(
    match_ptr: *mut u8,
    heroes: Option<&Arc<HeroConfig>>,
    source: MatchTickSource,
    custom_logger: Option<&Logger>,
) -> HandledHeroes {
    let Some(cfg) = heroes else {
        unsafe { restore_match_if_needed(match_ptr, custom_logger) };
        return HandledHeroes::new();
    };
    unsafe {
        apply_hero_mode_to_match_inner(
            match_ptr, cfg, Some(cfg), source, false, &mut 0, custom_logger,
        )
    }
}

unsafe fn apply_hero_mode_to_match_inner(
    match_ptr: *mut u8,
    hero_cfg: &HeroConfig,
    shared_cfg: Option<&Arc<HeroConfig>>,
    source: MatchTickSource,
    force_restore_only: bool,
    restored_out: &mut usize,
    custom_logger: Option<&Logger>,
) -> HandledHeroes {
    let Some(ext) = crate::match_cache::layout::active_extended_offsets() else {
        return HandledHeroes::new();
    };
    if !ptr_plausible(match_ptr) {
        return HandledHeroes::new();
    }
    let runtime_active = hero_cfg.is_runtime_active();
    if let Some(cfg) = shared_cfg
        && runtime_active
        && !force_restore_only
        && hero_cfg.mode != HeroMode::Off
    {
        if let fast_path::FastHeroVisit::Done(handled) =
            unsafe { fast_path::try_fast_hero_visit(match_ptr, cfg, source, custom_logger, ext) }
        {
            return handled;
        }
    }

    let base = match_ptr as usize;
    let mut mbi = MbiCache::new();
    let Some(header) = (unsafe { read_match_header(match_ptr, &mut mbi) }) else {
        return HandledHeroes::new();
    };
    let HeroMatchHeader { match_seed, match_clock, match_tick, finished, .. } = header;
    if match_seed == SHADOW_SIM_MATCH_SEED {
        if has_active_snapshots() {
            store()
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .drop_match_unrestored((base, match_seed));
        }
        return HandledHeroes::new();
    }
    if finished {
        match_cache::evict_match(base);
        match_cache::clear_pressing_this_cache();
    }
    let restore_only = force_restore_only || finished || hero_cfg.mode == HeroMode::Off;
    let match_key: MatchKey = (base, match_seed);
    let header_teams = header.validated_teams(&mut mbi);

    let mut lock_counted = false;
    if !runtime_active {
        let mut guard = store().lock().unwrap_or_else(|e| e.into_inner());
        probe::inc_lock();
        lock_counted = true;
        // Includes restore_match_if_needed: reject a reused MATCH before even looking up owners.
        guard.drop_other_seeds_unrestored(base, match_seed);
        if guard.drop_if_reused(match_key, match_tick, header_teams) {
            return HandledHeroes::new();
        }
        if !guard.match_owns_snapshots(match_key) {
            guard.drop_bookkeeping(match_key);
            return HandledHeroes::new();
        }
    }

    let teams = unsafe { Teams::from_validated_ptrs(header_teams) };
    let (scanned_buf, scanned_len, team_goals) = unsafe { teams.scan(&mut mbi, ext) };
    let scanned = &scanned_buf[..scanned_len];
    let batch = unsafe { collect_hero_candidates(scanned, hero_cfg, restore_only, &mut mbi, ext) };

    let mut guard = store().lock().unwrap_or_else(|e| e.into_inner());
    if lock_counted {
        probe::inc_scan();
    } else {
        probe::inc_lock_and_scan();
    }
    // Check reuse under the same lock as every snapshot lookup, including after a rescan.
    let is_new_tick = guard.begin_tick(
        match_key,
        match_tick,
        header_teams,
        !restore_only && batch.listed,
        !batch.active_uid_counts.is_empty(),
    );
    let owns_snapshots_before = guard.match_owns_snapshots(match_key);

    guard.visit_counter += 1;
    let visit_stamp = guard.visit_counter;
    probe::record_tick_counter(
        guard.match_states.get(&match_key).and_then(|st| st.counted_tick.map(|t| (match_key, t))),
    );

    let mut handled_heroes = HandledHeroes::new();
    let mut first_write = None;

    for sp in scanned {
        let snap_key: PlayerSnapshotKey = (base, match_seed, sp.player_ptr as usize);
        let uid_key: UidLogKey = (base, match_seed, sp.uid);
        guard.drop_snapshot_of_other_uid(snap_key, sp.uid);
        let is_active = sp.is_active();
        let resolved_opt = if restore_only {
            None
        } else {
            hero_cfg.resolve_player(sp.uid)
        };

        let is_dup_conflict = resolved_opt.is_some() && is_active && batch.is_duplicate(sp.uid);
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

        let should_apply_on =
            !restore_only && hero_cfg.mode == HeroMode::On && is_active && resolved_opt.is_some() && !is_dup_conflict;

        if !should_apply_on {
            if let Some(snap) = guard.remove_snapshot(&snap_key) {
                if unsafe { restore_player_from_snapshot(sp.player_ptr, snap, &mut mbi, ext) } {
                    *restored_out += 1;
                }
            }
        }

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
                let ca = if mbi.is_readable(p_addr + ext.mp_ca, 2) {
                    unsafe { sp.player_ptr.add(ext.mp_ca).cast::<u16>().read_unaligned() }
                } else {
                    0
                };
                let on_ball = if mbi.is_readable(p_addr + ext.mp_ball_carrier, size_of::<usize>()) {
                    unsafe { sp.player_ptr.add(ext.mp_ball_carrier).cast::<usize>().read_unaligned() == p_addr }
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
        if !check_hero_player_rw(&mut mbi, p_addr, ext) {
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
            if let Some(snap) = guard.remove_snapshot(&snap_key) {
                if unsafe { restore_player_from_snapshot(sp.player_ptr, snap, &mut mbi, ext) } {
                    *restored_out += 1;
                }
            }
            continue;
        }

        handled_heroes.push(p_addr);

        let cur_raw_flair = unsafe { *(sp.player_ptr.add(MP_FLAIR_SIGNED_OFFSET) as *const i8) };
        let cur_ppm = unsafe { sp.player_ptr.add(ext.mp_ppm).cast::<u64>().read_unaligned() };
        let cur_flair_rolled = unsafe { sp.player_ptr.add(ext.mp_flair_rolled).cast::<i32>().read_unaligned() };
        let cur_drib_rolled = unsafe { sp.player_ptr.add(ext.mp_drib_rolled).cast::<i32>().read_unaligned() };
        let cur_ft_rolled = unsafe { sp.player_ptr.add(ext.mp_ft_rolled).cast::<i32>().read_unaligned() };
        let cur_salt = unsafe { sp.player_ptr.add(ext.mp_salt).cast::<i32>().read_unaligned() };
        let carrier_ptr = unsafe { sp.player_ptr.add(ext.mp_ball_carrier).cast::<usize>().read_unaligned() };
        let on_ball = carrier_ptr == p_addr;
        let crowd_pressure = if on_ball {
            unsafe {
                sp.player_ptr.add(ext.mp_crowd_pressure).cast::<i32>().read_unaligned()
            }
        } else {
            0
        };
        let opps_within_radius = if on_ball {
            unsafe { *sp.player_ptr.add(ext.mp_opps_radius) }
        } else {
            0
        };
        let refresh_ticks = unsafe { snapshot::read_refresh_ticks(sp.player_ptr, ext) };

        let snapshot = guard.get_or_insert_snapshot(
            snap_key,
            HeroSnapshot {
                uid: sp.uid,
                orig_raw_flair: cur_raw_flair,
                last_raw_flair: None,
                owned_ppm: 0,
                orig_flair_rolled: cur_flair_rolled,
                orig_drib_rolled: cur_drib_rolled,
                orig_ft_rolled: cur_ft_rolled,
                orig_salt: cur_salt,
                last_t3_roll_tick: refresh_ticks.t3_roll,
                last_refresh_tick: refresh_ticks.t2_refresh,
                salt_modified: false,
            },
        );
        let first_raw_write = snapshot.last_raw_flair.is_none();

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
            refresh_ticks,
            match_clock,
            my_goals,
            opp_goals,
            on_ball,
            crowd_pressure,
            opps_within_radius,
        ) {
            if plan.new_raw_flair != cur_raw_flair {
                if first_raw_write {
                    unsafe {
                        ensure_role_isolation_snapshot_before_raw_write(
                            sp.player_ptr,
                            sp.uid,
                            snapshot.orig_raw_flair,
                        );
                    }
                }
                unsafe {
                    *(sp.player_ptr.add(MP_FLAIR_SIGNED_OFFSET) as *mut i8) = plan.new_raw_flair;
                }
            }
            if plan.new_ppm != cur_ppm {
                unsafe {
                    std::ptr::write_unaligned(
                        sp.player_ptr.add(ext.mp_ppm) as *mut u64,
                        plan.new_ppm,
                    );
                }
            }
            if plan.new_flair_rolled != cur_flair_rolled {
                unsafe {
                    std::ptr::write_unaligned(
                        sp.player_ptr.add(ext.mp_flair_rolled) as *mut i32,
                        plan.new_flair_rolled,
                    );
                }
            }
            if plan.new_drib_rolled != cur_drib_rolled {
                unsafe {
                    std::ptr::write_unaligned(
                        sp.player_ptr.add(ext.mp_drib_rolled) as *mut i32,
                        plan.new_drib_rolled,
                    );
                }
            }
            if plan.new_ft_rolled != cur_ft_rolled {
                unsafe {
                    std::ptr::write_unaligned(
                        sp.player_ptr.add(ext.mp_ft_rolled) as *mut i32,
                        plan.new_ft_rolled,
                    );
                }
            }
            if plan.new_salt != cur_salt {
                unsafe {
                    std::ptr::write_unaligned(
                        sp.player_ptr.add(ext.mp_salt) as *mut i32,
                        plan.new_salt,
                    );
                }
            }

            if plan.any_field_changed {
                first_write.get_or_insert((sp.uid, resolved.preset, plan, on_ball));
                if is_new_tick {
                    HERO_BOOSTS.fetch_add(1, Ordering::Relaxed);
                    if plan.salt_locked_this_tick {
                        HERO_SALT_LOCKS.fetch_add(1, Ordering::Relaxed);
                    }
                }
            }
        }
    }

    guard.finish_visit(match_key, restore_only, runtime_active, visit_stamp);
    let can_cache_no_heroes =
        !batch.listed && !owns_snapshots_before && !guard.match_owns_snapshots(match_key);
    let can_cache_cands = batch.listed
        && batch.all_rw_ok
        && !batch.overflow
        && batch.cand_len > 0
        && guard.all_match_snapshots_in(match_key, &batch.cand_ptrs[..batch.cand_len]);
    let snap_gen_after = match_cache::snapshot_generation();
    let should_log_write = first_write.is_some() && guard.write_log.record(source);
    drop(guard);

    if let Some(cfg) = shared_cfg
        && !restore_only
        && runtime_active
        && teams.complete(scanned_len)
        && let Some(header) = teams.header(base, match_seed, match_tick)
    {
        if can_cache_no_heroes {
            match_cache::store_hero_no_heroes(header, cfg, snap_gen_after);
        } else if can_cache_cands {
            match_cache::store_hero_candidates(
                header,
                cfg,
                snap_gen_after,
                batch.cand_len,
                batch.cands,
            );
        }
    }

    if should_log_write && let Some((uid, preset, plan, on_ball)) = first_write {
        let total = hero_boosts();
        let msg = format!(
            "Hero Mode [{}] UID {} ({}) rolled={} drib={} ft={} raw_flair={} zone={} on_ball={} salt_lock={} (total_hero_boosts={total})",
            source.as_str(),
            uid,
            preset.as_str(),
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
    handled_heroes
}

#[cfg(test)]
pub unsafe fn apply_hero_mode_to_match(
    match_ptr: *mut u8,
    hero_cfg: &HeroConfig,
    source: MatchTickSource,
    custom_logger: Option<&Logger>,
) -> Vec<usize> {
    if !hero_cfg.is_runtime_active() && !has_active_snapshots() {
        return Vec::new();
    }
    let mut _restored = 0usize;
    unsafe {
        apply_hero_mode_to_match_inner(
            match_ptr,
            hero_cfg,
            None,
            source,
            false,
            &mut _restored,
            custom_logger,
        )
        .to_vec()
    }
}

/// Captures the 69-byte pre-boost attribute block from `player_ptr + MP_GK_POS_OFFSET` on a
/// Hero player's first in-match `MP_FLAIR_SIGNED_OFFSET` write and registers it into Option C's
/// snapshot registry only if absent (never overwriting an existing pre-remap `vtable[20]` snapshot).
///
/// # Safety
/// `player_ptr + MP_GK_POS_OFFSET` must be verified readable for [`crate::hook::ATTR_BLOCK_LEN`]
/// bytes (guaranteed by `scan::check_hero_player_rw`).
pub(super) unsafe fn ensure_role_isolation_snapshot_before_raw_write(
    player_ptr: *const u8,
    uid: u32,
    orig_raw_flair: i8,
) {
    let mut pre_block = [0u8; crate::hook::ATTR_BLOCK_LEN];
    unsafe {
        std::ptr::copy_nonoverlapping(
            player_ptr.add(MP_GK_POS_OFFSET),
            pre_block.as_mut_ptr(),
            crate::hook::ATTR_BLOCK_LEN,
        );
    }
    pre_block[crate::role_isolation::ATTR_IDX_FLAIR] = orig_raw_flair as u8;
    let _ = crate::role_isolation::ensure_vanilla_snapshot_for_player(uid, &pre_block);
}

#[cfg(test)]
pub(crate) use tests::hookfix_tests::isolated_store;

#[cfg(test)]
mod tests {
    pub(super) mod hookfix_tests;
    mod pk_refresh_tests;

    use std::collections::BTreeSet;

    use super::*;
    use super::probe::{VISIT_PROBE, VisitProbe};
    use super::state::{HeroRuntimeStore, MAX_SNAPSHOTS};
    use crate::flair_boost::math::splitmix64;
    use fm27_tuner_core::HERO_PPM_PMRO;
    #[cfg(windows)]
    use crate::win32;

    #[cfg(windows)]
    use crate::memory::{is_range_readable as range_readable, is_range_writable as range_writable};
    use crate::match_cache::layout::{
        ExtendedLayoutVersion, MP_BALL_CARRIER_OFFSET, MP_CA_OFFSET,
        MP_CURRENT_REP_OFFSET, MP_DRIB_ROLLED_OFFSET, MP_EFF_FLAIR_OFFSET, MP_FLAIR_ROLLED_OFFSET,
        MP_FT_ROLLED_OFFSET, MP_LAST_REFRESH_TICK_OFFSET, MP_LAST_T3_ROLL_TICK_OFFSET, MP_PA_OFFSET,
        MP_PPM_OFFSET, MP_SALT_OFFSET, MP_STATUS_OFFSET, ScopedExtendedLayout, TEAM_COUNT_OFFSET,
        TEAM_PLAYERS_OFFSET,
    };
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
        p[MP_GK_POS_OFFSET + 9] = lw_pos;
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
        p[MP_LAST_T3_ROLL_TICK_OFFSET..MP_LAST_T3_ROLL_TICK_OFFSET + 4]
            .copy_from_slice(&480i32.to_le_bytes());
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
    fn hero_runtime_applies_and_restores_at_27_2_1_offsets_without_touching_27_2_0_slots() {
        let _layout = ScopedExtendedLayout::new(ExtendedLayoutVersion::Fm27_2_1);
        let (uid, seed) = (2_001_272_101, 0x2721_0001);
        let mut p = make_hero_player(uid, 1, 1, 20, 20, HERO_PPM_PMOO, 70, 8, 3, 2, 10000);
        set_on_ball(&mut p, true);
        // Build the shifted fixture independently of the runtime offset table.
        const SHIFT: usize = 0x20;
        p.copy_within(MP_PPM_OFFSET..=MP_STATUS_OFFSET, MP_PPM_OFFSET - SHIFT);
        p[MP_STATUS_OFFSET] = 0;
        let sentinels = [
            (MP_PPM_OFFSET, 8),
            (MP_FLAIR_ROLLED_OFFSET, 4),
            (MP_DRIB_ROLLED_OFFSET, 4),
            (MP_FT_ROLLED_OFFSET, 4),
            (MP_SALT_OFFSET, 4),
        ];
        for (off, len) in sentinels {
            p[off..off + len].fill(0xA5);
        }
        let vanilla = p.clone();
        let mut players = vec![p];
        let (_home, _away, mut m) = make_team_and_match(&mut players, 0, 1, seed, 1, 200);
        let mut cfg = overload_on_cfg(uid);
        cfg.players[0].rare_prob_override = Some(100);
        let handled = unsafe {
            apply_hero_mode_to_match(m.as_mut_ptr(), &cfg, MatchTickSource::Pressing, None)
        };
        let p = &players[0];
        assert_eq!(handled, vec![p.as_ptr() as usize]);
        assert_eq!(p[MP_FLAIR_SIGNED_OFFSET], 98);
        assert_ne!(read_u64(p, MP_PPM_OFFSET - SHIFT) & HERO_PPM_PMTT, 0);
        assert!((100..=105).contains(&read_i32(p, MP_FLAIR_ROLLED_OFFSET - SHIFT)));
        assert_eq!(read_i32(p, MP_DRIB_ROLLED_OFFSET - SHIFT), 30);
        assert_eq!(read_i32(p, MP_FT_ROLLED_OFFSET - SHIFT), 6);
        assert_eq!(read_i32(p, MP_SALT_OFFSET - SHIFT), 10001);
        let snap = snapshot_at(first_player_key(&m, seed, &players)).unwrap();
        assert_eq!((snap.last_t3_roll_tick, snap.last_refresh_tick), (480, 480));
        for (off, len) in sentinels {
            assert_eq!(&p[off..off + len], &vanilla[off..off + len]);
        }

        cfg.mode = HeroMode::Off;
        set_tick(&mut m, 2);
        let handled = unsafe {
            apply_hero_mode_to_match(m.as_mut_ptr(), &cfg, MatchTickSource::Pressing, None)
        };
        assert!(handled.is_empty());
        assert_eq!(players[0], vanilla);
        assert!(!match_has_snapshots((m.as_ptr() as usize, seed)));
    }

    #[test]
    fn hero_runtime_fails_closed_when_extended_layout_is_unsupported() {
        let _layout = ScopedExtendedLayout::new(ExtendedLayoutVersion::Unsupported);
        let (uid, seed) = (2_001_272_102, 0x2721_0002);
        let mut players = vec![make_hero_player(uid, 1, 1, 20, 20, 0, 70, 8, 3, 2, 10000)];
        let (home, away, mut m) = make_team_and_match(&mut players, 0, 1, seed, 1, 200);
        let before = (players.clone(), home.clone(), away.clone(), m.clone());
        let cfg = overload_on_cfg(uid);
        take_probe();
        let handled = unsafe {
            apply_hero_mode_to_match(m.as_mut_ptr(), &cfg, MatchTickSource::Pressing, None)
        };
        assert!(handled.is_empty());
        assert_eq!(unsafe { restore_match_if_needed(m.as_mut_ptr(), None) }, 0);
        assert_eq!(take_probe().scans, 0);
        assert_eq!(entries_of((m.as_ptr() as usize, seed)), NOTHING_LEFT);
        assert_eq!((players, home, away, m), before);
    }

    #[test]
    fn low_ca_hero_lifts_above_t3_locks_salt_only_on_ball_and_restores_cleanly() {
        let mut players = vec![
            make_hero_player(2000777001, 1, 1, 20, 20, HERO_PPM_PMOO, 70, 8, 3, 2, 10001),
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
        entry.rare_prob_override = Some(100);
        cfg.players.push(entry);

        let handled = unsafe {
            apply_hero_mode_to_match(m.as_mut_ptr(), &cfg, MatchTickSource::Pressing, None)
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
        let ppm = read_u64(&players[0], MP_PPM_OFFSET);
        assert_eq!(
            ppm,
            HERO_PPM_PMOO | HERO_PPM_PMTT | HERO_PPM_PMBM | HERO_PPM_PMPO | HERO_PPM_PMRO
        );
        assert_eq!(players[1][MP_FLAIR_SIGNED_OFFSET] as i8, 20);
        assert_eq!(read_i32(&players[1], MP_FLAIR_ROLLED_OFFSET), 8);

        set_on_ball(&mut players[0], false);
        m[MATCH_TICK_OFFSET..MATCH_TICK_OFFSET + 4].copy_from_slice(&1i32.to_le_bytes());
        let _ = unsafe {
            apply_hero_mode_to_match(m.as_mut_ptr(), &cfg, MatchTickSource::Pressing, None)
        };
        assert_eq!(read_i32(&players[0], MP_SALT_OFFSET), 10001);

        cfg.players[0] = HeroPlayerEntry::new(2000777001, HeroPresetKind::Steady);
        m[MATCH_TICK_OFFSET..MATCH_TICK_OFFSET + 4].copy_from_slice(&2i32.to_le_bytes());
        let _ = unsafe {
            apply_hero_mode_to_match(m.as_mut_ptr(), &cfg, MatchTickSource::Pressing, None)
        };
        let downgraded_rolled = read_i32(&players[0], MP_FLAIR_ROLLED_OFFSET);
        assert!(
            (64..=80).contains(&downgraded_rolled),
            "hot-downgrade must remap into [64..=80], got {downgraded_rolled}"
        );
        assert_eq!(read_i32(&players[0], MP_DRIB_ROLLED_OFFSET), 6);
        assert_eq!(read_i32(&players[0], MP_FT_ROLLED_OFFSET), 6);
        assert_eq!(read_u64(&players[0], MP_PPM_OFFSET), HERO_PPM_PMOO);

        cfg.mode = HeroMode::Off;
        m[MATCH_TICK_OFFSET..MATCH_TICK_OFFSET + 4].copy_from_slice(&3i32.to_le_bytes());
        let handled_off = unsafe {
            apply_hero_mode_to_match(m.as_mut_ptr(), &cfg, MatchTickSource::Pressing, None)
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
            make_hero_player(2000888001, 1, 1, 20, 30, 0, 80, 10, 4, 3, 501),
            make_hero_player(2000888002, 1, 1, 5, 30, 0, 80, 10, 4, 3, 502),
        ];
        let (_home, _away, mut m) = make_team_and_match(&mut players, 0, 0, 0xCAFE_1111, 10, 1000);

        let mut cfg = HeroConfig {
            mode: HeroMode::Observe,
            ..HeroConfig::default()
        };
        cfg.players
            .push(HeroPlayerEntry::new(2000888001, HeroPresetKind::Showman));
        let mut p2 = HeroPlayerEntry::new(2000888002, HeroPresetKind::Showman);
        p2.carry = true;
        cfg.players.push(p2);

        let handled_obs = unsafe {
            apply_hero_mode_to_match(m.as_mut_ptr(), &cfg, MatchTickSource::Pressing, None)
        };
        assert!(handled_obs.is_empty());
        assert_eq!(read_i32(&players[2], MP_FLAIR_ROLLED_OFFSET), 10);

        cfg.mode = HeroMode::On;
        m[MATCH_TICK_OFFSET..MATCH_TICK_OFFSET + 4].copy_from_slice(&11i32.to_le_bytes());
        let handled_on = unsafe {
            apply_hero_mode_to_match(m.as_mut_ptr(), &cfg, MatchTickSource::Pressing, None)
        };
        assert_eq!(handled_on, vec![players[2].as_ptr() as usize]);
        assert_eq!(read_i32(&players[0], MP_FLAIR_ROLLED_OFFSET), 10);
        assert_eq!(read_i32(&players[1], MP_FLAIR_ROLLED_OFFSET), 10);
        let p2_rolled = read_i32(&players[2], MP_FLAIR_ROLLED_OFFSET);
        assert!((85..=100).contains(&p2_rolled));
        assert_eq!(read_u64(&players[2], MP_PPM_OFFSET) & HERO_PPM_PMRO, 0);

        m[MATCH_FINISHED_OFFSET] = MATCH_FINISHED_MASK;
        let _ = unsafe {
            apply_hero_mode_to_match(m.as_mut_ptr(), &cfg, MatchTickSource::Pressing, None)
        };
        assert_eq!(players[2][MP_FLAIR_SIGNED_OFFSET] as i8, 30);
    }

    #[test]
    fn off_ball_crowd_pressure_never_triggers_zone_and_gk_requires_opt_in() {
        let mut snap = HeroSnapshot {
            uid: 9999,
            orig_raw_flair: 30,
            last_raw_flair: None,
            owned_ppm: 0,
            orig_flair_rolled: 10,
            orig_drib_rolled: 4,
            orig_ft_rolled: 4,
            orig_salt: 1234,
            last_t3_roll_tick: 480,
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

        assert!(compute_hero_update(
            resolved, true, false, 30, 0, 10, 4, 4, 1234, &mut snap, 1, 50,
            RefreshTicks::same(480), 100, 0, 0, true, 200, 3
        )
        .is_none());

        let plan = compute_hero_update(
            resolved, false, true, 30, 0, 10, 4, 4, 1234, &mut snap, 1, 50,
            RefreshTicks::same(480), 100, 0, 0, false, 200, 3,
        )
        .unwrap();
        assert!(!plan.zone_active);
        assert_eq!(plan.new_salt, 1234);

        let plan_on = compute_hero_update(
            resolved, false, true, 30, 0, 10, 4, 4, 1234, &mut snap, 1, 50,
            RefreshTicks::same(480), 100, 0, 0, true, 137, 2,
        )
        .unwrap();
        assert!(plan_on.zone_active);
    }

    #[test]
    fn duplicate_uid_active_and_bench_snapshots_stay_isolated_per_player_ptr() {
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

        let handled = unsafe {
            apply_hero_mode_to_match(m.as_mut_ptr(), &cfg, MatchTickSource::Pressing, None)
        };
        assert_eq!(handled, vec![players[0].as_ptr() as usize]);
        assert_eq!(players[0][MP_FLAIR_SIGNED_OFFSET] as i8, 98);
        assert_eq!(players[1][MP_FLAIR_SIGNED_OFFSET] as i8, 55);
        assert_eq!(read_u64(&players[1], MP_PPM_OFFSET), HERO_PPM_PMBM);

        players[1][MP_STATUS_OFFSET] = 1;
        m[MATCH_TICK_OFFSET..MATCH_TICK_OFFSET + 4].copy_from_slice(&2i32.to_le_bytes());
        let handled_dup = unsafe {
            apply_hero_mode_to_match(m.as_mut_ptr(), &cfg, MatchTickSource::Pressing, None)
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
        entry.rare_prob_override = Some(100);
        cfg.players.push(entry);

        let _ = unsafe {
            apply_hero_mode_to_match(m.as_mut_ptr(), &cfg, MatchTickSource::Pressing, None)
        };
        let locked_salt = read_i32(&players[0], MP_SALT_OFFSET);
        assert_eq!((2 + locked_salt).rem_euclid(3), 0);

        let mut steady = HeroPlayerEntry::new(2000999002, HeroPresetKind::Steady);
        steady.ft_floor_override = Some(4);
        cfg.players[0] = steady;
        m[MATCH_TICK_OFFSET..MATCH_TICK_OFFSET + 4].copy_from_slice(&3i32.to_le_bytes());
        let _ = unsafe {
            apply_hero_mode_to_match(m.as_mut_ptr(), &cfg, MatchTickSource::Pressing, None)
        };
        assert_eq!(read_i32(&players[0], MP_FLAIR_ROLLED_OFFSET), 70);
        assert_eq!(read_i32(&players[0], MP_DRIB_ROLLED_OFFSET), 6);
        assert_eq!(read_i32(&players[0], MP_FT_ROLLED_OFFSET), 4);

        cfg.players[0] = HeroPlayerEntry::new(2000999002, HeroPresetKind::Overload);
        cfg.players[0].rare_prob_override = Some(100);
        m[MATCH_TICK_OFFSET..MATCH_TICK_OFFSET + 4].copy_from_slice(&4i32.to_le_bytes());
        let _ = unsafe {
            apply_hero_mode_to_match(m.as_mut_ptr(), &cfg, MatchTickSource::Pressing, None)
        };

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
            apply_hero_mode_to_match(m.as_mut_ptr(), &cfg, MatchTickSource::Pressing, None)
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
            apply_hero_mode_to_match(m.as_mut_ptr(), &cfg, MatchTickSource::Pressing, None)
        };
        assert_eq!(players[0][MP_FLAIR_SIGNED_OFFSET] as i8, 98);
        let p_key = first_player_key(&m, 0x0B50_0001, &players);
        assert_eq!(
            snapshot_at(p_key).map(|s| s.uid),
            Some(2001000001),
            "A's snapshot must exist at P before P is reused"
        );

        let reused_ppm = HERO_PPM_PMBM | HERO_PPM_PMTT;
        let reused = make_hero_player(2001000002, 1, 1, 20, 98, reused_ppm, 80, 20, 7, 5, 701);
        let p_before = players[0].as_ptr();
        players[0].copy_from_slice(&reused);
        assert_eq!(players[0].as_ptr(), p_before);

        set_tick(&mut m, 2);
        let _ = unsafe {
            apply_hero_mode_to_match(m.as_mut_ptr(), &cfg, MatchTickSource::Pressing, None)
        };
        assert_eq!(players[0][MP_FLAIR_SIGNED_OFFSET] as i8, 98);
        assert_eq!(read_u64(&players[0], MP_PPM_OFFSET), reused_ppm);
        assert!(players[0] == reused, "B's buffer must stay byte-for-byte untouched");
        assert!(!match_has_snapshots((m.as_ptr() as usize, 0x0B50_0001)));
    }

    #[test]
    fn reused_player_buffer_with_other_hero_uid_captures_its_own_vanilla_baseline() {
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
            apply_hero_mode_to_match(m.as_mut_ptr(), &cfg, MatchTickSource::Pressing, None)
        };
        assert_eq!(players[0][MP_FLAIR_SIGNED_OFFSET] as i8, 98);

        let reused = make_hero_player(2001000012, 1, 1, 20, 70, HERO_PPM_PMBM, 80, 20, 7, 5, 711);
        players[0].copy_from_slice(&reused);
        set_tick(&mut m, 2);
        let _ = unsafe {
            apply_hero_mode_to_match(m.as_mut_ptr(), &cfg, MatchTickSource::Pressing, None)
        };
        assert_eq!(read_u64(&players[0], MP_PPM_OFFSET) & HERO_PPM_PMOO, 0);
        assert_eq!(players[0][MP_FLAIR_SIGNED_OFFSET] as i8, 98, "hero C must be boosted");
        let c_snap = snapshot_at(first_player_key(&m, 0x0B50_0002, &players))
            .expect("hero C must own the snapshot at P");
        assert_eq!(c_snap.uid, 2001000012);
        assert_eq!(c_snap.orig_raw_flair, 70);
        assert_eq!(c_snap.ppm_restore(read_u64(&players[0], MP_PPM_OFFSET)), Some(HERO_PPM_PMBM));
        assert_eq!(c_snap.ppm_restore(HERO_PPM_PMBM), None);
        assert_eq!(
            c_snap.owned_ppm,
            cfg.resolve_player(c_snap.uid).unwrap().spec.ppm_mask & !HERO_PPM_PMBM
        );

        cfg.mode = HeroMode::Off;
        set_tick(&mut m, 3);
        let _ = unsafe {
            apply_hero_mode_to_match(m.as_mut_ptr(), &cfg, MatchTickSource::Pressing, None)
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
        let mut backing = vec![0u8; LEN + 0x1000];
        let p = (backing.as_mut_ptr() as usize + 0xFFF) & !0xFFF;
        let player = unsafe { std::slice::from_raw_parts_mut(p as *mut u8, LEN) };

        let a = make_hero_player(2001000071, 1, 1, 20, 40, HERO_PPM_PMOO, 80, 10, 4, 3, 780);
        player.copy_from_slice(&a);
        let mut placeholder = vec![a];
        let (mut home, _away, mut m) = make_team_and_match(&mut placeholder, 0, 0, SEED, 1, 100);
        home[TEAM_PLAYERS_OFFSET..TEAM_PLAYERS_OFFSET + std::mem::size_of::<usize>()]
            .copy_from_slice(&p.to_ne_bytes());
        let p_key: PlayerSnapshotKey = (m.as_ptr() as usize, SEED, p);
        let cfg = hero_on_cfg(&[2001000071, 2001000072]);
        let _ = unsafe {
            apply_hero_mode_to_match(m.as_mut_ptr(), &cfg, MatchTickSource::Pressing, None)
        };
        let a_boosted = player[MP_FLAIR_SIGNED_OFFSET] as i8;
        let a_snap_uid = snapshot_at(p_key).map(|s| s.uid);

        let reused = make_hero_player(2001000072, 1, 1, 20, 70, HERO_PPM_PMBM, 80, 20, 7, 5, 781);
        player.copy_from_slice(&reused);
        let (checks_fail, handled, snap_after, untouched) = {
            let _ro = ReadOnlyPage::protect(p + 0x1000);
            let checks_fail = range_readable(p + MP_UID_OFFSET, 4)
                && range_readable(p + MP_STATUS_OFFSET, 1)
                && !range_writable(p + MP_PPM_OFFSET, 8);
            set_tick(&mut m, 2);
            let handled = unsafe {
                apply_hero_mode_to_match(m.as_mut_ptr(), &cfg, MatchTickSource::Pressing, None)
            };
            (checks_fail, handled, snapshot_at(p_key), player[..] == reused[..])
        };

        m[MATCH_FINISHED_OFFSET] = MATCH_FINISHED_MASK;
        set_tick(&mut m, 3);
        let _ = unsafe {
            apply_hero_mode_to_match(m.as_mut_ptr(), &cfg, MatchTickSource::Pressing, None)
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
        let cfg = hero_on_cfg(&[2001000051, 2001000052]);
        assert!(!cfg.resolve_player(2001000052).unwrap().allow_gk);
        let _ = unsafe {
            apply_hero_mode_to_match(m.as_mut_ptr(), &cfg, MatchTickSource::Pressing, None)
        };
        assert_eq!(players[0][MP_FLAIR_SIGNED_OFFSET] as i8, 98);
        let p_key = first_player_key(&m, 0x0B50_0007, &players);
        assert_eq!(snapshot_at(p_key).map(|s| s.uid), Some(2001000051));

        let reused_ppm = HERO_PPM_PMBM | HERO_PPM_PMTT;
        let reused = make_hero_player(2001000052, 1, 20, 1, 98, reused_ppm, 80, 20, 7, 5, 761);
        players[0].copy_from_slice(&reused);
        set_tick(&mut m, 2);
        let handled = unsafe {
            apply_hero_mode_to_match(m.as_mut_ptr(), &cfg, MatchTickSource::Pressing, None)
        };
        assert!(handled.is_empty(), "a goalkeeper without opt-in is not handled");
        assert!(players[0] == reused, "G's buffer must stay byte-for-byte untouched");
        assert!(!match_has_snapshots((m.as_ptr() as usize, 0x0B50_0007)));
    }

    fn synthetic_snapshot(uid: u32, orig_raw_flair: i8) -> HeroSnapshot {
        HeroSnapshot {
            uid,
            orig_raw_flair,
            last_raw_flair: None,
            owned_ppm: 0,
            orig_flair_rolled: 1,
            orig_drib_rolled: 1,
            orig_ft_rolled: 1,
            orig_salt: 1,
            last_t3_roll_tick: 480,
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

        let handled = unsafe {
            apply_hero_mode_to_match(m.as_mut_ptr(), &cfg, MatchTickSource::Pressing, None)
        };
        assert!(handled.is_empty());
        assert!(players[0] == vanilla, "shadow-sim hero must stay untouched");
        assert!(!match_has_snapshots(match_key));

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
                apply_hero_mode_to_match(m.as_mut_ptr(), &cfg, MatchTickSource::Pressing, None)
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
        guard.snapshots.insert(
            p_key,
            HeroSnapshot {
                last_raw_flair: Some(40),
                owned_ppm: HERO_PPM_PMOO,
                ..synthetic_snapshot(uid, 5)
            },
        );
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
            apply_hero_mode_to_match(m.as_mut_ptr(), &cfg, MatchTickSource::Pressing, None)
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
        s.stamp_visit(k1, 7);

        s.prune_if_oversized(k6);

        assert!(s.snapshots.len() <= MAX_SNAPSHOTS, "len {}", s.snapshots.len());
        let expected: BTreeSet<MatchKey> = [k1, k4, k5, k6].into_iter().collect();
        assert_eq!(owned_match_keys(&s), expected);
        assert_eq!(s.snapshots.len(), 4 * 52);
        assert_eq!(s.last_seen.keys().copied().collect::<BTreeSet<_>>(), expected);
        assert_eq!(s.last_seen.get(&k1), Some(&7));
    }

    #[test]
    fn eviction_never_drops_current_match_even_when_its_stamp_is_oldest() {
        let (mut s, [k1, k2, k3, k4, k5, k6]) = six_full_matches();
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
            s.begin_tick((mp, seed), 9, TeamPtrPair::default(), true, true);
            s.warned_duplicates.insert((mp, seed, 77));
            s.logged_observe.insert((mp, seed, 77));
            s.stamp_visit((mp, seed), 5);
        }

        s.drop_match_unrestored(target);

        let (tm, ts) = target;
        let (om, os) = other;
        assert!(!s.match_owns_snapshots(target));
        assert!(!s.match_states.contains_key(&target));
        assert!(!s.warned_duplicates.contains(&(tm, ts, 77)));
        assert!(!s.logged_observe.contains(&(tm, ts, 77)));
        assert!(!s.last_seen.contains_key(&target));
        assert_eq!(owned_match_keys(&s), [other].into_iter().collect());
        assert_eq!(s.snapshots.len(), 3);
        assert_eq!(s.match_states.get(&other).map(|st| st.last_tick), Some(9));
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


    #[test]
    fn eviction_over_cap_keeps_recently_seen_live_match_baseline() {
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
            apply_hero_mode_to_match(l_m.as_mut_ptr(), &cfg, MatchTickSource::Pressing, None)
        };
        assert_eq!(l_players[0][MP_FLAIR_SIGNED_OFFSET] as i8, 98);

        let l_key = first_player_key(&l_m, 0x0B50_0004, &l_players);

        let injected = inject_unseen_snapshots(0x0B5E_0004, MAX_SNAPSHOTS + 8);

        let mut x_players = vec![make_hero_player(2001000032, 1, 1, 20, 40, 0, 80, 10, 4, 3, 731)];
        let (_xh, _xa, mut x_m) = make_team_and_match(&mut x_players, 0, 0, 0x0B50_0005, 1, 100);
        let _ = unsafe {
            apply_hero_mode_to_match(x_m.as_mut_ptr(), &cfg, MatchTickSource::Pressing, None)
        };
        let (injected_left, l_uid) = {
            let guard = store().lock().unwrap_or_else(|e| e.into_inner());
            (count_present(&guard, &injected), guard.snapshots.get(&l_key).map(|s| s.uid))
        };

        set_tick(&mut l_m, 2);
        let _ = unsafe {
            apply_hero_mode_to_match(l_m.as_mut_ptr(), &cfg, MatchTickSource::Pressing, None)
        };
        cfg.mode = HeroMode::Off;
        set_tick(&mut l_m, 3);
        let _ = unsafe {
            apply_hero_mode_to_match(l_m.as_mut_ptr(), &cfg, MatchTickSource::Pressing, None)
        };
        remove_injected(&injected);
        assert!(
            injected_left < injected.len(),
            "eviction must drop never-stamped keys ({injected_left} of {} left)",
            injected.len()
        );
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
            apply_hero_mode_to_match(l_m.as_mut_ptr(), &cfg, MatchTickSource::Pressing, None)
        };
        assert_eq!(l_players[0][MP_FLAIR_SIGNED_OFFSET] as i8, 98);
        let l_key = first_player_key(&l_m, 0x0B50_0006, &l_players);
        const INJECTED: usize = 250;
        let injected = inject_unseen_snapshots(0x0B5E_0006, INJECTED);

        const ROUNDS: usize = 100;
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
                    apply_hero_mode_to_match(m.as_mut_ptr(), &cfg, MatchTickSource::Pressing, None)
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

        set_tick(&mut l_m, 2);
        l_m[MATCH_FINISHED_OFFSET] = MATCH_FINISHED_MASK;
        let _ = unsafe {
            apply_hero_mode_to_match(l_m.as_mut_ptr(), &cfg, MatchTickSource::Pressing, None)
        };
        for (_ps, _h, _a, m, _seed) in others.iter_mut() {
            m[MATCH_FINISHED_OFFSET] = MATCH_FINISHED_MASK;
            let _ = unsafe {
                apply_hero_mode_to_match(m.as_mut_ptr(), &cfg, MatchTickSource::Pressing, None)
            };
        }
        remove_injected(&injected);
        assert!(failures.is_empty(), "{failures:#?}");
        assert!(
            INJECTED - injected_left >= 1 + INJECTED + ROUNDS - MAX_SNAPSHOTS,
            "only {} never-stamped keys evicted",
            INJECTED - injected_left
        );
        assert_eq!(l_players[0][MP_FLAIR_SIGNED_OFFSET] as i8, 40);
        assert_eq!(read_u64(&l_players[0], MP_PPM_OFFSET), HERO_PPM_PMOO);
    }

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
        let (a_m, a_key, a_pkey, b_m, b_key, b_pkey) = if x_key < y_key {
            (&mut x_m, x_key, x_pkey, &mut y_m, y_key, y_pkey)
        } else {
            (&mut y_m, y_key, y_pkey, &mut x_m, x_key, x_pkey)
        };
        let cfg = hero_on_cfg(&[2001000061, 2001000062]);
        let visit = |m: &mut Vec<u8>, tick: i32| {
            set_tick(m, tick);
            let _ = unsafe {
                apply_hero_mode_to_match(m.as_mut_ptr(), &cfg, MatchTickSource::Pressing, None)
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
        let seed = 0x0C00_0002;
        let stale: MatchKey = (0xE200_0000, seed);
        let older: MatchKey = (0xE100_0000, seed);
        let l: MatchKey = (0xE000_0000, seed);
        let mut s = HeroRuntimeStore::default();
        for &k in &[stale, older, l] {
            fill_match(&mut s, k, 1);
        }
        s.stamp_visit(older, 1);
        s.stamp_visit(l, 2);
        let mut newer: Vec<MatchKey> = (0..MAX_SNAPSHOTS - 3)
            .map(|i| (0x1000 + 0x100 * i, seed))
            .collect();
        for (i, &k) in newer.iter().enumerate() {
            fill_match(&mut s, k, 1);
            s.stamp_visit(k, 3 + i as u64);
        }
        assert_eq!(s.snapshots.len(), MAX_SNAPSHOTS);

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
            last_raw_flair: None,
            owned_ppm: 0,
            orig_flair_rolled: 10,
            orig_drib_rolled: 4,
            orig_ft_rolled: 4,
            orig_salt: 1234,
            last_t3_roll_tick: 480,
            last_refresh_tick: 480,
            salt_modified: false,
        }
    }

    #[test]
    fn recapture_is_skipped_while_refresh_pending() {
        let resolved = overload_spec(9998);
        let mut snap = snapshot_captured_at_480();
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
            RefreshTicks {
                t3_roll: 480,
                t2_refresh: MP_REFRESH_PENDING_TICK,
            },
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
        assert_eq!(snap.last_t3_roll_tick, 480);
        assert_eq!(snap.last_refresh_tick, 480);
    }

    #[test]
    fn pending_window_ends_then_recapture_resumes() {
        let resolved = overload_spec(9998);
        let mut snap = snapshot_captured_at_480();
        let mut visit = |ticks: RefreshTicks, rolled: i32, drib: i32, ft: i32, salt: i32| {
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
                ticks,
                100,
                0,
                0,
                false,
                0,
                0,
            )
            .unwrap();
        };
        visit(
            RefreshTicks {
                t3_roll: 480,
                t2_refresh: MP_REFRESH_PENDING_TICK,
            },
            101,
            30,
            6,
            1234,
        );
        visit(RefreshTicks::same(960), 33, 14, 11, 55555);
        assert_eq!(snap.orig_flair_rolled, 33);
        assert_eq!(snap.orig_drib_rolled, 14);
        assert_eq!(snap.orig_ft_rolled, 11);
        assert_eq!(snap.orig_salt, 55555);
        assert_eq!(snap.last_t3_roll_tick, 960);
        assert_eq!(snap.last_refresh_tick, 960);
    }

    fn set_last_refresh_tick(p: &mut [u8], tick: i32) {
        p[MP_LAST_REFRESH_TICK_OFFSET..MP_LAST_REFRESH_TICK_OFFSET + 4]
            .copy_from_slice(&tick.to_le_bytes());
    }

    #[test]
    fn restore_inside_pending_window_writes_last_real_capture() {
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

        let _ = unsafe {
            apply_hero_mode_to_match(m.as_mut_ptr(), &cfg, MatchTickSource::Pressing, None)
        };
        let band_rolled = read_i32(&players[0], MP_FLAIR_ROLLED_OFFSET);
        assert!(band_rolled > 8, "Hero must have lifted Flair_rolled, got {band_rolled}");
        assert_eq!(read_i32(&players[0], MP_DRIB_ROLLED_OFFSET), 30);
        assert_eq!(read_i32(&players[0], MP_FT_ROLLED_OFFSET), 6);

        set_last_refresh_tick(&mut players[0], MP_REFRESH_PENDING_TICK);
        set_tick(&mut m, 2);
        let _ = unsafe {
            apply_hero_mode_to_match(m.as_mut_ptr(), &cfg, MatchTickSource::Pressing, None)
        };

        cfg.mode = HeroMode::Off;
        set_tick(&mut m, 3);
        let _ = unsafe {
            apply_hero_mode_to_match(m.as_mut_ptr(), &cfg, MatchTickSource::Pressing, None)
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
                apply_hero_mode_to_match(m.as_mut_ptr(), &cfg, MatchTickSource::Pressing, None)
            };
            assert_eq!(players[0][MP_FLAIR_SIGNED_OFFSET] as i8, 98, "cur_tick {cur_tick}: raised");
            assert!(snapshot_at(p_key).is_some(), "cur_tick {cur_tick}: snapshot taken");
            set_last_refresh_tick(&mut players[0], cur_tick);
            cfg.mode = HeroMode::Off;
            set_tick(&mut m, 2);
            let _ = unsafe {
                apply_hero_mode_to_match(m.as_mut_ptr(), &cfg, MatchTickSource::Pressing, None)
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
        entry.rare_prob_override = Some(100);
        cfg.players.push(entry);

        let _ = unsafe {
            apply_hero_mode_to_match(m.as_mut_ptr(), &cfg, MatchTickSource::Pressing, None)
        };
        assert_eq!(read_i32(&players[0], MP_SALT_OFFSET), 10001, "salt locked at tick 1");
        assert!(read_i32(&players[0], MP_FLAIR_ROLLED_OFFSET) > 8, "band written");

        mark_refresh_pending_raw(&mut players[0]);
        set_tick(&mut m, 3);
        let _ = unsafe {
            apply_hero_mode_to_match(m.as_mut_ptr(), &cfg, MatchTickSource::Pressing, None)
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
            apply_hero_mode_to_match(m.as_mut_ptr(), &cfg, MatchTickSource::Pressing, None)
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
        p[MP_LAST_T3_ROLL_TICK_OFFSET..MP_LAST_T3_ROLL_TICK_OFFSET + 4]
            .copy_from_slice(&tick.to_le_bytes());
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
            apply_hero_mode_to_match(m.as_mut_ptr(), &cfg, MatchTickSource::Pressing, None)
        };
        let first = snapshot_at(p_key).expect("first capture");
        assert_eq!(first.last_refresh_tick, MP_REFRESH_PENDING_TICK);
        assert_eq!((first.orig_flair_rolled, first.orig_drib_rolled), (8, 3));

        engine_refresh(&mut players[0], 960);
        set_tick(&mut m, 2);
        let _ = unsafe {
            apply_hero_mode_to_match(m.as_mut_ptr(), &cfg, MatchTickSource::Pressing, None)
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
            apply_hero_mode_to_match(m.as_mut_ptr(), &cfg, MatchTickSource::Pressing, None)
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
            apply_hero_mode_to_match(m.as_mut_ptr(), &cfg, MatchTickSource::Pressing, None)
        };
        assert_eq!(players[0][MP_FLAIR_SIGNED_OFFSET] as i8, 98, "boosted first");

        engine_refresh(&mut players[0], 960);
        cfg.mode = HeroMode::Off;
        set_tick(&mut m, 2);
        let _ = unsafe {
            apply_hero_mode_to_match(m.as_mut_ptr(), &cfg, MatchTickSource::Pressing, None)
        };
        assert_eq!(read_i32(&players[0], MP_FLAIR_ROLLED_OFFSET), 33, "engine's T2 roll stays");
        assert_eq!(read_i32(&players[0], MP_DRIB_ROLLED_OFFSET), 14);
        assert_eq!(read_i32(&players[0], MP_FT_ROLLED_OFFSET), 11);
        assert_eq!(read_i32(&players[0], MP_SALT_OFFSET), 55555);
        assert_eq!(players[0][MP_FLAIR_SIGNED_OFFSET] as i8, 20);
        assert_eq!(read_u64(&players[0], MP_PPM_OFFSET), HERO_PPM_PMOO);
    }


    fn tick_counter_of(match_key: MatchKey) -> Option<i32> {
        store()
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .match_states
            .get(&match_key)
            .and_then(|st| st.counted_tick)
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
                locks: 0,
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
            apply_hero_mode_to_match(m.as_mut_ptr(), &cfg, MatchTickSource::Pressing, None)
        };
        assert_eq!(take_probe().scans, 0, "no player scan");
        assert!(handled.is_empty());
        assert!(players[0] == vanilla);
        assert_eq!(tick_counter_of(match_key), None, "no match state");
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
            apply_hero_mode_to_match(m.as_mut_ptr(), &cfg, MatchTickSource::Pressing, None)
        };
        let scans = take_probe().scans;
        let k2_counter = tick_counter_of(k2);
        let k1_left = snapshot_at(k1_pkey).is_some();
        remove_planted(k1_pkey);
        assert_eq!(scans, 0, "K2 owns nothing: no player scan");
        assert!(players[0] == vanilla, "K2's player bytes must not change");
        assert_eq!(k2_counter, None, "no match_states[K2]");
        assert!(k1_left, "K1's snapshot must stay");
    }

    #[test]
    fn leaked_key_then_mode_on_without_heroes_visit_to_other_match_does_nothing() {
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
            apply_hero_mode_to_match(m.as_mut_ptr(), &cfg, MatchTickSource::Pressing, None)
        };
        let scans = take_probe().scans;
        let k2_counter = tick_counter_of(k2);
        let k1_left = snapshot_at(k1_pkey).is_some();
        remove_planted(k1_pkey);
        assert_eq!(scans, 0, "K2 owns nothing: no player scan");
        assert!(players[0] == vanilla, "K2's player bytes must not change");
        assert_eq!(k2_counter, None, "no match_states[K2]");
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
            apply_hero_mode_to_match(m1.as_mut_ptr(), &cfg, MatchTickSource::Pressing, None);
        }
        let snapshot = snapshot_at(k1).expect("K1 keeps the outer gate open");
        let boosted = p1[0].clone();

        cfg.mode = HeroMode::Observe;
        unsafe {
            apply_hero_mode_to_match(m2.as_mut_ptr(), &cfg, MatchTickSource::Pressing, None);
        }
        assert_eq!(take_probe().tick_counter_after_count, Some((k2, 1)));
        assert_eq!(entries_of(k2).3, 1, "K2 logged the observed hero");

        cfg.players.clear();
        unsafe {
            apply_hero_mode_to_match(m2.as_mut_ptr(), &cfg, MatchTickSource::Pressing, None);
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

        let _ = unsafe {
            apply_hero_mode_to_match(m.as_mut_ptr(), &cfg, MatchTickSource::Pressing, None)
        };
        let first = take_probe();
        assert!(players == vanilla, "no player may change");
        assert_eq!(first.scans, 1, "a configured hero is listed: the match is scanned");
        assert_eq!(first.tick_counter_after_count, None, "no hero in play: no tick counter");

        players[0][MP_STATUS_OFFSET] = 1;
        set_tick(&mut m, 2);
        let _ = unsafe {
            apply_hero_mode_to_match(m.as_mut_ptr(), &cfg, MatchTickSource::Pressing, None)
        };
        let counted = take_probe().tick_counter_after_count;
        m[MATCH_FINISHED_OFFSET] = MATCH_FINISHED_MASK;
        set_tick(&mut m, 3);
        let _ = unsafe {
            apply_hero_mode_to_match(m.as_mut_ptr(), &cfg, MatchTickSource::Pressing, None)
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
            apply_hero_mode_to_match(m.as_mut_ptr(), &cfg, MatchTickSource::Pressing, None)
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
            apply_hero_mode_to_match(m.as_mut_ptr(), &cfg, MatchTickSource::Pressing, None)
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
            s.begin_tick(k, 9, TeamPtrPair::default(), true, true);
            s.warned_duplicates.insert((k.0, k.1, 77));
            s.logged_observe.insert((k.0, k.1, 77));
        }
        let [k1, k2, k3, k4, k5, k6] = keys;

        s.prune_if_oversized(k6);

        assert_eq!(owned_match_keys(&s), [k3, k4, k5, k6].into_iter().collect());
        for k in [k1, k2] {
            assert!(!s.match_states.contains_key(&k), "evicted {k:?} match state");
            assert!(!s.warned_duplicates.contains(&(k.0, k.1, 77)), "evicted {k:?} dup log");
            assert!(!s.logged_observe.contains(&(k.0, k.1, 77)), "evicted {k:?} observe log");
        }
        for k in [k3, k4, k5, k6] {
            assert_eq!(s.match_states.get(&k).map(|st| st.last_tick), Some(9));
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
            apply_hero_mode_to_match(m.as_mut_ptr(), &cfg, MatchTickSource::Pressing, None)
        };
        assert_eq!(players[0][MP_FLAIR_SIGNED_OFFSET] as i8, 98);

        cfg.mode = HeroMode::Off;
        set_tick(&mut m, 2);
        let _ = unsafe {
            apply_hero_mode_to_match(m.as_mut_ptr(), &cfg, MatchTickSource::Pressing, None)
        };
        assert_eq!(players[0][MP_FLAIR_SIGNED_OFFSET] as i8, 40);
        assert_eq!(read_u64(&players[0], MP_PPM_OFFSET), HERO_PPM_PMOO);
        assert!(!match_has_snapshots(match_key));
        assert_eq!(tick_counter_of(match_key), None);
        assert_eq!(stamp_of(match_key), None);
    }


    /// Entries the global store holds for `match_key`:
    /// (snapshots, run marker, duplicate-UID log entries, observe log entries, stamp).
    fn entries_of(match_key: MatchKey) -> (usize, bool, usize, usize, bool) {
        let guard = store().lock().unwrap_or_else(|e| e.into_inner());
        let of_key = |&(mp, seed, _): &(usize, u32, usize)| (mp, seed) == match_key;
        let log_of_key = |&&(mp, seed, _): &&UidLogKey| (mp, seed) == match_key;
        (
            guard.snapshots.keys().copied().filter(|k| of_key(k)).count(),
            guard.match_states.contains_key(&match_key),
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
                apply_hero_mode_to_match(m.as_mut_ptr(), &cfg, MatchTickSource::Pressing, None)
            };
            assert_eq!(players[0][MP_FLAIR_SIGNED_OFFSET] as i8, 98, "{inactive_mode:?}: boost first");
            let boosted = players[0].clone();

            set_home_visible(&mut home, 1, false);
            cfg.players.clear();
            cfg.mode = inactive_mode;
            set_tick(&mut m, 2);
            let handled = unsafe {
                apply_hero_mode_to_match(m.as_mut_ptr(), &cfg, MatchTickSource::Pressing, None)
            };
            let snapshots_while_unseen = entries_of(match_key).0;
            assert!(handled.is_empty());
            assert!(players[0] == boosted, "{inactive_mode:?}: an unseen player is never written");
            assert_eq!(snapshots_while_unseen, 1, "{inactive_mode:?}: A's snapshot must survive");

            set_home_visible(&mut home, 1, true);
            set_tick(&mut m, 3);
            let handled = unsafe {
                apply_hero_mode_to_match(m.as_mut_ptr(), &cfg, MatchTickSource::Pressing, None)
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
            apply_hero_mode_to_match(m.as_mut_ptr(), &cfg, MatchTickSource::Pressing, None)
        };
        assert_eq!(players[0][MP_FLAIR_SIGNED_OFFSET] as i8, 98, "boost first");

        set_home_visible(&mut home, 1, false);
        cfg.players.clear();
        set_tick(&mut m, 2);
        let _ = unsafe {
            apply_hero_mode_to_match(m.as_mut_ptr(), &cfg, MatchTickSource::Pressing, None)
        };
        assert_eq!(entries_of(match_key).0, 1, "A's snapshot survives the unseen visit");

        players[0][MP_UID_OFFSET..MP_UID_OFFSET + 4].copy_from_slice(&other_uid.to_le_bytes());
        let reused = players[0].clone();
        set_home_visible(&mut home, 1, true);
        set_tick(&mut m, 3);
        let _ = unsafe {
            apply_hero_mode_to_match(m.as_mut_ptr(), &cfg, MatchTickSource::Pressing, None)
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
            apply_hero_mode_to_match(m.as_mut_ptr(), &cfg, MatchTickSource::Pressing, None)
        };
        assert_eq!(players[0][MP_FLAIR_SIGNED_OFFSET] as i8, 98, "boost first");

        let mut unseen = make_hero_player(uid + 10, 1, 1, 20, 98, 0, 80, 10, 4, 3, 799);
        let unseen_before = unseen.clone();
        {
            let mut guard = store().lock().unwrap_or_else(|e| e.into_inner());
            guard.snapshots.insert(
                (match_key.0, match_key.1, unseen.as_mut_ptr() as usize),
                HeroSnapshot {
                    last_raw_flair: Some(98),
                    ..synthetic_snapshot(uid + 10, 5)
                },
            );
            guard.warned_duplicates.insert((match_key.0, match_key.1, 77));
            guard.logged_observe.insert((match_key.0, match_key.1, 77));
            guard.sync_flag();
        }

        cfg.mode = HeroMode::Off;
        set_tick(&mut m, 2);
        let _ = unsafe {
            apply_hero_mode_to_match(m.as_mut_ptr(), &cfg, MatchTickSource::Pressing, None)
        };
        let left = entries_of(match_key);
        assert!(players[0] == vanilla, "the seen hero is restored");
        assert!(unseen == unseen_before, "an unseen player is never written");
        assert_eq!(left, NOTHING_LEFT, "mode off drops the unseen snapshot and the bookkeeping");
    }

    #[test]
    fn prune_caps_bound_bookkeeping_maps_and_keep_the_current_match() {
        let mut s = HeroRuntimeStore::default();
        let keep: MatchKey = (0x1000, 1);
        for i in 0..40usize {
            s.begin_tick((0x2000 + i, 2), 1, TeamPtrPair::default(), true, true);
        }
        for i in 0..200u32 {
            s.logged_observe.insert((0x3000, 3, i));
            s.warned_duplicates.insert((0x3000, 3, i));
        }
        s.begin_tick(keep, 7, TeamPtrPair::default(), true, true);
        s.logged_observe.insert((keep.0, keep.1, 9));
        s.warned_duplicates.insert((keep.0, keep.1, 9));
        s.prune_if_oversized(keep);
        assert!(s.match_states.len() <= 32);
        assert!(s.logged_observe.len() <= 128);
        assert!(s.warned_duplicates.len() <= 128);
        assert_eq!(s.match_states.get(&keep).map(|st| st.last_tick), Some(7));
        assert!(s.logged_observe.contains(&(keep.0, keep.1, 9)));
        assert!(s.warned_duplicates.contains(&(keep.0, keep.1, 9)));
    }

    #[test]
    fn local_stores_never_write_process_wide_flag() {
        let planted: PlayerSnapshotKey = (0xDEAD_1400_0000, 0x0B5E_0099, 0x30_0000);
        let mut guard = store().lock().unwrap_or_else(|e| e.into_inner());
        guard.snapshots.insert(planted, synthetic_snapshot(1, 5));
        guard.sync_flag();
        let before = has_active_snapshots();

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
                s.begin_tick(key, 1, TeamPtrPair::default(), true, true);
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
        ["match_states", "last_seen", "warned_duplicates", "logged_observe"];

    #[test]
    fn inactive_visit_end_drops_each_bookkeeping_map_of_a_match_without_snapshots() {
        let key: MatchKey = (0x4000, 4);
        for (which, name) in BOOKKEEPING_MAPS.into_iter().enumerate() {
            let mut s = store_with_one_entry(which, key);
            s.finish_visit(key, false, false, 9);
            assert!(s.match_states.is_empty(), "{name}: match state must go");
            assert!(s.last_seen.is_empty(), "{name}: stamp must go");
            assert!(s.warned_duplicates.is_empty(), "{name}: duplicate log must go");
            assert!(s.logged_observe.is_empty(), "{name}: observe log must go");
        }
    }

    #[test]
    fn visit_end_keeps_bookkeeping_while_the_match_owns_a_snapshot_or_the_runtime_is_active() {
        let key: MatchKey = (0x4000, 4);
        let mut s = store_with_one_entry(0, key);
        fill_match(&mut s, key, 1);
        s.finish_visit(key, false, false, 9);
        assert_eq!(s.snapshots.len(), 1, "the unseen player's snapshot stays");
        assert_eq!(s.match_states[&key].last_tick, 1, "owner keeps its tick counter");
        assert_eq!(s.last_seen.get(&key), Some(&9), "owner is stamped");
        let mut s = store_with_one_entry(3, key);
        s.begin_tick(key, 1, TeamPtrPair::default(), true, true);
        s.finish_visit(key, false, true, 9);
        assert_eq!(s.match_states[&key].last_tick, 1);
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
            apply_hero_mode_to_match(m.as_mut_ptr(), &cfg, MatchTickSource::Pressing, None)
        };
        assert_eq!(players[0][MP_FLAIR_SIGNED_OFFSET] as i8, 98);
        assert_eq!(players[1][MP_FLAIR_SIGNED_OFFSET] as i8, 98);

        cfg.players.retain(|p| p.uid == uid_a);
        set_tick(&mut m, 2);
        let handled = unsafe {
            apply_hero_mode_to_match(m.as_mut_ptr(), &cfg, MatchTickSource::Pressing, None)
        };
        assert_eq!(handled, vec![players[0].as_ptr() as usize]);
        assert!(players[1] == vanilla[1], "the removed hero is restored");
        assert_eq!(players[0][MP_FLAIR_SIGNED_OFFSET] as i8, 98, "the remaining hero stays boosted");

        cfg.mode = HeroMode::Off;
        set_tick(&mut m, 3);
        let _ = unsafe {
            apply_hero_mode_to_match(m.as_mut_ptr(), &cfg, MatchTickSource::Pressing, None)
        };
        assert!(players[0] == vanilla[0], "the remaining hero's snapshot was kept");
    }

    #[test]
    fn mid_match_hero_activation_and_hot_add_isolate_role_rating_without_clobbering_vt20_remap() {
        use std::sync::Arc;
        use crate::hook::{ATTR_BLOCK_LEN, apply_in_match_post_call};
        use crate::role_isolation::{
            ATTR_IDX_FLAIR, BasePlayingDataShadow, PLAYING_DATA_ATTRS_OFFSET,
            dispatch_role_rating, global_registry_ref, lookup_vanilla_snapshot,
            record_vanilla_snapshot,
        };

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

        let fill_valid_attrs = |p: &mut [u8], uid_salt: u8, finishing: u8, flair: u8| {
            for (i, slot) in p[MP_GK_POS_OFFSET..MP_GK_POS_OFFSET + 15].iter_mut().enumerate() {
                *slot = if i == 9 { 20 } else { 1 };
            }
            for (i, slot) in p[MP_GK_POS_OFFSET + 15..MP_GK_POS_OFFSET + ATTR_BLOCK_LEN]
                .iter_mut()
                .enumerate()
            {
                *slot = (((i + 15 + uid_salt as usize * 3) * 7) % 60 + 20) as u8;
            }
            p[MP_GK_POS_OFFSET + 22] = finishing;
            p[MP_GK_POS_OFFSET + ATTR_IDX_FLAIR] = flair;
        };

        let eval_flair = |p: &mut [u8], uid: u32, role_mask: u64| unsafe {
            dispatch_role_rating(
                p.as_mut_ptr().add(MP_GK_POS_OFFSET - PLAYING_DATA_ATTRS_OFFSET),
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
                global_registry_ref(),
                |_| uid,
            )
        };

        let uid_off_to_on: u32 = 2_000_990_001;
        let uid_obs_to_on: u32 = 2_000_990_002;
        let uid_hot_add: u32 = 2_000_990_003;
        let uid_balanced: u32 = 2_000_990_004;
        let uid_fast_sub: u32 = 2_000_990_005;
        let uid_in_range: u32 = 2_000_990_006;

        // 1. Mid-match Off -> On, Observe -> On, hot-added UID, bench->sub fast-path first write,
        //    and both negative-remapped & in-range-remapped vtable[20] players.
        let mut players = vec![
            make_hero_player(uid_off_to_on, 1, 1, 20, 20, HERO_PPM_PMOO, 80, 10, 4, 3, 9901),
            make_hero_player(uid_obs_to_on, 1, 1, 20, 20, HERO_PPM_PMOO, 80, 10, 4, 3, 9902),
            make_hero_player(uid_hot_add, 1, 1, 20, 20, HERO_PPM_PMOO, 80, 10, 4, 3, 9903),
            make_hero_player(uid_balanced, 1, 1, 20, 20, HERO_PPM_PMOO, 80, 10, 4, 3, 9904),
            make_hero_player(uid_fast_sub, 2, 1, 20, 20, HERO_PPM_PMOO, 80, 10, 4, 3, 9905), // starts on bench!
            make_hero_player(uid_in_range, 1, 1, 20, 20, HERO_PPM_PMOO, 80, 10, 4, 3, 9906),
        ];
        fill_valid_attrs(&mut players[0], 1, 55, 20);
        fill_valid_attrs(&mut players[1], 2, 56, 20);
        fill_valid_attrs(&mut players[2], 3, 57, 20);
        fill_valid_attrs(&mut players[3], 4, 40, 20);
        fill_valid_attrs(&mut players[4], 5, 58, 20);
        fill_valid_attrs(&mut players[5], 6, 40, 20);

        // Pre-remap player 3 (uid_balanced) negative (`#22` 40 -> -1) AND player 5 (uid_in_range)
        // in-range (`#22` 40 -> 80) like vtable[20] and record both in GLOBAL_REGISTRY.
        let mut balanced_vanilla = [0u8; ATTR_BLOCK_LEN];
        balanced_vanilla.copy_from_slice(&players[3][MP_GK_POS_OFFSET..MP_GK_POS_OFFSET + ATTR_BLOCK_LEN]);
        players[3][MP_GK_POS_OFFSET + 22] = (-1i8) as u8;
        let mut balanced_remapped = [0u8; ATTR_BLOCK_LEN];
        balanced_remapped.copy_from_slice(&players[3][MP_GK_POS_OFFSET..MP_GK_POS_OFFSET + ATTR_BLOCK_LEN]);
        assert!(record_vanilla_snapshot(uid_balanced, &balanced_remapped, &balanced_vanilla));

        let mut in_range_vanilla = [0u8; ATTR_BLOCK_LEN];
        in_range_vanilla.copy_from_slice(&players[5][MP_GK_POS_OFFSET..MP_GK_POS_OFFSET + ATTR_BLOCK_LEN]);
        players[5][MP_GK_POS_OFFSET + 22] = 80;
        let mut in_range_remapped = [0u8; ATTR_BLOCK_LEN];
        in_range_remapped.copy_from_slice(&players[5][MP_GK_POS_OFFSET..MP_GK_POS_OFFSET + ATTR_BLOCK_LEN]);
        assert!(record_vanilla_snapshot(uid_in_range, &in_range_remapped, &in_range_vanilla));

        let (_home, _away, mut m) = make_team_and_match(&mut players, 0, 0, 0x0B50_9901, 1, 100);

        // Tick 1: Observe mode on uid_obs_to_on (populates MATCH_CACHE without writing Flair).
        let mut obs_cfg = hero_on_cfg(&[uid_obs_to_on]);
        obs_cfg.mode = HeroMode::Observe;
        let obs_cfg = Arc::new(obs_cfg);
        unsafe {
            apply_in_match_post_call(m.as_mut_ptr(), MatchTickSource::Pressing, None, Some(&obs_cfg), None);
        }
        assert_eq!(players[1][MP_FLAIR_SIGNED_OFFSET] as i8, 20);

        // Tick 2: Switch Off -> On for uid_off_to_on, Observe -> On for uid_obs_to_on, and cache
        // bench player uid_fast_sub (status == 2) in MATCH_CACHE without writing Flair yet.
        let cfg_on = Arc::new(hero_on_cfg(&[
            uid_off_to_on,
            uid_obs_to_on,
            uid_balanced,
            uid_fast_sub,
            uid_in_range,
        ]));
        set_tick(&mut m, 2);
        unsafe {
            apply_in_match_post_call(m.as_mut_ptr(), MatchTickSource::Pressing, None, Some(&cfg_on), None);
        }
        assert_eq!(players[0][MP_FLAIR_SIGNED_OFFSET] as i8, 98);
        assert_eq!(players[1][MP_FLAIR_SIGNED_OFFSET] as i8, 98);
        assert_eq!(players[3][MP_FLAIR_SIGNED_OFFSET] as i8, 98);
        assert_eq!(players[4][MP_FLAIR_SIGNED_OFFSET] as i8, 20, "benched sub not boosted yet");
        assert_eq!(players[5][MP_FLAIR_SIGNED_OFFSET] as i8, 98);
        assert_eq!(eval_flair(&mut players[0], uid_off_to_on, 101), 20);
        assert_eq!(eval_flair(&mut players[1], uid_obs_to_on, 102), 20);

        // Tick 3: Sub uid_fast_sub ON (status 2 -> 1) under the SAME Arc<HeroConfig>, forcing
        // `fast_path::apply_one_fast_candidate` -> `write_plan_if_changed` first raw write!
        players[4][MP_STATUS_OFFSET] = 1;
        set_tick(&mut m, 3);
        unsafe {
            apply_in_match_post_call(m.as_mut_ptr(), MatchTickSource::Pressing, None, Some(&cfg_on), None);
        }
        assert_eq!(players[4][MP_FLAIR_SIGNED_OFFSET] as i8, 98);
        assert_eq!(
            eval_flair(&mut players[4], uid_fast_sub, 103),
            20,
            "fast-path first raw write must isolate boosted sub back to vanilla Flair 20"
        );

        // Tick 4: Hot-add uid_hot_add initially with low floor, then raise floor on Tick 5.
        let mut hot_on = hero_on_cfg(&[
            uid_off_to_on,
            uid_obs_to_on,
            uid_hot_add,
            uid_balanced,
            uid_fast_sub,
            uid_in_range,
        ]);
        hot_on.players[2].raw_flair_override = Some(15);
        let hot_on_low = Arc::new(hot_on);
        set_tick(&mut m, 4);
        unsafe {
            apply_in_match_post_call(
                m.as_mut_ptr(),
                MatchTickSource::Pressing,
                None,
                Some(&hot_on_low),
                None,
            );
        }
        assert_eq!(players[2][MP_FLAIR_SIGNED_OFFSET] as i8, 20);

        let hot_on_high = Arc::new(hero_on_cfg(&[
            uid_off_to_on,
            uid_obs_to_on,
            uid_hot_add,
            uid_balanced,
            uid_fast_sub,
            uid_in_range,
        ]));
        set_tick(&mut m, 5);
        unsafe {
            apply_in_match_post_call(
                m.as_mut_ptr(),
                MatchTickSource::Pressing,
                None,
                Some(&hot_on_high),
                None,
            );
        }
        assert_eq!(players[2][MP_FLAIR_SIGNED_OFFSET] as i8, 98);
        assert_eq!(eval_flair(&mut players[2], uid_hot_add, 104), 20);

        // Verify BOTH negative-remapped (`-1`) and in-range-remapped (`80`) players kept their
        // pre-remap vanilla `#22 = 40, #41 = 20` snapshots without clobbering.
        let mut balanced_live = [0u8; ATTR_BLOCK_LEN];
        balanced_live.copy_from_slice(&players[3][MP_GK_POS_OFFSET..MP_GK_POS_OFFSET + ATTR_BLOCK_LEN]);
        let recovered_neg = lookup_vanilla_snapshot(uid_balanced, &balanced_live)
            .expect("negative-remapped player must keep vtable[20] vanilla snapshot");
        assert_eq!(recovered_neg[22], 40);
        assert_eq!(recovered_neg[ATTR_IDX_FLAIR], 20);

        let mut in_range_live = [0u8; ATTR_BLOCK_LEN];
        in_range_live.copy_from_slice(&players[5][MP_GK_POS_OFFSET..MP_GK_POS_OFFSET + ATTR_BLOCK_LEN]);
        let recovered_in_range = lookup_vanilla_snapshot(uid_in_range, &in_range_live)
            .expect("in-range-remapped player must keep vtable[20] vanilla snapshot");
        assert_eq!(recovered_in_range[22], 40);
        assert_eq!(recovered_in_range[ATTR_IDX_FLAIR], 20);

        // Clean up global Hero snapshots for this test match.
        let _ = unsafe { restore_match_if_needed(m.as_mut_ptr(), None) };
        crate::match_cache::evict_match(m.as_ptr() as usize);
    }
}
