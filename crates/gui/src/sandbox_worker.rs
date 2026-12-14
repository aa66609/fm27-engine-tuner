use crate::app::{EditState, EditTarget, ToastKind, TunerApp};
use crate::hero_desk::HeroDesk;
use crate::hero_feedback::HeroToast;
use crate::sandbox_deck_state::{
    ComparisonMode, PendingHeroWrite, close_deck_top_overlay, next_scenario_preset_id,
};
use crate::sandbox_desk::{
    BakedDivergentReel, SandboxDesk, SandboxRunState, plan_what_if_write_back,
    sync_workbench_identity_after_what_if,
};
use crate::sandbox_text::{SandboxText, text};
use crate::ui_sianim_prompt::SianimPromptTrigger;
use crate::stage_text::{StageText, stext};
use crate::ws::Workspace;
use fm27_sandbox::patch::SianimPatchConfig;
use fm27_sandbox::pose::SianimPoseSolver;
use fm27_sandbox::sianim::{AnimCatalog, AnimClipData, AnimGender};
use fm27_sandbox::sim::{
    ClipTriggerHint, DivergentReelPayload, DuelMode, DuelPayload, DuelRequest, Pcg32, PlayerGender, PodVariant,
    ResolvedDuelRuntime, SandboxEngine, SandboxHeroEvalTarget, SandboxPlayerProfile,
    SandboxScenarioConfig, ScenarioMode, ScenarioPreviewRow, SimRequest, SimResult,
    apply_what_if_to_workbench_for_target, decorate_duel_summary,
};
use fm27_tuner_core::{HeroConfig, HeroPresetKind, Lang, LeverConfig};
use gpui::{Bounds, Context, KeyDownEvent, Pixels, Window};
use std::{cell::Cell, collections::HashMap, sync::Arc, time::{Duration, Instant, SystemTime, UNIX_EPOCH}};

const fn player_to_anim_gender(g: PlayerGender) -> AnimGender {
    match g { PlayerGender::Male => AnimGender::Male, PlayerGender::Female => AnimGender::Female }
}

struct WorkerInput {
    profile: SandboxPlayerProfile,
    tuned_profile: Option<SandboxPlayerProfile>,
    scenario: SandboxScenarioConfig,
    tuned_levers: LeverConfig, tuned_hero: HeroConfig, hero_target: SandboxHeroEvalTarget,
    patch_cfg: SianimPatchConfig, is_watched_match: bool, lang: Lang,
    catalog: Option<Arc<AnimCatalog>>,
    solver: Option<Arc<SianimPoseSolver>>,
    tuned_solver: Option<Arc<SianimPoseSolver>>,
    engine_epoch: u64, cached_engine: Option<Arc<SandboxEngine>>,
}

struct DuelJobOutcome {
    duel: DuelPayload, clips: Arc<HashMap<String, Arc<AnimClipData>>>,
    runtime: Arc<ResolvedDuelRuntime>, gender: PlayerGender, tuned_gender: PlayerGender,
    has_solver: bool, previews: Vec<ScenarioPreviewRow>,
}

struct ReelJobOutcome {
    reel: DivergentReelPayload, clips: Arc<HashMap<String, Arc<AnimClipData>>>,
    runtimes: Vec<Arc<ResolvedDuelRuntime>>, previews: Vec<Vec<ScenarioPreviewRow>>,
    gender: PlayerGender, tuned_gender: PlayerGender,
    has_solver: bool,
}

fn cache_run_engine(run: &mut SandboxRunState, epoch: u64, eng: Arc<SandboxEngine>) {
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

fn build_duel_outcome(eng: &SandboxEngine, inp: &WorkerInput, duel: DuelPayload) -> DuelJobOutcome {
    let clips = decode_needed_clips(inp.catalog.as_deref(), &duel.clip_keys_needed);
    let runtime = Arc::new(ResolvedDuelRuntime::build_with_solvers(
        &duel, &clips, inp.solver.as_deref(), inp.tuned_solver.as_deref(),
    ));
    let tuned_gender = inp.tuned_profile.as_ref().map_or(inp.profile.gender, |p| p.gender);
    let previews = eng.preview_all_scenarios(&build_duel_req(inp), inp.tuned_profile.as_ref(), duel.seed);
    DuelJobOutcome {
        duel, clips, runtime, gender: inp.profile.gender, tuned_gender,
        has_solver: inp.solver.is_some() || inp.tuned_solver.is_some(), previews,
    }
}

#[derive(Debug, PartialEq, Eq)]
enum HeroSettleAction { StartNextPreset { uid: u32, preset: HeroPresetKind }, Toast(ToastKind, SandboxText) }

fn settle_pending_hero_write<F: Clone>(
    pending: PendingHeroWrite, hero: &HeroDesk<F>, desk: &mut SandboxDesk,
) -> HeroSettleAction {
    let what_if = &mut desk.what_if;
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
                for target in [&mut desk.player.hero_target, &mut desk.right_player.hero_target] {
                    if target.selected_uid == Some(uid) { target.fallback_preset = preset; }
                }
                if what_if.overrides.is_empty() { what_if.expanded = false; }
                return HeroSettleAction::Toast(ToastKind::Success, SandboxText::WriteBackDone);
            }
            what_if.overrides.hero_preset.get_or_insert(preset);
        }
    }
    what_if.expanded = true;
    HeroSettleAction::Toast(ToastKind::Warning, SandboxText::WriteBackHeroSkipped)
}

fn clear_seed_edit_state(run: &mut SandboxRunState, editing: &mut Option<EditState>, bounds: &Cell<Option<Bounds<Pixels>>>) {
    if editing.take_if(|e| e.target == EditTarget::SandboxSeed).is_some() { bounds.set(None); }
    run.seed_input = format!("{:08X}", run.seed);
}

fn align_clip_scenario(scenario: &mut SandboxScenarioConfig, hint: ClipTriggerHint) {
    scenario.carry_speed = hint.dribble_speed_mps.into();
    scenario.exit_angle_deg = hint.exit_angle_deg.into();
    let h = f64::from(hint.ball_height_m);
    scenario.ball_height_m = if scenario.mode == ScenarioMode::OverheadShot { h.max(1.2) } else { h };
}

fn install_duel(sbx: &mut SandboxDesk, outcome: DuelJobOutcome, sync_seed: bool) {
    if sync_seed { sbx.run.set_seed(outcome.duel.seed); }
    sbx.run.duel = Some(outcome.duel);
    sbx.run.decoded_clips = outcome.clips;
    sbx.run.duel_rev = sbx.run.duel_rev.wrapping_add(1);
    sbx.run.duel_runtime = Some(outcome.runtime);
    sbx.run.duel_runtime_sig = Some((sbx.run.duel_rev, outcome.gender, outcome.tuned_gender, outcome.has_solver));
    sbx.deck.scenario_previews = outcome.previews;
    sbx.playback.scrubbing = false;
    sbx.playback.flash_gate = None;
    sbx.playback.restart();
}

fn complete_reel_job(
    sbx: &mut crate::sandbox_desk::SandboxDesk, editing: &mut Option<EditState>, bounds: &Cell<Option<Bounds<Pixels>>>,
    epoch: u64, my_gen: u64, eng: Arc<SandboxEngine>, outcome: ReelJobOutcome,
) {
    cache_run_engine(&mut sbx.run, epoch, eng);
    if sbx.run.duel_gen == my_gen {
        sbx.run.duel_busy = false;
        if sbx.run.seed_locked { sbx.deck.overlays.reel_auto_playing = false; return; }
        clear_seed_edit_state(&mut sbx.run, editing, bounds);
        let has_duels = !outcome.reel.duels.is_empty();
        sbx.run.decoded_clips = outcome.clips;
        if has_duels {
            sbx.run.reel = Some(BakedDivergentReel {
                payload: outcome.reel, runtimes: outcome.runtimes, previews: outcome.previews,
                gender: outcome.gender, tuned_gender: outcome.tuned_gender, has_solver: outcome.has_solver,
            });
            sbx.select_reel_step(0);
        } else {
            sbx.run.reel = None;
            sbx.deck.overlays.reel_auto_playing = false;
            sbx.run.duel_rev = sbx.run.duel_rev.wrapping_add(1);
            sbx.run.duel_runtime = None; sbx.run.duel_runtime_sig = None;
        }
    }
}

fn tick_sandbox_playback(sbx: &mut SandboxDesk, now: Instant) -> bool {
    let auto = sbx.deck.overlays.reel_auto_playing;
    let total = sbx.run.duel_total_sec();
    sbx.playback.advance_clock_with_loop(now, total, sbx.deck.loop_enabled && !auto);
    if !auto || sbx.run.duel_busy { return false; }
    let ended = sbx.playback.playhead_sec >= total;
    let count = sbx.run.reel.as_ref().map_or(0, |r| r.payload.duels.len());
    if count == 0 || sbx.playback.scrubbing || (!ended && !sbx.playback.playing) {
        sbx.deck.overlays.reel_auto_playing = false;
        return false;
    }
    if !ended { return false; }
    let next = sbx.run.reel_index + 1;
    if next >= count {
        sbx.deck.overlays.reel_auto_playing = false;
        (sbx.playback.playing, sbx.playback.last_frame_at) = (false, None);
        return false;
    }
    sbx.select_reel_step(next)
}

impl TunerApp {
    fn snapshot_sandbox_input(&self) -> WorkerInput {
        let sbx = &self.ws.sandbox;
        let base_hero = self.ws.hero.config().cloned().unwrap_or_default();
        let right_state = sbx.effective_right_player();
        let (tuned_levers, tuned_hero, hero_target) =
            sbx.what_if.overrides.resolve_effective(&self.config, &base_hero, &right_state.hero_target);
        let cached_engine = (sbx.run.cached_engine_epoch == sbx.run.engine_epoch)
            .then(|| sbx.run.cached_engine.clone()).flatten();
        let solver = self.ws.anim.solver_for(player_to_anim_gender(sbx.player.profile.gender));
        let tuned_profile = sbx.tuned_player_override().cloned();
        let tuned_gender = tuned_profile.as_ref().map_or(sbx.player.profile.gender, |p| p.gender);
        let tuned_solver = self.ws.anim.solver_for(player_to_anim_gender(tuned_gender));
        WorkerInput {
            profile: sbx.player.profile.clone(), tuned_profile, scenario: sbx.scenario.config.clone(),
            tuned_levers, tuned_hero, hero_target, patch_cfg: self.ws.sianim_patch.clone(),
            is_watched_match: sbx.what_if.is_watched_match, lang: self.lang,
            catalog: sbx.run.catalog.clone().or_else(|| self.ws.anim.catalog_arc()),
            solver, tuned_solver, engine_epoch: sbx.run.engine_epoch, cached_engine,
        }
    }

    fn finish_duel_job(&mut self, epoch: u64, eng: Arc<SandboxEngine>, my_gen: u64, outcome: DuelJobOutcome, sync_seed: bool, cx: &mut Context<Self>) -> bool {
        let run = &mut self.ws.sandbox.run;
        cache_run_engine(run, epoch, eng);
        if run.duel_gen != my_gen { return false; }
        (run.scan_progress, run.duel_busy) = (None, false);
        if sync_seed {
            if run.seed_locked {
                self.sandbox_run_seed(self.ws.sandbox.run.seed, cx);
                return false;
            }
            self.clear_sandbox_seed_editor();
        }
        install_duel(&mut self.ws.sandbox, outcome, sync_seed);
        true
    }

    fn begin_duel_job(&mut self, clear_reel: bool, scan_prog: Option<(u32, u32)>) -> (WorkerInput, u64, u64) {
        self.clear_sandbox_seed_editor();
        if clear_reel { self.ws.sandbox.clear_reel(); }
        (self.ws.sandbox.run.scan_progress, self.ws.sandbox.run.duel_busy) = (scan_prog, true);
        self.ws.sandbox.run.duel_gen = self.ws.sandbox.run.duel_gen.wrapping_add(1);
        let inp = self.snapshot_sandbox_input();
        let (my_gen, epoch) = (self.ws.sandbox.run.duel_gen, inp.engine_epoch);
        (inp, my_gen, epoch)
    }

    /// Clears active `EditTarget::SandboxSeed` editor so external seed updates are never reverted.
    pub(crate) fn clear_sandbox_seed_editor(&mut self) {
        clear_seed_edit_state(&mut self.ws.sandbox.run, &mut self.editing, &self.active_edit_bounds);
    }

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
        if std::mem::take(&mut self.sianim_prompt.pending_sandbox_trigger) {
            self.maybe_open_sianim_prompt(SianimPromptTrigger::Sandbox, cx);
        }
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
            let sim: SimResult = eng.run_simulation_paired(
                &SimRequest {
                    profile: &inp.profile, scenario: &inp.scenario, tuned_levers: &inp.tuned_levers,
                    tuned_hero: Some(&inp.tuned_hero), hero_target: &inp.hero_target,
                    patch_cfg: &inp.patch_cfg, is_watched_match: inp.is_watched_match, trials: 10_000, lang: inp.lang,
                },
                inp.tuned_profile.as_ref(),
            );
            let duel = refresh_duel.then(|| {
                let d = eng.generate_duel_paired(&build_duel_req(&inp), inp.tuned_profile.as_ref(), seed);
                build_duel_outcome(&eng, &inp, d)
            });
            (eng, sim, duel)
        });
        cx.spawn(async move |this, cx| {
            let (eng, sim, duel_out) = task.await;
            let _ = this.update(cx, |app, cx| {
                if app.ws.sandbox.run.sim_gen == my_sim { app.ws.sandbox.run.sim_result = Some(sim); app.ws.sandbox.run.sim_busy = false; }
                if let (Some(g), Some(out)) = (my_duel, duel_out) { app.finish_duel_job(epoch, eng, g, out, false, cx); } else { cache_run_engine(&mut app.ws.sandbox.run, epoch, eng); }
                cx.notify();
            });
        }).detach();
        cx.notify();
    }
    /// Syncs newly loaded `AnimCatalog` into Sandbox and re-indexes off the UI thread.
    pub(crate) fn on_anim_catalog_ready(&mut self, cx: &mut Context<Self>) {
        self.ws.sandbox.notify_catalog_ready(self.ws.anim.catalog_arc());
        if self.ws.sandbox.run.initialized { self.sandbox_refresh_preserving_handoff(cx); }
    }
    /// Refreshes the simulation and silently re-hunts an active, playable Pack clip.
    pub(crate) fn sandbox_refresh_preserving_handoff(&mut self, cx: &mut Context<Self>) {
        self.sandbox_refresh_all(cx);
        if let Some((id, label, side)) = self.ws.sandbox.deck.clip_handoff_banner.clone()
            && !label.contains("(0:NONE)")
            && let Some(clip_id) = id.strip_prefix('#').and_then(|s| s.parse::<u32>().ok())
        {
            self.sandbox_find_clip_duel_inner(clip_id, label, side, false, cx);
        }
    }
    /// Enables the hidden move on the tuned side and searches for a seed that triggers it.
    pub(crate) fn jump_to_hidden_clip(&mut self, clip_id: u32, cx: &mut Context<Self>) {
        self.switch_workspace(Workspace::Sandbox);
        self.sianim_prompt.pending_sandbox_trigger = false;
        self.ws.sandbox.prepare_hidden_clip_test(clip_id, &mut self.ws.sianim_patch, self.lang);
        self.persist_sianim_patch_config(); self.ws.sandbox.run.initialized = true;
        let label = self.ws.anim.catalog().and_then(|cat| cat.clip_meta(&format!("pack:{clip_id}")))
            .map(|meta| meta.label(self.lang).to_owned()).unwrap_or_default();
        self.sandbox_refresh_all(cx);
        self.sandbox_find_clip_duel(clip_id, label, PodVariant::Tuned, cx);
    }
    /// Runs 10,000-trial `rayon` Monte Carlo plus current-seed duel on a background thread.
    pub(crate) fn sandbox_refresh_all(&mut self, cx: &mut Context<Self>) { self.spawn_sandbox_refresh(true, cx); }
    /// Evaluates a single explicit PCG32 `seed` duel off the UI thread.
    pub(crate) fn sandbox_run_seed(&mut self, seed: u32, cx: &mut Context<Self>) {
        self.ws.sandbox.run.set_seed(seed);
        let (inp, my_gen, epoch) = self.begin_duel_job(true, None);
        let task = cx.background_executor().spawn(async move {
            let eng = resolve_engine(&inp);
            let d = eng.generate_duel_paired(&build_duel_req(&inp), inp.tuned_profile.as_ref(), seed);
            let out = build_duel_outcome(&eng, &inp, d);
            (eng, out)
        });
        cx.spawn(async move |this, cx| {
            let (eng, out) = task.await;
            let _ = this.update(cx, |app, cx| { app.finish_duel_job(epoch, eng, my_gen, out, false, cx); cx.notify(); });
        }).detach();
        cx.notify();
    }
    pub(crate) fn sandbox_seed_locked(&mut self, cx: &mut Context<Self>) -> bool {
        if !self.ws.sandbox.run.seed_locked { return false; }
        self.set_toast(ToastKind::Warning, stext(StageText::SeedLockedToast, self.lang), None, cx);
        cx.notify();
        true
    }
    /// Picks a fresh random PCG32 seed (unless locked) and re-evaluates the duel.
    pub(crate) fn sandbox_shuffle_seed(&mut self, cx: &mut Context<Self>) {
        if self.sandbox_seed_locked(cx) { return; }
        let nanos = SystemTime::now().duration_since(UNIX_EPOCH).map_or(1, |d| d.as_nanos() as u64);
        self.sandbox_run_seed(Pcg32::new(nanos ^ u64::from(self.ws.sandbox.run.seed), 0x9e37_79b9_7f4a_7c15).next_u32(), cx);
    }
    /// Searches the selected side for an exact Pack clip using the current paired profiles.
    pub(crate) fn sandbox_find_clip_duel(&mut self, clip_id: u32, clip_label: String, target_side: PodVariant, cx: &mut Context<Self>) {
        self.sandbox_find_clip_duel_inner(clip_id, clip_label, target_side, true, cx);
    }
    fn sandbox_find_clip_duel_inner(
        &mut self, clip_id: u32, clip_label: String, target_side: PodVariant, emit_toast: bool, cx: &mut Context<Self>,
    ) {
        if self.ws.sandbox.run.seed_locked {
            if emit_toast {
                self.set_toast(ToastKind::Warning, stext(StageText::ClipHuntLockedToast, self.lang), None, cx);
            } else {
                self.ws.sandbox.deck.clip_handoff_banner = None;
            }
            cx.notify();
            return;
        }
        let start_seed = self.ws.sandbox.run.seed.wrapping_add(1);
        let (mut inp, my_gen, epoch) = self.begin_duel_job(true, None);
        let task = cx.background_executor().spawn(async move {
            let eng = resolve_engine(&inp);
            let req = build_duel_req(&inp);
            let eligible = eng.is_clip_hunt_eligible(&req, inp.tuned_profile.as_ref(), target_side, clip_id);
            let hint = if eligible {
                let hint = eng.clip_trigger_hint(clip_id, &inp.patch_cfg);
                if let Some(h) = hint { align_clip_scenario(&mut inp.scenario, h); }
                hint
            } else { None };
            let trials = if eligible { 2048 } else { 0 };
            let (duel, found) = eng.find_duel_for_clip_paired(
                &build_duel_req(&inp), inp.tuned_profile.as_ref(), start_seed, target_side, clip_id, trials,
            );
            let out = build_duel_outcome(&eng, &inp, duel);
            (eng, out, hint, trials, eligible, found)
        });
        cx.spawn(async move |this, cx| {
            let (eng, out, hint, trials, eligible, found) = task.await;
            let _ = this.update(cx, |app, cx| {
                if !emit_toast && app.ws.sandbox.run.duel_gen == my_gen && app.ws.sandbox.run.seed_locked {
                    app.ws.sandbox.deck.clip_handoff_banner = None;
                }
                if !app.finish_duel_job(epoch, eng, my_gen, out, true, cx) { return; }
                if let Some(h) = hint {
                    align_clip_scenario(&mut app.ws.sandbox.scenario.config, h);
                    app.spawn_sandbox_refresh(false, cx);
                }
                if !emit_toast {
                    if !found { app.ws.sandbox.deck.clip_handoff_banner = None; }
                    cx.notify();
                    return;
                }
                let (kind, msg) = if found {
                    (ToastKind::Success, stext(StageText::ClipHuntHitToast, app.lang)
                        .replace("{seed}", &app.ws.sandbox.run.seed_input))
                } else if !eligible {
                    (ToastKind::Warning, stext(StageText::ClipHuntIneligibleToast, app.lang).to_owned())
                } else {
                    (ToastKind::Warning, stext(StageText::ClipHuntMissToast, app.lang)
                        .replace("{trials}", &crate::anim_text::fmt_thousands(trials as usize)))
                };
                let msg = msg.replace("{id}", &clip_id.to_string());
                app.set_toast(kind, if clip_label.is_empty() { msg } else { format!("{clip_label} · {msg}") }, None, cx);
                cx.notify();
            });
        }).detach();
        cx.notify();
    }
    /// Scans up to 512 PCG32 seeds in 64-seed chunks with live progress and cancellation.
    pub(crate) fn sandbox_find_divergent(&mut self, cx: &mut Context<Self>) {
        if self.sandbox_seed_locked(cx) || self.ws.sandbox.run.scan_progress.is_some() { return; }
        let start_seed = self.ws.sandbox.run.seed.wrapping_add(1);
        let (inp, my_gen, epoch) = self.begin_duel_job(true, Some((0, 512)));
        let inp = Arc::new(inp);
        cx.spawn(async move |this, cx| {
            let eng = cx.background_executor().spawn({ let inp = inp.clone(); async move { resolve_engine(&inp) } }).await;
            let (mut offset, mut last_duel) = (0u32, None);
            while offset < 512 {
                if !this.update(cx, |app, cx| { if app.ws.sandbox.run.duel_gen != my_gen { return false; } app.ws.sandbox.run.scan_progress = Some((offset, 512)); cx.notify(); true }).unwrap_or(false) { return; }
                let mut duel = cx.background_executor().spawn({
                    let (inp, eng) = (inp.clone(), eng.clone());
                    async move { eng.find_divergent_duel_paired(&build_duel_req(&inp), inp.tuned_profile.as_ref(), start_seed.wrapping_add(offset), 64) }
                }).await;
                let found = duel.divergent;
                duel.scanned_trials = if found { duel.scanned_trials + offset } else { (offset + 64).min(512) };
                decorate_duel_summary(&mut duel, inp.lang); last_duel = Some(duel);
                if found { break; }
                offset += 64;
            }
            if let Some(duel) = last_duel {
                let out = cx.background_executor().spawn({ let (inp, eng) = (inp.clone(), eng.clone()); async move { build_duel_outcome(&eng, &inp, duel) } }).await;
                let _ = this.update(cx, |app, cx| { app.finish_duel_job(epoch, eng, my_gen, out, true, cx); cx.notify(); });
            }
        }).detach();
        cx.notify();
    }
    /// Generates a 10-step Divergent Reel off the UI thread and activates step 0.
    pub(crate) fn sandbox_generate_reel(&mut self, cx: &mut Context<Self>) {
        if self.sandbox_seed_locked(cx) { return; }
        let base_seed = self.ws.sandbox.run.seed.wrapping_add(1);
        let (inp, my_gen, epoch) = self.begin_duel_job(false, None);
        let task = cx.background_executor().spawn(async move {
            let eng = resolve_engine(&inp);
            let req = build_duel_req(&inp);
            let reel: DivergentReelPayload = eng.generate_divergent_reel_paired(
                &req, inp.tuned_profile.as_ref(), base_seed, 10, DuelMode::Divergent,
            );
            let clips = decode_needed_clips(inp.catalog.as_deref(), &reel.clip_keys_needed);
            let runtimes: Vec<Arc<ResolvedDuelRuntime>> = reel.duels.iter()
                .map(|d| Arc::new(ResolvedDuelRuntime::build_with_solvers(d, &clips, inp.solver.as_deref(), inp.tuned_solver.as_deref())))
                .collect();
            let previews: Vec<Vec<ScenarioPreviewRow>> = reel.duels.iter()
                .map(|d| eng.preview_all_scenarios(&req, inp.tuned_profile.as_ref(), d.seed))
                .collect();
            let tuned_gender = inp.tuned_profile.as_ref().map_or(inp.profile.gender, |p| p.gender);
            (eng, ReelJobOutcome {
                reel, clips, runtimes, previews, gender: inp.profile.gender, tuned_gender,
                has_solver: inp.solver.is_some() || inp.tuned_solver.is_some(),
            })
        });
        cx.spawn(async move |this, cx| {
            let (eng, out) = task.await;
            let _ = this.update(cx, |app, cx| { complete_reel_job(&mut app.ws.sandbox, &mut app.editing, &app.active_edit_bounds, epoch, my_gen, eng, out); cx.notify(); });
        }).detach();
        cx.notify();
    }

    /// Executes 2-stage 3-second armed write-back from Sandbox What-If into the main workbench.
    pub(crate) fn sandbox_press_write_back(&mut self, cx: &mut Context<Self>) {
        if !self.ws.sandbox.press_write_back(Instant::now()) {
            cx.spawn(async move |this, cx| {
                for _ in 0..4 {
                    cx.background_executor().timer(Duration::from_millis(900)).await;
                    let keep = this.update(cx, |app, cx| {
                        let armed = app.ws.sandbox.remaining_secs(Instant::now()).is_some();
                        if !armed { app.ws.sandbox.what_if.armed_write_back = None; }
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
        let is_pk = self.ws.sandbox.deck.comparison_mode == ComparisonMode::DualPlayerPk;
        let (applied, plan) = {
            let right_target = if is_pk {
                &mut self.ws.sandbox.right_player.hero_target
            } else {
                &mut self.ws.sandbox.player.hero_target
            };
            plan_what_if_write_back(
                &mut self.ws.sandbox.what_if.overrides, right_target,
                hero_busy, self.ws.hero.config(),
            )
        };
        if plan.mutates_levers { self.push_undo(); }
        let mut scratch_hero = self.ws.hero.config().cloned().unwrap_or_default();
        let right_target_ref = self.ws.sandbox.effective_right_player().hero_target.clone();
        apply_what_if_to_workbench_for_target(&applied, &right_target_ref, &mut self.config, &mut scratch_hero);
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
            match settle_pending_hero_write(pending, &self.ws.hero, &mut self.ws.sandbox) {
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
        self.ws.sandbox.sync_hero_roster(self.ws.hero.config());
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

    /// Switches Sandbox to another built-in scenario preset by ID and triggers fresh simulation.
    pub(crate) fn sandbox_select_scenario(&mut self, preset_id: &str, cx: &mut Context<Self>) {
        self.sandbox_select_scenario_opts(preset_id, true, cx);
    }

    fn sandbox_select_scenario_opts(&mut self, preset_id: &str, close_dropdown: bool, cx: &mut Context<Self>) {
        self.ws.sandbox.scenario.apply_preset(preset_id, self.lang);
        if close_dropdown {
            self.ws.sandbox.deck.theater.scenario_open = false;
        }
        self.ws.sandbox.deck.theater.touch(Instant::now());
        self.sandbox_refresh_all(cx);
    }

    /// Steps through the 8 official FM27 scenarios (`delta = -1` or `+1`) live.
    pub(crate) fn sandbox_step_scenario(&mut self, delta: isize, cx: &mut Context<Self>) {
        let next = next_scenario_preset_id(&self.ws.sandbox.scenario.preset_id, delta, self.lang);
        self.sandbox_select_scenario_opts(&next, false, cx);
    }

    /// Switches between same-player comparison and dual-player PK.
    pub(crate) fn sandbox_set_comparison_mode(&mut self, mode: ComparisonMode, cx: &mut Context<Self>) {
        let lang = self.lang;
        self.ws.sandbox.set_comparison_mode(mode, lang);
        self.sandbox_refresh_all(cx);
    }

    /// Advances the baked reel after the deck clock reaches a non-looping step boundary.
    pub(crate) fn sandbox_tick_playback(&mut self, now: Instant, cx: &mut Context<Self>) {
        if tick_sandbox_playback(&mut self.ws.sandbox, now) {
            self.clear_sandbox_seed_editor();
            cx.notify();
        }
    }

    pub(crate) fn sandbox_transport(&mut self, step: i32) {
        let sbx = &mut self.ws.sandbox;
        let total = sbx.run.duel_total_sec();
        if step == 0 { sbx.playback.toggle_play(total); } else { sbx.playback.step_frame(step, total); }
        if !sbx.playback.playing { sbx.deck.overlays.reel_auto_playing = false; }
    }

    pub(crate) fn toggle_theater_quick_tune(&mut self) {
        let hud = &mut self.ws.sandbox.deck.theater;
        hud.quick_open = !hud.quick_open;
        hud.scenario_open = false;
        hud.touch(Instant::now());
    }

    fn sandbox_escape(&mut self, window: &mut Window) -> bool {
        let sbx = &mut self.ws.sandbox;
        if sbx.deck.overlays.popover.take().is_some() || close_deck_top_overlay(&mut sbx.deck) { return true; }
        if sbx.deck.theater.mode {
            self.toggle_stage_theater(window);
        } else if std::mem::take(&mut sbx.deck.theater.deck_fullscreen) || window.is_fullscreen() {
            if window.is_fullscreen() { window.toggle_fullscreen(); }
        } else {
            let had_reel = sbx.run.reel.is_some();
            sbx.clear_reel();
            return had_reel | sbx.what_if.armed_write_back.take().is_some() | std::mem::take(&mut sbx.player.hero_picker_open);
        }
        true
    }

    /// Handles non-editing Sandbox shortcuts, including repeatable scenario and frame stepping.
    pub(crate) fn handle_sandbox_keys(&mut self, ev: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let m = &ev.keystroke.modifiers;
        if m.control || m.alt || m.platform { return false; }
        let key = ev.keystroke.key.as_str();
        let hud = &mut self.ws.sandbox.deck.theater;
        hud.touch(Instant::now());
        let browsing = hud.scenario_open;
        let delta = if matches!(key, "left" | "up" | "[") { -1 } else { 1 };
        match key {
            "space" | "t" | "T" | "q" | "Q" if ev.is_held => return true,
            "space" => self.sandbox_transport(0),
            "[" | "]" => self.sandbox_step_scenario(delta, cx),
            "left" | "right" | "up" | "down" if browsing => self.sandbox_step_scenario(delta, cx),
            "enter" if browsing => hud.scenario_open = false,
            "left" | "right" => self.sandbox_transport(delta as i32),
            "t" | "T" => self.toggle_stage_theater(window),
            "q" | "Q" if hud.mode => self.toggle_theater_quick_tune(),
            "escape" => if !self.sandbox_escape(window) { return false; },
            _ => return false,
        }
        cx.notify();
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::hero_file_view::{Completion, Load};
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
    fn settled_preset_syncs_both_matching_hero_targets_even_after_switching_modes() {
        let mut hero = HeroDesk::for_game_dir(Some(Path::new("FM27")));
        let read = hero.begin_reload().unwrap();
        let cfg = HeroConfig::parse_strict("hero_mode on\nhero_player 77 overload\n").unwrap();
        hero.finish_read(&read, Load::Snapshot(HeroFileState::Valid(cfg), "fp"), UNIX_EPOCH);
        let mut desk = SandboxDesk::default();
        let preset = HeroPresetKind::Overload;
        let pending = PendingHeroWrite::Preset { uid: 77, preset };
        for (left, right) in [(77, 77), (77, 88), (88, 77)] {
            desk.player.hero_target.selected_uid = Some(left);
            desk.right_player.hero_target.selected_uid = Some(right);
            desk.player.hero_target.fallback_preset = HeroPresetKind::Steady;
            desk.right_player.hero_target.fallback_preset = HeroPresetKind::Steady;
            desk.deck.comparison_mode = if left == 77 { ComparisonMode::DualPlayerPk } else { ComparisonMode::SamePlayer };
            let result = settle_pending_hero_write(pending, &hero, &mut desk);
            assert_eq!(result, HeroSettleAction::Toast(ToastKind::Success, SandboxText::WriteBackDone));
            for target in [&desk.player.hero_target, &desk.right_player.hero_target] {
                let expected = if target.selected_uid == Some(77) { preset } else { HeroPresetKind::Steady };
                assert_eq!(target.fallback_preset, expected);
            }
        }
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

        let mut desk = SandboxDesk::default();
        desk.what_if.overrides.hero_preset = Some(HeroPresetKind::Steady);
        desk.player.hero_target.selected_uid = Some(77);
        let action = settle_pending_hero_write(
            PendingHeroWrite::Mode { mode: HeroMode::On, next_preset: Some((77, HeroPresetKind::Overload)) },
            &hero, &mut desk,
        );
        assert_eq!(action, HeroSettleAction::Toast(ToastKind::Warning, SandboxText::WriteBackHeroSkipped));
        assert!(hero.feedback.toasts.contains(&HeroToast::Error(ro_err)));
        assert_eq!(desk.what_if.overrides.hero_mode, Some(HeroMode::On));
        assert_eq!(desk.what_if.overrides.hero_preset, Some(HeroPresetKind::Steady));
        assert!(desk.what_if.expanded && desk.player.hero_target.fallback_preset == HeroPresetKind::Showman);

        let mut other = SandboxDesk::default();
        let action2 = settle_pending_hero_write(
            PendingHeroWrite::Mode { mode: HeroMode::On, next_preset: Some((77, HeroPresetKind::Overload)) },
            &hero, &mut other,
        );
        assert_eq!(action2, HeroSettleAction::Toast(ToastKind::Warning, SandboxText::WriteBackHeroSkipped));
        assert_eq!(other.what_if.overrides.hero_preset, Some(HeroPresetKind::Overload));
    }

    #[test]
    fn seed_editor_clear_and_outside_click_finalize_keep_seed_synced() {
        let mut desk = SandboxDesk::default();
        let bounds = Cell::new(None);
        let mut editing = Some(EditState::new(EditTarget::SandboxSeed, "11111111".to_owned()));
        clear_seed_edit_state(&mut desk.run, &mut editing, &bounds);
        assert!(editing.is_none());
        let mut other = Some(EditState::new(EditTarget::AnimSearch, "rabona".to_owned()));
        clear_seed_edit_state(&mut desk.run, &mut other, &bounds);
        assert!(other.is_some());
        assert!(crate::ws::finalize_sandbox_seed_edit(&mut desk, "0000ABCD"));
        assert_eq!(desk.run.seed, 0x0000_ABCD);
        assert!(!crate::ws::finalize_sandbox_seed_edit(&mut desk, "not_hex"));
        assert_eq!(desk.run.seed_input, "0000ABCD");
    }

    #[test]
    fn catalog_refresh_discards_uncommitted_seed_text() {
        let mut run = SandboxRunState::default();
        run.set_seed(0x0000_ABCD);
        run.seed_input = "123".into();
        let mut editing = Some(EditState::new(EditTarget::SandboxSeed, run.seed_input.clone()));
        clear_seed_edit_state(&mut run, &mut editing, &Cell::new(None));
        assert!(editing.is_none());
        assert_eq!(run.seed_input, "0000ABCD");
        assert_eq!(run.seed, 0xABCD);
    }

    #[test]
    fn clip_alignment_updates_the_three_live_scenario_controls() {
        let mut desk = SandboxDesk::default();
        let hint = ClipTriggerHint { action_id: 6, dribble_speed_mps: 4.25, exit_angle_deg: -37.5, ball_height_m: 0.25 };
        align_clip_scenario(&mut desk.scenario.config, hint);
        let config = &desk.scenario.config;
        assert_eq!((config.carry_speed, config.exit_angle_deg, config.ball_height_m), (4.25, -37.5, 0.25));
        desk.scenario.apply_preset("overhead_shot", Lang::En);
        for (ball_height_m, expected) in [(0.839, 1.2), (1.75, 1.75)] {
            align_clip_scenario(&mut desk.scenario.config, ClipTriggerHint { action_id: 3, ball_height_m, ..hint });
            assert_eq!(desk.scenario.config.ball_height_m, expected);
        }
    }

    #[test]
    fn empty_reel_finishes_idle_with_regeneration_available() {
        use crate::sandbox_deck_state::SandboxPopover;
        let mut desk = SandboxDesk::default();
        desk.deck.overlays.popover = Some(SandboxPopover::Reel);
        desk.run.duel_busy = true;
        let outcome = ReelJobOutcome {
            reel: DivergentReelPayload { count: 0, duels: vec![], clip_keys_needed: vec![] },
            clips: Arc::default(), runtimes: vec![], previews: vec![],
            gender: PlayerGender::Male, tuned_gender: PlayerGender::Male, has_solver: false,
        };
        let eng = Arc::new(SandboxEngine::new_synthetic());
        complete_reel_job(&mut desk, &mut None, &Cell::new(None), 0, 0, eng, outcome);
        assert!(!desk.run.duel_busy && desk.run.reel.is_none());
        assert_eq!(desk.deck.overlays.popover, Some(SandboxPopover::Reel));
    }

    fn generated_reel(desk: &SandboxDesk, eng: &SandboxEngine) -> ReelJobOutcome {
        let tuned = LeverConfig::from_preset(fm27_tuner_core::BuiltinPreset::Balanced);
        let patch = SianimPatchConfig::default();
        let req = DuelRequest {
            profile: &desk.player.profile, scenario: &desk.scenario.config, tuned_levers: &tuned,
            tuned_hero: None, hero_target: &desk.player.hero_target, patch_cfg: &patch,
            is_watched_match: true, lang: Lang::En,
        };
        let reel = eng.generate_divergent_reel(&req, 1, 3, DuelMode::Divergent);
        let clips = Arc::new(HashMap::new());
        let rts: Vec<Arc<ResolvedDuelRuntime>> = reel.duels.iter()
            .map(|d| Arc::new(ResolvedDuelRuntime::build(d, &clips, None)))
            .collect();
        ReelJobOutcome { reel, clips, runtimes: rts, previews: Vec::new(), gender: PlayerGender::Male, tuned_gender: PlayerGender::Male, has_solver: false }
    }

    #[test]
    fn searched_duel_syncs_seed_and_autoplays_from_frame_zero() {
        let mut desk = SandboxDesk::default();
        let mut reel = generated_reel(&desk, &SandboxEngine::new_synthetic());
        let duel = reel.reel.duels.pop().unwrap();
        let seed = duel.seed;
        desk.playback.jump_to_gate_frame(4, 1.2, 2.8);
        let outcome = DuelJobOutcome {
            duel, clips: reel.clips, runtime: reel.runtimes.pop().unwrap(), gender: reel.gender,
            tuned_gender: reel.tuned_gender, has_solver: reel.has_solver, previews: vec![],
        };
        install_duel(&mut desk, outcome, true);
        assert_eq!(desk.run.seed_input, format!("{seed:08X}"));
        assert!(desk.playback.playing);
        assert_eq!(desk.playback.playhead_sec, 0.0);
        assert!(desk.playback.flash_gate.is_none());
    }

    #[test]
    fn locked_seed_rejects_generated_reel_completion_selection_and_autoplay() {
        let mut desk = SandboxDesk::default();
        let eng = Arc::new(SandboxEngine::new_synthetic());
        let outcome = generated_reel(&desk, &eng);
        let seed = desk.run.seed;
        assert_ne!(outcome.reel.duels[0].seed, seed);
        desk.run.duel_busy = true;
        desk.run.seed_locked = true;
        complete_reel_job(&mut desk, &mut None, &Cell::new(None), 0, 0, eng.clone(), outcome);
        assert_eq!(desk.run.seed, seed);
        assert!(!desk.run.duel_busy && desk.run.duel.is_none());

        desk.run.seed_locked = false;
        let outcome = generated_reel(&desk, &eng);
        complete_reel_job(&mut desk, &mut None, &Cell::new(None), 0, 0, eng, outcome);
        let seed = desk.run.seed;
        assert_ne!(desk.run.reel.as_ref().unwrap().payload.duels[1].seed, seed);
        desk.run.seed_locked = true;
        desk.deck.overlays.reel_auto_playing = true;
        assert!(!desk.select_reel_step(1));
        assert!(!desk.deck.overlays.reel_auto_playing);
        desk.toggle_reel_autoplay();
        assert!(!desk.deck.overlays.reel_auto_playing);
        assert_eq!((desk.run.seed, desk.run.reel_index, desk.run.duel_rev), (seed, 0, 1));
    }

    #[test]
    fn async_reel_completion_clears_inflight_seed_editor_and_preserves_reel_on_step() {
        let mut desk = SandboxDesk::default();
        desk.run.duel_gen = 4;
        let eng = Arc::new(SandboxEngine::from_catalog(None));
        let outcome = generated_reel(&desk, &eng);
        let step1_seed = outcome.reel.duels[1].seed;
        let bounds = Cell::new(None);
        let mut editing = Some(EditState::new(EditTarget::SandboxSeed, "3F2A91C4".to_owned()));
        let epoch = desk.run.engine_epoch;
        complete_reel_job(&mut desk, &mut editing, &bounds, epoch, 4, eng, outcome);
        assert!(editing.is_none() && desk.run.duel_runtime.is_some() && desk.run.duel_rev == 1);
        if let Some(ed) = editing.take_if(|e| e.target == EditTarget::SandboxSeed) {
            let _ = crate::ws::finalize_sandbox_seed_edit(&mut desk, &ed.buffer);
        }
        desk.select_reel_step(2);
        desk.deck.overlays.popover = Some(crate::sandbox_deck_state::SandboxPopover::Reel);
        desk.playback.scrubbing = true;
        desk.playback.playing = false;
        desk.toggle_reel_autoplay();
        assert!(desk.deck.overlays.popover.is_none() && desk.deck.overlays.reel_auto_playing);
        assert!(desk.playback.playing && !desk.playback.scrubbing && desk.run.reel_index == 0);
        assert_eq!(desk.playback.playhead_sec, 0.0);
        assert!(!tick_sandbox_playback(&mut desk, Instant::now()));
        let finish_step = |desk: &mut SandboxDesk| {
            desk.playback.playhead_sec = desk.run.duel_total_sec() - 0.01;
            let now = desk.playback.last_frame_at.unwrap() + Duration::from_millis(30);
            tick_sandbox_playback(desk, now)
        };
        assert!(finish_step(&mut desk));
        assert!(desk.playback.playing && desk.playback.playhead_sec == 0.0);
        assert!(desk.run.reel.is_some() && desk.run.duel_rev == 4 && desk.run.duel_runtime.is_some());
        assert_eq!(desk.run.duel_runtime_sig, Some((4, PlayerGender::Male, PlayerGender::Male, false)));
        assert_eq!(desk.run.seed, step1_seed);
        assert!(finish_step(&mut desk));
        assert_eq!(desk.run.reel_index, 2);
        assert!(!finish_step(&mut desk));
        assert!(!desk.deck.overlays.reel_auto_playing && !desk.playback.playing);
        desk.toggle_reel_autoplay();
        desk.playback.playing = false;
        assert!(!tick_sandbox_playback(&mut desk, Instant::now()) && !desk.deck.overlays.reel_auto_playing);
    }
}
