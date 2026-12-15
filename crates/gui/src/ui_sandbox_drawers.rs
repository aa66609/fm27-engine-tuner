use crate::app::TunerApp;
use crate::sandbox_deck_state::SandboxDrawer;
use crate::sandbox_desk::SandboxDossierTab;
use crate::sandbox_text::{SandboxText, text};
use crate::stage25d::{IconKind, icon_canvas};
use crate::stage_text::{StageText, stext};
use crate::tokens::{FONT_MONO, c, floating_shadow_scaled, tok, u};
use crate::ui_kit::{card, card_title};
use crate::ui_sandbox_radar_chart::scenario_radar_chart;
use fm27_sandbox::sim::ScenarioPreviewRow;
use fm27_tuner_core::Lang;
use gpui::{AnyElement, Context, CursorStyle, Div, FontWeight, IntoElement, SharedString, div, prelude::*, relative};

pub(crate) fn share_meter(fraction: f32, color: u32, height: f32) -> Div {
    div().w_full().h(u(height)).rounded(u(999.)).bg(c(tok::TRACK)).overflow_hidden()
        .child(div().h_full().w(relative(fraction.clamp(0., 1.))).rounded(u(999.)).bg(c(color)))
}

pub(crate) fn gate_pill(gate: Option<u8>) -> Div {
    div().flex_none().px(u(5.)).rounded(u(4.)).font_family(FONT_MONO).text_size(u(10.))
        .font_weight(FontWeight::BOLD).bg(c(if gate.is_some() { tok::GOLD_SOFT } else { tok::FILL }))
        .text_color(c(if gate.is_some() { tok::GOLD_INK } else { tok::MUTED }))
        .child(gate.map_or_else(|| "=".to_owned(), |g| format!("G{g}")))
}

fn scenario_score(value: f32, color: u32, ink: u32) -> Div {
    div().flex_1().min_w_0().flex().gap(u(4.)).items_center()
        .child(div().flex_1().child(share_meter(value / 100., color, 5.)))
        .child(div().font_family(FONT_MONO).text_color(c(ink)).child(format!("{value:.0}")))
}

fn scenario_comparisons(rows: &[ScenarioPreviewRow], active_id: &str, lang: Lang, cx: &mut Context<TunerApp>) -> Div {
    let panel = card().py(u(6.)).gap(u(3.)).child(card_title(
        stext(StageText::ScenarioAll8Bars, lang).to_owned(),
        Some(format!("{} {}/8", text(SandboxText::DivergedChip, lang), rows.iter().filter(|r| r.divergent).count())),
    ));
    if rows.is_empty() {
        return panel.child(div().text_size(u(11.)).text_color(c(tok::MUTED)).child(text(SandboxText::Computing, lang)));
    }
    panel.children(rows.iter().map(|r| {
        let id = r.id.clone();
        let active = id == active_id;
        let tag = format!("1v{} · {}", r.defender_count, r.danger_zone.label(lang));
        let outcome = |label: &str, fg, bg| div().px(u(4.)).rounded(u(4.)).bg(c(bg)).text_color(c(fg)).child(label.to_owned());
        div().id(SharedString::from(format!("dr-sc8-{id}")))
            .px(u(7.)).py(u(4.)).rounded(u(7.)).border_1().text_size(u(10.5))
            .bg(c(if active { tok::GOLD_SOFT } else { tok::SURFACE_SUBTLE }))
            .border_color(c(if active { tok::GOLD } else { tok::LINE }))
            .hover(|s| s.border_color(c(tok::GOLD))).cursor(CursorStyle::PointingHand)
            .on_click(cx.listener(move |this, _, _, cx| this.sandbox_select_scenario(&id, cx)))
            .flex().flex_wrap().items_center().gap(u(4.)).line_height(u(16.))
            .child(div().flex_1().min_w(u(258.)).flex().items_center().gap(u(6.))
                .child(outcome(&r.badge, tok::DEF_INK, tok::DEF_SOFT).font_weight(FontWeight::BOLD))
                .child(div().flex_1().min_w_0().truncate().text_size(u(11.)).font_weight(FontWeight::SEMIBOLD).child(r.label.clone()))
                .child(div().text_color(c(tok::MUTED)).child(tag)))
            .child(div().flex_1().min_w(u(250.)).flex().items_center().gap(u(5.))
                .child(scenario_score(r.vanilla_success_pct, tok::NERF, tok::NERF_INK))
                .child(scenario_score(r.tuned_success_pct, tok::PRIMARY, tok::PRIMARY))
                .child(outcome(&r.vanilla_short, tok::NERF_INK, tok::NERF_SOFT))
                .child("→")
                .child(outcome(&r.tuned_short, tok::PRIMARY, tok::PRIMARY_SOFT))
                .child(gate_pill(r.first_divergent_gate)))
    }))
}

impl TunerApp {
    fn drawer_header(&self, tab: SandboxDrawer, cx: &mut Context<Self>) -> Div {
        let lang = self.lang;
        let tabs = [
            ("dr-t-scn", SandboxDrawer::ScenarioRadar, IconKind::IconCompass, StageText::DrawerTabRadar),
            ("dr-t-st", SandboxDrawer::Stats10k, IconKind::IconEqualizer, StageText::DrawerTabStats),
            ("dr-t-pt", SandboxDrawer::PatchHidden, IconKind::IconStar, StageText::DrawerTabHidden),
        ];
        let seed = format!("{} #{:08X}", stext(StageText::SeedLabel, lang), self.ws.sandbox.run.seed);
        let meta = || div().px(u(8.)).py(u(3.)).rounded(u(999.)).whitespace_nowrap();
        div().relative().flex_none().h(u(46.)).pt(u(6.)).px(u(12.)).border_b_1().border_color(c(tok::LINE))
            .flex().items_center().gap(u(4.)).text_size(u(11.5))
            .child(div().absolute().top(u(4.)).left(relative(0.5)).ml(u(-18.)).w(u(36.)).h(u(4.)).rounded(u(999.)).bg(c(tok::LINE_STRONG)))
            .children(tabs.into_iter().map(|(id, target, icon, key)| {
                let on = tab == target;
                let ink = if on { tok::PRIMARY } else { tok::MUTED };
                div().id(id).h(u(30.)).px(u(10.)).rounded(u(8.)).text_color(c(ink))
                    .when(on, |d| d.bg(c(tok::PRIMARY_SOFT)).font_weight(FontWeight::BOLD))
                    .when(!on, |d| d.hover(|s| s.bg(c(tok::RAIL)).text_color(c(tok::INK))))
                    .flex().items_center().gap(u(6.)).whitespace_nowrap().cursor(CursorStyle::PointingHand)
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.ws.sandbox.deck.overlays.drawer = Some(target);
                        if target == SandboxDrawer::PatchHidden { this.refresh_sianim_disk_status(cx); }
                        cx.notify();
                    }))
                    .child(icon_canvas(icon, 14., ink)).child(stext(key, lang))
            }))
            .child(div().flex_1().flex().justify_end().gap(u(8.)).pr(u(8.))
                .child(meta().bg(c(tok::PRIMARY_SOFT)).text_color(c(tok::PRIMARY)).child(stext(StageText::TenKSimMeta, lang)))
                .child(meta().bg(c(tok::RAIL)).text_color(c(tok::MUTED)).font_family(FONT_MONO).child(seed)))
            .child(div().id("dr-close").p(u(6.)).rounded(u(7.)).border_1().border_color(c(tok::LINE))
                .hover(|s| s.bg(c(tok::RAIL))).cursor(CursorStyle::PointingHand)
                .on_click(cx.listener(|this, _, _, cx| { this.ws.sandbox.deck.overlays.drawer = None; cx.notify(); }))
                .child(icon_canvas(IconKind::IconChevronDown, 16., tok::INK)))
    }

    fn scenario_drawer(&self, cx: &mut Context<Self>) -> Div {
        let rows = &self.ws.sandbox.deck.scenario_previews;
        let id = &self.ws.sandbox.scenario.preset_id;
        div().w_full().min_w(u(950.)).flex().gap(u(12.)).items_start()
            .child(card().w(u(274.)).px(u(6.)).bg(c(tok::SURFACE_SUBTLE))
                .child(div().text_center().font_weight(FontWeight::BOLD).text_size(u(11.5)).child(text(SandboxText::AccScenario, self.lang)))
                .child(self.render_scenario_acc_compact(cx)))
            .child(scenario_radar_chart(rows, id, self.lang).w(u(286.)))
            .child(div().flex_1().min_w_0().child(scenario_comparisons(rows, id, self.lang, cx)))
    }

    fn hidden_drawer(&self, cx: &mut Context<Self>) -> Div {
        let expanded = self.ws.sandbox.dossier_tab == SandboxDossierTab::Patch;
        let diff = div().id("dr-diff-toggle").p(u(8.)).rounded(u(7.)).bg(c(tok::RAIL))
            .flex().items_center().gap(u(6.)).text_size(u(11.5)).cursor(CursorStyle::PointingHand)
            .on_click(cx.listener(move |this, _, _, cx| {
                this.ws.sandbox.dossier_tab = if expanded { SandboxDossierTab::Stats } else { SandboxDossierTab::Patch };
                cx.notify();
            }))
            .child(if expanded { "▾" } else { "▸" }).child(text(SandboxText::TabPatch, self.lang));
        div().w_full().min_w(u(960.)).flex().gap(u(12.)).items_start()
            .child(div().flex_1().min_w_0().child(self.render_sandbox_hidden_acc(cx)))
            .child(div().w(u(338.)).flex_none().flex().flex_col().gap(u(8.))
                .child(diff).when(expanded, |d| d.child(self.render_sandbox_diff_tab(cx)))
                .child(self.render_sandbox_weights_acc(cx)))
    }

    pub(crate) fn render_sandbox_slide_drawer(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let tab = self.ws.sandbox.deck.overlays.drawer?;
        let content = match tab {
            SandboxDrawer::ScenarioRadar => self.scenario_drawer(cx).into_any_element(),
            SandboxDrawer::Stats10k => self.render_stats_tab(cx),
            SandboxDrawer::PatchHidden => self.hidden_drawer(cx).into_any_element(),
        };
        Some(div().id("deck-drawer-panel").occlude().absolute().left(u(8.)).right(u(8.)).bottom(u(80.))
            .h(u(354.)).rounded(u(10.)).bg(c(tok::SURFACE)).border_1().border_color(c(tok::LINE_STRONG))
            .shadow(floating_shadow_scaled(self.last_scale_out.effective_scale)).flex().flex_col().overflow_hidden()
            .child(self.drawer_header(tab, cx))
            .on_scroll_wheel(|_, _, cx| cx.stop_propagation())
            .child(div().id(SharedString::from(format!("deck-dr-scroll-{tab:?}")))
                .flex_1().min_h_0().overflow_scroll().p(u(10.)).child(content))
            .into_any_element())
    }
}
