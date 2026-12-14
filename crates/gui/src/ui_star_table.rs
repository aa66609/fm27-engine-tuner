use crate::app::{ActiveDrag, EditTarget, TunerApp};
use crate::star_desk::{
    CellRef, CellTier, DraftCommit, STAR_FIELDS, STAR_TRAITS, StarField, StepKind, carry_warned,
    cell_changed, cell_value, field_spec, live_target_dimmed, set_cell, step_kind_for_key, stepped,
    toggle_trait,
};
use crate::star_text::{StarText, fill, text};
use crate::star_text_fields::{FieldText, field_hint, field_label, text as field_text};
use crate::tokens::{FONT_MONO, c, tok, u};
use crate::ui_kit::{StepView, field_err};
use crate::ui_tip::text_tip;
use crate::ws::Workspace;
use fm27_tuner_core::Lang;
use fm27_tuner_core::vocab::player_trait_name;
use gpui::{AnyElement, Context, CursorStyle, Div, FontWeight, IntoElement, KeyDownEvent, SharedString, Window, div, prelude::*};
use std::time::Duration;

const TIERS: [CellTier; 3] = [CellTier::One, CellTier::Two, CellTier::Three];

pub(crate) fn range_text(field: StarField, lang: Lang) -> Option<String> {
    let spec = field_spec(field);
    match (spec.step > 0, spec.zero_is_off) {
        (false, _) => None,
        (true, false) => Some(format!("{}–{}", spec.min, spec.max)),
        (true, true) => Some(format!("{}–{} · {}", spec.min, spec.max, field_text(FieldText::ZeroOff, lang))),
    }
}

impl TunerApp {
    pub(crate) fn handle_star_keys(&mut self, ev: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let (key, mods) = (ev.keystroke.key.as_str(), ev.keystroke.modifiers);
        let ctrl = mods.control || mods.platform;
        let other_edit = self.editing.as_ref().is_some_and(|e| !matches!(e.target, EditTarget::StarCell(_)));
        let switch = ctrl && !mods.alt && self.modal.is_none() && !other_edit;
        if let Some(target) = Workspace::from_ctrl_digit(key).filter(|_| switch) {
            self.switch_workspace_from_shortcut(target, window);
            cx.notify();
            return true;
        }
        if let Some(EditTarget::StarCell(cell)) = self.editing.as_ref().map(|e| e.target) {
            match key {
                "escape" => {
                    self.editing = None;
                    self.active_edit_bounds.set(None);
                    self.ws.star.cancel_draft(cell);
                }
                "enter" => self.commit_active_edit_buffer(),
                _ => return false,
            }
            cx.notify();
            return true;
        }
        let idle = self.ws.active == Workspace::Star && self.editing.is_none() && self.modal.is_none();
        let Some(cell) = self.ws.star.selected().filter(|_| idle && !ctrl) else {
            return false;
        };
        if key == "escape" && self.ws.star.draft_text(cell).is_some() {
            self.ws.star.cancel_draft(cell);
            cx.notify();
            return true;
        }
        if key == "enter" && field_spec(cell.field).step > 0 {
            self.begin_edit(EditTarget::StarCell(cell), window, cx);
            return true;
        }
        let Some(kind) = step_kind_for_key(key) else {
            return false;
        };
        self.step_star_cell(cell, kind, !ev.is_held);
        cx.notify();
        true
    }

    pub(crate) fn sync_star_draft(&mut self, cell: CellRef, buf: &str) {
        if buf.trim().is_empty() {
            self.ws.star.cancel_draft(cell);
        } else {
            self.ws.star.edit_draft(cell, buf);
        }
    }

    pub(crate) fn commit_star_cell(&mut self, cell: CellRef) {
        let mut sf = self.config.star_flair.clone();
        if self.ws.star.commit_draft(cell, &mut sf) == (DraftCommit::Committed { changed: true }) {
            self.push_undo();
            self.config.star_flair = sf;
        }
    }

    pub(crate) fn star_edit_seed(&mut self, cell: CellRef) -> String {
        self.ws.star.begin_draft(cell, &self.config.star_flair);
        let committed = cell_value(&self.config.star_flair, cell).to_string();
        let retained = self.ws.star.draft_text(cell).filter(|t| *t != committed);
        retained.unwrap_or_default().to_owned()
    }

    fn step_star_cell(&mut self, cell: CellRef, kind: StepKind, record: bool) -> bool {
        self.ws.star.cancel_draft(cell);
        let Some(next) = stepped(&self.config.star_flair, cell, kind) else {
            return false;
        };
        if record {
            self.push_undo();
        }
        set_cell(&mut self.config.star_flair, cell, next)
    }

    fn write_star_cell(&mut self, cell: CellRef, value: i64) {
        self.commit_active_edit_buffer();
        self.ws.star.select(cell);
        if cell_value(&self.config.star_flair, cell) != value {
            self.push_undo();
            set_cell(&mut self.config.star_flair, cell, value);
        }
    }

    fn start_star_hold(&mut self, cell: CellRef, kind: StepKind, window: &Window, cx: &mut Context<Self>) {
        self.commit_active_edit_buffer();
        self.ws.star.select(cell);
        self.step_star_cell(cell, kind, true);
        self.active_drag = Some(ActiveDrag::StarHold(cell, kind));
        self.ws.hold_gen = self.ws.hold_gen.wrapping_add(1);
        let generation = self.ws.hold_gen;
        cx.spawn_in(window, async move |this, cx| {
            cx.background_executor().timer(Duration::from_millis(400)).await;
            while this
                .update_in(cx, |app, window, cx| app.repeat_star_hold(generation, window, cx))
                .unwrap_or(false)
            {
                cx.background_executor().timer(Duration::from_millis(60)).await;
            }
        })
        .detach();
        cx.notify();
    }

    fn repeat_star_hold(&mut self, generation: u64, window: &Window, cx: &mut Context<Self>) -> bool {
        let Some(ActiveDrag::StarHold(cell, kind)) = self.active_drag.filter(|_| self.ws.hold_gen == generation) else {
            return false;
        };
        if !window.is_window_active() {
            self.cancel_star_hold();
            return false;
        }
        let moved = self.step_star_cell(cell, kind, false);
        cx.notify();
        moved
    }

    pub(crate) fn render_star_table(&self, cx: &mut Context<Self>) -> AnyElement {
        let scale = self.last_scale_out.effective_scale;
        let header = div()
            .flex()
            .border_b_1()
            .border_color(c(tok::LINE))
            .text_size(u(11.))
            .font_weight(FontWeight::SEMIBOLD)
            .text_color(c(tok::SUBTLE))
            .child(div().w(u(176.)).flex_none().pl(u(6.)).py(u(4.)).child(text(StarText::FieldColumn, self.lang)))
            .children(TIERS.into_iter().zip(1..).map(|(tier, n)| {
                let label = field_text(tier.select([FieldText::StarTierOne, FieldText::StarTierTwo, FieldText::StarTierThree]), self.lang);
                let (stars, name) = label.split_once(' ').unwrap_or(("", label));
                div()
                    .id(SharedString::from(format!("tier-head-{n}")))
                    .flex_1()
                    .py(u(4.))
                    .flex()
                    .justify_center()
                    .gap(u(4.))
                    .whitespace_nowrap()
                    .tooltip(text_tip(fill(StarText::StarTierTip, self.lang, &[("n", &n.to_string())]), self.lang.font(), scale))
                    .child(div().text_color(c(tok::ROLL_INK)).child(stars.to_owned()))
                    .child(name.to_owned())
            }));
        div()
            .flex_none()
            .px(u(8.))
            .py(u(6.))
            .rounded(u(8.))
            .bg(c(tok::SURFACE))
            .border_1()
            .border_color(c(tok::LINE))
            .flex()
            .flex_col()
            .child(header)
            .children(STAR_FIELDS.into_iter().map(|field| self.render_star_row(field, cx)))
            .into_any_element()
    }

    fn render_star_row(&self, field: StarField, cx: &mut Context<Self>) -> AnyElement {
        let selected_row = self.ws.star.selected().is_some_and(|s| s.field == field);
        let dimmed = field == StarField::LiveTarget && live_target_dimmed(self.config.star_flair.mode);
        let hint = if dimmed {
            fill(StarText::StarLiveOnly, self.lang, &[("mode", text(StarText::StarModeBeyond, self.lang))])
        } else {
            field_hint(field, self.lang).to_owned()
        };
        div()
            .relative()
            .flex()
            .items_center()
            .border_b_1()
            .border_color(c(tok::GRID))
            .when(selected_row, |d| {
                d.bg(c(tok::PRIMARY_SOFT))
                    .child(div().absolute().left_0().top_0().bottom_0().w(u(3.)).bg(c(tok::PRIMARY)))
            })
            .child(
                div()
                    .w(u(176.))
                    .flex_none()
                    .pl(u(6.))
                    .pr(u(4.))
                    .py(u(3.))
                    .flex()
                    .flex_col()
                    .gap(u(1.))
                    .child(self.render_star_row_label(field))
                    .child(div().text_size(u(10.5)).line_height(u(14.)).text_color(c(tok::MUTED)).child(hint)),
            )
            .children(TIERS.into_iter().map(|tier| {
                let cell = CellRef { tier, field };
                div()
                    .id(SharedString::from(format!("cell-{tier:?}-{field:?}")))
                    .flex_1()
                    .min_w_0()
                    .px(u(4.))
                    .py(u(3.))
                    .flex()
                    .flex_col()
                    .items_center()
                    .gap(u(2.))
                    .when(dimmed, |d| d.opacity(0.45))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        if this.editing.as_ref().map(|e| e.target) != Some(EditTarget::StarCell(cell)) {
                            this.commit_active_edit_buffer();
                        }
                        this.ws.star.select(cell);
                        this.hover_tip = None;
                        cx.notify();
                    }))
                    .child(self.render_star_cell(cell, cx))
            }))
            .into_any_element()
    }

    fn render_star_row_label(&self, field: StarField) -> Div {
        let range = range_text(field, self.lang).unwrap_or_default();
        div()
            .flex()
            .flex_wrap()
            .items_baseline()
            .gap_x(u(4.))
            .child(
                div()
                    .text_size(u(12.))
                    .line_height(u(15.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .whitespace_nowrap()
                    .child(field_label(field, self.lang)),
            )
            .child(div().font_family(FONT_MONO).text_size(u(10.)).text_color(c(tok::MUTED)).child(range))
    }

    fn render_star_cell(&self, cell: CellRef, cx: &mut Context<Self>) -> AnyElement {
        match cell.field {
            StarField::CaRepRule => self.render_rule_toggle(cell, cx),
            StarField::Traits => self.render_trait_toggles(cell, cx),
            _ => self.render_star_stepper(cell, cx),
        }
    }

    fn render_star_stepper(&self, cell: CellRef, cx: &mut Context<Self>) -> AnyElement {
        let sf = &self.config.star_flair;
        let buffer = self.editing.as_ref().filter(|e| e.target == EditTarget::StarCell(cell)).map(|e| e.buffer.as_str());
        let editing = buffer.is_some();
        let placeholder = buffer.is_some_and(str::is_empty);
        let error = self.ws.star.draft_errors(sf).into_iter().find(|e| e.cell == cell);
        let committed = cell_value(sf, cell).to_string();
        let typed = buffer.or(self.ws.star.draft_text(cell)).filter(|t| !t.is_empty());
        let view = StepView {
            id: SharedString::from(format!("step-{:?}-{:?}", cell.tier, cell.field)),
            text: typed.map_or(committed, str::to_owned),
            placeholder,
            editing,
            typable: true,
            selected: self.ws.star.selected() == Some(cell),
            changed: cell_changed(sf, &self.baseline_config.star_flair, cell),
            error: error.is_some(),
            can_down: stepped(sf, cell, StepKind::Down).is_some(),
            can_up: stepped(sf, cell, StepKind::Up).is_some(),
        };
        let stepper = self.render_step_field(
            view,
            move |this, _, window, cx| this.start_star_hold(cell, StepKind::Down, window, cx),
            move |this, _, window, cx| this.start_star_hold(cell, StepKind::Up, window, cx),
            move |this, _, window, cx| {
                this.ws.star.select(cell);
                this.begin_edit(EditTarget::StarCell(cell), window, cx);
            },
            cx,
        );
        div()
            .flex()
            .flex_col()
            .items_center()
            .gap(u(2.))
            .child(stepper)
            .children(error.map(|e| field_err(fill(StarText::FieldMax, self.lang, &[("max", &e.max.to_string())]))))
            .into_any_element()
    }

    fn render_rule_toggle(&self, cell: CellRef, cx: &mut Context<Self>) -> AnyElement {
        let both = cell_value(&self.config.star_flair, cell) != 0;
        let changed = cell_changed(&self.config.star_flair, &self.baseline_config.star_flair, cell);
        let option = |value: i64, key: FieldText, on: bool| {
            div()
                .id(SharedString::from(format!("rule-{:?}-{value}", cell.tier)))
                .w_full()
                .h(u(17.))
                .px(u(4.))
                .rounded(u(6.))
                .flex()
                .items_center()
                .justify_center()
                .text_size(u(11.))
                .whitespace_nowrap()
                .cursor(CursorStyle::PointingHand)
                .when(on, |d| {
                    d.bg(c(tok::SURFACE))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(c(if changed { tok::BOOST_INK } else { tok::PRIMARY }))
                })
                .when(!on, |d| d.text_color(c(tok::MUTED)).hover(|s| s.text_color(c(tok::INK))))
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.write_star_cell(cell, value);
                    cx.notify();
                }))
                .child(field_text(key, self.lang))
        };
        div()
            .w(u(84.))
            .p(u(2.))
            .rounded(u(8.))
            .bg(c(tok::FILL))
            .flex()
            .flex_col()
            .gap(u(1.))
            .child(option(0, FieldText::StarOr, !both))
            .child(option(1, FieldText::StarAnd, both))
            .into_any_element()
    }

    fn render_trait_toggles(&self, cell: CellRef, cx: &mut Context<Self>) -> AnyElement {
        let mask = cell_value(&self.config.star_flair, cell) as u64;
        let carry = carry_warned(&self.config.star_flair, cell.tier);
        div()
            .w_full()
            .flex()
            .flex_col()
            .gap(u(2.))
            .children(STAR_TRAITS.into_iter().map(|t| {
                let on = mask & t.bit() != 0;
                let warn = on && carry && t == fm27_tuner_core::vocab::PlayerTrait::RunsWithBallOften;
                let (bg, line, ink) = match (on, warn) {
                    (true, true) => (tok::BOOST_SOFT, tok::BOOST, tok::BOOST_INK),
                    (true, false) => (tok::ROLL_SOFT, tok::ROLL, tok::ROLL_INK),
                    _ => (tok::SURFACE, tok::LINE, tok::SUBTLE),
                };
                div()
                    .id(SharedString::from(format!("trait-{:?}-{t:?}", cell.tier)))
                    .min_h(u(17.))
                    .px(u(4.))
                    .py(u(1.))
                    .rounded(u(10.))
                    .border_1()
                    .border_color(c(line))
                    .bg(c(bg))
                    .text_color(c(ink))
                    .text_size(u(10.5))
                    .line_height(u(13.))
                    .text_center()
                    .when(on, |d| d.font_weight(FontWeight::SEMIBOLD))
                    .cursor(CursorStyle::PointingHand)
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.commit_active_edit_buffer();
                        this.ws.star.select(cell);
                        this.push_undo();
                        toggle_trait(&mut this.config.star_flair, cell.tier, t);
                        cx.notify();
                    }))
                    .child(player_trait_name(t, self.lang))
            }))
            .into_any_element()
    }
}
