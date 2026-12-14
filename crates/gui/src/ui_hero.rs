use crate::app::{EditTarget, TunerApp};
use crate::hero_file_view::{DeskFile, ReadReason, Request};
use crate::hero_roster::{Edit, UidCheck, note_fits};
use crate::hero_text::{HeroText, fill, text};
use crate::hero_tune::preset_card_lines;
use crate::profiles::format_short_time;
use crate::star_text::{StarText, text as star_text};
use crate::tokens::{FONT_MONO, c, tok, u};
use crate::ui_hero_menu::PRESETS;
use crate::ui_hero_rows::HeroField;
use crate::ui_kit::{allm_pill, field_err, note, ring, topbar_pill};
use crate::ui_ws_switch::{bench_frame, rail_context_head, rail_frame};
use fm27_tuner_core::{HeroConfig, HeroFileError, HeroMode, HeroPresetKind, MAX_HERO_NOTE_CHARS, MAX_HERO_PLAYERS, vocab};
use gpui::{AnyElement, Context, CursorStyle, Div, FontWeight, IntoElement, SharedString, div, prelude::*};
use std::time::{SystemTime, UNIX_EPOCH};

const MODES: [HeroMode; 3] = [HeroMode::Off, HeroMode::Observe, HeroMode::On];

fn clock(at: SystemTime) -> String {
    let secs = at.duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs());
    format_short_time(secs).rsplit(' ').next().unwrap_or_default().to_owned()
}

fn note_at_limit(note: &str) -> bool {
    note.chars().count() >= MAX_HERO_NOTE_CHARS
}

fn stack(gap: f32) -> Div {
    div().flex_none().flex().flex_col().gap(u(gap))
}

fn notice(line: String) -> Div {
    div()
        .flex_none()
        .px(u(8.))
        .py(u(6.))
        .rounded(u(8.))
        .bg(c(tok::PRIMARY_SOFT))
        .text_color(c(tok::PRIMARY))
        .text_size(u(11.))
        .line_height(u(15.))
        .child(line)
}

impl TunerApp {
    pub(crate) fn render_hero_rail(&self, _cx: &mut Context<Self>) -> AnyElement {
        let fallback = HeroConfig::default();
        let cfg = self.ws.hero.config().unwrap_or(&fallback);
        let cards: Vec<Div> = PRESETS.into_iter().map(|kind| self.hero_preset_card(cfg, kind)).collect();
        let invalid = matches!(self.ws.hero.file(), DeskFile::Invalid(_) | DeskFile::SavedInvalid(_));
        let rail_note = [
            invalid.then(|| text(HeroText::RailInvalid, self.lang).to_owned()),
            Some(star_text(StarText::AppliesAllNote, self.lang).to_owned()),
            Some(fill(HeroText::RailOnNote, self.lang, &[])),
        ];
        let rail_note = rail_note.into_iter().flatten().collect::<Vec<_>>().join(" ");
        let mode_sub = format!(
            "{} · {} / {}",
            vocab::hero_mode_name(cfg.mode, self.lang),
            self.ws.hero.count().0,
            MAX_HERO_PLAYERS
        );
        rail_frame()
            .child(rail_context_head(text(HeroText::Title, self.lang), mode_sub))
            .child(
                div()
                    .flex_none()
                    .px(u(12.))
                    .py(u(4.))
                    .flex()
                    .justify_between()
                    .items_baseline()
                    .text_size(u(11.))
                    .child(div().font_weight(FontWeight::SEMIBOLD).child(text(HeroText::Presets, self.lang)))
                    .child(div().font_family(FONT_MONO).text_color(c(tok::MUTED)).child("hero_preset")),
            )
            .child(
                div()
                    .id("hero-preset-cards")
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .px(u(8.))
                    .flex()
                    .flex_col()
                    .gap(u(6.))
                    .children(cards),
            )
            .child(
                div()
                    .flex_none()
                    .px(u(12.))
                    .pt(u(10.))
                    .pb(u(12.))
                    .border_t_1()
                    .border_color(c(tok::LINE))
                    .flex()
                    .flex_col()
                    .items_start()
                    .gap(u(6.))
                    .child(allm_pill(star_text(StarText::AppliesAllMatches, self.lang)))
                    .child(note(rail_note, tok::MUTED)),
            )
            .into_any_element()
    }

    fn hero_preset_card(&self, cfg: &HeroConfig, kind: HeroPresetKind) -> Div {
        let spec = cfg.preset_spec(kind);
        div()
            .flex_none()
            .px(u(10.))
            .py(u(8.))
            .rounded(u(8.))
            .bg(c(tok::SURFACE))
            .border_1()
            .border_color(c(if kind == HeroPresetKind::Overload { tok::BOOST } else { tok::LINE }))
            .flex()
            .flex_col()
            .gap(u(3.))
            .child(
                div()
                    .flex()
                    .justify_between()
                    .items_center()
                    .text_size(u(12.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(vocab::hero_preset_name(kind, self.lang))
                    .child(
                        div()
                            .font_family(FONT_MONO)
                            .text_size(u(10.5))
                            .font_weight(FontWeight::NORMAL)
                            .text_color(c(tok::SUBTLE))
                            .child(kind.as_str()),
                    ),
            )
            .child(
                div()
                    .text_size(u(11.))
                    .line_height(u(15.5))
                    .text_color(c(tok::MUTED))
                    .children(preset_card_lines(&spec, self.lang).into_iter().map(|line| div().child(line))),
            )
    }

    pub(crate) fn render_hero_bench(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let desk = &self.ws.hero;
        let adding = |edit: &Edit| matches!(edit, Edit::Add { .. });
        let creating = desk.config().is_none()
            && match desk.busy() {
                Some(Request::Write(w)) => adding(&w.edit),
                Some(Request::Read(r)) => matches!(&r.reason, ReadReason::Saved { write, .. } if adding(&write.edit)),
                None => false,
            };
        let missing = matches!(desk.file(), DeskFile::Missing) || creating;
        let warnings = desk.warnings(self.lang);
        let listed = desk.config().is_some();
        let body = div()
            .flex_1()
            .min_h_0()
            .flex()
            .flex_col()
            .gap(u(8.))
            .when(listed || missing, |d| d.child(self.render_hero_add_row(cx)))
            .when(!warnings.is_empty(), |d| d.child(self.render_validation_warnings_box(&warnings, 4)))
            .child(if listed { self.render_hero_roster(cx) } else { self.render_hero_state(cx) });
        bench_frame()
            .child(self.render_hero_topbar(cx))
            .child(self.render_hero_head(missing))
            .child(body)
            .into_any_element()
    }

    fn render_hero_head(&self, missing: bool) -> Div {
        let desk = &self.ws.hero;
        let mode = desk.config().map(|cfg| cfg.mode);
        let count = (desk.config().is_some() || missing).then(|| format!("{} / {}", desk.count().0, MAX_HERO_PLAYERS));
        let sub = match mode {
            Some(HeroMode::Observe) => format!(
                "{} {}",
                fill(
                    HeroText::ObserveNote,
                    self.lang,
                    &[("mode", vocab::hero_mode_name(HeroMode::Observe, self.lang))]
                ),
                text(HeroText::Sub, self.lang)
            ),
            _ => text(HeroText::Sub, self.lang).to_owned(),
        };
        stack(4.)
            .child(
                div()
                    .flex()
                    .items_baseline()
                    .gap(u(8.))
                    .child(
                        div()
                            .text_size(u(21.))
                            .line_height(u(26.))
                            .font_weight(FontWeight::BOLD)
                            .child(text(HeroText::Title, self.lang)),
                    )
                    .children(count.map(|n| {
                        div()
                            .font_family(FONT_MONO)
                            .text_size(u(14.))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(c(tok::SUBTLE))
                            .child(n)
                    })),
            )
            .child(div().text_size(u(12.)).text_color(c(tok::MUTED)).child(sub))
            .child(notice(fill(HeroText::MatchChangeNote, self.lang, &[])))
    }

    fn render_hero_topbar(&self, cx: &mut Context<Self>) -> AnyElement {
        let desk = &self.ws.hero;
        let bad = matches!(
            desk.file(),
            DeskFile::Invalid(_) | DeskFile::SavedInvalid(_) | DeskFile::ReadError(_) | DeskFile::SavedReadError(_)
        );
        let mut chip = match desk.read_at() {
            Some(at) => fill(HeroText::FileReadAt, self.lang, &[("time", &clock(at))]),
            None => text(HeroText::Pending, self.lang).to_owned(),
        };
        if matches!(desk.file(), DeskFile::Invalid(_) | DeskFile::SavedInvalid(_)) {
            chip = format!("{chip} {}", text(HeroText::ChipInvalid, self.lang));
        }
        let can_reload = desk.path().is_some() && !desk.blocked();
        div()
            .flex_none()
            .flex()
            .flex_wrap()
            .items_center()
            .gap(u(6.))
            .min_h(u(28.))
            .child(self.render_hero_modes(cx))
            .child(div().flex_1())
            .when(desk.path().is_some(), |d| {
                d.child(
                    div()
                        .h(u(28.))
                        .px(u(8.))
                        .rounded(u(7.))
                        .flex()
                        .items_center()
                        .text_size(u(11.))
                        .whitespace_nowrap()
                        .bg(c(if bad { tok::ERR_SOFT } else { tok::CODE_BG }))
                        .text_color(c(if bad { tok::ERR } else { tok::MUTED }))
                        .when(bad, |d| d.font_weight(FontWeight::SEMIBOLD))
                        .child(chip),
                )
            })
            .child(
                topbar_pill("hero-reload", false, false)
                    .when(!can_reload, |d| d.opacity(0.45).cursor(CursorStyle::Arrow))
                    .when(can_reload, |d| {
                        d.on_click(cx.listener(|this, _, _, cx| {
                            this.commit_active_edit_buffer();
                            this.reload_heroes(cx);
                            cx.notify();
                        }))
                    })
                    .child(div().text_color(c(tok::MUTED)).child("↻"))
                    .child(text(HeroText::Reload, self.lang)),
            )
            .into_any_element()
    }

    fn render_hero_modes(&self, cx: &mut Context<Self>) -> AnyElement {
        let desk = &self.ws.hero;
        let enabled = matches!(desk.file(), DeskFile::Valid(_)) && !desk.input_locked();
        let current = desk.config().map(|cfg| cfg.mode);
        let scale = self.last_scale_out.effective_scale;
        div()
            .flex_none()
            .p(u(2.))
            .rounded(u(8.))
            .bg(c(tok::FILL))
            .flex()
            .gap(u(2.))
            .when(!enabled, |d| d.opacity(0.45))
            .children(MODES.map(|mode| {
                let on = current == Some(mode);
                let ink = if mode == HeroMode::Observe { tok::ROLL_INK } else { tok::PRIMARY };
                div()
                    .id(SharedString::from(format!("hero-mode-{mode:?}")))
                    .h(u(26.))
                    .px(u(10.))
                    .rounded(u(6.))
                    .flex()
                    .items_center()
                    .text_size(u(11.5))
                    .whitespace_nowrap()
                    .when(on, |d| {
                        d.bg(c(tok::SURFACE))
                            .text_color(c(ink))
                            .font_weight(FontWeight::SEMIBOLD)
                            .shadow(ring(tok::LINE, 1., 0., scale))
                    })
                    .when(!on, |d| d.text_color(c(tok::MUTED)))
                    .when(enabled && !on, |d| {
                        d.cursor(CursorStyle::PointingHand)
                            .hover(|s| s.text_color(c(tok::INK)))
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.commit_active_edit_buffer();
                                let prev_mode = this.ws.hero.config().map(|cfg| cfg.mode);
                                if let Some(job) = this.ws.hero.plan_set_mode(mode) {
                                    this.sianim_prompt.pending_hero_trigger = prev_mode != Some(HeroMode::On) && mode == HeroMode::On;
                                    this.run_hero_op(job, cx);
                                }
                                cx.notify();
                            }))
                    })
                    .child(vocab::hero_mode_name(mode, self.lang))
            }))
            .into_any_element()
    }

    fn render_hero_add_row(&self, cx: &mut Context<Self>) -> AnyElement {
        let desk = &self.ws.hero;
        let roster = &desk.roster;
        let locked = desk.input_locked();
        let full = desk.count().0 >= MAX_HERO_PLAYERS;
        let check = desk.uid_check(&roster.uid_input);
        let error = if full {
            Some(HeroFileError::Full.message(self.lang))
        } else {
            check.message(self.lang)
        };
        let writable = matches!(desk.file(), DeskFile::Valid(_) | DeskFile::Missing);
        let off = locked || full || !writable;
        let note_error = (!note_fits(&roster.note_input))
            .then(|| fill(HeroText::NoteLimit, self.lang, &[("max", &MAX_HERO_NOTE_CHARS.to_string())]));
        let at_limit = note_error.is_none() && note_at_limit(&roster.note_input);
        let can_add = !off && matches!(check, UidCheck::Ok(_)) && note_error.is_none();
        let uid_field = HeroField {
            id: "hero-uid".into(),
            target: EditTarget::HeroUid,
            stored: roster.uid_input.clone(),
            placeholder: vocab::player_id_label(self.lang),
            mono: true,
            error: !full && error.is_some(),
            disabled: off,
        };
        let note_field = HeroField {
            id: "hero-add-note".into(),
            target: EditTarget::HeroAddNote,
            stored: roster.note_input.clone(),
            placeholder: text(HeroText::NotePlaceholder, self.lang),
            mono: false,
            error: note_error.is_some(),
            disabled: off,
        };
        stack(4.)
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(u(6.))
                    .child(div().w(u(120.)).flex_none().child(self.render_hero_field(uid_field, cx)))
                    .child(div().flex_1().min_w_0().child(self.render_hero_field(note_field, cx)))
                    .child(self.render_preset_chip(None, roster.add_preset, !off, cx))
                    .child(
                        div()
                            .id("hero-add")
                            .flex_none()
                            .h(u(28.))
                            .px(u(16.))
                            .rounded(u(7.))
                            .bg(c(tok::PRIMARY))
                            .text_color(c(tok::PRIMARY_INK))
                            .text_size(u(12.5))
                            .font_weight(FontWeight::SEMIBOLD)
                            .whitespace_nowrap()
                            .flex()
                            .items_center()
                            .when(!can_add, |d| d.opacity(0.45))
                            .when(can_add, |d| {
                                d.cursor(CursorStyle::PointingHand)
                                    .hover(|s| s.bg(c(tok::PRIMARY_HOVER)))
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.hero_add(cx);
                                        cx.notify();
                                    }))
                            })
                            .child(text(HeroText::Add, self.lang)),
                    ),
            )
            .children(error.map(field_err))
            .children(note_error.map(|message| field_err(message).ml(u(126.))))
            .when(at_limit, |d| {
                d.child(note(fill(HeroText::NoteLimit, self.lang, &[("max", &MAX_HERO_NOTE_CHARS.to_string())]), tok::MUTED).ml(u(126.)))
            })
            .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn note_limit_hint_shows_once_the_note_reaches_the_cap() {
        let at = "é".repeat(MAX_HERO_NOTE_CHARS);
        assert!(!note_at_limit(&"é".repeat(MAX_HERO_NOTE_CHARS - 1)));
        assert!(note_at_limit(&at));
        assert!(note_fits(&at));
    }
}
