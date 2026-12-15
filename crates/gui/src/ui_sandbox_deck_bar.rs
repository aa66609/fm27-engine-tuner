use crate::app::{EditTarget, TunerApp};
use crate::sandbox_deck_state::{SandboxDrawer, SandboxPopover};
use crate::sandbox_desk::PlaybackSpeed;
use crate::sandbox_text::{SandboxText, text};
use crate::stage25d::{IconKind, icon_canvas};
use crate::stage_text::{StageText, stext};
use crate::tokens::{FONT_MONO, c, tok, u};
use crate::ui_tip::text_tip;
use gpui::{
    AnyElement, Context, CursorStyle, Div, FontWeight, MouseButton, SharedString, Stateful, Window,
    div, prelude::*,
};

pub(crate) fn deck_icon_btn(
    id: &'static str,
    size: f32,
    bg: u32,
    border: Option<u32>,
    icon: AnyElement,
    on_click: impl Fn(&gpui::ClickEvent, &mut Window, &mut gpui::App) + 'static,
) -> Stateful<Div> {
    div().id(id).flex_none().size(u(size)).rounded(u(7.)).bg(c(bg))
        .when_some(border, |d, b| d.border_1().border_color(c(b)).hover(|s| s.border_color(c(tok::PRIMARY))))
        .flex().items_center().justify_center().cursor(CursorStyle::PointingHand)
        .on_click(on_click).child(icon)
}

fn control_pill(id: &'static str, active: bool) -> Stateful<Div> {
    div().id(id).min_w_0().h(u(29.)).px(u(7.)).rounded(u(7.)).border_1()
        .bg(c(if active { tok::PRIMARY_SOFT } else { tok::SURFACE }))
        .border_color(c(if active { tok::PRIMARY } else { tok::LINE }))
        .text_color(c(if active { tok::PRIMARY } else { tok::INK }))
        .font_weight(FontWeight::SEMIBOLD).text_size(u(11.)).whitespace_nowrap()
        .hover(|s| s.border_color(c(tok::PRIMARY))).flex().items_center().gap(u(4.))
        .cursor(CursorStyle::PointingHand)
}

impl TunerApp {
    pub(crate) fn deck_transport(&self, cx: &mut Context<Self>) -> Div {
        let sbx = &self.ws.sandbox;
        let pb = &sbx.playback;
        let play_icon = if pb.playing { IconKind::IconPause } else { IconKind::IconPlay };
        let play = deck_icon_btn("deck-play", 34., tok::PRIMARY, None,
            icon_canvas(play_icon, 16., tok::PRIMARY_INK), cx.listener(|this, _, _, cx| {
                this.sandbox_transport(0);
                cx.notify();
            })).rounded(u(999.)).hover(|s| s.bg(c(tok::PRIMARY_HOVER)));
        let step = |id, icon, delta, cx: &mut Context<Self>| {
            deck_icon_btn(id, 27., tok::SURFACE, None, icon_canvas(icon, 14., tok::INK),
                cx.listener(move |this, _, _, cx| {
                    this.sandbox_transport(delta);
                    cx.notify();
                })).hover(|s| s.bg(c(tok::RAIL)))
        };
        let looping = sbx.deck.loop_enabled;
        let repeat = deck_icon_btn("deck-loop", 27., if looping { tok::PRIMARY_SOFT } else { tok::SURFACE },
            Some(if looping { tok::PRIMARY } else { tok::LINE }),
            icon_canvas(IconKind::IconRepeat, 14., if looping { tok::PRIMARY } else { tok::MUTED }),
            cx.listener(|this, _, _, cx| {
                let deck = &mut this.ws.sandbox.deck;
                deck.loop_enabled = !deck.loop_enabled;
                cx.notify();
            })).tooltip(text_tip(stext(StageText::LoopToggle, self.lang).to_owned(), self.lang.font(), self.last_scale_out.effective_scale));
        let speed = PlaybackSpeed::ALL.iter().position(|s| *s == pb.speed).unwrap_or(2);
        let labels = PlaybackSpeed::ALL.map(|s| SharedString::from(s.label()));
        div().flex_none().flex().items_center().gap(u(3.))
            .child(step("deck-sb", IconKind::IconStepBack, -1, cx)).child(play)
            .child(step("deck-sf", IconKind::IconStepFwd, 1, cx))
            .child(self.render_seg_control("deck-spd", &labels, speed, 28., |this, i, _, cx| {
                this.ws.sandbox.playback.speed = PlaybackSpeed::ALL[i];
                cx.notify();
            }, cx).font_family(FONT_MONO))
            .child(repeat)
    }

    pub(crate) fn deck_seed_field(&self, cx: &mut Context<Self>) -> Stateful<Div> {
        let run = &self.ws.sandbox.run;
        let locked = run.seed_locked;
        let target = EditTarget::SandboxSeed;
        let editing = !locked && self.editing.as_ref().is_some_and(|ed| ed.target == target);
        let label = if editing { format!("{}|", self.active_input_text(target, &run.seed_input)) } else { run.seed_input.clone() };
        div().id("deck-seed-in").relative().flex_none().w(u(81.)).h(u(28.)).px(u(6.)).rounded(u(6.))
            .bg(c(if locked { tok::RAIL } else { tok::SURFACE_SUBTLE })).border_1()
            .border_color(c(if editing { tok::PRIMARY } else { tok::LINE_STRONG }))
            .flex().items_center().font_family(FONT_MONO).text_size(u(11.5))
            .text_color(c(if locked { tok::SUBTLE } else { tok::INK }))
            .when(!locked, |d| d.cursor(CursorStyle::IBeam)
                .on_mouse_down(MouseButton::Left, cx.listener(|this, _, window, cx| {
                    if !this.ws.sandbox.run.seed_locked { this.begin_edit(EditTarget::SandboxSeed, window, cx); }
                })))
            .when(editing, |d| d.on_mouse_down_out(cx.listener(|this, _, _, cx| this.finalize_active_sandbox_seed(cx))))
            .child(div().overflow_hidden().whitespace_nowrap().child(label))
            .children(editing.then(|| self.render_ime_layer(cx)))
    }

    fn deck_seed_actions(&self, cx: &mut Context<Self>) -> Div {
        let lang = self.lang;
        let scale = self.last_scale_out.effective_scale;
        let run = &self.ws.sandbox.run;
        let locked = run.seed_locked;
        let shuffle = deck_icon_btn("deck-shuf", 28., tok::SURFACE, Some(tok::LINE),
            icon_canvas(IconKind::IconShuffle, 14., tok::INK), cx.listener(|this, _, _, cx| this.sandbox_shuffle_seed(cx)))
            .when(locked, |d| d.opacity(0.4).cursor(CursorStyle::Arrow))
            .tooltip(text_tip(text(SandboxText::ShuffleSeed, lang).to_owned(), lang.font(), scale));
        let lock = deck_icon_btn("deck-lock", 28., if locked { tok::PRIMARY_SOFT } else { tok::SURFACE },
            Some(if locked { tok::PRIMARY } else { tok::LINE }),
            icon_canvas(IconKind::IconLock, 14., if locked { tok::PRIMARY } else { tok::MUTED }),
            cx.listener(|this, _, _, cx| {
                this.clear_sandbox_seed_editor();
                let sbx = &mut this.ws.sandbox;
                sbx.run.seed_locked = !sbx.run.seed_locked;
                if sbx.run.seed_locked { sbx.deck.overlays.reel_auto_playing = false; }
                cx.notify();
            })).tooltip(text_tip(text(SandboxText::SeedLockTip, lang).to_owned(), lang.font(), scale));
        let find_label = run.scan_progress.map_or_else(|| text(SandboxText::FindDivergent, lang).to_owned(),
            |(a, b)| format!("{a}/{b}"));
        let find = control_pill("deck-find-div", false).bg(c(tok::GOLD_SOFT)).border_color(c(tok::GOLD))
            .text_color(c(tok::GOLD_INK)).when(locked, |d| d.opacity(0.65))
            .on_click(cx.listener(|this, _, _, cx| this.sandbox_find_divergent(cx)))
            .child(icon_canvas(IconKind::IconSearch, 13., tok::GOLD_INK))
            .child(div().truncate().child(find_label));
        let open = self.ws.sandbox.deck.overlays.popover == Some(SandboxPopover::Reel);
        let reel = control_pill("deck-reel-pop", open).on_click(cx.listener(|this, _, _, cx| {
            let opening = this.ws.sandbox.deck.overlays.popover != Some(SandboxPopover::Reel);
            let generate = opening && this.ws.sandbox.run.reel.is_none();
            if generate && this.sandbox_seed_locked(cx) { return; }
            this.ws.sandbox.deck.overlays.toggle_popover(SandboxPopover::Reel);
            if generate && !this.ws.sandbox.run.duel_busy {
                this.sandbox_generate_reel(cx);
            }
            cx.notify();
        }))
        .child(icon_canvas(IconKind::IconReel, 13., if open { tok::PRIMARY } else { tok::MUTED }))
        .child(div().truncate().child(text(SandboxText::DivergentReel, lang)))
        .when_some(run.reel.as_ref(), |d, r| d.child(div().flex_none().font_family(FONT_MONO)
            .text_color(c(tok::GOLD_INK)).child(format!("{}/{}", run.reel_index + 1, r.payload.duels.len()))));
        div().min_w_0().flex().items_center().gap(u(4.))
            .child(div().flex_none().text_size(u(11.)).text_color(c(tok::SUBTLE)).child(stext(StageText::SeedLabel, lang)))
            .child(self.deck_seed_field(cx)).child(shuffle).child(lock).child(find).child(reel)
    }

    fn deck_drawer_tabs(&self, cx: &mut Context<Self>) -> Div {
        let sbx = &self.ws.sandbox;
        let stats = sbx.run.sim_result.as_ref().filter(|_| !sbx.run.sim_busy)
            .map_or_else(|| "…".to_owned(), |s| format!("{:.1}%", s.single_duel_divergence_pct));
        let hidden = format!("{}/7", self.ws.sianim_patch.resolved_hidden_clips().len());
        let tabs = [
            ("deck-dr-scn", SandboxDrawer::ScenarioRadar, IconKind::IconCompass, StageText::DrawerTabRadar, None),
            ("deck-dr-st", SandboxDrawer::Stats10k, IconKind::IconLayers, StageText::DrawerTabStats, Some(stats)),
            ("deck-dr-pt", SandboxDrawer::PatchHidden, IconKind::IconSliders, StageText::DrawerTabHidden, Some(hidden)),
        ];
        div().min_w_0().flex().items_center().gap(u(5.)).children(tabs.map(|(id, tab, icon, key, extra)| {
            let on = sbx.deck.overlays.drawer == Some(tab);
            let tint = if on { tok::PRIMARY } else { tok::MUTED };
            control_pill(id, on).on_click(cx.listener(move |this, _, _, cx| {
                this.ws.sandbox.deck.overlays.toggle_drawer(tab);
                if tab == SandboxDrawer::PatchHidden { this.refresh_sianim_disk_status(cx); }
                cx.notify();
            }))
            .child(icon_canvas(icon, 13., tint))
            .child(div().truncate().child(stext(key, self.lang)))
            .when_some(extra, |d, count| d.child(div().flex_none().font_family(FONT_MONO).text_size(u(10.5))
                .text_color(c(tint)).child(format!("· {count}"))))
            .child(div().flex_none().text_size(u(11.)).text_color(c(tint)).child(if on { "⌄" } else { "⌃" }))
        }))
    }

    pub(crate) fn render_sandbox_deck_bar(&self, cx: &mut Context<Self>) -> Div {
        div().w_full().flex().items_center().justify_between().gap(u(10.))
            .child(self.deck_transport(cx)).child(self.deck_seed_actions(cx)).child(self.deck_drawer_tabs(cx))
    }

    pub(crate) fn render_sandbox_deck_playback(&self, cx: &mut Context<Self>) -> AnyElement {
        let sbx = &self.ws.sandbox;
        let sec = sbx.playback.playhead_sec;
        let cur = (sec * 60.).round() as u32;
        let tot = (sbx.run.duel_total_sec() * 60.).round() as u32;
        let timecode = div().flex_none().flex().items_center().gap(u(5.)).font_family(FONT_MONO)
            .child(div().font_weight(FontWeight::BOLD).text_color(c(tok::INK)).text_size(u(14.)).child(format!("F{cur:03}/{tot:03}")))
            .child(div().text_size(u(11.)).text_color(c(tok::SUBTLE)).child(format!("· {sec:.2}s")));
        div().flex_none().w_full().h(u(80.)).px(u(16.)).py(u(3.)).bg(c(tok::SURFACE))
            .border_t_1().border_color(c(tok::LINE)).flex().flex_col().justify_between()
            .child(div().w_full().flex().items_center().gap(u(16.))
                .child(self.render_sandbox_scrubber_track(cx)).child(timecode))
            .child(self.render_sandbox_deck_bar(cx))
            .into_any_element()
    }
}
