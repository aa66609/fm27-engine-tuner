use crate::app::{EditTarget, OpenModal, TunerApp};
use crate::hero_file_view::DeskFile;
use crate::hero_roster::UidCheck;
use crate::hero_text::{HeroText, text};
use crate::hero_tune::TuneField;
use crate::tokens::{FONT_MONO, c, tok, u};
use crate::ui_kit::ring;
use fm27_tuner_core::{HeroPlayerEntry, vocab};
use gpui::{AnyElement, Context, CursorStyle, Div, FontWeight, IntoElement, SharedString, div, prelude::*};
use std::time::{Duration, Instant};

const ACTIONS_W: f32 = 118.;

pub(crate) struct HeroField {
    pub id: SharedString,
    pub target: EditTarget,
    pub stored: String,
    pub placeholder: &'static str,
    pub mono: bool,
    pub error: bool,
    pub disabled: bool,
}

fn mini_btn(id: SharedString, enabled: bool) -> gpui::Stateful<Div> {
    div()
        .id(id)
        .flex_none()
        .h(u(24.))
        .px(u(8.))
        .rounded(u(6.))
        .border_1()
        .border_color(c(tok::LINE))
        .bg(c(tok::SURFACE))
        .text_size(u(11.))
        .whitespace_nowrap()
        .flex()
        .items_center()
        .justify_center()
        .gap(u(4.))
        .when(!enabled, |d| d.opacity(0.45))
        .when(enabled, |d| {
            d.cursor(CursorStyle::PointingHand)
                .hover(|s| s.border_color(c(tok::PRIMARY)))
        })
}

impl TunerApp {
    pub(crate) fn hero_add(&mut self, cx: &mut Context<Self>) {
        self.commit_active_edit_buffer();
        let roster = &self.ws.hero.roster;
        let (uid, note, preset) = (roster.uid_input.clone(), roster.note_input.clone(), roster.add_preset);
        if let Some(job) = self.ws.hero.plan_add(&uid, &note, preset) {
            self.run_hero_op(job, cx);
        }
    }

    pub(crate) fn hero_save_note(&mut self, uid: u32, cx: &mut Context<Self>) {
        self.commit_active_edit_buffer();
        let draft = self.ws.hero.roster.row_note.clone().filter(|(id, _)| *id == uid);
        if let Some((_, note)) = draft
            && let Some(job) = self.ws.hero.plan_set_note(uid, &note)
        {
            self.run_hero_op(job, cx);
        }
    }

    fn hero_press_remove(&mut self, uid: u32, cx: &mut Context<Self>) {
        self.commit_active_edit_buffer();
        let now = Instant::now();
        if let Some(job) = self.ws.hero.press_remove(uid, now) {
            self.run_hero_op(job, cx);
            self.hero_expire_readd(cx);
        } else if self.ws.hero.roster.armed.as_ref().is_some_and(|a| a.at == now) {
            cx.spawn(async move |this, cx| {
                cx.background_executor().timer(Duration::from_secs(3)).await;
                let _ = this.update(cx, |app, cx| {
                    if app.ws.hero.roster.armed.as_ref().is_some_and(|a| a.at == now) {
                        app.ws.hero.roster.disarm();
                        cx.notify();
                    }
                });
            })
            .detach();
        }
    }

    fn hero_open_tune(&mut self, uid: u32, cx: &mut Context<Self>) {
        self.commit_active_edit_buffer();
        let desk = &mut self.ws.hero;
        if desk.tune().is_some_and(|t| t.uid() != uid && t.is_dirty()) && !desk.blocked() {
            self.dismiss_stale_toast();
            self.modal = Some(OpenModal::HeroDiscard(Some(uid)));
        } else {
            desk.roster.selected = Some(uid);
            if let Some(read) = desk.open_tune(uid) {
                self.read_heroes(read, cx);
            }
        }
        cx.notify();
    }

    pub(crate) fn render_hero_field(&self, field: HeroField, cx: &mut Context<Self>) -> AnyElement {
        let active = self.editing.as_ref().is_some_and(|e| e.target == field.target);
        let display = self.active_input_text(field.target, &field.stored);
        let shown = match (display.is_empty(), active) {
            (true, true) => format!("|{}", field.placeholder),
            (true, false) => field.placeholder.to_owned(),
            (false, true) => format!("{display}|"),
            (false, false) => display.clone(),
        };
        let scale = self.last_scale_out.effective_scale;
        let border = match (field.error, active) {
            (true, _) => tok::ERR,
            (false, true) => tok::PRIMARY,
            (false, false) => tok::LINE_STRONG,
        };
        let target = field.target;
        let ime = active.then(|| self.render_ime_layer(cx));
        div()
            .id(field.id)
            .relative()
            .w_full()
            .h(u(28.))
            .px(u(8.))
            .rounded(u(7.))
            .bg(c(tok::SURFACE))
            .border_1()
            .border_color(c(border))
            .when(field.error, |d| d.shadow(ring(tok::ERR_SOFT, 0., 2., scale)))
            .when(active && !field.error, |d| d.shadow(ring(tok::PRIMARY_SOFT, 0., 2., scale)))
            .flex()
            .items_center()
            .overflow_hidden()
            .whitespace_nowrap()
            .text_size(u(12.))
            .text_color(c(if display.is_empty() { tok::SUBTLE } else { tok::INK }))
            .when(field.mono && !display.is_empty(), |d| d.font_family(FONT_MONO))
            .when(field.disabled, |d| d.opacity(0.5))
            .when(!field.disabled, |d| {
                d.cursor(CursorStyle::IBeam)
                    .on_click(cx.listener(move |this, _, window, cx| this.begin_edit(target, window, cx)))
            })
            .child(shown)
            .children(ime)
            .into_any_element()
    }

    pub(crate) fn render_hero_roster(&self, cx: &mut Context<Self>) -> AnyElement {
        let rows: Vec<AnyElement> = self
            .ws
            .hero
            .config()
            .map(|cfg| cfg.players.iter().map(|p| self.render_hero_row(p, cx)).collect())
            .unwrap_or_default();
        let head = |label: &str| {
            div()
                .text_size(u(11.))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(c(tok::SUBTLE))
                .whitespace_nowrap()
                .child(label.to_owned())
        };
        div()
            .flex_1()
            .min_h_0()
            .px(u(8.))
            .py(u(2.))
            .rounded(u(8.))
            .bg(c(tok::SURFACE))
            .border_1()
            .border_color(c(tok::LINE))
            .flex()
            .flex_col()
            .overflow_hidden()
            .child(
                div()
                    .flex_none()
                    .flex()
                    .items_center()
                    .gap(u(8.))
                    .pr(u(6.))
                    .py(u(4.))
                    .border_b_1()
                    .border_color(c(tok::LINE))
                    .child(div().w(u(3.)).flex_none())
                    .child(head(vocab::player_id_label(self.lang)).w(u(96.)).flex_none())
                    .child(head(text(HeroText::NoteHeader, self.lang)).flex_1().min_w_0())
                    .child(head(text(HeroText::Presets, self.lang)).w(u(92.)).flex_none())
                    .child(div().w(u(ACTIONS_W)).flex_none()),
            )
            .child(
                div()
                    .id("hero-roster")
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .flex()
                    .flex_col()
                    .children(rows),
            )
            .into_any_element()
    }

    fn render_hero_row(&self, player: &HeroPlayerEntry, cx: &mut Context<Self>) -> AnyElement {
        let desk = &self.ws.hero;
        let uid = player.uid;
        let editable = matches!(desk.file(), DeskFile::Valid(_)) && !desk.input_locked();
        let selected = desk.roster.selected == Some(uid);
        let duplicate = desk.uid_check(&desk.roster.uid_input) == UidCheck::Duplicate(uid);
        let armed = desk.roster.armed.as_ref().filter(|a| a.player.uid == uid);
        let editing = self.editing.as_ref().is_some_and(|e| e.target == EditTarget::HeroNote(uid));
        let draft = desk.roster.row_note.as_ref().is_some_and(|(id, _)| *id == uid);
        let note = player.note.clone().unwrap_or_default();
        let note_cell = if editing {
            let field = HeroField {
                id: SharedString::from(format!("hero-note-{uid}")),
                target: EditTarget::HeroNote(uid),
                stored: desk.note_seed(uid),
                placeholder: text(HeroText::NotePlaceholder, self.lang),
                mono: false,
                error: false,
                disabled: false,
            };
            div().id("hero-note-edit").flex_1().min_w_0().child(self.render_hero_field(field, cx))
        } else {
            div()
                .id(SharedString::from(format!("hero-notecell-{uid}")))
                .flex_1()
                .min_w_0()
                .h_full()
                .flex()
                .items_center()
                .gap(u(4.))
                .when(editable, |d| {
                    d.on_click(cx.listener(move |this, ev: &gpui::ClickEvent, window, cx| {
                        if ev.click_count() >= 2 {
                            this.begin_edit(EditTarget::HeroNote(uid), window, cx);
                        }
                    }))
                })
                .child(div().min_w_0().truncate().text_size(u(12.)).child(note))
                .when(draft, |d| d.child(div().flex_none().w(u(6.)).h(u(6.)).rounded(u(999.)).bg(c(tok::BOOST))))
        };
        div()
            .flex_none()
            .flex()
            .flex_col()
            .border_b_1()
            .border_color(c(tok::GRID))
            .child(
                div()
                    .id(SharedString::from(format!("hero-row-{uid}")))
                    .h(u(36.))
                    .pr(u(6.))
                    .flex()
                    .items_center()
                    .gap(u(8.))
                    .when(selected, |d| d.bg(c(tok::PRIMARY_SOFT)))
                    .when(duplicate, |d| d.bg(c(tok::BOOST_SOFT)))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.ws.hero.roster.selected = Some(uid);
                        cx.notify();
                    }))
                    .child(div().w(u(3.)).h_full().flex_none().when(selected, |d| d.bg(c(tok::PRIMARY))))
                    .child(div().w(u(96.)).flex_none().font_family(FONT_MONO).text_size(u(12.)).child(uid.to_string()))
                    .child(note_cell)
                    .child(self.render_preset_chip(Some(uid), player.preset, editable, cx))
                    .child(self.render_row_actions(player, editable, armed.is_some(), cx)),
            )
            .children(armed.map(|a| {
                div()
                    .mx(u(9.))
                    .mb(u(6.))
                    .px(u(8.))
                    .py(u(4.))
                    .rounded(u(6.))
                    .bg(c(tok::ERR_SOFT))
                    .text_size(u(10.5))
                    .line_height(u(14.))
                    .text_color(c(tok::ERR))
                    .flex()
                    .flex_col()
                    .children(a.player.warnings(self.lang))
            }))
            .into_any_element()
    }

    fn render_row_actions(&self, player: &HeroPlayerEntry, editable: bool, armed: bool, cx: &mut Context<Self>) -> AnyElement {
        let uid = player.uid;
        let tuning = self.ws.hero.tune().is_some_and(|t| t.uid() == uid);
        let overrides = TuneField::ALL.iter().filter(|f| f.stored(player).is_some()).count();
        let remove = mini_btn(SharedString::from(format!("hero-rm-{uid}")), editable)
            .when(armed, |d| d.bg(c(tok::ERR_SOFT)).border_color(c(tok::ERR)).text_color(c(tok::ERR)))
            .when(!armed, |d| d.w(u(24.)).px_0().text_color(c(tok::MUTED)))
            .when(editable, |d| {
                d.on_click(cx.listener(move |this, _, _, cx| {
                    this.hero_press_remove(uid, cx);
                    cx.notify();
                }))
            })
            .when(armed, |d| {
                d.on_mouse_down_out(cx.listener(|this, _, _, cx| {
                    this.ws.hero.roster.disarm();
                    cx.notify();
                }))
            })
            .child(if armed { text(HeroText::RemoveConfirm, self.lang) } else { "✕" });
        let tune = mini_btn(SharedString::from(format!("hero-tune-{uid}")), editable)
            .when(tuning, |d| d.border_color(c(tok::PRIMARY)).text_color(c(tok::PRIMARY)))
            .when(editable, |d| {
                d.on_click(cx.listener(move |this, _, _, cx| {
                    cx.stop_propagation();
                    this.hero_open_tune(uid, cx);
                }))
            })
            .child(text(HeroText::Tune, self.lang))
            .when(overrides > 0, |d| {
                d.child(
                    div()
                        .font_family(FONT_MONO)
                        .font_weight(FontWeight::BOLD)
                        .text_color(c(tok::BOOST_INK))
                        .child(overrides.to_string()),
                )
            });
        div()
            .w(u(ACTIONS_W))
            .flex_none()
            .flex()
            .items_center()
            .justify_end()
            .gap(u(4.))
            .when(!armed, |d| d.child(tune))
            .child(remove)
            .into_any_element()
    }
}
