//! Generation-cancelled background worker and workbench bridge for Sandbox (`Ctrl+4`).

use crate::app::{EditState, EditTarget, ToastKind, TunerApp};
use crate::hero_desk::HeroDesk;
use crate::hero_feedback::HeroToast;
use crate::sandbox_desk::{
    BakedDivergentReel, PendingHeroWrite, SandboxWhatIfState, plan_what_if_write_back,
    sync_workbench_identity_after_what_if,
};
use crate::sandbox_text::{SandboxText, text};
use crate::ws::Workspace;
use fm27_sandbox::patch::SianimPatchConfig;
use fm27_sandbox::pose::SianimPoseSolver;
use fm27_sandbox::sianim::{AnimCatalog, AnimClipData, AnimGender};
use fm27_sandbox::sim::{
    DivergentReelPayload, DuelMode, DuelPayload, DuelRequest, Pcg32, PlayerGender,
    ResolvedDuelRuntime, SandboxEngine, SandboxHeroEvalTarget, SandboxPlayerProfile,
    SandboxScenarioConfig, SimRequest, SimResult, apply_what_if_to_workbench_for_target,
    decorate_duel_summary,
};
use fm27_tuner_core::{HeroConfig, HeroPresetKind, Lang, LeverConfig};
use gpui::{Bounds, Context, KeyDownEvent, Pixels};
use std::{cell::Cell, collections::HashMap, sync::Arc, time::{Duration, Instant, SystemTime, UNIX_EPOCH}};

const fn player_to_anim_gender(g: PlayerGender) -> AnimGender {
    match g { PlayerGender::Male => AnimGender::Male, PlayerGender::Female => AnimGender::Female }
}

struct WorkerInput {
    profile: SandboxPlayerProfile, scenario: SandboxScenarioConfig,
    tuned_levers: LeverConfig, tuned_hero: HeroConfig, hero_target: SandboxHeroEvalTarget,
    patch_cfg: SianimPatchConfig, is_watched_match: bool, lang: Lang,
    catalog: Option<Arc<AnimCatalog>>, solver: Option<Arc<SianimPoseSolver>>,
    engine_epoch: u64, cached_engine: Option<Arc<SandboxEngine>>,
}

struct DuelJobOutcome {
    duel: DuelPayload, clips: Arc<HashMap<String, Arc<AnimClipData>>>,
    runtime: Arc<ResolvedDuelRuntime>, gender: PlayerGender, has_solver: bool,
}

struct ReelJobOutcome {
    reel: DivergentReelPayload, clips: Arc<HashMap<String, Arc<AnimClipData>>>,
    runtimes: Vec<Arc<ResolvedDuelRuntime>>, gender: PlayerGender, has_solver: bool,
}

fn cache_run_engine(run: &mut crate::sandbox_desk::SandboxRunState, epoch: u64, eng: Arc<SandboxEngine>) {
    if run.engine_epoch == epoch { run.cached_engine = Some(eng); run.cached_engine_epoch = epoch; }
}

fn resolve_engine(inp: &WorkerInput) -> Arc<SandboxEngine> {
    inp.cached_engine.clone().unwrap_or_else(|| Arc::new(SandboxEngine::from_catalog(inp.catalog.as_deref())))
}

fn decode_needed_clips(catalog: Option<&AnimCatalog>, keys: &[String]) -> Arc<HashMap<String, Arc<AnimClipData>>> {
    let mut map = HashMap::new();
    if let Some(cat) = catalog {
        for key in keys {
            if !map.contains_key(key) && let Ok(clip) = cat.decode_clip_by_key(key) { map.insert(key.clone(), Arc::new(clip)); }
        }
    }
    Arc::new(map)
}

fn build_duel_req<'a>(inp: &'a WorkerInput) -> DuelRequest<'a> {
    DuelRequest {
        profile: &inp.profile, scenario: &inp.scenario, tuned_levers: &inp.tuned_levers,
        tuned_hero: Some(&inp.tuned_hero), hero_target: &inp.hero_target,
        patch_cfg: &inp.patch_cfg, is_watched_match: inp.is_watched_match, lang: inp.lang,
    }
}

fn build_duel_outcome(inp: &WorkerInput, duel: DuelPayload) -> DuelJobOutcome {
    let clips = decode_needed_clips(inp.catalog.as_deref(), &duel.clip_keys_needed);
    let runtime = Arc::new(ResolvedDuelRuntime::build(&duel, &clips, inp.solver.as_deref()));
    DuelJobOutcome { duel, clips, runtime, gender: inp.profile.gender, has_solver: inp.solver.is_some() }
}

#[derive(Debug, PartialEq, Eq)]
enum HeroSettleAction { StartNextPreset { uid: u32, preset: HeroPresetKind }, Toast(ToastKind, SandboxText) }

fn settle_pending_hero_write<F: Clone>(
    pending: PendingHeroWrite, hero: &HeroDesk<F>, what_if: &mut SandboxWhatIfState, hero_target: &mut SandboxHeroEvalTarget,
) -> HeroSettleAction {
    let failed = hero.blocked() || hero.feedback.toasts.iter().any(|t| matches!(t, HeroToast::Error(_) | HeroToast::SavedReadError(_)));
    match pending {
        PendingHeroWrite::Mode { mode, next_preset } => {
            if !failed && hero.config().is_some_and(|c| c.mode == mode) {
                if let Some((uid, preset)) = next_preset { return HeroSettleAction::StartNextPreset { uid, preset }; }
                if what_if.overrides.is_empty() { what_if.expanded = false; }
                return HeroSettleAction::Toast(ToastKind::Success, SandboxText::WriteBackDone);
            }
            what_if.overrides.hero_mode.get_or_insert(mode);
            if let Some((_, p)) = next_preset { what_if.overrides.hero_preset.get_or_insert(p); }
        }
        PendingHeroWrite::Preset { uid, preset } => {
            if !failed && hero.config().and_then(|c| c.find_player(uid)).is_some_and(|p| p.preset == preset) {
                if hero_target.selected_uid == Some(uid) { hero_target.fallback_preset = preset; }
                if what_if.overrides.is_empty() { what_if.expanded = false; }
                return HeroSettleAction::Toast(ToastKind::Success, SandboxText::WriteBackDone);
            }
            what_if.overrides.hero_preset.get_or_insert(preset);
        }
    }
    what_if.expanded = true;
    HeroSettleAction::Toast(ToastKind::Warning, SandboxText::WriteBackHeroSkipped)
}

fn clear_seed_edit_state(editing: &mut Option<EditState>, bounds: &Cell<Option<Bounds<Pixels>>>) {
    if editing.take_if(|e| e.target == EditTarget::SandboxSeed).is_some() { bounds.set(None); }
}

fn complete_reel_job(
    sbx: &mut crate::sandbox_desk::SandboxDesk, editing: &mut Option<EditState>, bounds: &Cell<Option<Bounds<Pixels>>>,
    epoch: u64, my_gen: u64, eng: Arc<SandboxEngine>, outcome: ReelJobOutcome,
) {
    cache_run_engine(&mut sbx.run, epoch, eng);
    if sbx.run.duel_gen == my_gen {
        clear_seed_edit_state(editing, bounds);
        let has_duels = !outcome.reel.duels.is_empty();
        sbx.run.decoded_clips = outcome.clips;
        if has_duels {
            sbx.run.reel = Some(BakedDivergentReel {
                payload: outcome.reel, runtimes: outcome.runtimes,
                gender: outcome.gender, has_solver: outcome.has_solver,
            });
            sbx.select_reel_step(0);
        } else {
            sbx.run.reel = None;
            sbx.run.duel_rev = sbx.run.duel_rev.wrapping_add(1);
            sbx.run.duel_runtime = None; sbx.run.duel_runtime_sig = None;
        }
        sbx.run.duel_busy = false;
    }
}

impl TunerApp {
    fn snapshot_sandbox_input(&self) -> WorkerInput {
        let sbx = &self.ws.sandbox;
        let base_hero = self.ws.hero.config().cloned().unwrap_or_default();
        let (tuned_levers, tuned_hero, hero_target) =
            sbx.what_if.overrides.resolve_effective(&self.config, &base_hero, &sbx.player.hero_target);
        let cached_engine = (sbx.run.cached_engine_epoch == sbx.run.engine_epoch)
            .then(|| sbx.run.cached_engine.clone()).flatten();
        let solver = self.ws.anim.solver_for(player_to_anim_gender(sbx.player.profile.gender));
        WorkerInput {
            profile: sbx.player.profile.clone(), scenario: sbx.scenario.config.clone(),
            tuned_levers, tuned_hero, hero_target, patch_cfg: self.ws.sianim_patch.clone(),
            is_watched_match: sbx.what_if.is_watched_match, lang: self.lang,
            catalog: sbx.run.catalog.clone().or_else(|| self.ws.anim.catalog_arc()),
            solver, engine_epoch: sbx.run.engine_epoch, cached_engine,
        }
    }

    fn finish_duel_job(&mut self, epoch: u64, eng: Arc<SandboxEngine>, my_gen: u64, outcome: DuelJobOutcome, sync_seed: bool) {
        cache_run_engine(&mut self.ws.sandbox.run, epoch, eng);
        if self.ws.sandbox.run.duel_gen == my_gen {
            if sync_seed { self.clear_sandbox_seed_editor(); self.ws.sandbox.run.set_seed(outcome.duel.seed); }
            let sbx = &mut self.ws.sandbox;
            sbx.run.duel = Some(outcome.duel); sbx.run.decoded_clips = outcome.clips;
            sbx.run.duel_rev = sbx.run.duel_rev.wrapping_add(1);
            sbx.run.duel_runtime = Some(outcome.runtime);
            sbx.run.duel_runtime_sig = Some((sbx.run.duel_rev, outcome.gender, outcome.has_solver));
            sbx.run.scan_progress = None; sbx.run.duel_busy = false; sbx.playback.restart();
        }
    }

    fn begin_duel_job(&mut self, clear_reel: bool, scan_prog: Option<(u32, u32)>) -> (WorkerInput, u64, u64) {
        self.clear_sandbox_seed_editor();
        if clear_reel { self.ws.sandbox.run.reel = None; }
        (self.ws.sandbox.run.scan_progress, self.ws.sandbox.run.duel_busy) = (scan_prog, true);
        self.ws.sandbox.run.duel_gen = self.ws.sandbox.run.duel_gen.wrapping_add(1);
        let inp = self.snapshot_sandbox_input();
        let (my_gen, epoch) = (self.ws.sandbox.run.duel_gen, inp.engine_epoch);
        (inp, my_gen, epoch)
    }

    /// Clears active `EditTarget::SandboxSeed` editor so external seed updates are never reverted.
    pub(crate) fn clear_sandbox_seed_editor(&mut self) { clear_seed_edit_state(&mut self.editing, &self.active_edit_bounds); }

    /// Finalizes `EditTarget::SandboxSeed` on outside-click, running the seed if it changed.
    pub(crate) fn finalize_active_sandbox_seed(&mut self, cx: &mut Context<Self>) {
        if let Some(ed) = self.editing.take_if(|e| e.target == EditTarget::SandboxSeed) {
            self.active_edit_bounds.set(None);
            if crate::ws::finalize_sandbox_seed_edit(&mut self.ws.sandbox, &ed.buffer) { self.sandbox_run_seed(self.ws.sandbox.run.seed, cx); return; }
            cx.notify();
        }
    }

    /// Marks Live Sync stale when main workbench attributes, stars, or hero config change.
    pub(crate) fn mark_workbench_dirty(&mut self) {
        self.ws.sandbox.run.workbench_dirty = true;
        self.ws.sandbox.run.debounce_gen = self.ws.sandbox.run.debounce_gen.wrapping_add(1);
    }

    /// Launches initial simulation or 120ms debounced refresh when Sandbox is active and stale.
    pub(crate) fn ensure_sandbox_fresh(&mut self, cx: &mut Context<Self>) {
        if self.ws.sandbox.run.catalog.is_none() && let Some(cat) = self.ws.anim.catalog_arc() { self.ws.sandbox.notify_catalog_ready(Some(cat)); }
        if !self.ws.sandbox.run.initialized && !self.ws.sandbox.is_computing() {
            self.ws.sandbox.localize_for_lang(self.lang);
            (self.ws.sandbox.run.initialized, self.ws.sandbox.run.workbench_dirty) = (true, false);
            self.sandbox_refresh_all(cx); return;
        }
        if self.ws.sandbox.run.workbench_dirty {
            self.ws.sandbox.run.workbench_dirty = false;
            let gen_id = self.ws.sandbox.run.debounce_gen;
            let duel_gen_at_sched = self.ws.sandbox.run.duel_gen;
            cx.spawn(async move |this, cx| {
                cx.background_executor().timer(Duration::from_millis(120)).await;
                let _ = this.update(cx, |app, cx| if app.ws.sandbox.run.debounce_gen == gen_id {
                    app.spawn_sandbox_refresh(app.ws.sandbox.run.duel_gen == duel_gen_at_sched, cx);
                });
            }).detach();
        }
    }

    fn spawn_sandbox_refresh(&mut self, refresh_duel: bool, cx: &mut Context<Self>) {
        (self.ws.sandbox.run.workbench_dirty, self.ws.sandbox.run.sim_busy) = (false, true);
        let seed = self.ws.sandbox.run.seed;
        self.ws.sandbox.run.sim_gen = self.ws.sandbox.run.sim_gen.wrapping_add(1);
        let my_sim = self.ws.sandbox.run.sim_gen;
        let (inp, my_duel, epoch) = if refresh_duel {
            let (i, g, e) = self.begin_duel_job(true, None);
            (i, Some(g), e)
        } else {
            let i = self.snapshot_sandbox_input();
            let e = i.engine_epoch;
            (i, None, e)
        };
        let task = cx.background_executor().spawn(async move {
            let eng = resolve_engine(&inp);
            let sim: SimResult = eng.run_simulation(&SimRequest {
                profile: &inp.profile, scenario: &inp.scenario, tuned_levers: &inp.tuned_levers,
                tuned_hero: Some(&inp.tuned_hero), hero_target: &inp.hero_target,
                patch_cfg: &inp.patch_cfg, is_watched_match: inp.is_watched_match, trials: 10_000, lang: inp.lang,
            });
            let duel = refresh_duel.then(|| build_duel_outcome(&inp, eng.generate_duel(&build_duel_req(&inp), seed))); (eng, sim, duel)
        });
        cx.spawn(async move |this, cx| {
            let (eng, sim, duel_out) = task.await;
            let _ = this.update(cx, |app, cx| {
                if app.ws.sandbox.run.sim_gen == my_sim { app.ws.sandbox.run.sim_result = Some(sim); app.ws.sandbox.run.sim_busy = false; }
                if let (Some(g), Some(out)) = (my_duel, duel_out) { app.finish_duel_job(epoch, eng, g, out, false); } else { cache_run_engine(&mut app.ws.sandbox.run, epoch, eng); }
                cx.notify();
            });
        }).detach();
        cx.notify();
    }
    /// Syncs newly loaded `AnimCatalog` into Sandbox and re-indexes off the UI thread.
    pub(crate) fn on_anim_catalog_ready(&mut self, cx: &mut Context<Self>) {
        self.ws.sandbox.notify_catalog_ready(self.ws.anim.catalog_arc());
        if self.ws.sandbox.run.initialized { self.sandbox_refresh_all(cx); }
    }
    /// Switches to Sandbox, enables `clip_id`, picks a matching scenario, and hunts a divergent seed.
    pub(crate) fn jump_to_hidden_clip(&mut self, clip_id: u32, cx: &mut Context<Self>) {
        self.switch_workspace(Workspace::Sandbox);
        self.ws.sandbox.prepare_hidden_clip_test(clip_id, &mut self.ws.sianim_patch, self.lang);
        self.persist_sianim_patch_config(); self.ws.sandbox.run.initialized = true;
        self.sandbox_refresh_all(cx); self.sandbox_find_divergent(cx); cx.notify();
    }
    /// Runs 10,000-trial `rayon` Monte Carlo plus current-seed duel on a background thread.
    pub(crate) fn sandbox_refresh_all(&mut self, cx: &mut Context<Self>) { self.spawn_sandbox_refresh(true, cx); }
    /// Evaluates a single explicit PCG32 `seed` duel off the UI thread.
    pub(crate) fn sandbox_run_seed(&mut self, seed: u32, cx: &mut Context<Self>) {
        self.ws.sandbox.run.set_seed(seed);
        let (inp, my_gen, epoch) = self.begin_duel_job(true, None);
        let task = cx.background_executor().spawn(async move {
            let eng = resolve_engine(&inp);
            let out = build_duel_outcome(&inp, eng.generate_duel(&build_duel_req(&inp), seed)); (eng, out)
        });
        cx.spawn(async move |this, cx| {
            let (eng, out) = task.await;
            let _ = this.update(cx, |app, cx| { app.finish_duel_job(epoch, eng, my_gen, out, false); cx.notify(); });
        }).detach();
        cx.notify();
    }
    /// Picks a fresh random PCG32 seed (unless locked) and re-evaluates the duel.
    pub(crate) fn sandbox_shuffle_seed(&mut self, cx: &mut Context<Self>) {
        if self.ws.sandbox.run.seed_locked { self.sandbox_run_seed(self.ws.sandbox.run.seed, cx); return; }
        let nanos = SystemTime::now().duration_since(UNIX_EPOCH).map_or(1, |d| d.as_nanos() as u64);
        self.sandbox_run_seed(Pcg32::new(nanos ^ u64::from(self.ws.sandbox.run.seed), 0x9e37_79b9_7f4a_7c15).next_u32(), cx);
    }
    /// Scans up to 512 PCG32 seeds in 64-seed chunks with live progress and cancellation.
    pub(crate) fn sandbox_find_divergent(&mut self, cx: &mut Context<Self>) {
        let start_seed = self.ws.sandbox.run.seed.wrapping_add(1);
        let (inp, my_gen, epoch) = self.begin_duel_job(true, Some((0, 512)));
        let inp = Arc::new(inp);
        cx.spawn(async move |this, cx| {
            let eng = cx.background_executor().spawn({ let inp = inp.clone(); async move { resolve_engine(&inp) } }).await;
            let (mut offset, mut last_duel) = (0u32, None);
            while offset < 512 {
                if !this.update(cx, |app, cx| { if app.ws.sandbox.run.duel_gen != my_gen { return false; } app.ws.sandbox.run.scan_progress = Some((offset, 512)); cx.notify(); true }).unwrap_or(false) { return; }
                let mut duel = cx.background_executor().spawn({ let (inp, eng) = (inp.clone(), eng.clone()); async move { eng.find_divergent_duel(&build_duel_req(&inp), start_seed.wrapping_add(offset), 64) } }).await;
                let found = duel.divergent;
                duel.scanned_trials = if found { duel.scanned_trials + offset } else { (offset + 64).min(512) };
                decorate_duel_summary(&mut duel, inp.lang); last_duel = Some(duel);
                if found { break; }
                offset += 64;
            }
            if let Some(duel) = last_duel {
                let out = cx.background_executor().spawn({ let inp = inp.clone(); async move { build_duel_outcome(&inp, duel) } }).await;
                let _ = this.update(cx, |app, cx| { app.finish_duel_job(epoch, eng, my_gen, out, true); cx.notify(); });
            }
        }).detach();
        cx.notify();
    }
    /// Generates a 10-step Divergent Reel off the UI thread and activates step 0.
    pub(crate) fn sandbox_generate_reel(&mut self, cx: &mut Context<Self>) {
        let base_seed = self.ws.sandbox.run.seed.wrapping_add(1);
        let (inp, my_gen, epoch) = self.begin_duel_job(false, None);
        let task = cx.background_executor().spawn(async move {
            let eng = resolve_engine(&inp);
            let reel: DivergentReelPayload = eng.generate_divergent_reel(&build_duel_req(&inp), base_seed, 10, DuelMode::Divergent);
            let clips = decode_needed_clips(inp.catalog.as_deref(), &reel.clip_keys_needed);
            let runtimes: Vec<Arc<ResolvedDuelRuntime>> = reel.duels.iter().map(|d| Arc::new(ResolvedDuelRuntime::build(d, &clips, inp.solver.as_deref()))).collect();
            (eng, ReelJobOutcome { reel, clips, runtimes, gender: inp.profile.gender, has_solver: inp.solver.is_some() })
        });
        cx.spawn(async move |this, cx| {
            let (eng, out) = task.await;
            let _ = this.update(cx, |app, cx| { complete_reel_job(&mut app.ws.sandbox, &mut app.editing, &app.active_edit_bounds, epoch, my_gen, eng, out); cx.notify(); });
        }).detach();
        cx.notify();
    }

    /// Executes 2-stage 3-second armed write-back from Sandbox What-If into the main workbench.
    pub(crate) fn sandbox_press_write_back(&mut self, cx: &mut Context<Self>) {
        if !self.ws.sandbox.what_if.press_write_back(Instant::now()) {
            cx.spawn(async move |this, cx| {
                for _ in 0..4 {
                    cx.background_executor().timer(Duration::from_millis(900)).await;
                    let keep = this.update(cx, |app, cx| {
                        let armed = app.ws.sandbox.what_if.remaining_secs(Instant::now()).is_some();
                        if !armed { app.ws.sandbox.what_if.write_back_armed_at = None; }
                        cx.notify();
                        armed
                    }).unwrap_or(false);
                    if !keep { break; }
                }
            }).detach();
            cx.notify();
            return;
        }
        let hero_busy = self.ws.hero.blocked() || self.ws.hero.fingerprint().is_none()
            || self.ws.hero.path().is_none() || self.ws.sandbox.what_if.pending_hero.is_some();
        let (applied, plan) = plan_what_if_write_back(
            &mut self.ws.sandbox.what_if.overrides, &mut self.ws.sandbox.player.hero_target,
            hero_busy, self.ws.hero.config(),
        );
        if plan.mutates_levers { self.push_undo(); }
        let mut scratch_hero = self.ws.hero.config().cloned().unwrap_or_default();
        apply_what_if_to_workbench_for_target(&applied, &self.ws.sandbox.player.hero_target, &mut self.config, &mut scratch_hero);
        sync_workbench_identity_after_what_if(
            &applied, &self.config, &mut self.baseline_config, &mut self.active_preset,
            &mut self.baseline_preset, &mut self.active_profile_id, &mut self.active_profile_name, &mut self.ws.star,
        );
        let (mut hero_skipped, mut hero_io_started) = (plan.hero_skipped, false);
        if let Some(mode) = plan.start_mode {
            if let Some(job) = self.ws.hero.plan_set_mode(mode) {
                self.ws.sandbox.what_if.pending_hero = Some(PendingHeroWrite::Mode { mode, next_preset: plan.pending_preset });
                hero_io_started = true; self.run_hero_op(job, cx);
            } else {
                self.ws.sandbox.what_if.overrides.hero_mode.get_or_insert(mode);
                if let Some((_, p)) = plan.pending_preset { self.ws.sandbox.what_if.overrides.hero_preset.get_or_insert(p); }
                hero_skipped = true;
            }
        } else if let Some((uid, preset)) = plan.start_preset {
            if let Some(job) = self.ws.hero.plan_set_preset(uid, preset) {
                self.ws.sandbox.what_if.pending_hero = Some(PendingHeroWrite::Preset { uid, preset });
                hero_io_started = true; self.run_hero_op(job, cx);
            } else {
                self.ws.sandbox.what_if.overrides.hero_preset.get_or_insert(preset); hero_skipped = true;
            }
        }
        if self.ws.sandbox.what_if.overrides.is_empty() && !hero_io_started { self.ws.sandbox.what_if.expanded = false; }
        if hero_skipped { self.set_toast(ToastKind::Warning, text(SandboxText::WriteBackHeroSkipped, self.lang), None, cx); }
        else if !hero_io_started { self.set_toast(ToastKind::Success, text(SandboxText::WriteBackDone, self.lang), None, cx); }
        self.sandbox_refresh_all(cx);
    }

    /// Advances queued Sandbox Hero write-back steps and refreshes Sandbox once `HeroDesk` settles.
    pub(crate) fn sandbox_on_hero_settled(&mut self, cx: &mut Context<Self>) {
        if let Some(pending) = self.ws.sandbox.what_if.pending_hero.take() {
            match settle_pending_hero_write(pending, &self.ws.hero, &mut self.ws.sandbox.what_if, &mut self.ws.sandbox.player.hero_target) {
                HeroSettleAction::StartNextPreset { uid, preset } => {
                    if let Some(job) = self.ws.hero.plan_set_preset(uid, preset) {
                        self.ws.sandbox.what_if.pending_hero = Some(PendingHeroWrite::Preset { uid, preset });
                        self.run_hero_op(job, cx); return;
                    }
                    self.ws.sandbox.what_if.overrides.hero_preset.get_or_insert(preset);
                    self.ws.sandbox.what_if.expanded = true;
                    self.set_toast(ToastKind::Warning, text(SandboxText::WriteBackHeroSkipped, self.lang), None, cx);
                }
                HeroSettleAction::Toast(kind, key) => self.set_toast(kind, text(key, self.lang), None, cx),
            }
        }
        self.mark_workbench_dirty();
        if self.ws.active == Workspace::Sandbox && self.ws.sandbox.run.initialized { self.sandbox_refresh_all(cx); }
    }

    /// Syncs inline hex seed editor text from `EditTarget::SandboxSeed`.
    pub(crate) fn sync_sandbox_seed_input(&mut self, raw: &str) {
        self.ws.sandbox.run.seed_input = raw.chars().take(12).collect();
    }

    /// Commits `EditTarget::SandboxSeed` and evaluates that seed if valid, repainting on rejection.
    pub(crate) fn commit_sandbox_seed_input(&mut self, cx: &mut Context<Self>) {
        let raw = match self.editing.take_if(|e| e.target == EditTarget::SandboxSeed) {
            Some(ed) => { self.active_edit_bounds.set(None); ed.buffer }
            None => self.ws.sandbox.run.seed_input.clone(),
        };
        if self.ws.sandbox.run.parse_and_set_seed(&raw) { self.sandbox_run_seed(self.ws.sandbox.run.seed, cx); } else { cx.notify(); }
    }

    /// Handles non-editing Sandbox keyboard shortcuts (`Space`, `Left`, `Right`, `Esc`).
    pub(crate) fn handle_sandbox_keys(&mut self, ev: &KeyDownEvent, cx: &mut Context<Self>) -> bool {
        let m = &ev.keystroke.modifiers;
        if m.control || m.alt || m.platform { return false; }
        let total = self.ws.sandbox.run.duel_total_sec();
        match ev.keystroke.key.as_str() {
            "space" => {
                self.ws.sandbox.playback.playing = !self.ws.sandbox.playback.playing;
                self.ws.sandbox.playback.last_frame_at = self.ws.sandbox.playback.playing.then(Instant::now);
                cx.notify();
                true
            }
            "left" => { self.ws.sandbox.playback.step_frame(-1, total); cx.notify(); true }
            "right" => { self.ws.sandbox.playback.step_frame(1, total); cx.notify(); true }
            "escape" => {
                let sbx = &mut self.ws.sandbox;
                let had_overlay = sbx.run.reel.take().is_some()
                    | sbx.what_if.write_back_armed_at.take().is_some()
                    | std::mem::take(&mut sbx.player.hero_picker_open);
                if had_overlay { cx.notify(); }
                had_overlay
            }
            _ => false,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::hero_file_view::{Completion, Load};
    use crate::sandbox_desk::SandboxDesk;
    use fm27_sandbox::sim::{DefenderRole, player_preset_by_id, scenario_preset_by_id};
    use fm27_tuner_core::{HeroFileError, HeroFileState, HeroMode};
    use std::path::Path;

    #[test]
    fn localize_for_lang_updates_presets_defenders_and_dirty_flag() {
        let mut desk = SandboxDesk::default();
        desk.localize_for_lang(Lang::Ko);
        assert_eq!(desk.player.profile.name, player_preset_by_id("superstar", Lang::Ko).profile.name);
        assert_eq!(desk.scenario.config.defenders[0].label, scenario_preset_by_id("1v1_front", Lang::Ko).scenario.defenders[0].label);
        assert!(!desk.run.workbench_dirty);
        desk.player.step_attr(41, -1);
        desk.scenario.add_defender(Lang::Ko);
        desk.scenario.cycle_defender_role(0, Lang::Ko);
        desk.run.initialized = true;
        desk.localize_for_lang(Lang::Ja);
        assert_eq!(desk.player.profile.flair, 19);
        assert_eq!(desk.player.profile.name, player_preset_by_id("superstar", Lang::Ja).profile.name);
        assert_eq!(desk.scenario.config.defenders[0].label, DefenderRole::Flank.label(Lang::Ja));
        assert_eq!(desk.scenario.config.defenders[1].label, format!("{} 2", DefenderRole::RearChase.label(Lang::Ja)));
        assert!(desk.run.workbench_dirty && desk.run.debounce_gen == 1);
    }

    #[test]
    fn failed_step1_hero_mode_write_aborts_step2_preserves_error_and_restores_without_clobber() {
        use fm27_tuner_core::{HeroFileIoError, HeroFileIoStep};
        let mut hero: HeroDesk<&'static str> = HeroDesk::for_game_dir(Some(Path::new("FM27")));
        let read = hero.begin_reload().unwrap();
        let cfg = HeroConfig::parse_strict("hero_mode off\nhero_player 77 showman\n").unwrap();
        hero.finish_read(&read, Load::Snapshot(HeroFileState::Valid(cfg), "fp1"), UNIX_EPOCH);
        let job = hero.plan_set_mode(HeroMode::On).unwrap();
        let ro_err = HeroFileError::Io(HeroFileIoError { step: HeroFileIoStep::TargetReadOnly, kind: std::io::ErrorKind::PermissionDenied, os_code: None });
        let done = hero.finish_write(&job, Err(ro_err.clone()));
        assert!(matches!(done, Completion::Done));
        assert!(hero.feedback.toasts.contains(&HeroToast::Error(ro_err.clone())));

        let mut what_if = SandboxWhatIfState::default();
        what_if.overrides.hero_preset = Some(HeroPresetKind::Steady);
        let mut target = SandboxHeroEvalTarget { selected_uid: Some(77), ..Default::default() };
        let action = settle_pending_hero_write(
            PendingHeroWrite::Mode { mode: HeroMode::On, next_preset: Some((77, HeroPresetKind::Overload)) },
            &hero, &mut what_if, &mut target,
        );
        assert_eq!(action, HeroSettleAction::Toast(ToastKind::Warning, SandboxText::WriteBackHeroSkipped));
        assert!(hero.feedback.toasts.contains(&HeroToast::Error(ro_err)));
        assert_eq!(what_if.overrides.hero_mode, Some(HeroMode::On));
        assert_eq!(what_if.overrides.hero_preset, Some(HeroPresetKind::Steady));
        assert!(what_if.expanded && target.fallback_preset == HeroPresetKind::Showman);

        let mut what_if2 = SandboxWhatIfState::default();
        let action2 = settle_pending_hero_write(
            PendingHeroWrite::Mode { mode: HeroMode::On, next_preset: Some((77, HeroPresetKind::Overload)) },
            &hero, &mut what_if2, &mut target,
        );
        assert_eq!(action2, HeroSettleAction::Toast(ToastKind::Warning, SandboxText::WriteBackHeroSkipped));
        assert_eq!(what_if2.overrides.hero_preset, Some(HeroPresetKind::Overload));
    }

    #[test]
    fn seed_editor_clear_and_outside_click_finalize_keep_seed_synced() {
        let mut desk = SandboxDesk::default();
        let bounds = Cell::new(None);
        let mut editing = Some(EditState::new(EditTarget::SandboxSeed, "11111111".to_owned()));
        clear_seed_edit_state(&mut editing, &bounds);
        assert!(editing.is_none());
        let mut other = Some(EditState::new(EditTarget::AnimSearch, "rabona".to_owned()));
        clear_seed_edit_state(&mut other, &bounds);
        assert!(other.is_some());
        assert!(crate::ws::finalize_sandbox_seed_edit(&mut desk, "0000ABCD"));
        assert_eq!(desk.run.seed, 0x0000_ABCD);
        assert!(!crate::ws::finalize_sandbox_seed_edit(&mut desk, "not_hex"));
        assert_eq!(desk.run.seed_input, "0000ABCD");
    }

    #[test]
    fn async_reel_completion_clears_inflight_seed_editor_and_preserves_reel_on_step() {
        let mut desk = SandboxDesk::default();
        desk.run.duel_gen = 4;
        let eng = Arc::new(SandboxEngine::from_catalog(None));
        let tuned = LeverConfig::from_preset(fm27_tuner_core::BuiltinPreset::Balanced);
        let patch = SianimPatchConfig::default();
        let req = DuelRequest {
            profile: &desk.player.profile, scenario: &desk.scenario.config, tuned_levers: &tuned,
            tuned_hero: None, hero_target: &desk.player.hero_target, patch_cfg: &patch,
            is_watched_match: true, lang: Lang::En,
        };
        let reel = eng.generate_divergent_reel(&req, 1, 3, DuelMode::Divergent);
        let step1_seed = reel.duels[1].seed;
        let bounds = Cell::new(None);
        let mut editing = Some(EditState::new(EditTarget::SandboxSeed, "3F2A91C4".to_owned()));
        let epoch = desk.run.engine_epoch;
        let clips = Arc::new(HashMap::new());
        let rts: Vec<Arc<ResolvedDuelRuntime>> = reel.duels.iter()
            .map(|d| Arc::new(ResolvedDuelRuntime::build(d, &clips, None)))
            .collect();
        let outcome = ReelJobOutcome { reel, clips, runtimes: rts, gender: PlayerGender::Male, has_solver: false };
        complete_reel_job(&mut desk, &mut editing, &bounds, epoch, 4, eng, outcome);
        assert!(editing.is_none() && desk.run.duel_runtime.is_some() && desk.run.duel_rev == 1);
        if let Some(ed) = editing.take_if(|e| e.target == EditTarget::SandboxSeed) {
            let _ = crate::ws::finalize_sandbox_seed_edit(&mut desk, &ed.buffer);
        }
        desk.select_reel_step(1);
        assert!(desk.run.reel.is_some() && desk.run.duel_rev == 2 && desk.run.duel_runtime.is_some());
        assert_eq!(desk.run.duel_runtime_sig, Some((2, PlayerGender::Male, false)));
        assert_eq!(desk.run.seed, step1_seed);
    }
}
