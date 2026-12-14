//! Unified 44px free-stage top mode bar shared pixel-identically between
//! Sandbox Broadcast Control Deck and Move Library Floating Studio.

use crate::app::TunerApp;
use crate::sandbox_deck_state::{SandboxPopover, set_deck_theater_mode};
use crate::sandbox_text::{SandboxText, fill};
use crate::stage25d::{IconKind, icon_canvas};
use crate::stage_text::{StageText, stext};
use crate::tokens::{FONT_MONO, c, tok, u};
use crate::ui_anim_rail::clear_anim_search_editor;
use crate::ui_top_nav::format_thousands;
use crate::ws::{Workspace, Workspaces};
use gpui::{AnyElement, Context, CursorStyle, Div, FontWeight, IntoElement, KeyDownEvent, SharedString, Window, div, prelude::*};
use std::time::Instant;

fn toggle_lightweight_fullscreen(ws: &mut Workspaces, native_fullscreen: bool) -> Option<bool> {
    let now = Instant::now();
    let active = match ws.active {
        Workspace::Sandbox => {
            let deck = &mut ws.sandbox.deck;
            if deck.theater.mode { set_deck_theater_mode(deck, false, now); }
            &mut deck.theater.deck_fullscreen
        }
        Workspace::AnimLib => {
            let studio = &mut ws.anim.studio;
            studio.warn_vanilla_hidden = None;
            studio.theater.set_mode(false, now);
            &mut studio.theater.studio_fullscreen
        }
        _ => return None,
    };
    *active = !native_fullscreen && !*active;
    Some(*active)
}

fn shortcut_chip(key: &'static str) -> Div {
    div().flex_none().px(u(4.)).rounded(u(4.)).border_1().border_color(c(tok::LINE_STRONG))
        .bg(c(tok::SURFACE)).font_family(FONT_MONO).text_size(u(10.)).text_color(c(tok::MUTED)).child(key)
}

fn top_action_btn(id: &'static str, icon: IconKind, label: impl Into<SharedString>, active: bool) -> gpui::Stateful<Div> {
    div()
        .id(id).flex_none().h(u(28.)).px(u(7.)).rounded(u(6.)).border_1()
        .flex().items_center().gap(u(5.)).text_size(u(11.5)).font_weight(FontWeight::MEDIUM)
        .whitespace_nowrap().cursor(CursorStyle::PointingHand)
        .when(active, |d| d.bg(c(tok::PRIMARY_SOFT)).border_color(c(tok::PRIMARY)).text_color(c(tok::PRIMARY)).font_weight(FontWeight::SEMIBOLD))
        .when(!active, |d| d.bg(c(tok::SURFACE_SUBTLE)).border_color(c(tok::LINE)).text_color(c(tok::INK)).hover(|s| s.border_color(c(tok::PRIMARY)).text_color(c(tok::PRIMARY))))
        .child(icon_canvas(icon, 12.5, if active { tok::PRIMARY } else { tok::MUTED }))
        .child(label.into())
}

fn stage_mode_tab(
    id: &'static str,
    icon: IconKind,
    label: impl Into<SharedString>,
    active: bool,
    target: Workspace,
    cx: &mut Context<TunerApp>,
) -> gpui::Stateful<Div> {
    div()
        .id(id).h_full().px(u(12.)).rounded(u(6.)).flex().items_center().gap(u(5.))
        .text_size(u(12.)).whitespace_nowrap().cursor(CursorStyle::PointingHand)
        .when(active, |d| d.bg(c(tok::SURFACE)).border_1().border_color(c(tok::LINE)).text_color(c(tok::PRIMARY)).font_weight(FontWeight::BOLD))
        .when(!active, |d| d.text_color(c(tok::MUTED)).font_weight(FontWeight::MEDIUM).hover(|s| s.text_color(c(tok::INK))))
        .on_click(cx.listener(move |this, _, window, cx| {
            this.switch_workspace_from_shortcut(target, window);
            cx.notify();
        }))
        .child(icon_canvas(icon, 12., if active { tok::PRIMARY } else { tok::MUTED }))
        .child(label.into())
}

impl TunerApp {
    fn render_free_stage_left(&self, cx: &mut Context<Self>) -> Div {
        let lang = self.lang;
        div()
            .flex_1().min_w_0().flex().items_center().gap(u(8.))
            .child(
                div()
                    .id("fs-back-workbench").flex_none().h(u(28.)).px(u(9.)).rounded(u(6.))
                    .bg(c(tok::SURFACE_SUBTLE)).border_1().border_color(c(tok::LINE))
                    .hover(|s| s.border_color(c(tok::PRIMARY)).text_color(c(tok::PRIMARY)))
                    .flex().items_center().gap(u(4.)).text_size(u(11.5)).font_weight(FontWeight::MEDIUM)
                    .text_color(c(tok::INK)).whitespace_nowrap().cursor(CursorStyle::PointingHand)
                    .on_click(cx.listener(|this, _, window, cx| {
                        this.switch_workspace_from_shortcut(this.last_workbench_ws, window);
                        cx.notify();
                    }))
                    .child(icon_canvas(IconKind::IconChevronLeft, 15., tok::INK))
                    .child(stext(StageText::BackToWorkbench, lang)),
            )
            .child(div().flex_none().w(u(1.)).h(u(18.)).bg(c(tok::LINE)))
            .child(
                div().flex_none().w(u(22.)).h(u(22.)).rounded(u(6.)).bg(c(tok::PRIMARY))
                    .flex().items_center().justify_center().font_family(FONT_MONO)
                    .text_size(u(10.5)).font_weight(FontWeight::BOLD).text_color(c(tok::PRIMARY_INK)).child("27"),
            )
            .child(
                div().text_size(u(12.5)).font_weight(FontWeight::BOLD).text_color(c(tok::INK))
                    .whitespace_nowrap().child(stext(StageText::FreeStageTitle, lang)),
            )
    }

    fn render_free_stage_center(&self, in_sandbox: bool, cx: &mut Context<Self>) -> Div {
        let lang = self.lang;
        let clip_total = self.ws.anim.total_clip_count();
        let count = (clip_total > 0).then(|| div().px(u(5.)).rounded(u(999.)).bg(c(tok::FILL))
            .font_family(FONT_MONO).font_weight(FontWeight::MEDIUM).text_size(u(10.5))
            .text_color(c(tok::MUTED)).child(format_thousands(clip_total)));
        div()
            .flex_none().h(u(30.)).p(u(2.)).rounded(u(8.)).bg(c(tok::RAIL))
            .border_1().border_color(c(tok::LINE)).flex().items_center().gap(u(2.))
            .child(stage_mode_tab("fs-tab-sandbox", IconKind::IconSliders, stext(StageText::TabSandbox, lang), in_sandbox, Workspace::Sandbox, cx))
            .child(stage_mode_tab("fs-tab-movelib", IconKind::IconFilm, stext(StageText::TabMoveLib, lang), !in_sandbox, Workspace::AnimLib, cx).children(count))
    }

    /// Handles shared top-bar shortcuts; Theater and workspace-specific keys stay with their views.
    pub(crate) fn handle_free_stage_key(&mut self, ev: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) -> bool {
        if !matches!(self.ws.active, Workspace::Sandbox | Workspace::AnimLib) { return false; }
        let mods = ev.keystroke.modifiers;
        let key = ev.keystroke.key.as_str();
        if !mods.control && !mods.platform && !mods.alt {
            let collapse = self.ws.active == Workspace::AnimLib && !self.ws.anim.studio.theater.mode && key.eq_ignore_ascii_case("h");
            if collapse || key.eq_ignore_ascii_case("f") {
                if ev.is_held { return true; }
                if collapse { self.ws.anim.studio.toggle_collapse_both(); }
                else { self.toggle_stage_fullscreen(window); }
                cx.notify();
                return true;
            }
        }
        match self.ws.active {
            Workspace::Sandbox => self.handle_sandbox_keys(ev, window, cx),
            Workspace::AnimLib => self.handle_anim_keys(ev, window, cx),
            _ => false,
        }
    }

    pub(crate) fn toggle_stage_fullscreen(&mut self, window: &mut Window) {
        self.clear_sandbox_seed_editor();
        clear_anim_search_editor(&mut self.editing, &self.active_edit_bounds);
        let fullscreen = window.is_fullscreen();
        if toggle_lightweight_fullscreen(&mut self.ws, fullscreen) == Some(!fullscreen) {
            window.toggle_fullscreen();
        }
    }

    pub(crate) fn toggle_stage_theater(&mut self, window: &mut Window) {
        self.clear_sandbox_seed_editor();
        clear_anim_search_editor(&mut self.editing, &self.active_edit_bounds);
        let now = Instant::now();
        let entering = match self.ws.active {
            Workspace::Sandbox => {
                let deck = &mut self.ws.sandbox.deck;
                let next = !deck.theater.mode;
                set_deck_theater_mode(deck, next, now);
                next
            }
            Workspace::AnimLib => {
                self.ws.anim.studio.warn_vanilla_hidden = None;
                let hud = &mut self.ws.anim.studio.theater;
                hud.set_mode(!hud.mode, now);
                hud.mode
            }
            _ => return,
        };
        if !entering && window.is_fullscreen() { window.toggle_fullscreen(); }
    }

    fn render_free_stage_right(&self, in_sandbox: bool, window: &Window, cx: &mut Context<Self>) -> Div {
        let lang = self.lang;
        let (is_dark, is_fs) = (self.theme.is_dark(), window.is_fullscreen());
        let theater = if in_sandbox { self.ws.sandbox.deck.theater.mode } else { self.ws.anim.studio.theater.mode };
        let ctx_btn: AnyElement = if in_sandbox {
            let ov_n = self.ws.sandbox.what_if_override_count();
            let active = self.ws.sandbox.deck.overlays.popover == Some(SandboxPopover::SyncWhatIf);
            let lbl = if ov_n > 0 {
                fill(SandboxText::WhatIfActiveTitle, lang, &[("n", &ov_n.to_string())])
            } else {
                self.t("即時同步", "实时同步", "Live sync", "실시간 동기화", "ライブ同期").to_owned()
            };
            div()
                .id("fs-sync-pill").flex_none().h(u(28.)).px(u(9.)).rounded(u(999.)).border_1()
                .bg(c(if ov_n > 0 { tok::BOOST_SOFT } else { tok::PRIMARY_SOFT }))
                .border_color(c(if ov_n > 0 { tok::BOOST } else if active { tok::PRIMARY } else { tok::LINE }))
                .flex().items_center().gap(u(5.)).text_size(u(11.)).font_weight(FontWeight::SEMIBOLD)
                .text_color(c(if ov_n > 0 { tok::BOOST_INK } else { tok::PRIMARY }))
                .whitespace_nowrap().cursor(CursorStyle::PointingHand)
                .on_click(cx.listener(|this, _, _, cx| { this.ws.sandbox.deck.overlays.toggle_popover(SandboxPopover::SyncWhatIf); cx.notify(); }))
                .child(div().w(u(6.)).h(u(6.)).rounded(u(999.)).bg(c(if ov_n > 0 { tok::BOOST } else { tok::PRIMARY })))
                .child(lbl)
                .into_any_element()
        } else {
            let studio = &self.ws.anim.studio;
            let collapsed = studio.finder_collapsed && studio.dossier_collapsed;
            top_action_btn(
                "fs-hide-islands",
                if collapsed { IconKind::IconEye } else { IconKind::IconEyeOff },
                stext(if collapsed { StageText::ExpandIslands } else { StageText::CollapseIslands }, lang),
                collapsed,
            )
            .child(shortcut_chip("H"))
            .on_click(cx.listener(|this, _, _, cx| {
                this.ws.anim.studio.toggle_collapse_both();
                if this.ws.anim.studio.finder_collapsed {
                    clear_anim_search_editor(&mut this.editing, &this.active_edit_bounds);
                }
                cx.notify();
            }))
            .into_any_element()
        };

        div()
            .flex_1().min_w_0().flex().items_center().justify_end().gap(u(6.))
            .child(ctx_btn)
            .child(
                top_action_btn("fs-theme-btn", if is_dark { IconKind::IconSun } else { IconKind::IconMoon }, stext(if is_dark { StageText::ThemeLight } else { StageText::ThemeDark }, lang), false)
                    .on_click(cx.listener(|this, _, _, cx| this.action_toggle_theme(cx))),
            )
            .child(
                top_action_btn("fs-theater-btn", IconKind::IconTheater, stext(if theater { StageText::ExitTheaterBtn } else { StageText::TheaterBtn }, lang), theater)
                    .child(shortcut_chip("T"))
                    .on_click(cx.listener(|this, _, window, cx| {
                        this.toggle_stage_theater(window);
                        cx.notify();
                    })),
            )
            .child(
                top_action_btn("fs-fullscreen-btn", if is_fs { IconKind::IconExitFullscreen } else { IconKind::IconFullscreen }, stext(if is_fs { StageText::ExitFullscreenBtn } else { StageText::FullscreenBtn }, lang), is_fs)
                    .child(shortcut_chip("F"))
                    .on_click(cx.listener(|this, _, window, cx| {
                        this.toggle_stage_fullscreen(window);
                        cx.notify();
                    })),
            )
    }

    /// Renders the unified 44px free-stage top bar for Sandbox (`Ctrl+4`) and Move Library (`Ctrl+5`).
    pub(crate) fn render_free_stage_top_bar(&self, window: &Window, cx: &mut Context<Self>) -> AnyElement {
        let in_sandbox = self.ws.active == Workspace::Sandbox;
        div()
            .flex_none().h(u(44.)).w_full().px(u(12.)).bg(c(tok::SURFACE))
            .border_b_1().border_color(c(tok::LINE)).flex().items_center().gap(u(8.))
            .child(self.render_free_stage_left(cx))
            .child(self.render_free_stage_center(in_sandbox, cx))
            .child(self.render_free_stage_right(in_sandbox, window, cx))
            .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fullscreen_round_trip_leaves_theater_in_both_workspaces() {
        for active in [Workspace::Sandbox, Workspace::AnimLib] {
            let mut ws = Workspaces { active, ..Default::default() };
            let now = Instant::now();
            if active == Workspace::Sandbox {
                set_deck_theater_mode(&mut ws.sandbox.deck, true, now);
                ws.sandbox.deck.theater.quick_open = true;
            } else {
                ws.anim.studio.theater.set_mode(true, now);
                ws.anim.studio.theater.picker_open = true;
            }
            assert_eq!(toggle_lightweight_fullscreen(&mut ws, false), Some(true));
            let deck = &ws.sandbox.deck.theater;
            let studio = &ws.anim.studio.theater;
            assert!(!deck.mode && !studio.mode && !deck.quick_open && !studio.picker_open);
            assert_eq!(deck.deck_fullscreen, active == Workspace::Sandbox);
            assert_eq!(studio.studio_fullscreen, active == Workspace::AnimLib);
            assert_eq!(toggle_lightweight_fullscreen(&mut ws, true), Some(false));
            assert!(!ws.sandbox.deck.theater.deck_fullscreen && !ws.anim.studio.theater.studio_fullscreen);
            assert_eq!(toggle_lightweight_fullscreen(&mut ws, false), Some(true));
            assert_eq!(toggle_lightweight_fullscreen(&mut ws, false), Some(false));
        }
    }
}
