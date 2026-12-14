use crate::anim_text::{self, AnimText};
use crate::app::TunerApp;
use crate::stage25d::{IconKind, icon_canvas};
use crate::stage_text::{StageText, stext};
use crate::tokens::{FONT_MONO, c, ca, rem_scale, tok, u};
use crate::ui_anim_dossier_island::{anim_id_badge, archived, display_clip_id};
use crate::ui_anim_studio::{anim_button, anim_glass, chevron_up};
use fm27_sandbox::sianim::{AnimClipData, AnimTier};
use fm27_sandbox::sim::PodVariant;
use gpui::{
    AnyElement, Context, CursorStyle, Div, FontWeight, MouseButton, ScrollHandle, SharedString,
    Stateful, Window, div, point, prelude::*, px,
};
use std::time::Instant;

const PICKER_ROWS: usize = 24;
const ROW_HEIGHT: f32 = 34.;

fn picker_window<'a>(keys: &'a [String], selected: Option<&'a str>) -> (Vec<&'a str>, usize) {
    let index = selected.and_then(|key| keys.iter().position(|k| k == key));
    let start = index.unwrap_or(0).saturating_sub(PICKER_ROWS / 2).min(keys.len().saturating_sub(PICKER_ROWS));
    let outside = selected.filter(|_| index.is_none());
    let rows = outside.into_iter().chain(keys[start..].iter().map(String::as_str)).take(PICKER_ROWS).collect();
    (rows, index.unwrap_or(0) - start)
}

fn wake_anim_theater(this: &mut TunerApp, cx: &mut Context<TunerApp>) {
    let now = Instant::now();
    let hud = &mut this.ws.anim.studio.theater;
    let faded = !hud.controls_active(now, this.ws.anim.play.playing);
    hud.touch(now);
    if faded { cx.notify(); }
}

fn dismiss_picker(this: &mut TunerApp, cx: &mut Context<TunerApp>) {
    if this.ws.anim.studio.theater.picker_open {
        this.ws.anim.studio.theater.picker_open = false;
        cx.notify();
    }
    wake_anim_theater(this, cx);
}

fn capsule(id: &'static str, faded: bool, window: &Window, cx: &Context<TunerApp>) -> Stateful<Div> {
    anim_glass(id, window).h(u(42.)).px(u(5.)).rounded(u(999.)).items_center().gap(u(4.))
        .opacity(if faded { 0.35 } else { 1. })
        .on_mouse_move(cx.listener(|this, _, _, cx| wake_anim_theater(this, cx)))
}

impl TunerApp {
    pub(crate) fn render_anim_theater(&mut self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let (stage, clip) = self.anim_stage_content(window, cx);
        let hud = &self.ws.anim.studio.theater;
        let is_idle_faded = !hud.controls_active(Instant::now(), self.ws.anim.play.playing);
        let top = div().absolute().top(u(18.)).left(u(18.)).right(u(18.)).flex().justify_between().items_center().gap(u(12.))
            .child(self.anim_file_pill(is_idle_faded, window, cx))
            .child(self.anim_theater_actions(is_idle_faded, window, cx));
        let bottom = self.anim_theater_bottom(clip.as_deref(), is_idle_faded, window, cx);
        let picker = hud.picker_open.then(|| self.anim_theater_picker(window, cx));
        div().id("mth-root").relative().flex_1().min_h_0().w_full().bg(c(tok::THEATER_BG)).overflow_hidden()
            .on_mouse_move(cx.listener(|this, _, _, cx| wake_anim_theater(this, cx)))
            .child(div().id("mth-backdrop").size_full().flex()
                .on_mouse_down(MouseButton::Left, cx.listener(|this, _, _, cx| dismiss_picker(this, cx)))
                .child(stage))
            .child(top).child(bottom).children(picker).into_any_element()
    }

    fn anim_file_pill(&self, faded: bool, window: &Window, cx: &mut Context<Self>) -> Stateful<Div> {
        let open = self.ws.anim.studio.theater.picker_open;
        capsule("mth-file-pill", faded, window, cx).max_w(u(470.)).min_w_0().pr(u(12.)).gap(u(8.))
            .cursor(CursorStyle::PointingHand).hover(|s| s.bg(c(tok::SURFACE)))
            .when(open, |d| d.border_color(c(tok::PRIMARY)))
            .on_click(cx.listener(|this, _, _, cx| {
                let hud = &mut this.ws.anim.studio.theater;
                hud.picker_open = !hud.picker_open;
                hud.touch(Instant::now());
                cx.notify();
            }))
            .when_some(self.ws.anim.selected_meta(), |d, meta| {
                d.child(anim_id_badge(meta))
                    .child(div().min_w_0().truncate().text_size(u(13.)).font_weight(FontWeight::BOLD).child(meta.label(self.lang).to_owned()))
                    .child(self.anim_archive_tag(archived(meta)))
            })
            .child(if open { chevron_up() } else { icon_canvas(IconKind::IconChevronDown, 14., tok::MUTED) })
    }

    fn anim_theater_actions(&self, faded: bool, window: &Window, cx: &mut Context<Self>) -> Stateful<Div> {
        let lang = self.lang;
        let play = &self.ws.anim.play;
        let dark = self.theme.is_dark();
        let theme = stext(if dark { StageText::ThemeLight } else { StageText::ThemeDark }, lang);
        let toggle = |id, icon, on| {
            anim_button(id).hover(|s| s.bg(c(tok::FILL))).text_color(c(if on { tok::PRIMARY } else { tok::MUTED }))
                .when(on, |d| d.bg(c(tok::PRIMARY_SOFT)))
                .child(icon_canvas(icon, 14., if on { tok::PRIMARY } else { tok::MUTED }))
        };
        capsule("mth-right-pill", faded, window, cx).flex_none()
            .on_mouse_down(MouseButton::Left, cx.listener(|this, _, _, cx| dismiss_picker(this, cx)))
            .child(toggle("mth-mir", IconKind::IconMirror, play.mirror)
                .child(format!("{} (M)", anim_text::text(AnimText::MirrorLbl, lang)))
                .on_click(cx.listener(|this, _, _, cx| { this.ws.anim.play.toggle_mirror(); cx.notify(); })))
            .child(toggle("mth-rt", IconKind::IconRootTrail, play.root_motion)
                .child(anim_text::text(AnimText::RootMotionLbl, lang))
                .on_click(cx.listener(|this, _, _, cx| { this.ws.anim.play.toggle_root_motion(); cx.notify(); })))
            .child(toggle("mth-th", if dark { IconKind::IconSun } else { IconKind::IconMoon }, false)
                .child(format!("{theme} (D)"))
                .on_click(cx.listener(|this, _, _, cx| this.action_toggle_theme(cx))))
            .child(div().w(u(1.)).h(u(20.)).mx(u(2.)).bg(ca(tok::GLASS_BORDER_A)))
            .child(anim_button("mth-send").bg(c(tok::PRIMARY)).text_color(c(tok::PRIMARY_INK))
                .hover(|s| s.bg(c(tok::PRIMARY_HOVER))).child(icon_canvas(IconKind::IconSliders, 14., tok::PRIMARY_INK))
                .child(stext(StageText::SendToSandboxB, lang))
                .on_click(cx.listener(|this, _, window, cx| {
                    if this.send_anim_clip_to_sandbox(PodVariant::Tuned, cx) { this.exit_anim_presentation(window); }
                })))
            .child(anim_button("mth-exit").bg(c(tok::INK)).text_color(c(tok::BG)).hover(|s| s.bg(c(tok::MUTED)))
                .child(icon_canvas(IconKind::IconExitFullscreen, 14., tok::BG)).child(stext(StageText::ExitTheaterEsc, lang))
                .on_click(cx.listener(|this, _, window, cx| { this.exit_anim_presentation(window); cx.notify(); })))
    }

    fn anim_theater_picker(&self, window: &mut Window, cx: &mut Context<Self>) -> Stateful<Div> {
        let desk = &self.ws.anim;
        let selected = desk.selected_key.as_deref();
        let (keys, index) = picker_window(&desk.filtered_keys, selected);
        let scale = rem_scale(window);
        let height = (f32::from(window.viewport_size().height) / scale - 210.).clamp(ROW_HEIGHT, 440.);
        let scroll_key = SharedString::from(format!("mth-list-{}-{index}", selected.unwrap_or_default()));
        let handle = window.use_keyed_state(scroll_key, cx, |_, _| {
            let handle = ScrollHandle::new();
            let offset = ((index as f32 + 0.5) * ROW_HEIGHT - height / 2.).max(0.);
            handle.set_offset(point(px(0.), px(-offset * scale)));
            handle
        });
        let scroll = handle.read(cx).clone();
        let header = div().flex_none().h(u(32.)).px(u(8.)).flex().items_center().justify_between().gap(u(6.))
            .text_size(u(11.5)).font_weight(FontWeight::SEMIBOLD).text_color(c(tok::MUTED))
            .child(stext(StageText::QuickSwitchHeader, self.lang))
            .child(div().text_color(c(tok::ROLL)).child(format!("● = {}", AnimTier::Hidden.label(self.lang))))
            .child(anim_button("mth-pk-x").size(u(24.)).px_0().hover(|s| s.bg(c(tok::FILL))).child("×")
                .on_click(cx.listener(|this, _, _, cx| dismiss_picker(this, cx))));
        let rows = keys.into_iter().enumerate().filter_map(|(i, key)| {
            let meta = desk.catalog()?.clip_meta(key)?;
            let hidden = archived(meta);
            let active = selected == Some(key);
            let target = key.to_owned();
            Some(div().id(("mth-pk", i)).h(u(ROW_HEIGHT)).rounded(u(9.)).px(u(8.)).flex().items_center().gap(u(8.))
                .cursor(CursorStyle::PointingHand).hover(|s| s.bg(c(tok::FILL)))
                .when(active, |d| d.bg(c(if hidden { tok::ROLL_SOFT } else { tok::PRIMARY_SOFT })).border_1()
                    .border_color(c(if hidden { tok::ROLL } else { tok::PRIMARY })))
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.ws.anim.select_clip_key(&target, true);
                    dismiss_picker(this, cx);
                }))
                .child(div().w(u(52.)).font_family(FONT_MONO).text_size(u(11.5)).font_weight(FontWeight::BOLD)
                    .text_color(c(if hidden { tok::ROLL } else { tok::MUTED })).child(display_clip_id(meta)))
                .child(div().flex_1().min_w_0().truncate().text_size(u(12.5)).font_weight(FontWeight::SEMIBOLD).child(meta.label(self.lang).to_owned()))
                .child(self.anim_archive_tag(hidden)))
        });
        anim_glass("mth-picker-pop", window).absolute().top(u(70.)).left(u(18.)).w(u(400.)).p(u(8.)).flex_col()
            .child(header).child(div().id("mth-pk-scroll").max_h(u(height)).overflow_y_scroll().track_scroll(&scroll).children(rows))
    }

    fn anim_theater_bottom(&self, clip: Option<&AnimClipData>, faded: bool, window: &Window, cx: &mut Context<Self>) -> Div {
        let center = div().absolute().left(u(18.)).right(u(18.)).flex().justify_center();
        if faded {
            let peek = anim_glass("mth-peek", window).w(u(160.)).h(u(22.)).rounded(u(8.))
                .flex().items_center().justify_center().gap(u(5.)).text_size(u(11.)).text_color(c(tok::MUTED))
                .cursor(CursorStyle::PointingHand).on_mouse_move(cx.listener(|this, _, _, cx| wake_anim_theater(this, cx)))
                .on_click(cx.listener(|this, _, _, cx| wake_anim_theater(this, cx)))
                .child(chevron_up()).child(stext(StageText::PeekControls, self.lang));
            return center.bottom_0().child(peek);
        }
        let pinned = self.ws.anim.studio.theater.pinned;
        let pin = anim_button("mth-pin").rounded(u(8.)).hover(|s| s.bg(c(tok::FILL))).border_1().border_color(c(tok::LINE_STRONG))
            .when(pinned, |d| d.border_color(c(tok::PRIMARY)).bg(c(tok::PRIMARY_SOFT)).text_color(c(tok::PRIMARY)))
            .on_click(cx.listener(|this, _, _, cx| {
                let hud = &mut this.ws.anim.studio.theater;
                hud.pinned = !hud.pinned;
                hud.touch(Instant::now());
                cx.notify();
            }))
            .child(icon_canvas(if pinned { IconKind::IconPin } else { IconKind::IconEyeOff }, 14., tok::MUTED))
            .child(stext(if pinned { StageText::PinControls } else { StageText::AutoHideControls }, self.lang));
        let bar = anim_glass("mth-bottom-bar", window).w_full().max_w(u(1040.)).h(u(64.)).rounded(u(18.))
            .px(u(12.)).items_center().gap(u(8.))
            .on_mouse_down(MouseButton::Left, cx.listener(|this, _, _, cx| dismiss_picker(this, cx)))
            .on_mouse_move(cx.listener(|this, _, _, cx| wake_anim_theater(this, cx)))
            .child(self.anim_transport(clip, true, cx).flex_1()).child(pin);
        center.bottom(u(20.)).child(bar)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn quick_switch_centers_selection_and_keeps_filtered_out_clip_visible() {
        let keys: Vec<_> = (0..100).map(|i| format!("pack:{i}")).collect();
        for (key, index) in [("pack:1", 1), ("pack:62", 12), ("pack:99", 23), ("pack:5098", 0)] {
            let (rows, position) = picker_window(&keys, Some(key));
            assert_eq!((rows.len(), position, rows[position]), (24, index, key));
        }
        assert_eq!(picker_window(&[], Some("pack:5098")).0, ["pack:5098"]);
    }
}
