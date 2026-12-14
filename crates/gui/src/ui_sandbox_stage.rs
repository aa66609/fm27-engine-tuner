//! Sandbox (`Ctrl+4`) center column: h34 divergence workflow bar, h30 summary banner,
//! 2.5D dual-pod stage with narrow auto-collapse, and 2-row playback/camera controls.

use crate::app::{EditTarget, TunerApp};
use crate::sandbox_desk::{PlaybackSpeed, SandboxDesk, StageFocus};
use crate::sandbox_text::{SandboxText, fill, text};
use crate::stage25d::{
    CameraPreset, IconKind, KIT_DEFENDER, KIT_TUNED, KIT_VANILLA, PodStageView, StageActorView,
    StageBallView, StageChip, StageInteraction, TacticalOverlayView, icon_canvas,
    render_pod_canvas, synthetic_skeleton, transform_render_frame,
};
use crate::tokens::{FONT_MONO, c, ca, rem_scale, tok, u};
use crate::ui_tip::text_tip;
use crate::ui_ws_switch::{bench_frame, side_width};
use fm27_sandbox::pose::{AnimPlaybackOptions, RenderJoint, SianimPoseSolver};
use fm27_sandbox::sianim::AnimGender;
use fm27_sandbox::sim::{
    ActorSlot, DecisionBranch, DefenderOutcomeKind, DuelPod, PlayerGender, PodVariant,
    compute_multi_defender_pressure,
};
use fm27_tuner_core::Lang;
use gpui::{
    AnyElement, Context, CursorStyle, Div, FontWeight, IntoElement, MouseButton, MouseDownEvent,
    SharedString, Window, canvas, div, prelude::*,
};
use std::rc::Rc;
use std::time::Instant;

const fn to_anim_gender(g: PlayerGender) -> AnimGender {
    match g { PlayerGender::Male => AnimGender::Male, PlayerGender::Female => AnimGender::Female }
}

fn build_pod_view(
    desk: &SandboxDesk,
    pod: Option<&DuelPod>,
    variant: PodVariant,
    solver: Option<&SianimPoseSolver>,
    divergent: bool,
    lang: Lang,
) -> PodStageView {
    let t = desk.playback.playhead_sec;
    let is_tuned = variant == PodVariant::Tuned;
    let mut actors = Vec::new();
    let (mut att_xz, mut def_xzs) = ([0.0f32, 0.0], Vec::new());

    if let Some(pod) = pod {
        for plan in &pod.actors {
            let Some(seg) = plan.segments.iter().rfind(|s| t >= s.start_sec).or_else(|| plan.segments.first()) else { continue; };
            let elapsed = (t - seg.start_sec).clamp(0.0, seg.duration_sec.max(0.0));
            let lt = (t - seg.start_sec).max(0.0) * seg.playback_rate;
            let (wx, wz) = seg.velocity_xz.map_or((seg.start_pos[0], seg.start_pos[1]), |v| (seg.start_pos[0] + v[0] * elapsed, seg.start_pos[1] + v[1] * elapsed));
            let skel = if let (Some(sol), Some(clip)) = (solver, desk.run.decoded_clips.get(&seg.clip_key)) {
                let tf = f64::from(clip.total_frames.max(1));
                let f = if seg.velocity_xz.is_some() { (lt * 60.0) % tf } else { (lt * 60.0).min(tf) };
                let loc = sol.evaluate_render_frame(clip, f, AnimPlaybackOptions { mirror: seg.mirror, root_motion: seg.root_motion });
                transform_render_frame(&loc, [wx as f32, wz as f32], seg.start_yaw_deg as f32)
            } else {
                synthetic_skeleton([wx as f32, wz as f32], seg.start_yaw_deg as f32, (lt * 7.5) as f32, if seg.role_tag.contains("Slip") { 0.85 } else { 0.25 })
            };
            let hip = skel.joint(RenderJoint::Pelvis);
            let kit = match (plan.slot, is_tuned) { (ActorSlot::Attacker, true) => KIT_TUNED, (ActorSlot::Attacker, false) => KIT_VANILLA, _ => KIT_DEFENDER };
            if plan.slot == ActorSlot::Attacker { att_xz = [hip[0], hip[2]]; } else { def_xzs.push([hip[0], hip[2]]); }
            let chip = if plan.slot == ActorSlot::Attacker {
                let br = pod.trace.chosen_branch;
                let ink = match br {
                    DecisionBranch::Rare => tok::GOLD_INK, DecisionBranch::Flair => tok::ROLL_INK,
                    DecisionBranch::Dispossessed => tok::DEF_INK, _ => if is_tuned { tok::PRIMARY } else { tok::NERF_INK },
                };
                Some(StageChip { text: br.short_label(lang).to_owned(), ink, bg: None, border: None })
            } else {
                let di = match plan.slot { ActorSlot::Def1 => 0, ActorSlot::Def2 => 1, _ => 2 };
                pod.trace.defender_outcomes.get(di).and_then(|o| {
                    matches!(o.outcome, DefenderOutcomeKind::BeatenSlip | DefenderOutcomeKind::BeatenDummy | DefenderOutcomeKind::TackleSliding | DefenderOutcomeKind::TackleLunge | DefenderOutcomeKind::ShirtPull)
                        .then(|| StageChip { text: o.outcome_label.clone(), ink: tok::DEF_INK, bg: Some(tok::DEF_SOFT), border: None })
                })
            };
            actors.push(StageActorView { skeleton: skel, kit, chip });
        }
    } else {
        let kit = if is_tuned { KIT_TUNED } else { KIT_VANILLA };
        actors.push(StageActorView { skeleton: synthetic_skeleton([0.0, 0.0], 0.0, 0.0, 0.15), kit, chip: None });
    }

    let ball = pod.map(|p| {
        let bp = p.ball_plan.sample_pos_gltf(t);
        let mut arc = Vec::new();
        if p.ball_plan.peak_height_m > 0.25 {
            for k in 0..=14 {
                let ut = p.ball_plan.contact_sec + (p.ball_plan.release_end_sec - p.ball_plan.contact_sec) * (f64::from(k) / 14.0);
                let q = p.ball_plan.sample_pos_gltf(ut);
                arc.push([q[0] as f32, q[1] as f32, q[2] as f32]);
            }
        }
        let age = ((t - p.contact_sec) * 60.0) as f32;
        StageBallView {
            pos: [bp[0] as f32, bp[1] as f32, bp[2] as f32], spin_rad: (t * 9.0) as f32, flight_arc: arc,
            contact_ripple_age_frames: (0.0..=18.0).contains(&age).then_some(age),
            contact_world_xz: Some([p.ball_plan.contact_xz[0] as f32, p.ball_plan.contact_xz[1] as f32]),
        }
    });
    let press = compute_multi_defender_pressure(&desk.scenario.config.defenders, desk.scenario.config.exit_angle_deg, desk.scenario.config.danger_zone);
    let overlays = desk.playback.show_overlays.then(|| TacticalOverlayView {
        origin_xz: att_xz, exit_angle_deg: desk.scenario.config.exit_angle_deg as f32,
        narrow_veto_active: press.narrow_veto_primary, defenders_xz: def_xzs,
        flash_gate: desk.playback.active_flash_gate(Instant::now()),
    });
    let badge_left = Some(if is_tuned {
        StageChip { text: text(SandboxText::PodTuned, lang).to_owned(), ink: tok::SURFACE, bg: Some(if divergent { tok::BOOST_INK } else { tok::PRIMARY }), border: None }
    } else {
        StageChip { text: text(SandboxText::PodVanilla, lang).to_owned(), ink: tok::SURFACE, bg: Some(tok::NERF), border: None }
    });
    PodStageView {
        id: SharedString::from(if is_tuned { "sbx-pod-tuned" } else { "sbx-pod-vanilla" }),
        camera: desk.playback.camera, danger_zone: desk.scenario.config.danger_zone, actors, ball, overlays,
        badge_left,
        badge_right: pod.map(|p| StageChip { text: p.trace.effective_plan.label(lang).to_owned(), ink: tok::INK, bg: None, border: Some(tok::LINE) }),
        footer_chip: pod.map(|p| StageChip { text: p.trace.chosen_clip_label.clone(), ink: tok::INK, bg: None, border: Some(tok::LINE) }),
        highlight_divergent: is_tuned && divergent, anim_time_sec: t as f32, path_budget_limit: 220, lang,
    }
}

fn sq_icon_btn(
    id: &'static str,
    size: f32,
    bg: u32,
    border: Option<u32>,
    icon: AnyElement,
    on_click: impl Fn(&gpui::ClickEvent, &mut Window, &mut gpui::App) + 'static,
) -> gpui::Stateful<Div> {
    div()
        .id(id).flex_none().w(u(size)).h(u(size)).rounded(u(7.)).bg(c(bg))
        .when_some(border, |d, b| d.border_1().border_color(c(b)).hover(|s| s.border_color(c(tok::PRIMARY))))
        .flex().items_center().justify_center().cursor(CursorStyle::PointingHand)
        .on_click(on_click).child(icon)
}

impl TunerApp {
    /// Renders the Sandbox center column (workflow bar, summary banner, 2.5D pods, 2-row controls).
    pub(crate) fn render_sandbox_stage(&mut self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        self.ensure_sandbox_fresh(cx);
        let now = Instant::now();
        let total = self.ws.sandbox.run.duel_total_sec();
        self.ws.sandbox.playback.advance_clock(now, total);
        if self.ws.sandbox.playback.playing {
            window.request_animation_frame();
        }
        let lang = self.lang;
        let vw: f32 = window.viewport_size().width.into();
        let w_log = vw / rem_scale(window);
        let (sbx_right, _) = side_width(window);
        let pod_w = ((w_log - 268.0 - sbx_right) - 40.0) * 0.5;
        let narrow_collapse = self.ws.sandbox.playback.focus == StageFocus::Dual && pod_w < 232.0;
        let eff_focus = if narrow_collapse { StageFocus::Right } else { self.ws.sandbox.playback.focus };

        let solver = self.ws.anim.solver_for(to_anim_gender(self.ws.sandbox.player.profile.gender));
        let duel = self.ws.sandbox.run.duel.as_ref();
        let divergent = duel.is_some_and(|d| d.divergent);
        let entity = cx.entity().clone();
        let on_interact: Rc<dyn Fn(StageInteraction, &mut Window, &mut gpui::App)> = Rc::new(move |ev, _, cx| {
            let _ = entity.update(cx, |this, cx| {
                match ev {
                    StageInteraction::OrbitDelta { dx_px, dy_px } => this.ws.sandbox.playback.camera.apply_orbit_drag(dx_px, dy_px),
                    StageInteraction::ZoomLines(lines) => this.ws.sandbox.playback.camera.apply_zoom_delta(lines),
                    StageInteraction::ResetCamera => this.ws.sandbox.playback.camera.reset_to_preset(),
                }
                cx.notify();
            });
        });
        let drag = self.ws.sandbox.playback.stage_drag.clone();
        let van_pod = matches!(eff_focus, StageFocus::Dual | StageFocus::Left)
            .then(|| render_pod_canvas(build_pod_view(&self.ws.sandbox, duel.map(|d| &d.vanilla), PodVariant::Vanilla, solver.as_deref(), divergent, lang), drag.clone(), on_interact.clone(), window));
        let tun_pod = matches!(eff_focus, StageFocus::Dual | StageFocus::Right)
            .then(|| render_pod_canvas(build_pod_view(&self.ws.sandbox, duel.map(|d| &d.tuned), PodVariant::Tuned, solver.as_deref(), divergent, lang), drag, on_interact, window));
        let show_orbit_hint = self.ws.sandbox.playback.stage_hovered && self.ws.sandbox.playback.orbit_hint_hovers <= 3;

        bench_frame()
            .px(u(12.)).py(u(8.)).gap(u(8.))
            .child(self.render_workflow_strip(cx))
            .child(self.render_summary_banner(divergent, cx))
            .when(narrow_collapse, |d| {
                d.child(div().flex_none().px(u(8.)).py(u(3.)).rounded(u(6.)).bg(c(tok::FILL)).text_size(u(10.5)).text_color(c(tok::MUTED)).child(text(SandboxText::NarrowAutoCollapse, lang)))
            })
            .child(
                div().id("sbx-stage-wrap").relative().flex_1().min_h_0().flex().gap(u(8.))
                    .on_hover(cx.listener(|this, hovered, _, cx| {
                        let pb = &mut this.ws.sandbox.playback;
                        if *hovered && !pb.stage_hovered && pb.orbit_hint_hovers <= 3 {
                            pb.orbit_hint_hovers = pb.orbit_hint_hovers.saturating_add(1);
                        }
                        pb.stage_hovered = *hovered;
                        cx.notify();
                    }))
                    .children(van_pod).children(tun_pod)
                    .when(show_orbit_hint, |d| {
                        d.child(
                            div().absolute().bottom(u(10.)).left_0().right_0().flex().justify_center()
                                .child(div().px(u(10.)).py(u(3.)).rounded(u(999.)).bg(ca(tok::STAGE_CHIP_A)).border_1().border_color(c(tok::LINE)).text_size(u(10.5)).text_color(c(tok::INK)).child(text(SandboxText::OrbitHint, lang))),
                        )
                    }),
            )
            .child(self.render_stage_controls(cx))
            .into_any_element()
    }

    fn render_workflow_strip(&self, cx: &mut Context<Self>) -> Div {
        let lang = self.lang;
        let run = &self.ws.sandbox.run;
        let find_lbl = match run.scan_progress {
            Some((cur, max)) => fill(SandboxText::ScanningProgress, lang, &[("cur", &cur.to_string()), ("max", &max.to_string())]),
            None => text(SandboxText::FindDivergent, lang).to_owned(),
        };
        let has_reel = run.reel.is_some();
        let editing_seed = self.editing.as_ref().is_some_and(|e| e.target == EditTarget::SandboxSeed);
        let seed_txt = self.active_input_text(EditTarget::SandboxSeed, &run.seed_input);
        let seed_shown = if editing_seed { format!("{seed_txt}|") } else { seed_txt };

        let reel_el: AnyElement = if let Some(reel) = run.reel.as_ref() {
            let cur = run.reel_index;
            let count = reel.duels.len().max(1);
            div()
                .flex_none().h(u(28.)).px(u(6.)).rounded(u(7.)).bg(c(tok::FILL))
                .flex().items_center().gap(u(4.))
                .child(div().id("sbx-reel-prev").px(u(4.)).text_size(u(12.)).text_color(c(tok::INK)).cursor(CursorStyle::PointingHand).on_click(cx.listener(move |this, _, _, cx| { this.clear_sandbox_seed_editor(); this.ws.sandbox.select_reel_step((cur + count - 1) % count); cx.notify(); })).child("‹"))
                .children(reel.duels.iter().enumerate().map(|(i, d)| {
                    let on = i == cur;
                    let col = if on { tok::BOOST_INK } else if d.divergent { tok::BOOST } else { tok::LINE_STRONG };
                    div().id(SharedString::from(format!("sbx-rdot-{i}")))
                        .w(u(if on { 9. } else { 7. })).h(u(if on { 9. } else { 7. })).rounded(u(999.)).bg(c(col))
                        .cursor(CursorStyle::PointingHand)
                        .on_click(cx.listener(move |this, _, _, cx| { this.clear_sandbox_seed_editor(); this.ws.sandbox.select_reel_step(i); cx.notify(); }))
                }))
                .child(div().id("sbx-reel-next").px(u(4.)).text_size(u(12.)).text_color(c(tok::INK)).cursor(CursorStyle::PointingHand).on_click(cx.listener(move |this, _, _, cx| { this.clear_sandbox_seed_editor(); this.ws.sandbox.select_reel_step((cur + 1) % count); cx.notify(); })).child("›"))
                .child(div().id("sbx-reel-close").px(u(4.)).text_size(u(10.5)).text_color(c(tok::MUTED)).hover(|s| s.text_color(c(tok::ERR))).cursor(CursorStyle::PointingHand).on_click(cx.listener(|this, _, _, cx| { this.ws.sandbox.run.reel = None; cx.notify(); })).child("✕"))
                .into_any_element()
        } else {
            div()
                .id("sbx-reel-btn").flex_none().h(u(28.)).px(u(9.)).rounded(u(7.))
                .bg(c(tok::SURFACE)).border_1().border_color(c(tok::LINE_STRONG))
                .hover(|s| s.border_color(c(tok::PRIMARY))).text_size(u(11.5)).font_weight(FontWeight::MEDIUM)
                .text_color(c(tok::INK)).whitespace_nowrap().flex().items_center().gap(u(5.)).cursor(CursorStyle::PointingHand)
                .on_click(cx.listener(|this, _, _, cx| { this.sandbox_generate_reel(cx); }))
                .child(icon_canvas(IconKind::IconReel, 12., tok::MUTED))
                .child(text(SandboxText::DivergentReel, lang))
                .into_any_element()
        };

        let scale = self.last_scale_out.effective_scale;
        div()
            .flex_none().h(u(34.)).flex().items_center().gap(u(6.))
            .child(sq_icon_btn("sbx-shuffle", 28., tok::SURFACE, Some(tok::LINE_STRONG), icon_canvas(IconKind::IconShuffle, 12., tok::INK), cx.listener(|this, _, _, cx| { this.sandbox_shuffle_seed(cx); })).tooltip(text_tip(text(SandboxText::ShuffleSeed, lang).to_owned(), lang.font(), scale)))
            .child(
                div().id("sbx-find-div").flex_none().h(u(28.)).px(u(10.)).rounded(u(7.))
                    .bg(c(tok::PRIMARY)).hover(|s| s.bg(c(tok::PRIMARY_HOVER)))
                    .text_size(u(11.5)).font_weight(FontWeight::SEMIBOLD).text_color(c(tok::PRIMARY_INK))
                    .whitespace_nowrap().flex().items_center().gap(u(5.)).cursor(CursorStyle::PointingHand)
                    .on_click(cx.listener(|this, _, _, cx| { this.sandbox_find_divergent(cx); }))
                    .child(icon_canvas(IconKind::IconCrosshair, 12., tok::PRIMARY_INK))
                    .child(find_lbl),
            )
            .child(reel_el)
            .child(div().flex_1())
            .child(
                div().id("sbx-seed-box").relative().flex_none().w(u(if has_reel { 96. } else { 108. })).h(u(28.)).px(u(7.))
                    .rounded(u(7.)).bg(c(tok::SURFACE)).border_1()
                    .border_color(c(if editing_seed { tok::PRIMARY } else { tok::LINE_STRONG }))
                    .flex().items_center().gap(u(3.)).cursor(CursorStyle::IBeam)
                    .on_mouse_down(MouseButton::Left, cx.listener(|this, _, window, cx| {
                        this.begin_edit(EditTarget::SandboxSeed, window, cx);
                    }))
                    .when(editing_seed, |d| {
                        d.on_mouse_down_out(cx.listener(|this, _, _, cx| {
                            this.finalize_active_sandbox_seed(cx);
                        }))
                    })
                    .child(div().font_family(FONT_MONO).text_size(u(11.)).text_color(c(tok::MUTED)).child("#"))
                    .child(div().flex_1().min_w_0().overflow_hidden().font_family(FONT_MONO).text_size(u(11.)).text_color(c(tok::INK)).whitespace_nowrap().child(seed_shown))
                    .children(editing_seed.then(|| self.render_ime_layer(cx))),
            )
            .child(sq_icon_btn("sbx-seed-lock", 28., if run.seed_locked { tok::PRIMARY_SOFT } else { tok::SURFACE }, Some(if run.seed_locked { tok::PRIMARY } else { tok::LINE_STRONG }), icon_canvas(IconKind::IconLock, 12., if run.seed_locked { tok::PRIMARY } else { tok::MUTED }), cx.listener(|this, _, _, cx| {
                this.ws.sandbox.run.seed_locked = !this.ws.sandbox.run.seed_locked;
                cx.notify();
            })).tooltip(text_tip(text(SandboxText::SeedLockTip, lang).to_owned(), lang.font(), scale)))
    }

    fn render_summary_banner(&self, divergent: bool, cx: &mut Context<Self>) -> Div {
        let lang = self.lang;
        let sbx = &self.ws.sandbox;
        let msg = sbx.run.duel.as_ref().map(|d| d.divergence_summary.clone()).unwrap_or_else(|| text(SandboxText::Computing, lang).to_owned());
        div()
            .flex_none().h(u(30.)).px(u(10.)).rounded(u(7.))
            .bg(c(if divergent { tok::BOOST_SOFT } else { tok::FILL }))
            .when(divergent, |d| d.border_l_4().border_color(c(tok::BOOST)))
            .flex().items_center().gap(u(7.)).overflow_hidden()
            .child(div().flex_none().text_size(u(11.)).font_weight(FontWeight::BOLD).text_color(c(if divergent { tok::BOOST_INK } else { tok::MUTED })).child(if divergent { "◆" } else { "=" }))
            .child(
                div().flex_none().h(u(18.)).px(u(6.)).rounded(u(4.))
                    .bg(c(if divergent { tok::BOOST_INK } else { tok::SURFACE }))
                    .text_color(c(if divergent { tok::SURFACE } else { tok::MUTED }))
                    .text_size(u(10.)).font_weight(FontWeight::BOLD).whitespace_nowrap().flex().items_center()
                    .child(text(if divergent { SandboxText::DivergedChip } else { SandboxText::MatchedChip }, lang)),
            )
            .child(div().flex_1().min_w_0().overflow_hidden().whitespace_nowrap().text_size(u(11.5)).font_weight(FontWeight::MEDIUM).text_color(c(tok::INK)).child(msg))
            .when(sbx.is_computing(), |d| d.child(div().flex_none().text_size(u(10.5)).text_color(c(tok::MUTED)).whitespace_nowrap().child(text(SandboxText::Computing, lang))))
            .when(!divergent && !sbx.is_computing(), |d| {
                d.child(
                    div().id("sbx-banner-find").flex_none().text_size(u(11.)).font_weight(FontWeight::SEMIBOLD)
                        .text_color(c(tok::PRIMARY)).whitespace_nowrap().cursor(CursorStyle::PointingHand)
                        .on_click(cx.listener(|this, _, _, cx| { this.sandbox_find_divergent(cx); }))
                        .child(text(SandboxText::FindDivergentLink, lang)),
                )
            })
    }

    fn render_stage_controls(&self, cx: &mut Context<Self>) -> Div {
        let lang = self.lang;
        let pb = &self.ws.sandbox.playback;
        let run = &self.ws.sandbox.run;
        let total = run.duel_total_sec();
        let pct = ((pb.playhead_sec / total) as f32).clamp(0.0, 1.0);
        let contact_pct = run.duel.as_ref().map_or(0.45, |d| (d.tuned.contact_sec / total) as f32).clamp(0.02, 0.98);
        let cur_f = (pb.playhead_sec * 60.0).round() as u32;
        let tot_f = (total * 60.0).round() as u32;
        let spd_idx = PlaybackSpeed::ALL.iter().position(|&s| s == pb.speed).unwrap_or(2);
        let spd_lbls: Vec<SharedString> = PlaybackSpeed::ALL.iter().map(|s| SharedString::from(s.label())).collect();
        let foc_idx = match pb.focus { StageFocus::Dual => 0, StageFocus::Left => 1, StageFocus::Right => 2 };
        let foc_lbls = [SandboxText::FocusDual, SandboxText::FocusLeft, SandboxText::FocusRight].map(|k| SharedString::from(text(k, lang)));
        let cam_idx = CameraPreset::ALL.iter().position(|&p| p == pb.camera.preset).unwrap_or(0);
        let cam_lbls = [SandboxText::CamBroadcast, SandboxText::CamCloseup, SandboxText::CamTopDown].map(|k| SharedString::from(text(k, lang)));
        let scrub_cell = pb.scrubber_bounds.clone();
        let scrub_click = pb.scrubber_bounds.clone();

        let row1 = div()
            .flex().items_center().gap(u(6.))
            .child(sq_icon_btn("sbx-play", 30., tok::PRIMARY, None, icon_canvas(if pb.playing { IconKind::IconPause } else { IconKind::IconPlay }, 12., tok::PRIMARY_INK), cx.listener(|this, _, _, cx| {
                this.ws.sandbox.playback.playing = !this.ws.sandbox.playback.playing;
                this.ws.sandbox.playback.last_frame_at = this.ws.sandbox.playback.playing.then(Instant::now);
                cx.notify();
            })))
            .child(sq_icon_btn("sbx-step-b", 26., tok::SURFACE, Some(tok::LINE_STRONG), icon_canvas(IconKind::IconStepBack, 11., tok::INK), cx.listener(|this, _, _, cx| { let tot = this.ws.sandbox.run.duel_total_sec(); this.ws.sandbox.playback.step_frame(-1, tot); cx.notify(); })))
            .child(sq_icon_btn("sbx-step-f", 26., tok::SURFACE, Some(tok::LINE_STRONG), icon_canvas(IconKind::IconStepFwd, 11., tok::INK), cx.listener(|this, _, _, cx| { let tot = this.ws.sandbox.run.duel_total_sec(); this.ws.sandbox.playback.step_frame(1, tot); cx.notify(); })))
            .child(self.render_seg_control("sbx-spd-seg", &spd_lbls, spd_idx, 26., |this, i, _, cx| { this.ws.sandbox.playback.speed = PlaybackSpeed::ALL[i]; cx.notify(); }, cx))
            .child(
                div().id("sbx-scrubber").relative().flex_1().h(u(22.)).flex().items_center().cursor(CursorStyle::PointingHand)
                    .on_mouse_down(MouseButton::Left, cx.listener(move |this, ev: &MouseDownEvent, _, cx| {
                        if let Some(b) = scrub_click.get() {
                            let x: f32 = ev.position.x.into();
                            let ox: f32 = b.origin.x.into();
                            let w: f32 = b.size.width.into();
                            let frac = f64::from(((x - ox) / w.max(1.0)).clamp(0.0, 1.0));
                            this.ws.sandbox.playback.playing = false;
                            this.ws.sandbox.playback.last_frame_at = None;
                            this.ws.sandbox.playback.playhead_sec = frac * this.ws.sandbox.run.duel_total_sec();
                            cx.notify();
                        }
                    }))
                    .child(div().w_full().h(u(6.)).rounded(u(999.)).bg(c(tok::TRACK)).overflow_hidden().child(div().h_full().w(gpui::relative(pct)).bg(c(tok::PRIMARY))))
                    .child(div().absolute().top(u(3.)).bottom(u(3.)).left(gpui::relative(contact_pct)).w(u(2.)).bg(c(tok::GOLD_INK)))
                    .child(div().absolute().inset_0().child(canvas(move |b, _, _| { scrub_cell.set(Some(b)); }, |_, _, _, _| {}).size_full())),
            )
            .child(div().flex_none().font_family(FONT_MONO).text_size(u(10.5)).text_color(c(tok::MUTED)).child(format!("{cur_f:03}/{tot_f:03}")));

        let row2 = div()
            .flex().items_center().gap(u(6.))
            .child(self.render_seg_control("sbx-foc-seg", &foc_lbls, foc_idx, 26., |this, i, _, cx| {
                this.ws.sandbox.playback.focus = match i { 1 => StageFocus::Left, 2 => StageFocus::Right, _ => StageFocus::Dual };
                cx.notify();
            }, cx))
            .child(self.render_seg_control("sbx-cam-seg", &cam_lbls, cam_idx, 26., |this, i, _, cx| {
                this.ws.sandbox.playback.camera.set_preset(CameraPreset::ALL[i]);
                cx.notify();
            }, cx))
            .child(div().flex_1())
            .child(
                div().id("sbx-ovl-btn").flex_none().h(u(26.)).px(u(9.)).rounded(u(7.)).border_1()
                    .when(pb.show_overlays, |d| d.bg(c(tok::PRIMARY_SOFT)).border_color(c(tok::PRIMARY)).text_color(c(tok::PRIMARY)).font_weight(FontWeight::SEMIBOLD))
                    .when(!pb.show_overlays, |d| d.bg(c(tok::SURFACE)).border_color(c(tok::LINE_STRONG)).text_color(c(tok::MUTED)))
                    .text_size(u(11.)).whitespace_nowrap().flex().items_center().cursor(CursorStyle::PointingHand)
                    .on_click(cx.listener(|this, _, _, cx| { this.ws.sandbox.playback.show_overlays = !this.ws.sandbox.playback.show_overlays; cx.notify(); }))
                    .child(text(SandboxText::OverlaysToggle, lang)),
            );

        div().flex_none().flex().flex_col().gap(u(6.)).child(row1).child(row2)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use fm27_sandbox::patch::SianimPatchConfig;
    use fm27_sandbox::sim::{DuelRequest, SandboxEngine};
    use fm27_tuner_core::{BuiltinPreset, LeverConfig};

    #[test]
    fn world_translation_stays_continuous_across_segment_boundary_at_high_playback_rate() {
        let mut desk = SandboxDesk::default();
        let eng = SandboxEngine::from_catalog(None);
        let tuned = LeverConfig::from_preset(BuiltinPreset::Balanced);
        let patch = SianimPatchConfig::default();
        let req = DuelRequest {
            profile: &desk.player.profile, scenario: &desk.scenario.config, tuned_levers: &tuned,
            tuned_hero: None, hero_target: &desk.player.hero_target, patch_cfg: &patch,
            is_watched_match: true, lang: Lang::En,
        };
        let mut duel = eng.generate_duel(&req, 7);
        let att = duel.tuned.actors.iter_mut().find(|a| a.slot == ActorSlot::Attacker).unwrap();
        assert!(att.segments.len() >= 2 && att.segments[0].velocity_xz.is_some());
        att.segments[0].playback_rate = 1.35;
        let t_before = att.segments[0].start_sec + att.segments[0].duration_sec - 1e-4;
        let next_start = att.segments[1].start_pos;
        desk.playback.playhead_sec = t_before;
        let view = build_pod_view(&desk, Some(&duel.tuned), PodVariant::Tuned, None, duel.divergent, Lang::En);
        let hip = view.actors[0].skeleton.joint(RenderJoint::Pelvis);
        let dist = ((f64::from(hip[0]) - next_start[0]).hypot(f64::from(hip[2]) - next_start[1])) as f32;
        assert!(dist < 0.02, "expected < 0.02m continuity at playback_rate=1.35, got {dist:.4}m");
    }
}
