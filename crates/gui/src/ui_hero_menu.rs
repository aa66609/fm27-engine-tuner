use crate::app::{EditTarget, TunerApp};
use crate::hero_roster::PresetMenu;
use crate::hero_text::preset_description;
use crate::tokens::{c, floating_shadow_scaled, tok, u};
use crate::ui_kit::ring;
use crate::ws::Workspace;
use fm27_tuner_core::{HeroPresetKind, vocab};
use gpui::{
    AnyElement, Context, Corner, CursorStyle, FontWeight, IntoElement, KeyDownEvent, MouseButton, SharedString,
    Window, anchored, deferred, div, prelude::*, px,
};

pub(crate) const PRESETS: [HeroPresetKind; 3] =
    [HeroPresetKind::Steady, HeroPresetKind::Showman, HeroPresetKind::Overload];

fn preset_tone(preset: HeroPresetKind) -> (u32, u32, u32) {
    match preset {
        HeroPresetKind::Steady => (tok::FILL, tok::MUTED, tok::LINE),
        HeroPresetKind::Showman => (tok::PRIMARY_SOFT, tok::PRIMARY, tok::PRIMARY),
        HeroPresetKind::Overload => (tok::BOOST_SOFT, tok::BOOST_INK, tok::BOOST),
    }
}

impl TunerApp {
    pub(crate) fn handle_hero_keys(&mut self, ev: &KeyDownEvent, _window: &mut Window, cx: &mut Context<Self>) -> bool {
        if self.ws.active != Workspace::Hero || self.modal.is_some() {
            return false;
        }
        let key = ev.keystroke.key.as_str();
        match (self.editing.as_ref().map(|e| e.target), key) {
            (Some(EditTarget::HeroUid | EditTarget::HeroAddNote), "enter") => self.hero_add(cx),
            (Some(EditTarget::HeroNote(uid)), "enter") => self.hero_save_note(uid, cx),
            (Some(EditTarget::HeroNote(uid)), "escape") => {
                self.editing = None;
                self.active_edit_bounds.set(None);
                self.ws.hero.roster.row_note.take_if(|(id, _)| *id == uid);
            }
            (Some(_), _) => return false,
            (None, _) => return self.hero_menu_key(key, cx),
        }
        cx.notify();
        true
    }

    fn hero_menu_key(&mut self, key: &str, cx: &mut Context<Self>) -> bool {
        let locked = self.ws.hero.input_locked();
        let roster = &mut self.ws.hero.roster;
        let Some(menu) = roster.menu.as_mut() else {
            if key != "escape" || roster.armed.is_none() {
                return false;
            }
            roster.disarm();
            cx.notify();
            return true;
        };
        match key {
            "up" if !locked => menu.move_up(),
            "down" if !locked => menu.move_down(),
            "up" | "down" => {}
            "escape" => roster.menu = None,
            "enter" => {
                if let Some(job) = self.ws.hero.choose_preset() {
                    self.run_hero_op(job, cx);
                }
            }
            _ => return false,
        }
        cx.notify();
        true
    }

    pub(crate) fn render_preset_chip(
        &self,
        uid: Option<u32>,
        preset: HeroPresetKind,
        enabled: bool,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let open = self.ws.hero.roster.menu.as_ref().is_some_and(|m| m.uid == uid);
        let (bg, fg, border) = preset_tone(preset);
        let scale = self.last_scale_out.effective_scale;
        let id = uid.map_or_else(|| "hero-pchip-add".to_owned(), |uid| format!("hero-pchip-{uid}"));
        div()
            .relative()
            .flex_none()
            .child(
                div()
                    .id(SharedString::from(id))
                    .h(u(24.))
                    .w(u(92.))
                    .pl(u(9.))
                    .pr(u(6.))
                    .rounded(u(999.))
                    .border_1()
                    .border_color(c(border))
                    .bg(c(bg))
                    .text_color(c(fg))
                    .text_size(u(11.5))
                    .font_weight(FontWeight::SEMIBOLD)
                    .whitespace_nowrap()
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap(u(4.))
                    .when(open, |d| d.shadow(ring(tok::PRIMARY, 0., 2., scale)))
                    .when(!enabled, |d| d.opacity(0.45))
                    .when(enabled, |d| {
                        d.cursor(CursorStyle::PointingHand).on_mouse_down(
                            MouseButton::Left,
                            cx.listener(move |this, _, _, cx| {
                                this.commit_active_edit_buffer();
                                if !open {
                                    this.ws.hero.roster.menu = Some(PresetMenu::open(uid, preset));
                                }
                                cx.notify();
                            }),
                        )
                    })
                    .child(vocab::hero_preset_name(preset, self.lang))
                    .child(div().text_size(u(10.)).child("▾")),
            )
            .when(open, |d| d.child(self.render_preset_menu(preset, cx)))
            .into_any_element()
    }

    fn render_preset_menu(&self, current: HeroPresetKind, cx: &mut Context<Self>) -> AnyElement {
        let highlighted = self.ws.hero.roster.menu.as_ref().map(|m| m.highlighted);
        let locked = self.ws.hero.input_locked();
        let scale = self.last_scale_out.effective_scale;
        let items = PRESETS.map(|kind| {
            let lit = highlighted == Some(kind);
            div()
                .id(SharedString::from(format!("hero-pmenu-{kind:?}")))
                .px(u(8.))
                .py(u(6.))
                .rounded(u(6.))
                .flex()
                .gap(u(6.))
                .when(locked, |d| d.opacity(0.45))
                .when(!locked, |d| d.cursor(CursorStyle::PointingHand))
                .when(lit, |d| d.bg(c(tok::PRIMARY_SOFT)).shadow(ring(tok::PRIMARY, 0., 1., scale)))
                .when(!lit && !locked, |d| d.hover(|s| s.bg(c(tok::SURFACE_SUBTLE))))
                .on_click(cx.listener(move |this, _, _, cx| {
                    let locked = this.ws.hero.input_locked();
                    if let Some(menu) = this.ws.hero.roster.menu.as_mut().filter(|_| !locked) {
                        menu.highlighted = kind;
                    }
                    if let Some(job) = this.ws.hero.choose_preset() {
                        this.run_hero_op(job, cx);
                    }
                    cx.notify();
                }))
                .child(
                    div()
                        .w(u(14.))
                        .flex_none()
                        .text_size(u(12.))
                        .text_color(c(tok::PRIMARY))
                        .child(if kind == current { "✓" } else { "" }),
                )
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .flex()
                        .flex_col()
                        .child(
                            div()
                                .text_size(u(12.))
                                .font_weight(FontWeight::SEMIBOLD)
                                .child(vocab::hero_preset_name(kind, self.lang)),
                        )
                        .child(
                            div()
                                .text_size(u(10.5))
                                .line_height(u(14.))
                                .text_color(c(tok::MUTED))
                                .child(preset_description(kind, self.lang)),
                        ),
                )
        });
        div()
            .absolute()
            .right_0()
            .top(u(28.))
            .child(deferred(
                anchored().anchor(Corner::TopRight).snap_to_window_with_margin(px(8.)).child(
                    div()
                        .id("hero-pmenu")
                        .occlude()
                        .w(u(236.))
                        .p(u(4.))
                        .rounded(u(10.))
                        .bg(c(tok::SURFACE))
                        .border_1()
                        .border_color(c(tok::LINE))
                        .shadow(floating_shadow_scaled(scale))
                        .flex()
                        .flex_col()
                        .gap(u(2.))
                        .on_mouse_down_out(cx.listener(|this, _, _, cx| {
                            this.ws.hero.roster.menu = None;
                            cx.notify();
                        }))
                        .children(items),
                ),
            ))
            .into_any_element()
    }

}
