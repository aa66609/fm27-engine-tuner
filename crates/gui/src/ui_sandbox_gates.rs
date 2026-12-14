use crate::app::TunerApp;
use crate::sandbox_desk::{SandboxPlaybackState, SandboxRunState};
use crate::sandbox_text::short_side_labels;
use crate::stage_text::{StageText, stext};
use crate::tokens::{FONT_MONO, c, ca, floating_shadow_scaled, tok, u};
use crate::ui_sandbox_dossier::duel_primary_contact_sec;
use crate::ui_tip::text_tip;
use fm27_sandbox::sim::{DuelGate, GateStatus};
use gpui::{
    AnyElement, Context, CursorStyle, Div, FontWeight, MouseButton, MouseDownEvent, MouseMoveEvent,
    PathBuilder, SharedString, canvas, div, point, prelude::*, relative,
};

fn frame_at(sec: f64) -> i32 { (sec * 60.).round() as i32 }

impl SandboxPlaybackState {
    /// Sample all five timestamps with the same seek logic used by the dossier.
    pub(crate) fn gate_time_sec(run: &SandboxRunState) -> [f64; 5] {
        let contact = duel_primary_contact_sec(run);
        let total = run.duel_total_sec();
        let mut probe = Self::default();
        [1, 2, 3, 4, 5].map(|index| {
            probe.jump_to_gate_frame(index, contact, total);
            probe.playhead_sec
        })
    }

    fn seek_to_gate(&mut self, index: u8, run: &SandboxRunState) {
        let overlays = self.show_overlays;
        self.scrubbing = false;
        self.jump_to_gate_frame(index, duel_primary_contact_sec(run), run.duel_total_sec());
        self.show_overlays = overlays;
    }
}

fn gate_tick(gate: &DuelGate, fraction: f32, passed: bool) -> Div {
    let first = gate.status == GateStatus::FirstDivergence;
    let ink = match gate.status {
        GateStatus::FirstDivergence | GateStatus::Downstream => tok::GOLD,
        GateStatus::Match if passed => tok::PRIMARY,
        GateStatus::Match => tok::LINE_STRONG,
    };
    let diamond = canvas(|bounds, _, _| bounds, move |_, bounds, window, _| {
        for (scale, color) in [(1.0_f32, ink), (0.57, if first { ink } else { tok::SURFACE })] {
            let center = bounds.center();
            let radius = bounds.size.width * (0.5 * scale);
            let mut path = PathBuilder::fill();
            path.add_polygon(&[
                point(center.x, center.y - radius), point(center.x + radius, center.y),
                point(center.x, center.y + radius), point(center.x - radius, center.y),
            ], true);
            if let Ok(shape) = path.build() { window.paint_path(shape, c(color)); }
        }
    }).size(u(12.));
    div().absolute().left(relative(fraction)).ml(u(-10.)).top(u(15.)).w(u(20.))
        .flex().flex_col().items_center().child(diamond)
        .child(div().font_family(FONT_MONO).font_weight(FontWeight::BOLD).text_size(u(9.5)).line_height(u(11.))
            .text_color(c(if first { tok::GOLD_INK } else { tok::MUTED })).child(format!("G{}", gate.gate_index)))
}

impl TunerApp {
    fn gate_card(&self, g: &DuelGate, frame: i32, current: bool, cx: &mut Context<Self>) -> AnyElement {
        let idx = g.gate_index;
        let passed = frame_at(self.ws.sandbox.playback.playhead_sec) >= frame;
        let first = g.status == GateStatus::FirstDivergence;
        let split = g.status != GateStatus::Match;
        let (bg, fg) = if first { (tok::GOLD, tok::KIT_OUTLINE) }
            else if passed { (tok::PRIMARY, tok::PRIMARY_INK) } else { (tok::FILL, tok::MUTED) };
        let border = if current { tok::INK } else if split { tok::GOLD } else if passed { tok::LINE_STRONG } else { tok::LINE };
        let tag = if first { StageText::FirstDivFlag } else { StageText::ChainTag };
        let head = div().w_full().flex().items_center().gap(u(4.)).whitespace_nowrap()
            .when(first, |d| d.rounded(u(4.)).bg(c(tok::GOLD_SOFT)))
            .font_weight(FontWeight::BOLD).text_size(u(11.5)).line_height(u(16.)).text_color(c(tok::INK))
            .child(div().flex_none().px(u(4.)).rounded(u(4.)).bg(c(bg)).text_color(c(fg))
                .font_family(FONT_MONO).text_size(u(10.)).child(format!("G{idx}")))
            .child(div().flex_1().min_w_0().truncate().child(g.title.clone()))
            .when(split, |d| d.child(div().flex_none().rounded(u(4.)).px(u(4.)).border_1().border_color(c(tok::GOLD))
                .when(first, |d| d.bg(c(tok::GOLD))).text_size(u(9.5)).line_height(u(14.))
                .text_color(c(if first { tok::KIT_OUTLINE } else { tok::GOLD_INK })).child(stext(tag, self.lang))))
            .child(div().flex_none().font_family(FONT_MONO).text_size(u(10.)).text_color(c(tok::MUTED)).child(format!("F{frame}")));
        let outcome = |side: &str, value: &str, color| div().w_full().truncate().text_size(u(10.5))
            .line_height(u(14.)).text_color(c(color)).child(format!("{side}: {value}"));
        let [vanilla, tuned] = short_side_labels(self.lang);
        let tip = format!("G{idx} {} · F{frame}\n{vanilla}: {}\n{tuned}: {}", g.title, g.vanilla_value, g.tuned_value);
        div().id(SharedString::from(format!("deck-g-{idx}"))).flex_1().min_w_0().h_full().px(u(7.))
            .flex().flex_col().justify_center().gap(u(2.)).rounded(u(7.)).border_1().border_color(c(border))
            .bg(c(tok::SURFACE))
            .when(current, |d| d.border_2().when(!split, |d| d.bg(c(tok::PRIMARY_SOFT))))
            .hover(|s| s.border_color(c(tok::PRIMARY))).cursor(CursorStyle::PointingHand)
            .tooltip(text_tip(tip, self.lang.font(), self.last_scale_out.effective_scale))
            .on_click(cx.listener(move |this, _, _, cx| {
                this.seek_sandbox_gate(idx, cx);
            }))
            .child(head)
            .child(div().w_full().flex().flex_col()
                .child(outcome(vanilla, &g.vanilla_value, tok::NERF_INK))
                .child(outcome(tuned, &g.tuned_value, if split { tok::GOLD_INK } else { tok::PRIMARY })
                    .when(split, |d| d.font_weight(FontWeight::BOLD))))
            .into_any_element()
    }

    pub(crate) fn render_sandbox_5gate_bar(&self, cx: &mut Context<Self>) -> Option<Div> {
        let sbx = &self.ws.sandbox;
        if sbx.deck.overlays.drawer.is_some() { return None; }
        let duel = sbx.run.duel.as_ref()?;
        let frames = SandboxPlaybackState::gate_time_sec(&sbx.run).map(frame_at);
        let cur = frame_at(sbx.playback.playhead_sec);
        let active = frames.iter().rposition(|&f| f <= cur);
        let heading = div().flex_none().px(u(8.)).max_w(u(129.)).flex().flex_col().justify_center().gap(u(3.))
            .child(div().text_size(u(12.)).font_weight(FontWeight::BOLD).text_color(c(tok::INK))
                .child(stext(StageText::GateBarTitle, self.lang)))
            .child(div().text_size(u(10.)).line_height(u(12.)).text_color(c(tok::MUTED))
                .child(stext(StageText::GateBarHint, self.lang)));
        let panel = div().occlude().w_full().max_w(u(1190.)).h(u(72.)).p(u(4.)).rounded(u(12.))
            .bg(ca(tok::GLASS_BG_A)).border_1().border_color(ca(tok::GLASS_BORDER_A))
            .shadow(floating_shadow_scaled(self.last_scale_out.effective_scale)).flex().gap(u(3.))
            .child(heading).children(duel.gate_chain.gates.iter().enumerate().map(|(i, g)| {
                self.gate_card(g, frames[i], active == Some(i), cx)
            }));
        Some(div().absolute().left(u(20.)).right(u(20.)).bottom(u(16.)).flex().justify_center().child(panel))
    }

    fn seek_sandbox_gate(&mut self, index: u8, cx: &mut Context<Self>) {
        let sbx = &mut self.ws.sandbox;
        sbx.deck.overlays.reel_auto_playing = false;
        sbx.playback.seek_to_gate(index, &sbx.run);
        cx.notify();
    }

    fn scrubber_flag(&self, first: Option<u8>, times: &[f64; 5], cx: &mut Context<Self>) -> AnyElement {
        let idx = first.unwrap_or(4);
        let sec = times[usize::from(idx - 1)];
        let fraction = (sec / self.ws.sandbox.run.duel_total_sec()) as f32;
        let frame = frame_at(sec);
        let (label, bg, ink) = match first {
            Some(n) => (format!("★ F{frame} {} · G{n}", stext(StageText::FirstDivFlag, self.lang)), tok::GOLD, tok::KIT_OUTLINE),
            None => {
                let matched = self.t("接觸 · 同軌", "接触 · 同轨", "Contact · matched", "접촉 · 일치", "接触 · 一致");
                (format!("F{frame} {matched}"), tok::PRIMARY_SOFT, tok::PRIMARY)
            }
        };
        let flag = div().id("deck-scrub-flag").h(u(15.)).rounded(u(4.)).px(u(7.)).bg(c(bg)).text_color(c(ink))
            .cursor(CursorStyle::PointingHand).text_size(u(10.)).line_height(u(15.)).font_weight(FontWeight::BOLD)
            .whitespace_nowrap().child(label).on_mouse_down(MouseButton::Left, cx.listener(move |this, _, _, cx| {
                cx.stop_propagation();
                this.seek_sandbox_gate(idx, cx);
            }));
        div().absolute().top_0().left(relative(fraction)).h(u(15.)).w(u(152.)).flex()
            .map(|d| if fraction < 0.12 { d.justify_start() } else if fraction > 0.88 {
                d.ml(u(-152.)).justify_end()
            } else { d.ml(u(-76.)).justify_center() })
            .child(flag).into_any_element()
    }

    fn scrub_to_pointer(&mut self, x: f32) {
        let sbx = &mut self.ws.sandbox;
        let pb = &mut sbx.playback;
        let Some(bounds) = pb.scrubber_bounds.get() else { return; };
        let width = f32::from(bounds.size.width).max(1.);
        let fraction = ((x - f32::from(bounds.origin.x)) / width).clamp(0., 1.);
        sbx.deck.overlays.reel_auto_playing = false;
        pb.playing = false;
        pb.last_frame_at = None;
        pb.flash_gate = None;
        pb.playhead_sec = f64::from(fraction) * sbx.run.duel_total_sec();
    }

    pub(crate) fn render_sandbox_scrubber_track(&self, cx: &mut Context<Self>) -> AnyElement {
        let sbx = &self.ws.sandbox;
        let pb = &sbx.playback;
        let total = sbx.run.duel_total_sec();
        let pct = (pb.playhead_sec / total).clamp(0., 1.) as f32;
        let cell = pb.scrubber_bounds.clone();
        let rail = div().absolute().left_0().right_0().top(u(18.5)).h(u(5.)).rounded(u(999.)).bg(c(tok::TRACK))
            .child(div().h_full().w(relative(pct)).rounded(u(999.)).bg(c(tok::PRIMARY)));
        let mut track = div().id("deck-scrub").relative().flex_1().min_w_0().h(u(38.)).cursor(CursorStyle::PointingHand)
            .on_mouse_down(MouseButton::Left, cx.listener(|this, ev: &MouseDownEvent, _, cx| {
                this.ws.sandbox.playback.scrubbing = true;
                this.scrub_to_pointer(ev.position.x.into());
                cx.notify();
            }))
            .on_mouse_move(cx.listener(|this, ev: &MouseMoveEvent, _, cx| {
                if !this.ws.sandbox.playback.scrubbing { return; }
                if ev.pressed_button == Some(MouseButton::Left) {
                    this.scrub_to_pointer(ev.position.x.into());
                } else {
                    this.ws.sandbox.playback.scrubbing = false;
                }
                cx.notify();
            }))
            .on_mouse_up(MouseButton::Left, cx.listener(|this, _, _, _| this.ws.sandbox.playback.scrubbing = false))
            .on_mouse_up_out(MouseButton::Left, cx.listener(|this, _, _, _| this.ws.sandbox.playback.scrubbing = false))
            .child(rail)
            .child(div().absolute().inset_0().child(canvas(move |bounds, _, _| cell.set(Some(bounds)), |_, _, _, _| {}).size_full()))
            .child(div().absolute().left(relative(pct)).top(u(14.)).ml(u(-7.)).size(u(14.)).rounded(u(999.))
                .bg(c(tok::SURFACE)).border_2().border_color(c(tok::PRIMARY)));
        if let Some(duel) = sbx.run.duel.as_ref().filter(|_| !sbx.run.duel_busy) {
            let times = SandboxPlaybackState::gate_time_sec(&sbx.run);
            track = track.children(duel.gate_chain.gates.iter().zip(times).map(|(g, t)| {
                gate_tick(g, (t / total) as f32, frame_at(pb.playhead_sec) >= frame_at(t))
            })).child(self.scrubber_flag(duel.gate_chain.first_divergent_gate, &times, cx));
        }
        track.into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn all_gate_seeks_land_on_their_ticks_without_enabling_overlays() {
        let run = SandboxRunState::default();
        let mut pb = SandboxPlaybackState { show_overlays: false, ..Default::default() };
        for (idx, time) in (1..=5).zip(SandboxPlaybackState::gate_time_sec(&run)) {
            pb.restart();
            pb.seek_to_gate(idx, &run);
            assert_eq!(pb.playhead_sec, time);
            assert!(!pb.playing && !pb.show_overlays && pb.last_frame_at.is_none());
        }
    }
}
