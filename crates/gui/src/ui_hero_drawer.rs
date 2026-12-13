use crate::app::{OpenModal, TunerApp};
use crate::hero_text::{HeroText, fill, text};
use crate::hero_tune::{TuneField, TuneSource, TuneView};
use crate::tokens::{FONT_MONO, c, tok, u};
use crate::ui_kit::{field_err, note};
use crate::ui_ws_switch::dossier_frame;
use fm27_tuner_core::vocab;
use fm27_tuner_core::{MAX_SAFE_HERO_DRIB_FLOOR, MAX_SAFE_HERO_FLAIR_ROLLED, MAX_SAFE_HERO_FT_FLOOR, MAX_SAFE_HERO_RAW_FLAIR};
use gpui::{AnyElement, Context, CursorStyle, Div, FontWeight, IntoElement, SharedString, Stateful, div, prelude::*};

const RARE_RANGE: (i32, i32) = (33, 100);

pub(crate) fn bounds(field: TuneField) -> Option<(i32, i32)> {
    match field {
        TuneField::RawFlair => Some((0, i32::from(MAX_SAFE_HERO_RAW_FLAIR))),
        TuneField::Flair => Some((0, MAX_SAFE_HERO_FLAIR_ROLLED)),
        TuneField::Drib => Some((0, MAX_SAFE_HERO_DRIB_FLOOR)),
        TuneField::Ft => Some((0, MAX_SAFE_HERO_FT_FLOOR)),
        TuneField::Rare => Some(RARE_RANGE),
        _ => None,
    }
}

fn hint_key(field: TuneField) -> HeroText {
    match field {
        TuneField::Archetype => HeroText::StyleHint,
        TuneField::Carry => HeroText::CarryHint,
        TuneField::AllowGk => HeroText::ApplyKeeperHint,
        TuneField::RawFlair => HeroText::BaseFlairFloorHint,
        TuneField::Flair => HeroText::FlairBandHint,
        TuneField::Drib => HeroText::DribFloorHint,
        TuneField::Ft => HeroText::TouchFloorHint,
        TuneField::Salt => HeroText::RareBoostHint,
        TuneField::Rare => HeroText::RareRateHint,
        TuneField::Zone => HeroText::ClutchBoostHint,
        TuneField::Ppm => HeroText::PlayerTraitsHint,
    }
}

fn clickable(d: Stateful<Div>, enabled: bool) -> Stateful<Div> {
    d.when(!enabled, |d| d.opacity(0.45)).when(enabled, |d| d.cursor(CursorStyle::PointingHand))
}

pub(crate) fn seg_btn(id: SharedString, label: &str, on: bool, enabled: bool) -> Stateful<Div> {
    div()
        .id(id)
        .h(u(22.))
        .px(u(8.))
        .rounded(u(6.))
        .flex()
        .items_center()
        .text_size(u(11.))
        .whitespace_nowrap()
        .when(on, |d| d.bg(c(tok::SURFACE)).text_color(c(tok::PRIMARY)).font_weight(FontWeight::SEMIBOLD))
        .when(!on, |d| d.text_color(c(tok::MUTED)))
        .when(!enabled, |d| d.opacity(0.45))
        .when(enabled && !on, |d| d.cursor(CursorStyle::PointingHand).hover(|s| s.text_color(c(tok::INK))))
        .child(label.to_owned())
}

pub(crate) fn seg_rail() -> Div {
    div().flex_none().p(u(2.)).rounded(u(8.)).bg(c(tok::FILL)).flex().gap(u(2.))
}

pub(crate) fn switch(id: SharedString, on: bool, enabled: bool) -> Stateful<Div> {
    clickable(
        div()
            .id(id)
            .flex_none()
            .w(u(34.))
            .h(u(18.))
            .rounded(u(999.))
            .p(u(2.))
            .flex()
            .items_center()
            .bg(c(if on { tok::PRIMARY } else { tok::TRACK }))
            .map(|d| if on { d.justify_end() } else { d.justify_start() })
            .child(div().size(u(14.)).rounded(u(999.)).bg(c(tok::SURFACE))),
        enabled,
    )
}

pub(crate) fn pill(id: SharedString, label: &str, tone: Option<(u32, u32, u32)>, enabled: bool) -> Stateful<Div> {
    let (bg, line, ink) = tone.unwrap_or((tok::SURFACE, tok::LINE, tok::SUBTLE));
    clickable(
        div()
            .id(id)
            .min_h(u(20.))
            .px(u(7.))
            .py(u(3.))
            .rounded(u(10.))
            .border_1()
            .border_color(c(line))
            .bg(c(bg))
            .text_color(c(ink))
            .text_size(u(10.5))
            .line_height(u(13.))
            .when(tone.is_some(), |d| d.font_weight(FontWeight::SEMIBOLD))
            .child(label.to_owned()),
        enabled,
    )
}

pub(crate) fn mini(id: SharedString, label: &str, enabled: bool) -> Stateful<Div> {
    clickable(
        div()
            .id(id)
            .flex_none()
            .h(u(22.))
            .px(u(8.))
            .rounded(u(6.))
            .border_1()
            .border_color(c(tok::LINE))
            .bg(c(tok::SURFACE))
            .flex()
            .items_center()
            .justify_center()
            .text_size(u(11.))
            .whitespace_nowrap()
            .child(label.to_owned()),
        enabled,
    )
}

fn foot_btn(id: &'static str, label: String, primary: bool, enabled: bool) -> Stateful<Div> {
    clickable(
        div()
            .id(id)
            .h(u(34.))
            .px(u(14.))
            .rounded(u(7.))
            .flex()
            .items_center()
            .whitespace_nowrap()
            .text_size(u(12.))
            .map(|d| match primary {
                true => d.bg(c(tok::PRIMARY)).text_color(c(tok::PRIMARY_INK)).font_weight(FontWeight::SEMIBOLD),
                false => d.border_1().border_color(c(tok::LINE_STRONG)),
            })
            .child(label),
        enabled,
    )
}

impl TunerApp {
    pub(crate) fn hero_close_drawer(&mut self, cx: &mut Context<Self>) {
        self.cancel_star_hold();
        self.commit_active_edit_buffer();
        let desk = &mut self.ws.hero;
        if !desk.close_tune(false) && desk.tune().is_some_and(|t| t.is_dirty()) && !desk.blocked() {
            self.dismiss_stale_toast();
            self.modal = Some(OpenModal::HeroDiscard(None));
        }
        cx.notify();
    }

    pub(crate) fn render_hero_drawer(&self, cx: &mut Context<Self>) -> AnyElement {
        let desk = &self.ws.hero;
        let lang = self.lang;
        let Some(tune) = desk.tune() else { return self.render_hero_dossier(cx) };
        let view = desk.tune_view();
        let locked = desk.input_locked();
        let errors = tune.errors(lang);
        let body = match &view {
            Some(view) => div().children(TuneField::ALL.map(|f| self.render_tune_row(view, f, &errors, !locked, cx))),
            None => div().py(u(10.)).child(note(desk.file().message(lang).unwrap_or_default(), tok::MUTED)),
        };
        let can_save = view.is_some() && !locked && tune.can_save();
        dossier_frame()
            .bg(c(tok::SURFACE))
            .child(self.render_drawer_head(tune.uid(), locked, cx))
            .children(tune.refreshed_note(lang).map(|line| {
                div()
                    .flex_none()
                    .mx(u(14.))
                    .mt(u(8.))
                    .px(u(8.))
                    .py(u(6.))
                    .rounded(u(8.))
                    .bg(c(tok::PRIMARY_SOFT))
                    .text_color(c(tok::PRIMARY))
                    .text_size(u(11.))
                    .line_height(u(15.))
                    .child(format!("↻ {line}"))
            }))
            .child(
                div()
                    .id("hero-drawer-body")
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .px(u(14.))
                    .py(u(6.))
                    .when(locked, |d| d.opacity(0.6))
                    .child(body),
            )
            .child(self.render_drawer_foot(tune.changed_fields().len(), !locked, can_save, cx))
            .into_any_element()
    }

    fn render_drawer_head(&self, uid: u32, locked: bool, cx: &mut Context<Self>) -> Div {
        let lang = self.lang;
        let id = format!("{} {uid}", vocab::player_id_label(lang));
        let player = self.ws.hero.config().and_then(|cfg| cfg.find_player(uid));
        let name = player.and_then(|p| p.note.clone()).filter(|n| !n.is_empty()).unwrap_or_else(|| id.clone());
        let sub = match player {
            Some(p) => fill(
                HeroText::DrawerSub,
                lang,
                &[("uid", &uid.to_string()), ("preset", vocab::hero_preset_name(p.preset, lang))],
            ),
            None => id,
        };
        div()
            .flex_none()
            .px(u(14.))
            .py(u(10.))
            .border_b_1()
            .border_color(c(tok::LINE))
            .flex()
            .items_start()
            .justify_between()
            .gap(u(8.))
            .child(
                div()
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .gap(u(2.))
                    .child(
                        div()
                            .text_size(u(15.5))
                            .font_weight(FontWeight::BOLD)
                            .child(format!("{} · {name}", text(HeroText::Customize, lang))),
                    )
                    .child(note(sub, tok::MUTED)),
            )
            .child(
                mini("hero-drawer-x".into(), "✕", !locked)
                    .w(u(26.))
                    .h(u(26.))
                    .when(!locked, |d| d.on_click(cx.listener(|this, _, _, cx| this.hero_close_drawer(cx)))),
            )
    }

    fn render_drawer_foot(&self, unsaved: usize, open: bool, can_save: bool, cx: &mut Context<Self>) -> Div {
        let lang = self.lang;
        let dirty = unsaved > 0 && open;
        let count = (unsaved > 0).then(|| fill(HeroText::UnsavedCount, lang, &[("n", &unsaved.to_string())]));
        let buttons = div()
            .flex()
            .items_center()
            .gap(u(8.))
            .child(
                foot_btn("hero-drawer-discard", text(HeroText::Discard, lang).into(), false, dirty).when(dirty, |d| {
                    d.on_click(cx.listener(|this, _, _, cx| {
                        this.ws.hero.discard_tune();
                        cx.notify();
                    }))
                }),
            )
            .child(div().flex_1())
            .child(
                foot_btn("hero-drawer-cancel", text(HeroText::Cancel, lang).into(), false, open)
                    .when(open, |d| d.on_click(cx.listener(|this, _, _, cx| this.hero_close_drawer(cx)))),
            )
            .child(
                foot_btn("hero-drawer-save", text(HeroText::SaveOverrides, lang).into(), true, can_save).when(
                    can_save,
                    |d| {
                        d.on_click(cx.listener(|this, _, _, cx| {
                            this.commit_active_edit_buffer();
                            if let Some(job) = this.ws.hero.plan_save_tune() {
                                this.run_hero_op(job, cx);
                            }
                            cx.notify();
                        }))
                    },
                ),
            );
        div()
            .flex_none()
            .px(u(14.))
            .py(u(10.))
            .border_t_1()
            .border_color(c(tok::LINE))
            .flex()
            .flex_col()
            .gap(u(8.))
            .child(
                div()
                    .text_size(u(11.))
                    .line_height(u(15.))
                    .text_color(c(tok::MUTED))
                    .children(count.map(|n| {
                        div().font_weight(FontWeight::SEMIBOLD).text_color(c(tok::BOOST_INK)).child(n)
                    }))
                    .child(text(HeroText::SaveNote, lang)),
            )
            .child(buttons)
    }

    fn render_tune_row(
        &self,
        view: &TuneView,
        field: TuneField,
        errors: &[(TuneField, String)],
        enabled: bool,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let lang = self.lang;
        let row = view.row(field);
        let error = errors.iter().find(|(f, _)| *f == field).map(|(_, m)| m.clone());
        let replaced = field == TuneField::Archetype && view.pack_replaced();
        let range = bounds(field).map(|(lo, hi)| format!("{lo}–{hi}"));
        let stacked = field == TuneField::Ppm;
        let control = self.tune_control(field, &row, enabled, error.is_some(), cx);
        let head = div()
            .flex_1()
            .min_w_0()
            .flex()
            .flex_col()
            .gap(u(1.))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(u(6.))
                    .text_size(u(12.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(field.label(lang))
                    .when(row.source == TuneSource::Custom, |d| {
                        d.child(div().size(u(6.)).rounded(u(999.)).bg(c(tok::BOOST)))
                    })
                    .children(range.map(|r| {
                        div().font_family(FONT_MONO).text_size(u(10.)).font_weight(FontWeight::NORMAL).text_color(c(tok::SUBTLE)).child(r)
                    })),
            )
            .child(
                div()
                    .text_size(u(10.5))
                    .line_height(u(14.))
                    .text_color(c(tok::SUBTLE))
                    .map(|d| match replaced {
                        true => d.font_weight(FontWeight::SEMIBOLD).text_color(c(tok::BOOST_INK)).child(text(HeroText::PackReplaced, lang)),
                        false => d.child(fill(hint_key(field), lang, &[])),
                    }),
            );
        let top = div().flex().items_center().gap(u(10.)).child(head);
        let (top, below) = match stacked {
            true => (top, Some(control)),
            false => (top.child(div().flex_none().when(replaced, |d| d.opacity(0.5)).child(control)), None),
        };
        div()
            .py(u(5.))
            .border_b_1()
            .border_color(c(tok::GRID))
            .flex()
            .flex_col()
            .gap(u(4.))
            .child(top)
            .children(below)
            .children(error.map(field_err))
            .into_any_element()
    }
}
