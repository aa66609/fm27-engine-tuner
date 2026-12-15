use crate::app::TunerApp;
use crate::compare_desk::{DossierTab, SAMPLE_FIELDS, SampleField};
use crate::preview_samples::{SAMPLES, SampleId};
use crate::preview_vm::{CompareResult, CompareRowKind, CompareValue, TraitTag, compare};
use crate::star_desk::StepKind;
use crate::star_text::{StarText, text};
use crate::star_text_fields::{FieldText, text as field_text};
use crate::tokens::{FONT_MONO, c, tok, u};
use crate::ui_kit::{StepView, TraitTone, card, card_title, note, trait_tag, trait_tags};
use crate::ui_ws_switch::dossier_frame;
use fm27_tuner_core::Lang;
use fm27_tuner_core::vocab::player_trait_name;
use gpui::{AnyElement, Context, CursorStyle, Div, FontWeight, IntoElement, SharedString, div, prelude::*};

pub(crate) fn sample_name(id: SampleId, lang: Lang) -> &'static str {
    let key = match id {
        SampleId::Regular => FieldText::PreviewRegular,
        SampleId::OneStar => FieldText::StarTierOne,
        SampleId::TwoStar => FieldText::StarTierTwo,
        SampleId::ThreeStar => FieldText::StarTierThree,
    };
    field_text(key, lang)
}

pub(crate) fn row_label(kind: CompareRowKind, lang: Lang) -> &'static str {
    let key = match kind {
        CompareRowKind::Technique => FieldText::PreviewTechnique,
        CompareRowKind::BaseFlair => FieldText::PreviewBaseFlair,
        CompareRowKind::Traits => FieldText::PreviewTraits,
        CompareRowKind::LiveTarget => FieldText::LiveTarget,
        CompareRowKind::FlairBand => FieldText::PreviewFlairBand,
        CompareRowKind::ClutchBand => FieldText::PreviewClutchBand,
        CompareRowKind::RareRate => FieldText::PreviewRareRate,
        CompareRowKind::AttrTuning => FieldText::PreviewAttrTuning,
    };
    field_text(key, lang)
}

pub(crate) fn value_text(value: &CompareValue, lang: Lang) -> String {
    match value {
        CompareValue::Num(n) => n.to_string(),
        CompareValue::Band(lo, hi) => format!("{lo}–{hi}"),
        CompareValue::Pct(p) => format!("{p}%"),
        CompareValue::VanillaRareCap => "≤33%".to_owned(),
        CompareValue::HeroTakesOver => text(StarText::PreviewHeroTakesOver, lang).to_owned(),
        CompareValue::RemapApplied => field_text(FieldText::PreviewRemapApplied, lang).to_owned(),
        CompareValue::RemapSkippedScope => field_text(FieldText::PreviewRemapSkipped, lang).to_owned(),
        CompareValue::Off | CompareValue::Traits(_) => "—".to_owned(),
    }
}

pub(crate) fn trait_cell(tags: &[TraitTag], lang: Lang) -> Div {
    trait_tags(
        tags.iter()
            .map(|tag| {
                let tone = match (tag.conditional, tag.inherited) {
                    (true, _) => TraitTone::Conditional,
                    (_, true) => TraitTone::Inherited,
                    _ => TraitTone::Granted,
                };
                let plus = if matches!(lang, Lang::En | Lang::Ko) { "+" } else { "＋" };
                let prefix = if tag.added { plus } else { "" };
                let suffix = if tag.conditional { "*" } else { "" };
                trait_tag(format!("{prefix}{}{suffix}", player_trait_name(tag.t, lang)), tone)
            })
            .collect(),
    )
}

impl TunerApp {
    pub(crate) fn star_preview(&self, id: SampleId) -> CompareResult {
        let paused = self.ws.star.has_invalid_drafts(&self.config.star_flair);
        compare(&self.ws.compare.input(id), &self.config, self.ws.hero.config(), paused)
    }

    pub(crate) fn render_star_dossier(&self, cx: &mut Context<Self>) -> AnyElement {
        let tab = self.ws.compare.tab;
        let tab_btn = |key: StarText, target: DossierTab, cx: &mut Context<Self>| {
            self.render_tab_btn(
                SharedString::from(format!("dz-tab-{target:?}")),
                text(key, self.lang).to_owned(),
                tab == target,
                cx.listener(move |this, _, _, cx| {
                    this.commit_active_edit_buffer();
                    this.ws.compare.tab = target;
                    cx.notify();
                }),
            )
        };
        let head = div()
            .flex_none()
            .px(u(14.))
            .py(u(10.))
            .border_b_1()
            .border_color(c(tok::LINE))
            .flex()
            .flex_col()
            .gap(u(2.))
            .child(div().text_size(u(15.5)).font_weight(FontWeight::BOLD).child(self.star_dossier_title()))
            .children(self.star_dossier_sub().map(|sub| note(sub, tok::MUTED)))
            .child(
                div()
                    .mt(u(6.))
                    .flex()
                    .gap(u(6.))
                    .child(tab_btn(StarText::ExplainTab, DossierTab::Guide, cx))
                    .child(tab_btn(StarText::PreviewTab, DossierTab::Compare, cx)),
            );
        let body = match tab {
            DossierTab::Guide => self.render_star_guide(cx),
            DossierTab::Compare => self.render_compare_tab(cx),
        };
        dossier_frame()
            .child(head)
            .child(
                div()
                    .id(SharedString::from(format!("dz-star-{tab:?}")))
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .px(u(14.))
                    .py(u(10.))
                    .flex()
                    .flex_col()
                    .gap(u(10.))
                    .child(body),
            )
            .into_any_element()
    }

    fn render_compare_tab(&self, cx: &mut Context<Self>) -> AnyElement {
        let live = self.ws.compare.live;
        let source = |key: StarText, value: bool, cx: &mut Context<Self>| {
            div()
                .id(SharedString::from(format!("dz-src-{value}")))
                .flex_1()
                .h(u(26.))
                .rounded(u(6.))
                .flex()
                .items_center()
                .justify_center()
                .text_size(u(11.5))
                .cursor(CursorStyle::PointingHand)
                .when(live == value, |d| d.bg(c(tok::SURFACE)).text_color(c(tok::PRIMARY)).font_weight(FontWeight::SEMIBOLD))
                .when(live != value, |d| d.text_color(c(tok::MUTED)).hover(|s| s.text_color(c(tok::INK))))
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.commit_active_edit_buffer();
                    this.ws.compare.live = value;
                    cx.notify();
                }))
                .child(text(key, self.lang))
        };
        let seg = div()
            .p(u(2.))
            .rounded(u(8.))
            .bg(c(tok::FILL))
            .flex()
            .child(source(StarText::PreviewSrcTarget, false, cx))
            .child(source(StarText::PreviewSrcLive, true, cx));
        let body = if live {
            self.render_live_unavailable()
        } else {
            self.render_projection(cx)
        };
        div().flex().flex_col().gap(u(10.)).child(seg).child(body).into_any_element()
    }

    fn render_projection(&self, cx: &mut Context<Self>) -> AnyElement {
        let result = self.star_preview(self.ws.compare.sample);
        let paused = result == CompareResult::Paused;
        let remap = match &result {
            CompareResult::Rows(rows) => rows.iter().find(|r| r.kind == CompareRowKind::AttrTuning).map(|r| r.after.clone()),
            _ => None,
        };
        let inputs = card()
            .child(card_title(text(StarText::PreviewSamples, self.lang).to_owned(), None))
            .child(self.render_sample_pills(cx))
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .gap(u(8.))
                    .children(SAMPLE_FIELDS.into_iter().map(|f| self.render_sample_input(f, cx)))
                    .child(self.sample_slot(field_text(FieldText::PreviewUid, self.lang), div().h(u(26.)).flex().items_center().font_family(FONT_MONO).text_color(c(tok::SUBTLE)).child("—").into_any_element())),
            )
            .child(self.render_match_kind(remap, cx));
        div()
            .flex()
            .flex_col()
            .gap(u(10.))
            .when(paused, |d| d.child(note(text(StarText::PreviewPaused, self.lang).to_owned(), tok::ERR).font_weight(FontWeight::SEMIBOLD)))
            .child(inputs.when(paused, |d| d.opacity(0.38)))
            .child(self.render_result_card(&result))
            .child(note(text(StarText::PreviewStaticNote, self.lang).to_owned(), tok::MUTED))
            .into_any_element()
    }

    pub(crate) fn render_sample_pills(&self, cx: &mut Context<Self>) -> AnyElement {
        div()
            .flex()
            .flex_wrap()
            .gap(u(4.))
            .children(SAMPLES.into_iter().map(|id| {
                let on = self.ws.compare.sample == id;
                div()
                    .id(SharedString::from(format!("sample-{id:?}")))
                    .h(u(26.))
                    .px(u(9.))
                    .rounded(u(999.))
                    .border_1()
                    .text_size(u(11.5))
                    .flex()
                    .items_center()
                    .cursor(CursorStyle::PointingHand)
                    .when(on, |d| d.bg(c(tok::PRIMARY_SOFT)).border_color(c(tok::PRIMARY)).text_color(c(tok::PRIMARY)).font_weight(FontWeight::SEMIBOLD))
                    .when(!on, |d| d.bg(c(tok::SURFACE)).border_color(c(tok::LINE)).hover(|s| s.border_color(c(tok::PRIMARY))))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.commit_active_edit_buffer();
                        this.ws.compare.sample = id;
                        cx.notify();
                    }))
                    .child(sample_name(id, self.lang))
            }))
            .into_any_element()
    }

    fn sample_slot(&self, label: &str, control: AnyElement) -> Div {
        div()
            .w(u(122.))
            .flex()
            .flex_col()
            .gap(u(2.))
            .child(div().text_size(u(10.5)).text_color(c(tok::SUBTLE)).whitespace_nowrap().child(label.to_owned()))
            .child(control)
    }

    fn render_sample_input(&self, field: SampleField, cx: &mut Context<Self>) -> Div {
        let label = field_text(
            match field {
                SampleField::Ca => FieldText::PreviewCa,
                SampleField::Pa => FieldText::PreviewPa,
                SampleField::Rep => FieldText::PreviewRep,
                SampleField::Flair => FieldText::PreviewBaseFlair,
                SampleField::Tech => FieldText::PreviewBaseTech,
            },
            self.lang,
        );
        let desk = &self.ws.compare;
        let view = StepView {
            id: SharedString::from(format!("sample-step-{field:?}")),
            text: desk.value(field).to_string(),
            placeholder: false,
            editing: false,
            typable: false,
            selected: false,
            changed: false,
            error: false,
            can_down: desk.can_step(field, StepKind::Down),
            can_up: desk.can_step(field, StepKind::Up),
        };
        let step = move |kind: StepKind| {
            move |this: &mut Self, _: &gpui::MouseDownEvent, _: &mut gpui::Window, cx: &mut Context<Self>| {
                this.commit_active_edit_buffer();
                this.ws.compare.step(field, kind);
                cx.notify();
            }
        };
        let control = self.render_step_field(view, step(StepKind::Down), step(StepKind::Up), |_, _, _, _| {}, cx);
        self.sample_slot(label, control)
    }

    fn render_match_kind(&self, remap: Option<CompareValue>, cx: &mut Context<Self>) -> Div {
        let watched = self.ws.compare.watched;
        let option = |key: StarText, value: bool, cx: &mut Context<Self>| {
            div()
                .id(SharedString::from(format!("match-kind-{value}")))
                .h(u(22.))
                .px(u(12.))
                .rounded(u(6.))
                .flex()
                .items_center()
                .text_size(u(11.5))
                .whitespace_nowrap()
                .cursor(CursorStyle::PointingHand)
                .when(watched == value, |d| d.bg(c(tok::SURFACE)).text_color(c(tok::PRIMARY)).font_weight(FontWeight::SEMIBOLD))
                .when(watched != value, |d| d.text_color(c(tok::MUTED)))
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.commit_active_edit_buffer();
                    this.ws.compare.watched = value;
                    cx.notify();
                }))
                .child(text(key, self.lang))
        };
        div()
            .flex()
            .flex_wrap()
            .items_center()
            .gap(u(8.))
            .child(
                div()
                    .p(u(2.))
                    .rounded(u(8.))
                    .bg(c(tok::FILL))
                    .flex()
                    .child(option(StarText::PreviewMatchWatched, true, cx))
                    .child(option(StarText::PreviewMatchNot, false, cx)),
            )
            .children(remap.map(|value| {
                div()
                    .flex()
                    .gap(u(4.))
                    .text_size(u(11.))
                    .text_color(c(tok::MUTED))
                    .child(row_label(CompareRowKind::AttrTuning, self.lang))
                    .child(div().font_weight(FontWeight::BOLD).text_color(c(tok::PRIMARY)).child(value_text(&value, self.lang)))
            }))
    }
}
