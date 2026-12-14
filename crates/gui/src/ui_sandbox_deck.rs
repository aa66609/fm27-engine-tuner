use crate::app::TunerApp;
use crate::sandbox_deck_state::SandboxStageLayout;
use crate::sandbox_text::{SandboxText, short_side_labels, text};
use crate::stage25d::{CameraPreset, IconKind, StageInteraction, icon_canvas, render_pod_canvas};
use crate::stage_text::{StageText, stext};
use crate::tokens::{FONT_MONO, c, ca, floating_shadow_scaled, rem_scale, tok, u};
use crate::ui_sandbox_stage::{build_pod_stage_view, to_anim_gender};
use fm27_sandbox::sim::{PodVariant, ResolvedDuelRuntime};
use gpui::{AnyElement, Context, CursorStyle, Div, FontWeight, SharedString, Stateful, Window, div, prelude::*};
use std::rc::Rc;
use std::sync::Arc;
use std::time::Instant;

fn compact_deck(window: &Window) -> bool {
    f32::from(window.viewport_size().width) / rem_scale(window) < 1340.
}

fn tool_button(id: &'static str, icon: IconKind, label: String, active: bool) -> Stateful<Div> {
    let (bg, border, ink) = if active { (tok::PRIMARY_SOFT, tok::PRIMARY, tok::PRIMARY) }
        else { (tok::SURFACE, tok::LINE, tok::MUTED) };
    div().id(id).h(u(24.)).px(u(6.)).rounded(u(999.)).bg(c(bg)).border_1().border_color(c(border))
        .cursor(CursorStyle::PointingHand).hover(|s| s.border_color(c(tok::PRIMARY)))
        .flex().items_center().gap(u(4.)).whitespace_nowrap().text_size(u(11.))
        .text_color(c(ink)).font_weight(FontWeight::SEMIBOLD).child(icon_canvas(icon, 13., ink)).child(label)
}

fn floating_pill(scale: f32) -> Div {
    div().occlude().p(u(4.)).rounded(u(999.)).bg(ca(tok::GLASS_BG_A))
        .border_1().border_color(ca(tok::GLASS_BORDER_A)).shadow(floating_shadow_scaled(scale))
        .flex().items_center().gap(u(3.))
}

impl TunerApp {
    pub(crate) fn render_sandbox_free_workspace(
        &mut self, window: &mut Window, cx: &mut Context<Self>,
    ) -> AnyElement {
        self.ws.stage3d.borrow_mut().retain_only_slots(&["sbx-pod-vanilla", "sbx-pod-tuned"], window);
        self.ensure_sandbox_fresh(cx);
        self.ensure_stage3d_load(false, cx);
        self.advance_sandbox_playback(window, cx);
        self.ensure_sandbox_duel_runtime();
        if self.ws.sandbox.deck.theater.mode {
            return self.render_sandbox_theater_view(window, cx);
        }
        let fullscreen = self.ws.sandbox.deck.theater.deck_fullscreen;
        div().relative().flex_1().min_h_0().w_full().bg(c(tok::BG)).flex().flex_col().overflow_hidden()
            .when(!fullscreen, |d| d.child(self.render_free_stage_top_bar(window, cx))
                .child(self.render_sandbox_duel_banner(cx)).children(self.render_sandbox_handoff_banner(cx)))
            .child(self.render_sandbox_deck_stage(window, cx))
            .child(self.render_sandbox_deck_playback(cx))
            .children(self.render_sandbox_slide_drawer(cx))
            .children(self.render_sandbox_active_popover(window, cx))
            .into_any_element()
    }

    fn advance_sandbox_playback(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.sandbox_tick_playback(Instant::now(), cx);
        if self.ws.sandbox.playback.playing { window.request_animation_frame(); }
    }

    pub(crate) fn ensure_sandbox_duel_runtime(&mut self) {
        let sbx = &mut self.ws.sandbox;
        let gender = sbx.player.profile.gender;
        let tuned_gender = sbx.effective_right_player().profile.gender;
        let solver = self.ws.anim.solver_for(to_anim_gender(gender));
        let tuned_solver = self.ws.anim.solver_for(to_anim_gender(tuned_gender));
        let run = &mut sbx.run;
        let sig = (run.duel_rev, gender, tuned_gender, solver.is_some() || tuned_solver.is_some());
        if run.duel_runtime_sig != Some(sig) {
            run.duel_runtime = run.duel.as_ref().map(|d| {
                Arc::new(ResolvedDuelRuntime::build_with_solvers(
                    d, &run.decoded_clips, solver.as_deref(), tuned_solver.as_deref(),
                ))
            });
            run.duel_runtime_sig = Some(sig);
        }
    }

    pub(crate) fn sandbox_camera_input(cx: &Context<Self>) -> Rc<dyn Fn(StageInteraction, &mut Window, &mut gpui::App)> {
        let entity = cx.entity();
        Rc::new(move |ev, _, app| {
            entity.update(app, |this, cx| {
                let camera = &mut this.ws.sandbox.playback.camera;
                match ev {
                    StageInteraction::OrbitDelta { dx_px, dy_px } => camera.apply_orbit_drag(dx_px, dy_px),
                    StageInteraction::ZoomLines(lines) => camera.apply_zoom_delta(lines),
                    StageInteraction::ResetCamera => camera.reset_to_preset(),
                }
                cx.notify();
            });
        })
    }

    pub(crate) fn render_sandbox_stage_pods(&self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let sbx = &self.ws.sandbox;
        let in_theater = sbx.deck.theater.mode;
        let full_bleed = in_theater || sbx.deck.theater.deck_fullscreen;
        let build = |side| {
            let player = if side == PodVariant::Tuned { sbx.effective_right_player() } else { &sbx.player };
            let solver = self.ws.anim.solver_for(to_anim_gender(player.profile.gender));
            build_pod_stage_view(sbx, side, solver.as_deref(), Some(self.ws.stage3d.clone()), self.lang, in_theater)
        };
        let input = Self::sandbox_camera_input(cx);
        let drag = sbx.playback.stage_drag.clone();
        let dual = sbx.deck.stage_layout == SandboxStageLayout::Dual;
        if !dual {
            let drop_slot = if sbx.deck.single_side == PodVariant::Tuned { "sbx-pod-vanilla" } else { "sbx-pod-tuned" };
            self.ws.stage3d.borrow_mut().drop_slot_image(drop_slot, window);
        }
        let below_toolbar = compact_deck(window);
        let pod = |side| {
            let canvas = render_pod_canvas(build(side), drag.clone(), input.clone(), window);
            div().relative().flex_1().min_w_0().h_full().flex().child(canvas)
                .when(!in_theater, |d| d.child(self.deck_pod_chip(side, below_toolbar)))
        };
        let mut row = div().flex_1().min_h_0().w_full().flex();
        if dual {
            row = row.child(pod(PodVariant::Vanilla))
                .child(div().flex_none().w(u(if full_bleed { 2. } else { 8. }))
                    .when(full_bleed, |d| d.bg(c(tok::LINE_STRONG))))
                .child(pod(PodVariant::Tuned));
        } else {
            row = row.child(pod(sbx.deck.single_side));
        }
        row.into_any_element()
    }

    fn deck_pod_chip(&self, side: PodVariant, lower: bool) -> Div {
        let sbx = &self.ws.sandbox;
        let tuned = side == PodVariant::Tuned;
        let player = if tuned { sbx.effective_right_player() } else { &sbx.player };
        let eff = sbx.run.duel.as_ref().filter(|_| tuned && !sbx.run.duel_busy).map(|d| d.tuned.trace.eff_flair);
        let pill = |bg, ink| div().flex_none().h(u(20.)).px(u(7.)).rounded(u(999.)).bg(c(bg))
            .flex().items_center().font_weight(FontWeight::BOLD).text_size(u(11.)).text_color(c(ink));
        let chip = div().occlude().min_w_0().max_w(u(320.)).h(u(30.)).px(u(5.)).rounded(u(999.))
            .overflow_hidden().bg(ca(tok::GLASS_BG_A)).border_1().border_color(ca(tok::GLASS_BORDER_A))
            .flex().items_center().gap(u(6.)).whitespace_nowrap()
            .when(!tuned, |d| d.pr(u(10.)).child(pill(tok::NERF, tok::PRIMARY_INK).child(text(SandboxText::PodVanilla, self.lang))))
            .when_some(eff, |d, n| d.child(pill(tok::GOLD_SOFT, tok::GOLD_INK).font_family(FONT_MONO).child(format!("eff {n}"))))
            .child(div().min_w_0().truncate().text_size(u(11.)).text_color(c(tok::INK)).child(player.display_name(self.lang)))
            .when(tuned, |d| d.child(pill(tok::PRIMARY, tok::PRIMARY_INK).child(text(SandboxText::PodTuned, self.lang))));
        div().absolute().left(u(12.)).right(u(12.)).top(u(if lower { 48. } else { 12. }))
            .flex().when(tuned, |d| d.justify_end()).child(chip)
    }

    pub(crate) fn sandbox_side_toggle(&self, height: f32, cx: &mut Context<Self>) -> Div {
        let labels = short_side_labels(self.lang).map(SharedString::from);
        let tuned = self.ws.sandbox.deck.single_side == PodVariant::Tuned;
        self.render_seg_control("deck-single-side", &labels, usize::from(tuned), height, |this, i, _, cx| {
            this.ws.sandbox.deck.single_side = if i == 0 { PodVariant::Vanilla } else { PodVariant::Tuned };
            cx.notify();
        }, cx)
    }

    fn render_sandbox_handoff_banner(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let (id, name, side) = self.ws.sandbox.deck.clip_handoff_banner.as_ref()?;
        let msg = stext(if *side == PodVariant::Tuned { StageText::HandoffBannerB } else { StageText::HandoffBannerA }, self.lang);
        Some(div().flex_none().h(u(26.)).px(u(12.)).bg(c(tok::ROLL_SOFT)).border_b_1().border_color(c(tok::ROLL))
            .flex().items_center().justify_between().gap(u(8.)).text_color(c(tok::ROLL_INK)).text_size(u(11.))
            .child(div().min_w_0().truncate().font_weight(FontWeight::SEMIBOLD).child(format!("{id} {name} · {msg}")))
            .child(div().id("deck-handoff-x").px(u(6.)).cursor(CursorStyle::PointingHand)
                .on_click(cx.listener(|this, _, _, cx| { this.ws.sandbox.deck.clip_handoff_banner = None; cx.notify(); })).child("✕"))
            .into_any_element())
    }

    fn fullscreen_pill(&self, window: &Window, cx: &mut Context<Self>) -> Div {
        let theater = format!("{} (T)", stext(StageText::TheaterBtn, self.lang));
        let exit = format!("{} (Esc)", stext(StageText::ExitFullscreenBtn, self.lang));
        let top = if compact_deck(window) { 10. } else { 48. };
        floating_pill(rem_scale(window)).absolute().right(u(12.)).top(u(top))
            .child(tool_button("deck-to-theater", IconKind::IconTheater, theater, false)
                .on_click(cx.listener(|this, _, window, cx| { this.toggle_stage_theater(window); cx.notify(); })))
            .child(tool_button("deck-exit-full", IconKind::IconExitFullscreen, exit, false)
                .on_click(cx.listener(|this, _, window, cx| {
                    this.toggle_stage_fullscreen(window);
                    cx.notify();
                })))
    }

    fn deck_toolbar(&self, window: &Window, cx: &mut Context<Self>) -> Div {
        use SandboxStageLayout::{Dual, Single};
        let sbx = &self.ws.sandbox;
        let layout = sbx.deck.stage_layout;
        let overlays = sbx.playback.show_overlays;
        let layouts = [
            ("deck-lay-0", Dual, IconKind::IconMirror, StageText::LayoutDual),
            ("deck-lay-1", Single, IconKind::IconTheater, StageText::LayoutSingle),
        ];
        let cameras = [
            ("deck-cam-0", CameraPreset::Broadcast, IconKind::IconTheater, SandboxText::CamBroadcast),
            ("deck-cam-1", CameraPreset::Closeup, IconKind::IconSearch, SandboxText::CamCloseup),
            ("deck-cam-2", CameraPreset::TopDown, IconKind::IconCrosshair, SandboxText::CamTopDown),
        ];
        let divider = || div().h(u(17.)).w(u(1.)).mx(u(3.)).bg(c(tok::LINE_STRONG));
        floating_pill(rem_scale(window))
            .children(layouts.map(|(id, target, icon, key)| {
                tool_button(id, icon, stext(key, self.lang).to_owned(), layout == target)
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.ws.sandbox.deck.stage_layout = target;
                        cx.notify();
                    }))
            }))
            .when(layout == Single, |d| d.child(self.sandbox_side_toggle(24., cx)))
            .child(divider())
            .children(cameras.map(|(id, preset, icon, key)| {
                tool_button(id, icon, text(key, self.lang).to_owned(), sbx.playback.camera.preset == preset)
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.ws.sandbox.playback.camera.set_preset(preset);
                        cx.notify();
                    }))
            }))
            .child(divider())
            .child(tool_button("deck-ovl", if overlays { IconKind::IconEye } else { IconKind::IconEyeOff },
                text(SandboxText::OverlaysToggle, self.lang).to_owned(), overlays)
                .on_click(cx.listener(|this, _, _, cx| {
                    let pb = &mut this.ws.sandbox.playback;
                    pb.show_overlays = !pb.show_overlays;
                    cx.notify();
                })))
    }

    fn render_sandbox_deck_stage(&self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let fullscreen = self.ws.sandbox.deck.theater.deck_fullscreen;
        let compact = fullscreen && compact_deck(window);
        div().relative().flex_1().min_h_0().w_full().flex().overflow_hidden().bg(c(tok::RAIL))
            .when(!fullscreen, |d| d.p(u(8.)))
            .child(self.render_sandbox_stage_pods(window, cx))
            .child(div().absolute().top(u(10.)).left_0().right_0().flex().justify_center()
                .when(compact, |d| d.justify_start().pl(u(10.))).child(self.deck_toolbar(window, cx)))
            .when(fullscreen, |d| d.child(self.fullscreen_pill(window, cx)))
            .children(self.render_sandbox_5gate_bar(cx))
            .into_any_element()
    }
}
