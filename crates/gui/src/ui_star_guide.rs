use crate::app::TunerApp;
use crate::compare_desk::DossierTab;
use crate::preview_samples::SAMPLES;
use crate::preview_vm::{CompareResult, CompareRowKind, CompareValue, sample_tier};
use crate::star_desk::{CellRef, STAR_TRAITS, StarField, cell_value, live_target_dimmed};
use crate::star_text::{StarText, field_guide, fill, star_draft_err, text};
use crate::star_text_fields::{FieldText, field_label, text as field_text};
use crate::tokens::{FONT_MONO, c, tok, u};
use crate::ui_compare::{row_label, sample_name, trait_cell, value_text};
use crate::ui_compare_result::value_ink;
use crate::ui_kit::{card, card_title, error_summary_box, note};
use crate::ui_star_table::range_text;
use crate::ws::Workspace;
use fm27_tuner_core::vocab::{player_trait_name, star_tier_label, star_tier_name};
use fm27_tuner_core::{Lang, STAR_ATTR_IDX_FLAIR, StarFlairConfig, StarTier};
use gpui::{AnyElement, Context, CursorStyle, Div, FontWeight, IntoElement, SharedString, div, prelude::*};

const SAMPLE_COLUMNS: [f32; 4] = [56., 66., 72., 84.];

impl TunerApp {
    pub(crate) fn star_dossier_title(&self) -> String {
        match (self.ws.compare.tab, self.ws.star.selected()) {
            (DossierTab::Compare, _) => text(StarText::PreviewTab, self.lang).to_owned(),
            (DossierTab::Guide, Some(cell)) => {
                let tier = cell.tier.select([StarTier::T1, StarTier::T2, StarTier::T3]);
                format!(
                    "{} · {}",
                    star_tier_name(tier, self.lang).unwrap_or_default(),
                    field_label(cell.field, self.lang)
                )
            }
            (DossierTab::Guide, None) => text(StarText::StarTitle, self.lang).to_owned(),
        }
    }

    pub(crate) fn star_dossier_sub(&self) -> Option<String> {
        match (self.ws.compare.tab, self.ws.star.selected()) {
            (DossierTab::Compare, _) => Some(text(StarText::PreviewSub, self.lang).to_owned()),
            (DossierTab::Guide, Some(cell)) => Some(self.field_bounds(cell)),
            (DossierTab::Guide, None) => None,
        }
    }

    fn field_bounds(&self, cell: CellRef) -> String {
        let defaults = StarFlairConfig::with_mode(self.config.star_flair.mode);
        let value = cell_value(&defaults, cell);
        let shown = match cell.field {
            StarField::CaRepRule => {
                let rule = if value != 0 { FieldText::StarAnd } else { FieldText::StarOr };
                field_text(rule, self.lang).to_owned()
            }
            StarField::Traits => {
                let names: Vec<&str> = STAR_TRAITS
                    .into_iter()
                    .filter(|t| value as u64 & t.bit() != 0)
                    .map(|t| player_trait_name(t, self.lang))
                    .collect();
                if names.is_empty() {
                    "—".to_owned()
                } else {
                    names.join(text(StarText::Separator, self.lang))
                }
            }
            _ => value.to_string(),
        };
        let default = format!("{} {shown}", text(StarText::FieldDefault, self.lang));
        match range_text(cell.field, self.lang) {
            Some(range) => format!("{} {range} · {default}", text(StarText::FieldRange, self.lang)),
            None => default,
        }
    }

    pub(crate) fn render_star_guide(&self, cx: &mut Context<Self>) -> AnyElement {
        let sf = &self.config.star_flair;
        let paused = self.ws.star.has_invalid_drafts(sf);
        let field_card = self.ws.star.selected().map(|cell| {
            let error = self.ws.star.draft_errors(sf).into_iter().find(|e| e.cell == cell);
            let timing = matches!(cell.field, StarField::FlairFloor | StarField::LiveTarget);
            let dimmed = cell.field == StarField::LiveTarget && live_target_dimmed(sf.mode);
            let [what, lower, higher] = field_guide(cell.field, self.lang);
            card()
                .child(card_title(text(StarText::GuideWhat, self.lang).to_owned(), None))
                .child(note(what.to_owned(), tok::INK))
                .children(error.map(|e| {
                    error_summary_box(
                        fill(StarText::FieldMax, self.lang, &[("max", &e.max.to_string())]),
                        vec![star_draft_err(&e, self.lang)],
                    )
                }))
                .child(guide_pair(
                    [
                        (StarText::GuideLower, lower, tok::NERF_SOFT, tok::NERF_INK),
                        (StarText::GuideHigher, higher, tok::BOOST_SOFT, tok::BOOST_INK),
                    ],
                    self.lang,
                ))
                .when(dimmed, |d| {
                    d.child(note(
                        fill(StarText::StarLiveOnly, self.lang, &[("mode", text(StarText::StarModeBeyond, self.lang))]),
                        tok::WARN,
                    ))
                })
                .when(timing, |d| d.child(note(text(StarText::StarTiming, self.lang).to_owned(), tok::MUTED)))
        });
        div()
            .flex()
            .flex_col()
            .gap(u(10.))
            .children(field_card)
            .when(paused, |d| {
                d.child(note(text(StarText::PreviewPaused, self.lang).to_owned(), tok::ERR).font_weight(FontWeight::SEMIBOLD))
            })
            .child(self.render_sample_tiers(cx).when(paused, |d| d.opacity(0.4)))
            .child(self.render_sample_summary().when(paused, |d| d.opacity(0.4)))
            .into_any_element()
    }

    fn render_sample_tiers(&self, cx: &mut Context<Self>) -> Div {
        let head = [
            field_text(FieldText::PreviewCa, self.lang).to_owned(),
            field_text(FieldText::PreviewRep, self.lang).to_owned(),
            format!("{} / {}", field_text(FieldText::PreviewBaseFlair, self.lang), field_text(FieldText::PreviewBaseTech, self.lang)),
            text(StarText::PreviewResult, self.lang).to_owned(),
        ];
        let header = sample_line(text(StarText::PreviewSample, self.lang).to_owned(), head.map(|h| div().line_height(u(13.)).child(h).into_any_element()))
            .border_color(c(tok::LINE))
            .text_size(u(11.))
            .font_weight(FontWeight::SEMIBOLD)
            .text_color(c(tok::SUBTLE));
        card()
            .gap(u(0.))
            .child(header)
            .children(SAMPLES.into_iter().map(|id| {
                let input = self.ws.compare.input(id);
                let flair = input.raw_attrs[STAR_ATTR_IDX_FLAIR];
                let tech = input.raw_attrs[fm27_tuner_core::STAR_ATTR_IDX_TECHNIQUE];
                let badge = sample_tier(&input, &self.config.star_flair)
                    .and_then(|t| star_tier_label(t, self.lang))
                    .map_or_else(|| tier_badge(text(StarText::PreviewNoTier, self.lang).to_owned(), false), |l| tier_badge(l.to_owned(), true));
                let cells = [
                    mono(input.ca.to_string()),
                    mono(input.current_rep.to_string()),
                    mono(format!("{flair} / {tech}")),
                    badge.into_any_element(),
                ];
                let on = self.ws.compare.sample == id;
                div()
                    .id(SharedString::from(format!("tier-sample-{id:?}")))
                    .relative()
                    .cursor(CursorStyle::PointingHand)
                    .when(on, |d| {
                        d.bg(c(tok::PRIMARY_SOFT))
                            .child(div().absolute().left_0().top_0().bottom_0().w(u(3.)).bg(c(tok::PRIMARY)))
                    })
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.commit_active_edit_buffer();
                        this.ws.compare.sample = id;
                        cx.notify();
                    }))
                    .child(sample_line(sample_name(id, self.lang).to_owned(), cells).text_size(u(12.)))
            }))
    }

    fn render_sample_summary(&self) -> Div {
        let id = self.ws.compare.sample;
        let rows = match self.star_preview(id) {
            CompareResult::Rows(rows) => rows,
            _ => Vec::new(),
        };
        let kinds = [CompareRowKind::BaseFlair, CompareRowKind::Traits, CompareRowKind::LiveTarget];
        card()
            .bg(c(tok::SURFACE_SUBTLE))
            .child(card_title(
                sample_name(id, self.lang).to_owned(),
                Some(text(StarText::PreviewSrcTarget, self.lang).to_owned()),
            ))
            .children(rows.into_iter().filter(|r| kinds.contains(&r.kind)).map(|row| {
                let value = match (&row.before, &row.after) {
                    (_, CompareValue::Traits(tags)) => trait_cell(tags, self.lang).into_any_element(),
                    (CompareValue::Num(b), CompareValue::Num(a)) if row.kind == CompareRowKind::BaseFlair => div()
                        .flex()
                        .gap(u(4.))
                        .child(format!("{b} →"))
                        .child(div().font_weight(FontWeight::BOLD).text_color(c(value_ink(&row))).child(a.to_string()))
                        .into_any_element(),
                    (_, after) => div().child(value_text(after, self.lang)).into_any_element(),
                };
                div()
                    .flex()
                    .justify_between()
                    .gap(u(10.))
                    .text_size(u(11.5))
                    .child(div().flex_none().text_color(c(tok::MUTED)).child(row_label(row.kind, self.lang)))
                    .child(div().font_family(FONT_MONO).flex().justify_end().child(value))
            }))
    }

    pub(crate) fn render_star_active_card(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let shown = self.selected_id == STAR_ATTR_IDX_FLAIR as i32 && self.config.star_flair.is_enabled();
        shown.then(|| {
            card()
                .bg(c(tok::ROLL_SOFT))
                .border_color(c(tok::ROLL))
                .child(
                    card_title(
                        format!("✦ {}", text(StarText::StarActiveCard, self.lang)),
                        Some(text(StarText::AppliesAllNarrow, self.lang).to_owned()),
                    )
                    .text_color(c(tok::ROLL_INK)),
                )
                .child(note(text(StarText::StarCurveNote, self.lang).to_owned(), tok::INK))
                .child(
                    div().flex().child(
                        div()
                            .id("star-card-open")
                            .h(u(24.))
                            .px(u(8.))
                            .rounded(u(6.))
                            .border_1()
                            .border_color(c(tok::LINE_STRONG))
                            .bg(c(tok::SURFACE))
                            .hover(|s| s.border_color(c(tok::PRIMARY)))
                            .text_size(u(11.))
                            .flex()
                            .items_center()
                            .cursor(CursorStyle::PointingHand)
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.switch_workspace(Workspace::Star);
                                cx.notify();
                            }))
                            .child(text(StarText::OpenStars, self.lang)),
                    ),
                )
                .into_any_element()
        })
    }
}

fn sample_line(name: String, cells: [AnyElement; 4]) -> Div {
    div()
        .flex()
        .items_center()
        .gap(u(4.))
        .py(u(4.))
        .px(u(6.))
        .border_b_1()
        .border_color(c(tok::GRID))
        .child(div().flex_1().min_w_0().child(name))
        .children(cells.into_iter().zip(SAMPLE_COLUMNS).map(|(cell, w)| div().w(u(w)).flex_none().child(cell)))
}

fn mono(value: String) -> AnyElement {
    div().font_family(FONT_MONO).child(value).into_any_element()
}

fn tier_badge(label: String, tiered: bool) -> Div {
    div().flex().child(
        div()
            .px(u(6.))
            .py(u(1.))
            .rounded(u(999.))
            .bg(c(if tiered { tok::ROLL_SOFT } else { tok::FILL }))
            .text_color(c(if tiered { tok::ROLL_INK } else { tok::MUTED }))
            .text_size(u(10.5))
            .font_weight(FontWeight::SEMIBOLD)
            .whitespace_nowrap()
            .child(label),
    )
}

fn guide_pair(parts: [(StarText, &'static str, u32, u32); 2], lang: Lang) -> Div {
    div().flex().gap(u(6.)).children(parts.map(|(head, body, bg, ink)| {
        div()
            .flex_1()
            .min_w_0()
            .px(u(8.))
            .py(u(6.))
            .rounded(u(6.))
            .bg(c(bg))
            .text_color(c(ink))
            .text_size(u(11.))
            .line_height(u(15.5))
            .child(div().text_size(u(10.5)).font_weight(FontWeight::BOLD).child(text(head, lang)))
            .child(body)
    }))
}
