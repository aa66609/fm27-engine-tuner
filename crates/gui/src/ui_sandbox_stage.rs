use crate::app::TunerApp;
use crate::sandbox_desk::{SandboxDesk, StageFocus};
use crate::sandbox_text::{SandboxText, fill, text};
use crate::stage25d::{
    CameraPreset, IconKind, KIT_DEFENDER, KIT_TUNED, KIT_VANILLA, PodStageView, StageActorView,
    StageBallView, StageChip, TacticalOverlayView, icon_canvas,
    render_pod_canvas, spin_quat_to_25d_rad, synthetic_skeleton,
};
use crate::stage3d_host::{
    Stage3dHost, camera_to_3d, kit3d_defender, kit3d_tuned, kit3d_vanilla, pod_accent_linear_rgb,
};
use crate::stage_text::{StageText, stext};
use crate::tokens::{FONT_MONO, c, ca, rem_scale, tok, u};
use crate::ui_sandbox_deck_bar::deck_icon_btn as sq_icon_btn;
use crate::ui_tip::text_tip;
use crate::ui_ws_switch::{bench_frame, side_width};
use fm27_sandbox::pose::SianimPoseSolver;
use fm27_sandbox::sianim::AnimGender;
use fm27_sandbox::sim::{
    ActorSlot, DangerZone, DecisionBranch, DefenderOutcomeKind, DuelPod, PlayerGender, PodVariant,
    compute_multi_defender_pressure,
};
use fm27_stage3d::{ActorRender3d, BallRender3d, OverlayRender3d, StageRenderRequest};
use fm27_tuner_core::Lang;
use gpui::{
    AnyElement, Context, CursorStyle, Div, FontWeight, IntoElement, SharedString, Window, div, prelude::*,
};
use std::cell::RefCell;
use std::rc::Rc;
use std::time::Instant;

pub(crate) const fn to_anim_gender(g: PlayerGender) -> AnimGender {
    match g { PlayerGender::Male => AnimGender::Male, PlayerGender::Female => AnimGender::Female }
}

fn actor_stage_chip(pod: &DuelPod, slot: ActorSlot, is_tuned: bool, remaining: i32, lang: Lang) -> Option<StageChip> {
    if remaining > 0 {
        return (slot == ActorSlot::Attacker).then(|| {
            let judging = stext(StageText::JudgingPreContact, lang);
            let countdown = stext(StageText::FramesToContact, lang).replace("{n}", &remaining.to_string());
            StageChip { text: format!("{judging} · {countdown}"), ink: tok::INK, bg: None, border: Some(tok::LINE) }
        });
    }
    if slot == ActorSlot::Attacker {
        let br = pod.trace.chosen_branch;
        let ink = match br {
            DecisionBranch::Rare => tok::GOLD_INK, DecisionBranch::Flair => tok::ROLL_INK,
            DecisionBranch::Dispossessed => tok::DEF_INK, _ => if is_tuned { tok::PRIMARY } else { tok::NERF_INK },
        };
        let rare = br == DecisionBranch::Rare || pod.trace.final_action_id == 6;
        let gold = rare || pod.trace.is_hidden_clip;
        let mut label = br.short_label(lang).to_owned();
        if gold && br != DecisionBranch::Rare {
            label.push_str(" · ");
            label.push_str(if rare { "RARE" } else { text(SandboxText::HiddenTag, lang) });
        }
        return Some(StageChip { text: label, ink: if gold { tok::GOLD_INK } else { ink },
            bg: gold.then_some(tok::GOLD_SOFT), border: gold.then_some(tok::GOLD) });
    }
    let di = match slot { ActorSlot::Def1 => 0, ActorSlot::Def2 => 1, _ => 2 };
    pod.trace.defender_outcomes.get(di).and_then(|o| {
        matches!(o.outcome, DefenderOutcomeKind::BeatenSlip | DefenderOutcomeKind::BeatenDummy | DefenderOutcomeKind::TackleSliding | DefenderOutcomeKind::TackleLunge | DefenderOutcomeKind::ShirtPull)
            .then(|| StageChip { text: o.outcome_label.clone(), ink: tok::DEF_INK, bg: Some(tok::DEF_SOFT), border: None })
    })
}

pub(crate) fn build_pod_view(
    desk: &SandboxDesk,
    variant: PodVariant,
    solver: Option<&SianimPoseSolver>,
    stage3d_host: Option<Rc<RefCell<Stage3dHost>>>,
    lang: Lang,
) -> PodStageView {
    let mut view = build_pod_stage_view(desk, variant, solver, stage3d_host, lang, false);
    let tuned = variant == PodVariant::Tuned;
    let key = if tuned { SandboxText::PodTuned } else { SandboxText::PodVanilla };
    view.badge_left = Some(StageChip { text: text(key, lang).to_owned(), ink: tok::PRIMARY_INK,
        bg: Some(if tuned { tok::PRIMARY } else { tok::NERF }), border: None });
    if desk.playback.show_overlays && let Some(duel) = &desk.run.duel {
        let trace = if tuned { &duel.tuned.trace } else { &duel.vanilla.trace };
        view.badge_right = Some(StageChip { text: trace.effective_plan.label(lang).to_owned(), ink: tok::INK, bg: None, border: Some(tok::LINE) });
    }
    view
}

pub(crate) fn build_pod_stage_view(
    desk: &SandboxDesk, variant: PodVariant, solver: Option<&SianimPoseSolver>,
    stage3d_host: Option<Rc<RefCell<Stage3dHost>>>, lang: Lang, hide_chrome: bool,
) -> PodStageView {
    let (t, is_tuned) = (desk.playback.playhead_sec, variant == PodVariant::Tuned);
    let side_gender = if is_tuned { desk.effective_right_player().profile.gender } else { desk.player.profile.gender };
    let anim_gender = to_anim_gender(side_gender);
    let duel = desk.run.duel.as_ref();
    let pod = duel.map(|d| if is_tuned { &d.tuned } else { &d.vanilla });
    let overlay_enabled = desk.playback.show_overlays;
    let runtime = desk.run.duel_runtime.as_deref();
    let contact_sec = runtime.map(|rt| rt.primary_contact_sec(variant))
        .or_else(|| pod.map(|p| p.tackle_contact_sec.unwrap_or(p.contact_sec))).unwrap_or_default();
    let cur_frame = (t * 60.).round() as i32;
    let contact_frame = (contact_sec * 60.).round() as i32;
    let annotated = pod.filter(|_| overlay_enabled && !desk.run.duel_busy);
    let eval = runtime.map(|rt| rt.step_pod(variant, t, solver));
    let (mut actors, mut actors_3d) = (Vec::new(), Vec::new());
    let (mut att_xz, mut def_xzs) = ([0.0f32, 0.0], Vec::new());
    let (mut ball, mut ball_3d) = (None, None);

    if let Some(ev) = eval {
        (att_xz, def_xzs) = (ev.attacker_xz, ev.defenders_xz);
        for actor in ev.actors {
            let kit = match (actor.slot, is_tuned) { (ActorSlot::Attacker, true) => KIT_TUNED, (ActorSlot::Attacker, false) => KIT_VANILLA, _ => KIT_DEFENDER };
            let kit3d = match (actor.slot, is_tuned) {
                (ActorSlot::Attacker, true) => kit3d_tuned(), (ActorSlot::Attacker, false) => kit3d_vanilla(),
                (ActorSlot::Def1, _) => kit3d_defender(0), (ActorSlot::Def2, _) => kit3d_defender(1), _ => kit3d_defender(2),
            };
            let chip = annotated.and_then(|p| actor_stage_chip(p, actor.slot, is_tuned, contact_frame - cur_frame, lang));
            actors.push(StageActorView { skeleton: actor.skeleton_world, kit, chip });
            actors_3d.push(ActorRender3d {
                gender: anim_gender, world_anchor_xz: actor.root_anchor_xz, yaw_rad: actor.yaw_rad,
                hips_world_xz: actor.hips_world_xz, pelvis_height: actor.pelvis_height,
                bone_world_local: actor.pose_local, kit: kit3d,
            });
        }
        if let Some(mut b) = ev.ball {
            if !overlay_enabled {
                b.flight_arc.clear();
                b.contact_flash = 0.;
                b.contact_ripple_age_frames = None;
                b.contact_world_xz = None;
            }
            ball = Some(StageBallView {
                pos: b.pos_world, spin_rad: spin_quat_to_25d_rad(b.spin_quat), opacity: b.opacity, flight_arc: b.flight_arc.clone(),
                contact_ripple_age_frames: b.contact_ripple_age_frames, contact_world_xz: b.contact_world_xz,
            });
            ball_3d = Some(BallRender3d {
                pos: b.pos_world, spin_quat: b.spin_quat, opacity: b.opacity, contact_flash: b.contact_flash,
                contact_ripple_age_frames: b.contact_ripple_age_frames, contact_world_xz: b.contact_world_xz,
                flight_arc: b.flight_arc,
            });
        }
    } else {
        actors.push(StageActorView { skeleton: synthetic_skeleton([0.0, 0.0], 0.0, 0.0, 0.15), kit: if is_tuned { KIT_TUNED } else { KIT_VANILLA }, chip: None });
        actors_3d.push(ActorRender3d {
            gender: anim_gender, world_anchor_xz: [0.0, 0.0], yaw_rad: 0.0,
            hips_world_xz: [0.0, 0.0], pelvis_height: 0.92, bone_world_local: None,
            kit: if is_tuned { kit3d_tuned() } else { kit3d_vanilla() },
        });
    }

    let press = compute_multi_defender_pressure(&desk.scenario.config.defenders, desk.scenario.config.exit_angle_deg, desk.scenario.config.danger_zone);
    let danger_zone = if overlay_enabled { desk.scenario.config.danger_zone } else { DangerZone::Open };
    let flash_gate = if overlay_enabled { desk.playback.active_flash_gate(Instant::now()) } else { None };
    let overlays = overlay_enabled.then(|| TacticalOverlayView {
        origin_xz: att_xz, exit_angle_deg: desk.scenario.config.exit_angle_deg as f32,
        narrow_veto_active: press.narrow_veto_primary, defenders_xz: def_xzs.clone(), flash_gate,
    });
    let overlay_3d = OverlayRender3d {
        show_pod_ring: overlay_enabled, show_actor_rings: overlay_enabled,
        pod_accent_rgb: pod_accent_linear_rgb(is_tuned), danger_zone,
        attacker_xz: overlay_enabled.then_some(att_xz), exit_angle_deg: desk.scenario.config.exit_angle_deg as f32,
        narrow_veto_active: overlay_enabled && press.narrow_veto_primary,
        defenders_xz: if overlay_enabled { def_xzs } else { Vec::new() },
        root_trail_xz: Vec::new(), flash_gate,
    };
    let has_3d = desk.run.duel_runtime.is_some() && !actors_3d.is_empty() && actors_3d.iter().all(|a| a.bone_world_local.is_some());
    let stage3d = stage3d_host.filter(|_| has_3d).map(|h| (h, StageRenderRequest {
        width: 640, height: 480, camera: camera_to_3d(&desk.playback.camera),
        actors: actors_3d, ball: ball_3d, overlay: overlay_3d, anim_time_sec: t as f32,
    }));
    let footer_chip = annotated.filter(|_| !hide_chrome && cur_frame >= contact_frame).map(|p| StageChip {
        text: p.trace.chosen_clip_label.clone(), ink: tok::INK, bg: None, border: Some(tok::LINE),
    });
    PodStageView {
        id: SharedString::from(if is_tuned { "sbx-pod-tuned" } else { "sbx-pod-vanilla" }),
        full_bleed: desk.deck.theater.mode || desk.deck.theater.deck_fullscreen,
        camera: desk.playback.camera, danger_zone, actors, ball, overlays,
        badge_left: None, badge_right: None, footer_chip,
        highlight_divergent: is_tuned && duel.is_some_and(|d| d.divergent),
        anim_time_sec: t as f32, path_budget_limit: 220, lang, stage3d,
    }
}

impl TunerApp {
    /// Renders the Sandbox center column (workflow bar, summary banner, 2.5D pods, 2-row controls).
    pub(crate) fn render_sandbox_stage(&mut self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        self.ensure_sandbox_fresh(cx);
        self.ensure_stage3d_load(false, cx);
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

        let gender = self.ws.sandbox.player.profile.gender;
        let tuned_gender = self.ws.sandbox.effective_right_player().profile.gender;
        let solver = self.ws.anim.solver_for(to_anim_gender(gender));
        let tuned_solver = self.ws.anim.solver_for(to_anim_gender(tuned_gender));
        self.ensure_sandbox_duel_runtime();
        let divergent = self.ws.sandbox.run.duel.as_ref().is_some_and(|d| d.divergent);
        let on_interact = Self::sandbox_camera_input(cx);
        let drag = self.ws.sandbox.playback.stage_drag.clone();
        let show_left = matches!(eff_focus, StageFocus::Dual | StageFocus::Left);
        let show_right = matches!(eff_focus, StageFocus::Dual | StageFocus::Right);
        let van_view = show_left.then(|| build_pod_view(&self.ws.sandbox, PodVariant::Vanilla, solver.as_deref(), Some(self.ws.stage3d.clone()), lang));
        let tun_view = show_right.then(|| build_pod_view(&self.ws.sandbox, PodVariant::Tuned, tuned_solver.as_deref(), Some(self.ws.stage3d.clone()), lang));
        if van_view.as_ref().is_none_or(|v| v.stage3d.is_none()) { self.ws.stage3d.borrow_mut().drop_slot_image("sbx-pod-vanilla", window); }
        if tun_view.as_ref().is_none_or(|v| v.stage3d.is_none()) { self.ws.stage3d.borrow_mut().drop_slot_image("sbx-pod-tuned", window); }
        let van_pod = van_view.map(|v| render_pod_canvas(v, drag.clone(), on_interact.clone(), window));
        let tun_pod = tun_view.map(|v| render_pod_canvas(v, drag, on_interact, window));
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

        let reel_el: AnyElement = if let Some(reel) = run.reel.as_ref().map(|r| &r.payload) {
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
                .on_click(cx.listener(|this, _, _, cx| {
                    let run = &this.ws.sandbox.run;
                    if run.reel.is_none() && !run.duel_busy { this.sandbox_generate_reel(cx); }
                }))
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
            .child(self.deck_seed_field(cx))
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
                    .text_color(c(if divergent { tok::PRIMARY_INK } else { tok::MUTED }))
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
        let cur_f = (pb.playhead_sec * 60.0).round() as u32;
        let tot_f = (total * 60.0).round() as u32;
        let foc_idx = match pb.focus { StageFocus::Dual => 0, StageFocus::Left => 1, StageFocus::Right => 2 };
        let foc_lbls = [SandboxText::FocusDual, SandboxText::FocusLeft, SandboxText::FocusRight].map(|k| SharedString::from(text(k, lang)));
        let cam_idx = CameraPreset::ALL.iter().position(|&p| p == pb.camera.preset).unwrap_or(0);
        let cam_lbls = [SandboxText::CamBroadcast, SandboxText::CamCloseup, SandboxText::CamTopDown].map(|k| SharedString::from(text(k, lang)));
        let row1 = div().flex().items_center().gap(u(12.))
            .child(self.deck_transport(cx))
            .child(self.render_sandbox_scrubber_track(cx))
            .child(div().flex_none().font_family(FONT_MONO).text_size(u(10.5)).text_color(c(tok::MUTED)).child(format!("{cur_f:03}/{tot_f:03}")));
        let row2 = div().flex().items_center().gap(u(6.))
            .child(self.render_seg_control("sbx-foc-seg", &foc_lbls, foc_idx, 26., |this, i, _, cx| { this.ws.sandbox.playback.focus = match i { 1 => StageFocus::Left, 2 => StageFocus::Right, _ => StageFocus::Dual }; cx.notify(); }, cx))
            .child(self.render_seg_control("sbx-cam-seg", &cam_lbls, cam_idx, 26., |this, i, _, cx| { this.ws.sandbox.playback.camera.set_preset(CameraPreset::ALL[i]); cx.notify(); }, cx))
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
    use fm27_sandbox::pose::RenderJoint;
    use fm27_sandbox::sim::{DuelRequest, ResolvedDuelRuntime, SandboxEngine};
    use fm27_tuner_core::{BuiltinPreset, LeverConfig};
    use std::sync::Arc;

    #[test]
    fn resolved_runtime_pod_view_stays_continuous_and_respects_overlay_toggle() {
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
        let t_boundary = att.segments[0].start_sec + att.segments[0].duration_sec;
        let rt = Arc::new(ResolvedDuelRuntime::build(&duel, &desk.run.decoded_clips, None));
        desk.run.duel = Some(duel);
        desk.run.duel_runtime = Some(rt);

        let host = Rc::new(RefCell::new(Stage3dHost::default()));
        desk.playback.playhead_sec = (t_boundary - 1.0 / 60.0).max(0.0);
        let v_before = build_pod_view(&desk, PodVariant::Tuned, None, Some(host.clone()), Lang::En);
        desk.playback.playhead_sec = t_boundary + 1.0 / 60.0;
        let v_after = build_pod_view(&desk, PodVariant::Tuned, None, Some(host.clone()), Lang::En);
        let (h0, h1) = (v_before.actors[0].skeleton.joint(RenderJoint::Pelvis), v_after.actors[0].skeleton.joint(RenderJoint::Pelvis));
        let step_dist = (h1[0] - h0[0]).hypot(h1[2] - h0[2]);
        assert!(step_dist < 0.35, "expected smooth boundary step (<0.35m over 2 frames), got {step_dist:.4}m");

        assert!(v_after.stage3d.is_none(), "synthetic fallback without sianim poses must use 2.5D");
        assert!(v_after.overlays.is_some());
        let contact = desk.run.duel_runtime.as_ref().unwrap().primary_contact_sec(PodVariant::Tuned);
        desk.playback.playhead_sec = contact - 1. / 60.;
        let pre = build_pod_stage_view(&desk, PodVariant::Tuned, None, None, Lang::En, false);
        assert!(pre.footer_chip.is_none());
        assert!(pre.actors.iter().filter_map(|a| a.chip.as_ref()).any(|ch| ch.text.contains("Frames to contact: 1")));
        desk.playback.playhead_sec = contact;
        let post = build_pod_stage_view(&desk, PodVariant::Tuned, None, None, Lang::En, false);
        assert!(post.footer_chip.is_some());
        desk.deck.theater.mode = true;
        let theater = build_pod_stage_view(&desk, PodVariant::Tuned, None, None, Lang::En, true);
        assert!(theater.full_bleed && theater.badge_left.is_none() && theater.badge_right.is_none() && theater.footer_chip.is_none());
        desk.playback.show_overlays = false;
        let v_off = build_pod_stage_view(&desk, PodVariant::Tuned, None, Some(host), Lang::En, false);
        assert!(v_off.stage3d.is_none() && v_off.overlays.is_none() && v_off.footer_chip.is_none());
        assert!(v_off.actors.iter().all(|a| a.chip.is_none()));
    }
}
