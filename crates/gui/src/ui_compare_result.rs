use crate::app::TunerApp;
use crate::preview_vm::{CompareResult, CompareRow, CompareRowKind, CompareValue, RowSource, sample_tier};
use crate::star_text::{StarText, fill, text};
use crate::star_text_fields::{FieldText, text as field_text};
use crate::tokens::{FONT_MONO, c, tok, u};
use crate::ui_compare::{row_label, trait_cell, value_text};
use crate::ui_kit::{TraitTone, card, card_title, note, trait_tag};
use fm27_tuner_core::Lang;
use fm27_tuner_core::vocab::{player_trait_name, star_tier_name};
use gpui::{AnyElement, Div, FontWeight, IntoElement, div, prelude::*};

const LIVE_STATES: [StarText; 5] = [
    StarText::PreviewNoMatch,
    StarText::PreviewPlayerAbsent,
    StarText::PreviewPluginPaused,
    StarText::PreviewRosterKept,
    StarText::PreviewScopeSkipped,
];

fn row_source(row: &CompareRow, tier: Option<&str>, lang: Lang) -> Option<String> {
    let star = text(StarText::WsStar, lang);
    let star = match tier {
        Some(tier) if matches!(row.kind, CompareRowKind::BaseFlair | CompareRowKind::Traits) => format!("{star} · {tier}"),
        _ => star.to_owned(),
    };
    match row.source {
        RowSource::Unchanged => None,
        RowSource::Levers => Some("levers.cfg".to_owned()),
        RowSource::Star => Some(star),
        RowSource::Both => Some(format!("levers.cfg · {star}")),
        RowSource::Hero => Some(text(StarText::WsHero, lang).to_owned()),
    }
}

pub(crate) fn value_ink(row: &CompareRow) -> u32 {
    match (&row.before, &row.after) {
        (CompareValue::Num(b), CompareValue::Num(a)) if a > b => tok::BOOST_INK,
        (CompareValue::Num(b), CompareValue::Num(a)) if a < b => tok::NERF_INK,
        (_, CompareValue::Off) => tok::SUBTLE,
        (CompareValue::Off, _) | (CompareValue::VanillaRareCap, CompareValue::Pct(_)) => tok::BOOST_INK,
        _ => tok::INK,
    }
}

impl TunerApp {
    pub(crate) fn render_live_unavailable(&self) -> AnyElement {
        let icon = div()
            .flex_none()
            .w(u(32.))
            .h(u(32.))
            .rounded(u(999.))
            .bg(c(tok::FILL))
            .flex()
            .items_center()
            .justify_center()
            .text_color(c(tok::MUTED))
            .child("◷");
        let detail = div()
            .flex_1()
            .min_w_0()
            .flex()
            .flex_col()
            .gap(u(4.))
            .child(card_title(text(StarText::PreviewLiveUnavailable, self.lang).to_owned(), None))
            .child(note(text(StarText::PreviewLiveDetail, self.lang).to_owned(), tok::INK))
            .child(note(text(StarText::PreviewLiveNeeds, self.lang).to_owned(), tok::MUTED));
        let states = card()
            .child(card_title(text(StarText::PreviewLiveStates, self.lang).to_owned(), None))
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .gap(u(4.))
                    .children(LIVE_STATES.map(|key| trait_tag(text(key, self.lang).to_owned(), TraitTone::Inherited))),
            );
        div()
            .flex()
            .flex_col()
            .gap(u(10.))
            .child(card().flex_row().items_start().gap(u(10.)).child(icon).child(detail))
            .child(states)
            .into_any_element()
    }

    pub(crate) fn render_result_card(&self, result: &CompareResult) -> AnyElement {
        let rejection = match result {
            CompareResult::AllZero => Some(field_text(FieldText::PreviewAllZero, self.lang).to_owned()),
            CompareResult::Rejected { slot, value, max } => Some(fill(
                StarText::PreviewRejected,
                self.lang,
                &[("slot", &slot.to_string()), ("value", &value.to_string()), ("max", &max.to_string())],
            )),
            _ => None,
        };
        if let Some(message) = rejection {
            return card().bg(c(tok::ERR_SOFT)).border_color(c(tok::ERR)).child(note(message, tok::ERR).font_weight(FontWeight::SEMIBOLD)).into_any_element();
        }
        let rows = match result {
            CompareResult::Rows(rows) => rows.clone(),
            _ => Vec::new(),
        };
        let clutch = result.clutch_rare_rate();
        let input = self.ws.compare.input(self.ws.compare.sample);
        let tier = sample_tier(&input, &self.config.star_flair).and_then(|t| star_tier_name(t, self.lang));
        let header = self.result_line(
            text(StarText::PreviewItem, self.lang).to_owned(),
            Some(text(StarText::PreviewSource, self.lang).to_owned()),
            field_text(FieldText::PreviewBefore, self.lang).to_owned(),
            field_text(FieldText::PreviewAfter, self.lang).into_any_element(),
            true,
        );
        card()
            .px(u(8.))
            .py(u(4.))
            .gap(u(0.))
            .when(result == &CompareResult::Paused, |d| d.opacity(0.38))
            .child(header)
            .children(rows.iter().filter(|r| r.kind != CompareRowKind::AttrTuning).map(|row| {
                let fresh_capped = row.is_fresh_engine_capped();
                let after = match &row.after {
                    CompareValue::Traits(tags) => trait_cell(tags, self.lang).into_any_element(),
                    other if fresh_capped => div()
                        .flex()
                        .items_center()
                        .gap(u(4.))
                        .child(
                            div()
                                .font_family(FONT_MONO)
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(c(value_ink(row)))
                                .child(value_text(other, self.lang)),
                        )
                        .child(
                            div()
                                .px(u(5.))
                                .py(u(1.))
                                .rounded(u(4.))
                                .bg(c(tok::BOOST_SOFT))
                                .text_size(u(10.))
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(c(tok::BOOST_INK))
                                .child("→100"),
                        )
                        .into_any_element(),
                    other => div().font_family(FONT_MONO).font_weight(FontWeight::SEMIBOLD).text_color(c(value_ink(row))).child(value_text(other, self.lang)).into_any_element(),
                };
                let before = match &row.before {
                    CompareValue::Traits(tags) if !tags.is_empty() => tags.iter().map(|t| player_trait_name(t.t, self.lang)).collect::<Vec<_>>().join(", "),
                    other => value_text(other, self.lang),
                };
                let source = row_source(row, tier, self.lang);
                let line = self.result_line(row_label(row.kind, self.lang).to_owned(), source, before, after, false);
                if fresh_capped {
                    line.child(note(field_text(FieldText::PreviewFreshCap, self.lang).to_owned(), tok::BOOST_INK).pl(u(6.)))
                } else {
                    match (row.kind, clutch) {
                        (CompareRowKind::RareRate, Some(rate)) => line.child(note(format!("{} {rate}%", field_text(FieldText::PreviewClutchRate, self.lang)), tok::MUTED).pl(u(6.))),
                        _ => line,
                    }
                }
            }))
            .into_any_element()
    }

    fn result_line(&self, label: String, source: Option<String>, before: String, after: AnyElement, head: bool) -> Div {
        div()
            .flex()
            .flex_col()
            .border_b_1()
            .border_color(c(if head { tok::LINE } else { tok::GRID }))
            .py(u(4.))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(u(6.))
                    .text_size(u(if head { 11. } else { 11.5 }))
                    .when(head, |d| d.font_weight(FontWeight::SEMIBOLD).text_color(c(tok::SUBTLE)))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .px(u(6.))
                            .flex()
                            .flex_col()
                            .child(label)
                            .children(source.map(|s| div().text_size(u(10.)).line_height(u(13.)).text_color(c(tok::SUBTLE)).child(s))),
                    )
                    .child(div().w(u(64.)).flex_none().text_right().font_family(FONT_MONO).text_color(c(tok::SUBTLE)).child(before))
                    .child(div().w(u(170.)).flex_none().px(u(6.)).flex().justify_end().child(after)),
            )
    }
}
