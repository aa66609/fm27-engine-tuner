use crate::app::TunerApp;
use crate::sandbox_deck_state::SandboxStageLayout;
use crate::sandbox_desk::{PlaybackSpeed, SandboxDesk, SandboxPlaybackState};
use crate::sandbox_text::{SandboxText, text};
use crate::stage25d::{CameraPreset, IconKind, icon_canvas};
use crate::stage_text::{StageText, stext};
use crate::tokens::{FONT_MONO, c, ca, floating_shadow_scaled, rem_scale, tok, u};
use fm27_sandbox::sim::{GateStatus, STAGE_FPS, pick_lang};
use fm27_tuner_core::Lang;
use gpui::{
    AnyElement, Context, CursorStyle, Div, FontWeight, IntoElement, MouseButton, SharedString,
    Stateful, Window, div, prelude::*, relative,
};
use std::time::Instant;

pub(crate) fn frame(sec: f64) -> u32 { (sec * STAGE_FPS).round() as u32 }

pub(crate) struct TheaterTimeline {
    pub current: u32,
    pub total: u32,
    pub first: Option<u8>,
    pub busy: bool,
    frames: [u32; 5],
    status: [GateStatus; 5],
}

impl TheaterTimeline {
    fn new(sbx: &SandboxDesk) -> Self {
        let run = &sbx.run;
        let duel = run.duel.as_ref().filter(|_| !run.duel_busy);
        Self {
            current: frame(sbx.playback.playhead_sec), total: frame(run.duel_total_sec()),
            first: duel.and_then(|d| d.gate_chain.first_divergent_gate), busy: duel.is_none(),
            frames: SandboxPlaybackState::gate_time_sec(run).map(frame),
            status: std::array::from_fn(|i| duel.map_or(GateStatus::Match, |d| d.gate_chain.gates[i].status)),
        }
    }

    pub(crate) fn gate(&self, n: u8) -> (u32, GateStatus) {
        let i = usize::from(n - 1);
        (self.frames[i], self.status[i])
    }

    pub(crate) fn summary(&self, lang: Lang) -> Div {
        let (label, ink, bg) = if self.busy {
            (text(SandboxText::Computing, lang).to_owned(), tok::MUTED, tok::RAIL)
        } else if let Some(n) = self.first {
            let gate = pick_lang(lang, "第 {g} 關分歧", "第 {g} 关分歧", "Gate {g} split", "{g}단계 분기", "第{g}段階で分岐")
                .replace("{g}", &n.to_string());
            (format!("◆ {gate} · F{}", self.gate(n).0), tok::GOLD_INK, tok::GOLD_SOFT)
        } else {
            (format!("● {}", stext(StageText::SameTrack5, lang)), tok::PRIMARY, tok::PRIMARY_SOFT)
        };
        div().rounded(u(6.)).px(u(6.)).py(u(3.)).bg(c(bg))
            .text_size(u(12.)).font_weight(FontWeight::BOLD).text_color(c(ink)).child(label)
    }
}

fn wake_sbx_theater(this: &mut TunerApp, cx: &mut Context<TunerApp>) {
    let now = Instant::now();
    let sbx = &mut this.ws.sandbox;
    let hidden = !sbx.deck.theater.controls_active(now, sbx.playback.playing);
    sbx.deck.theater.touch(now);
    if hidden { cx.notify(); }
}

pub(crate) fn glass(id: &'static str, cx: &Context<TunerApp>) -> Stateful<Div> {
    div().id(id).occlude().bg(ca(tok::GLASS_STRONG_A)).border_1().border_color(ca(tok::GLASS_BORDER_A))
        .rounded(u(8.)).flex().items_center().whitespace_nowrap().text_color(c(tok::INK)).text_size(u(11.))
        .on_mouse_move(cx.listener(|this, _, _, cx| wake_sbx_theater(this, cx)))
        .on_mouse_down(MouseButton::Left, cx.listener(|this, _, _, cx| wake_sbx_theater(this, cx)))
}

pub(crate) fn theater_button(id: impl Into<SharedString>, active: bool) -> Stateful<Div> {
    div().id(id.into()).flex_none().flex().items_center().justify_center().gap(u(4.))
        .px(u(7.)).h(u(30.)).rounded(u(7.)).border_1().font_weight(FontWeight::SEMIBOLD)
        .cursor(CursorStyle::PointingHand).border_color(c(tok::LINE_STRONG)).text_color(c(tok::INK))
        .when(active, |d| d.bg(c(tok::PRIMARY_SOFT)).border_color(c(tok::PRIMARY)).text_color(c(tok::PRIMARY)))
        .hover(|s| s.border_color(c(tok::PRIMARY)))
}

impl TunerApp {
    pub(crate) fn render_sandbox_theater_view(&self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let sbx = &self.ws.sandbox;
        let hud = &sbx.deck.theater;
        let idle = !hud.controls_active(Instant::now(), sbx.playback.playing);
        let timeline = TheaterTimeline::new(sbx);
        let stage = self.render_sandbox_stage_pods(window, cx);
        div().id("sbx-theater-root").relative().flex_1().min_h_0().w_full().bg(c(tok::THEATER_BG)).overflow_hidden()
            .on_mouse_move(cx.listener(|this, _, _, cx| wake_sbx_theater(this, cx)))
            .child(div().size_full().flex().child(stage))
            .when(hud.quick_open || hud.scenario_open, |d| d.child(
                div().absolute().inset_0().occlude()
                    .on_mouse_move(cx.listener(|this, _, _, cx| wake_sbx_theater(this, cx)))
                    .on_mouse_down(MouseButton::Left, cx.listener(|this, _, _, cx| {
                        let hud = &mut this.ws.sandbox.deck.theater;
                        (hud.quick_open, hud.scenario_open) = (false, false);
                        hud.touch(Instant::now());
                        cx.notify();
                    }))))
            .when(idle, |d| d.child(self.theater_peek(cx)))
            .child(self.theater_hud(&timeline, idle, window, cx))
            .into_any_element()
    }

    pub(crate) fn theater_seek_to_gate(&mut self, n: u8, cx: &mut Context<Self>) {
        let sbx = &mut self.ws.sandbox;
        sbx.seek_sandbox_gate(n);
        sbx.deck.theater.touch(Instant::now());
        cx.notify();
    }

    fn theater_peek(&self, cx: &Context<Self>) -> AnyElement {
        glass("th-peek", cx).absolute().bottom_0().left(relative(0.5)).ml(u(-80.))
            .w(u(160.)).h(u(22.)).justify_center().gap(u(5.)).rounded_t(u(9.)).text_color(c(tok::MUTED))
            .cursor(CursorStyle::PointingHand).on_click(cx.listener(|this, _, _, cx| wake_sbx_theater(this, cx)))
            .child("⌃").child(stext(StageText::PeekControls, self.lang)).into_any_element()
    }

    pub(crate) fn theater_bar(&self, line: &TheaterTimeline, window: &Window, cx: &mut Context<Self>) -> AnyElement {
        let sec = self.ws.sandbox.playback.playhead_sec;
        glass("th-bottom-bar", cx).w_full().flex_none()
            .px(u(14.)).py(u(7.)).rounded(u(14.)).shadow(floating_shadow_scaled(rem_scale(window)))
            .flex_col().gap(u(4.))
            .child(div().w_full().flex().items_center().gap(u(18.))
                .child(self.render_sandbox_scrubber_track(cx))
                .child(div().font_family(FONT_MONO).font_weight(FontWeight::BOLD)
                    .child(format!("F{}/{} · {sec:.2}s", line.current, line.total))))
            .child(div().w_full().flex().flex_wrap().items_center().justify_between().gap(u(5.))
                .child(self.theater_transport(cx))
                .child(self.theater_view_controls(cx))
                .child(self.theater_actions(cx)))
            .into_any_element()
    }

    fn theater_transport(&self, cx: &mut Context<Self>) -> Div {
        let sbx = &self.ws.sandbox;
        let pb = &sbx.playback;
        let play = if pb.playing { IconKind::IconPause } else { IconKind::IconPlay };
        let controls = [("th-step-b", -1, IconKind::IconStepBack), ("th-play", 0, play), ("th-step-f", 1, IconKind::IconStepFwd)];
        let speeds = PlaybackSpeed::ALL.map(|s| SharedString::from(s.label()));
        let active = PlaybackSpeed::ALL.iter().position(|&s| s == pb.speed).unwrap_or(2);
        let looping = sbx.deck.loop_enabled;
        div().flex().items_center().gap(u(4.))
            .children(controls.map(|(id, delta, icon)| {
                theater_button(id, false).size(u(30.)).px_0().border_0()
                    .when(delta == 0, |d| d.size(u(38.)).rounded(u(20.)).bg(c(tok::PRIMARY)))
                    .on_click(cx.listener(move |this, _, _, cx| { this.sandbox_transport(delta); cx.notify(); }))
                    .child(icon_canvas(icon, 16., if delta == 0 { tok::PRIMARY_INK } else { tok::INK }))
            }))
            .child(self.render_seg_control("th-spd", &speeds, active, 30., |this, i, _, cx| {
                this.ws.sandbox.playback.speed = PlaybackSpeed::ALL[i];
                cx.notify();
            }, cx))
            .child(theater_button("th-loop", looping)
                .on_click(cx.listener(|this, _, _, cx| {
                    this.ws.sandbox.deck.loop_enabled = !this.ws.sandbox.deck.loop_enabled;
                    cx.notify();
                })).child(icon_canvas(IconKind::IconRepeat, 14., if looping { tok::PRIMARY } else { tok::MUTED })))
    }

    fn theater_view_controls(&self, cx: &mut Context<Self>) -> Div {
        use SandboxStageLayout::{Dual, Single};
        let sbx = &self.ws.sandbox;
        let single = sbx.deck.stage_layout == Single;
        let names = [StageText::LayoutDual, StageText::LayoutSingle].map(|k| SharedString::from(stext(k, self.lang)));
        let cameras = [SandboxText::CamBroadcast, SandboxText::CamCloseup, SandboxText::CamTopDown]
            .map(|k| SharedString::from(text(k, self.lang)));
        let cam = CameraPreset::ALL.iter().position(|&p| p == sbx.playback.camera.preset).unwrap_or(0);
        div().flex().items_center().gap(u(5.))
            .child(self.render_seg_control("th-lay", &names, usize::from(single), 30., |this, i, _, cx| {
                this.ws.sandbox.deck.stage_layout = if i == 0 { Dual } else { Single };
                cx.notify();
            }, cx))
            .when(single, |d| d.child(self.sandbox_side_toggle(30., cx)))
            .child(self.render_seg_control("th-cam", &cameras, cam, 30., |this, i, _, cx| {
                this.ws.sandbox.playback.camera.set_preset(CameraPreset::ALL[i]);
                cx.notify();
            }, cx))
            .child(theater_button("th-overlay", sbx.playback.show_overlays)
                .on_click(cx.listener(|this, _, _, cx| {
                    this.ws.sandbox.playback.show_overlays = !this.ws.sandbox.playback.show_overlays;
                    cx.notify();
                })).child(text(SandboxText::OverlaysToggle, self.lang)))
    }

    fn theater_actions(&self, cx: &Context<Self>) -> Div {
        let hud = &self.ws.sandbox.deck.theater;
        let (theme, icon) = if self.theme.is_dark() {
            (StageText::ThemeLight, IconKind::IconSun)
        } else {
            (StageText::ThemeDark, IconKind::IconMoon)
        };
        let pin = if hud.pinned { StageText::PinControls } else { StageText::AutoHideControls };
        div().flex().items_center().gap(u(5.))
            .child(theater_button("th-theme", false).child(icon_canvas(icon, 14., tok::INK))
                .child(format!("{} D", stext(theme, self.lang)))
                .on_click(cx.listener(|this, _, _, cx| this.action_toggle_theme(cx))))
            .child(theater_button("th-qbtn", hud.quick_open)
                .when(hud.quick_open, |d| d.bg(c(tok::GOLD_SOFT)).border_color(c(tok::GOLD)).text_color(c(tok::GOLD_INK)))
                .child(icon_canvas(IconKind::IconSliders, 14., tok::INK))
                .child(format!("{} Q", stext(StageText::DirectorQuickTune, self.lang)))
                .on_click(cx.listener(|this, _, _, cx| { this.toggle_theater_quick_tune(); cx.notify(); })))
            .child(theater_button("th-pin", hud.pinned)
                .child(icon_canvas(if hud.pinned { IconKind::IconLock } else { IconKind::IconEyeOff }, 14., tok::INK))
                .child(stext(pin, self.lang))
                .on_click(cx.listener(|this, _, _, cx| {
                    this.ws.sandbox.deck.theater.pinned = !this.ws.sandbox.deck.theater.pinned;
                    cx.notify();
                })))
            .child(theater_button("th-exit", false).bg(c(tok::INK)).text_color(c(tok::BG))
                .child(icon_canvas(IconKind::IconExitFullscreen, 14., tok::BG)).child(stext(StageText::ExitTheaterEsc, self.lang))
                .on_click(cx.listener(|this, _, window, cx| { this.toggle_stage_theater(window); cx.notify(); })))
    }
}
