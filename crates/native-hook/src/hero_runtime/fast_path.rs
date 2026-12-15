use std::sync::Arc;
use std::sync::atomic::Ordering;

use fm27_tuner_core::{HeroConfig, HeroMode, HeroPresetKind};

use crate::hero_runtime::probe;
use crate::hero_runtime::snapshot::{self, HeroSnapshot, RefreshTicks};
use crate::hero_runtime::state::{
    HERO_BOOSTS, HERO_DUP_SKIPS, HERO_OBSERVE_HITS, HERO_RESTORES, HERO_SALT_LOCKS, HeroEvalInput,
    HeroRuntimeStore, HeroUpdatePlan, MP_REFRESH_PENDING_TICK, MatchKey, PlayerSnapshotKey,
    UidLogKey, emit_info, emit_warn, eval_hero_update, hero_boosts, store,
};
use crate::logger::Logger;
use crate::match_cache::layout::{
    MP_BALL_CARRIER_OFFSET, MP_CA_OFFSET, MP_CROWD_PRESSURE_OFFSET, MP_DRIB_ROLLED_OFFSET,
    MP_FLAIR_ROLLED_OFFSET, MP_FLAIR_SIGNED_OFFSET, MP_FT_ROLLED_OFFSET, MP_OPPS_RADIUS_OFFSET,
    MP_PPM_OFFSET, MP_SALT_OFFSET, MP_STATUS_OFFSET, MatchTickSource,
};
use crate::match_cache::{
    self, HandledHeroes, HeroCandidate, HeroFastContext, HeroLookupResult, MAX_HERO_FAST,
};

#[derive(Clone, Copy)]
struct LiveHeroSample {
    cand: HeroCandidate,
    status: u8,
    cur_raw_flair: i8,
    cur_ppm: u64,
    cur_flair_rolled: i32,
    cur_drib_rolled: i32,
    cur_ft_rolled: i32,
    cur_salt: i32,
    on_ball: bool,
    crowd_pressure: i32,
    opps_within_radius: u8,
    refresh_ticks: RefreshTicks,
    ca: u16,
}

impl Default for LiveHeroSample {
    fn default() -> Self {
        Self {
            cand: HeroCandidate::default(),
            status: 0,
            cur_raw_flair: 0,
            cur_ppm: 0,
            cur_flair_rolled: 0,
            cur_drib_rolled: 0,
            cur_ft_rolled: 0,
            cur_salt: 0,
            on_ball: false,
            crowd_pressure: 0,
            opps_within_radius: 0,
            refresh_ticks: RefreshTicks::same(0),
            ca: 0,
        }
    }
}

pub(super) enum FastHeroVisit {
    Miss,
    Done(HandledHeroes),
}

type WriteSample = (u32, HeroPresetKind, HeroUpdatePlan, bool);
type ObsSample = (u32, HeroPresetKind, u16, u8, bool);

struct FastLogBatch {
    dup_warns: [u32; MAX_HERO_FAST],
    dup_len: usize,
    obs_logs: [ObsSample; MAX_HERO_FAST],
    obs_len: usize,
    first_write: Option<WriteSample>,
    log_write: bool,
}

impl FastLogBatch {
    fn new() -> Self {
        Self {
            dup_warns: [0; MAX_HERO_FAST],
            dup_len: 0,
            obs_logs: [(0, HeroPresetKind::Showman, 0, 0, false); MAX_HERO_FAST],
            obs_len: 0,
            first_write: None,
            log_write: false,
        }
    }

    fn emit(&self, source: MatchTickSource, match_tick: i32, custom_logger: Option<&Logger>) {
        for &uid in &self.dup_warns[..self.dup_len] {
            emit_warn(
                custom_logger,
                &format!("Hero Mode skipped duplicate active UID {uid} in match (other hero UIDs unaffected)"),
            );
        }
        for &(uid, preset, ca, status, on_ball) in &self.obs_logs[..self.obs_len] {
            emit_info(
                custom_logger,
                &format!(
                    "Hero Observe [{}] matched UID {} (preset={}, CA={}, status={}, on_ball={}, tick={}) — dry-run, 0 bytes written",
                    source.as_str(), uid, preset.as_str(), ca, status, on_ball, match_tick
                ),
            );
        }
        if self.log_write && let Some((uid, preset, plan, on_ball)) = self.first_write {
            let total = hero_boosts();
            emit_info(
                custom_logger,
                &format!(
                    "Hero Mode [{}] UID {} ({}) rolled={} drib={} ft={} raw_flair={} zone={} on_ball={} salt_lock={} (total_hero_boosts={total})",
                    source.as_str(), uid, preset.as_str(), plan.new_flair_rolled,
                    plan.new_drib_rolled, plan.new_ft_rolled, plan.new_raw_flair,
                    plan.zone_active, on_ball, plan.salt_locked_this_tick
                ),
            );
        }
    }
}

struct FastPassCtx<'a> {
    base: usize,
    hero_cfg: &'a HeroConfig,
    ctx: HeroFastContext,
    is_new_tick: bool,
}

unsafe fn read_live_samples(
    ctx: HeroFastContext,
    cands: &[HeroCandidate],
) -> (HeroFastContext, usize, [LiveHeroSample; MAX_HERO_FAST]) {
    let mut out = [LiveHeroSample::default(); MAX_HERO_FAST];
    let count = cands.len().min(MAX_HERO_FAST);
    for (i, &cand) in cands[..count].iter().enumerate() {
        let p = cand.player_ptr as *mut u8;
        let status = unsafe { *p.add(MP_STATUS_OFFSET) };
        let carrier = unsafe { std::ptr::read_unaligned(p.add(MP_BALL_CARRIER_OFFSET) as *const usize) };
        let on_ball = carrier == cand.player_ptr;
        let crowd_pressure = if on_ball {
            unsafe { std::ptr::read_unaligned(p.add(MP_CROWD_PRESSURE_OFFSET) as *const i32) }
        } else {
            0
        };
        let opps_within_radius = if on_ball { unsafe { *p.add(MP_OPPS_RADIUS_OFFSET) } } else { 0 };
        out[i] = LiveHeroSample {
            cand,
            status,
            cur_raw_flair: unsafe { *(p.add(MP_FLAIR_SIGNED_OFFSET) as *const i8) },
            cur_ppm: unsafe { std::ptr::read_unaligned(p.add(MP_PPM_OFFSET) as *const u64) },
            cur_flair_rolled: unsafe { std::ptr::read_unaligned(p.add(MP_FLAIR_ROLLED_OFFSET) as *const i32) },
            cur_drib_rolled: unsafe { std::ptr::read_unaligned(p.add(MP_DRIB_ROLLED_OFFSET) as *const i32) },
            cur_ft_rolled: unsafe { std::ptr::read_unaligned(p.add(MP_FT_ROLLED_OFFSET) as *const i32) },
            cur_salt: unsafe { std::ptr::read_unaligned(p.add(MP_SALT_OFFSET) as *const i32) },
            on_ball,
            crowd_pressure,
            opps_within_radius,
            refresh_ticks: unsafe { snapshot::read_refresh_ticks(p) },
            ca: unsafe { std::ptr::read_unaligned(p.add(MP_CA_OFFSET) as *const u16) },
        };
    }
    (ctx, count, out)
}

unsafe fn write_plan_if_changed(
    p: *mut u8,
    s: &LiveHeroSample,
    plan: &HeroUpdatePlan,
    first_raw_write: bool,
    orig_raw_flair: i8,
) {
    unsafe {
        if plan.new_raw_flair != s.cur_raw_flair {
            if first_raw_write {
                super::ensure_role_isolation_snapshot_before_raw_write(p, s.cand.uid, orig_raw_flair);
            }
            *(p.add(MP_FLAIR_SIGNED_OFFSET) as *mut i8) = plan.new_raw_flair;
        }
        if plan.new_ppm != s.cur_ppm {
            std::ptr::write_unaligned(p.add(MP_PPM_OFFSET) as *mut u64, plan.new_ppm);
        }
        if plan.new_flair_rolled != s.cur_flair_rolled {
            std::ptr::write_unaligned(p.add(MP_FLAIR_ROLLED_OFFSET) as *mut i32, plan.new_flair_rolled);
        }
        if plan.new_drib_rolled != s.cur_drib_rolled {
            std::ptr::write_unaligned(p.add(MP_DRIB_ROLLED_OFFSET) as *mut i32, plan.new_drib_rolled);
        }
        if plan.new_ft_rolled != s.cur_ft_rolled {
            std::ptr::write_unaligned(p.add(MP_FT_ROLLED_OFFSET) as *mut i32, plan.new_ft_rolled);
        }
        if plan.new_salt != s.cur_salt {
            std::ptr::write_unaligned(p.add(MP_SALT_OFFSET) as *mut i32, plan.new_salt);
        }
    }
}

unsafe fn restore_verified_player(p: *mut u8, snap: HeroSnapshot) {
    let cur_ticks = unsafe { snapshot::read_refresh_ticks(p) };
    unsafe {
        snap.restore_raw_and_ppm(p);
        if snapshot::should_restore_tier3(&snap, cur_ticks, MP_REFRESH_PENDING_TICK) {
            std::ptr::write_unaligned(p.add(MP_FLAIR_ROLLED_OFFSET) as *mut i32, snap.orig_flair_rolled);
            std::ptr::write_unaligned(p.add(MP_DRIB_ROLLED_OFFSET) as *mut i32, snap.orig_drib_rolled);
            std::ptr::write_unaligned(p.add(MP_FT_ROLLED_OFFSET) as *mut i32, snap.orig_ft_rolled);
            if snap.salt_modified {
                std::ptr::write_unaligned(p.add(MP_SALT_OFFSET) as *mut i32, snap.orig_salt);
            }
        }
    }
    HERO_RESTORES.fetch_add(1, Ordering::Relaxed);
}

fn active_uid_count(samples: &[LiveHeroSample], uid: u32) -> usize {
    samples
        .iter()
        .filter(|s| s.cand.uid == uid && matches!(s.status, 1 | 4 | 7))
        .count()
}

pub(super) unsafe fn try_fast_hero_visit(
    match_ptr: *mut u8,
    cfg: &Arc<HeroConfig>,
    source: MatchTickSource,
    custom_logger: Option<&Logger>,
) -> FastHeroVisit {
    match unsafe {
        match_cache::lookup_hero_with(match_ptr, cfg, |ctx, cands| read_live_samples(ctx, cands))
    } {
        HeroLookupResult::Miss => FastHeroVisit::Miss,
        HeroLookupResult::NoHeroes => FastHeroVisit::Done(HandledHeroes::new()),
        HeroLookupResult::Candidates((ctx, count, samples)) => {
            let handled = unsafe {
                apply_fast_samples(match_ptr as usize, cfg, source, ctx, &samples[..count], custom_logger)
            };
            FastHeroVisit::Done(handled)
        }
    }
}

unsafe fn apply_one_fast_candidate(
    guard: &mut HeroRuntimeStore,
    pass: &FastPassCtx<'_>,
    samples: &[LiveHeroSample],
    s: &LiveHeroSample,
    out: &mut (HandledHeroes, FastLogBatch),
) {
    let snap_key: PlayerSnapshotKey = (pass.base, pass.ctx.match_seed, s.cand.player_ptr);
    let uid_key: UidLogKey = (pass.base, pass.ctx.match_seed, s.cand.uid);
    guard.drop_snapshot_of_other_uid(snap_key, s.cand.uid);
    let is_active = matches!(s.status, 1 | 4 | 7);
    let resolved_opt = pass.hero_cfg.resolve_player(s.cand.uid);
    let is_dup = resolved_opt.is_some() && is_active && active_uid_count(samples, s.cand.uid) > 1;
    if is_dup {
        if guard.warned_duplicates.insert(uid_key) && out.1.dup_len < MAX_HERO_FAST {
            out.1.dup_warns[out.1.dup_len] = s.cand.uid;
            out.1.dup_len += 1;
        }
        if pass.is_new_tick {
            HERO_DUP_SKIPS.fetch_add(1, Ordering::Relaxed);
        }
    }
    let should_apply_on =
        pass.hero_cfg.mode == HeroMode::On && is_active && resolved_opt.is_some() && !is_dup;
    if !should_apply_on {
        if let Some(snap) = guard.remove_snapshot(&snap_key) {
            unsafe { restore_verified_player(s.cand.player_ptr as *mut u8, snap) };
        }
    }
    if pass.hero_cfg.mode == HeroMode::Observe && is_active && !is_dup && let Some(resolved) = resolved_opt {
        if pass.is_new_tick {
            HERO_OBSERVE_HITS.fetch_add(1, Ordering::Relaxed);
        }
        if guard.logged_observe.insert(uid_key) && out.1.obs_len < MAX_HERO_FAST {
            out.1.obs_logs[out.1.obs_len] = (s.cand.uid, resolved.preset, s.ca, s.status, s.on_ball);
            out.1.obs_len += 1;
        }
        return;
    }
    if !should_apply_on {
        return;
    }
    let resolved = resolved_opt.unwrap();
    if s.cand.is_gk && !resolved.allow_gk {
        if let Some(snap) = guard.remove_snapshot(&snap_key) {
            unsafe { restore_verified_player(s.cand.player_ptr as *mut u8, snap) };
        }
        return;
    }
    out.0.push(s.cand.player_ptr);
    let snapshot = guard.get_or_insert_snapshot(
        snap_key,
        HeroSnapshot {
            uid: s.cand.uid,
            orig_raw_flair: s.cur_raw_flair,
            last_raw_flair: None,
            owned_ppm: 0,
            orig_flair_rolled: s.cur_flair_rolled,
            orig_drib_rolled: s.cur_drib_rolled,
            orig_ft_rolled: s.cur_ft_rolled,
            orig_salt: s.cur_salt,
            last_t3_roll_tick: s.refresh_ticks.t3_roll,
            last_refresh_tick: s.refresh_ticks.t2_refresh,
            salt_modified: false,
        },
    );
    let first_raw_write = snapshot.last_raw_flair.is_none();
    let my_goals = pass.ctx.team_goals[s.cand.team_idx as usize];
    let opp_goals = pass.ctx.team_goals[1 - s.cand.team_idx as usize];
    if let Some(plan) = eval_hero_update(
        HeroEvalInput {
            resolved,
            is_gk: s.cand.is_gk,
            natural_attacker: s.cand.natural_attacker,
            cur_raw_flair: s.cur_raw_flair,
            cur_ppm: s.cur_ppm,
            cur_flair_rolled: s.cur_flair_rolled,
            cur_drib_rolled: s.cur_drib_rolled,
            cur_ft_rolled: s.cur_ft_rolled,
            cur_salt: s.cur_salt,
            match_seed: pass.ctx.match_seed,
            match_tick: pass.ctx.match_tick,
            refresh_ticks: s.refresh_ticks,
            match_clock: pass.ctx.match_clock,
            team_goals: my_goals,
            opp_goals: opp_goals,
            on_ball: s.on_ball,
            crowd_pressure: s.crowd_pressure,
            opps_within_radius: s.opps_within_radius,
        },
        snapshot,
    ) {
        unsafe {
            write_plan_if_changed(
                s.cand.player_ptr as *mut u8,
                s,
                &plan,
                first_raw_write,
                snapshot.orig_raw_flair,
            );
        }
        if plan.any_field_changed {
            out.1.first_write.get_or_insert((s.cand.uid, resolved.preset, plan, s.on_ball));
            if pass.is_new_tick {
                HERO_BOOSTS.fetch_add(1, Ordering::Relaxed);
                if plan.salt_locked_this_tick {
                    HERO_SALT_LOCKS.fetch_add(1, Ordering::Relaxed);
                }
            }
        }
    }
}

unsafe fn apply_fast_samples(
    base: usize,
    hero_cfg: &HeroConfig,
    source: MatchTickSource,
    ctx: HeroFastContext,
    samples: &[LiveHeroSample],
    custom_logger: Option<&Logger>,
) -> HandledHeroes {
    let match_key: MatchKey = (base, ctx.match_seed);
    let has_active_hero = samples.iter().any(|s| matches!(s.status, 1 | 4 | 7));
    let mut out = (HandledHeroes::new(), FastLogBatch::new());

    {
        let mut guard = store().lock().unwrap_or_else(|e| e.into_inner());
        probe::inc_lock_and_scan();
        guard.visit_counter += 1;
        let visit_stamp = guard.visit_counter;
        let is_new_tick = guard.last_counted_tick.get(&match_key).copied() != Some(ctx.match_tick);
        if is_new_tick && has_active_hero {
            guard.last_counted_tick.insert(match_key, ctx.match_tick);
        }
        probe::record_tick_counter(guard.last_counted_tick.get(&match_key).map(|&t| (match_key, t)));
        let pass = FastPassCtx { base, hero_cfg, ctx, is_new_tick };
        for s in samples {
            unsafe { apply_one_fast_candidate(&mut guard, &pass, samples, s, &mut out) };
        }
        guard.finish_visit(match_key, false, true, visit_stamp);
        out.1.log_write = out.1.first_write.is_some() && guard.write_log.record(source);
    }

    out.1.emit(source, ctx.match_tick, custom_logger);
    out.0
}
