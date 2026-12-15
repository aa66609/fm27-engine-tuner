use crate::app::TunerApp;
use crate::i18n::{Lang, attr_name};
use crate::sandbox_deck_state::{ComparisonMode, SandboxDrawer, SandboxPopover};
use crate::sandbox_desk::{SandboxPlaybackState, SandboxPlayerState};
use crate::sandbox_text::{SandboxText, text};
use crate::stage25d::{IconKind, icon_canvas};
use crate::stage_text::{StageText, stext};
use crate::tokens::{FONT_MONO, c, tok, u};
use crate::ui_sandbox_theater::frame;
use fm27_sandbox::sim::{
    EffectiveStarPlan, PlayerEvalInput, ResolvedPlayerState, live_scenario_badge, resolve_player_state, scenario_preset_by_id,
};
use fm27_tuner_core::vocab::hero_preset_name;
use gpui::{
    AnyElement, Context, CursorStyle, Div, FontWeight, SharedString, div, linear_color_stop,
    linear_gradient, prelude::*,
};

fn chip(label: impl Into<SharedString>, bg: u32, ink: u32) -> Div {
    div().h(u(17.)).px(u(5.)).rounded(u(999.)).bg(c(bg)).flex().items_center().gap(u(3.))
        .text_size(u(10.)).line_height(u(13.)).text_color(c(ink)).font_weight(FontWeight::SEMIBOLD)
        .whitespace_nowrap().child(label.into())
}

fn player_stats(player: &SandboxPlayerState, ink: u32, lang: Lang) -> Div {
    div().flex_none().flex().gap(u(3.)).children([41, 16, 38].map(|id| {
        div().min_w(u(33.)).flex().flex_col().items_center().gap(u(2.))
            .child(div().font_family(FONT_MONO).text_size(u(19.)).line_height(u(20.))
                .font_weight(FontWeight::BOLD).text_color(c(ink)).child(player.attr_value(id).to_string()))
            .child(div().text_size(u(10.)).whitespace_nowrap().text_color(c(tok::MUTED)).child(attr_name(id, lang)))
    }))
}

impl TunerApp {
    pub(crate) fn sandbox_tuned_player_state(&self) -> ResolvedPlayerState {
        let sbx = &self.ws.sandbox;
        let right = sbx.effective_right_player();
        let (levers, hero, target) = sbx.what_if.overrides.resolve_effective(
            &self.config, self.ws.hero.config().unwrap_or(&Default::default()), &right.hero_target,
        );
        resolve_player_state(&PlayerEvalInput {
            profile: &right.profile, levers: &levers, hero: Some(&hero), hero_target: &target,
            is_watched_match: sbx.what_if.is_watched_match,
        })
    }

    fn tuned_mod_chips(&self) -> Vec<Div> {
        let lang = self.lang;
        let tun_p = self.sandbox_tuned_player_state();
        let gate = stext(StageText::StarGateLabel, lang);
        let mut chips = vec![if tun_p.star_gate_applied {
            chip(gate, tok::PRIMARY_SOFT, tok::PRIMARY)
        } else {
            chip(gate, tok::RAIL, tok::MUTED).line_through()
        }];
        if tun_p.effective_plan == EffectiveStarPlan::BeyondCap {
            chips.push(chip(stext(StageText::RecipeBeyondCap, lang), tok::BOOST_SOFT, tok::BOOST_INK));
        }
        if tun_p.hero_mode_applied && let Some(hp) = tun_p.hero_preset {
            chips.push(chip(hero_preset_name(hp, lang), tok::GOLD_SOFT, tok::GOLD_INK));
        }
        chips
    }

    fn player_identity(&self, player: &SandboxPlayerState, tuned: bool) -> Div {
        let lang = self.lang;
        let p = &player.profile;
        let row = || div().max_w_full().min_w_0().flex().items_center().gap(u(4.))
            .when(tuned, |d| d.flex_row_reverse());
        let title = text(if tuned { SandboxText::PodTuned } else { SandboxText::PodVanilla }, lang);
        let heading = row().child(div().flex_none().text_size(u(12.)).line_height(u(16.))
            .font_weight(FontWeight::BOLD).text_color(c(tok::INK)).child(title))
            .when(tuned, |d| d.children(self.tuned_mod_chips()))
            .when(!tuned, |d| d.child(chip(stext(StageText::VanillaLockBadge, lang), tok::RAIL, tok::MUTED)
                .flex_row_reverse().child(icon_canvas(IconKind::IconLock, 10., tok::MUTED))));
        let picker = row().w_full().h(u(21.)).px(u(7.)).rounded(u(999.)).bg(c(tok::SURFACE))
            .border_1().border_color(c(tok::LINE_STRONG)).overflow_hidden()
            .child(div().flex_1().min_w_0().truncate().text_size(u(11.5)).font_weight(FontWeight::BOLD)
                .when(tuned, |d| d.text_right()).text_color(c(tok::INK)).child(player.display_name(lang)))
            .child(icon_canvas(IconKind::IconChevronDown, 12., tok::SUBTLE));
        let follow = tuned && self.ws.sandbox.deck.comparison_mode == ComparisonMode::SamePlayer;
        let hidden_n = if tuned { self.ws.sianim_patch.resolved_hidden_clips().len() } else { 0 };
        let meta = format!("CA {} · {} {}", p.ca, text(SandboxText::RepLbl, lang), p.reputation);
        div().flex_1().min_w_0().flex().flex_col().gap(u(2.)).items_start()
            .when(tuned, |d| d.items_end()).child(heading)
            .child(picker)
            .child(row().child(div().min_w_0().truncate().font_family(FONT_MONO).text_size(u(10.5))
                .line_height(u(15.)).text_color(c(tok::MUTED)).child(meta))
                .when(follow, |d| d.child(chip(stext(StageText::FollowLeftBadge, lang), tok::NERF_SOFT, tok::NERF_INK)))
                .when(p.is_goalkeeper, |d| d.child(chip("GK", tok::FILL, tok::MUTED)))
                .when(hidden_n > 0, |d| {
                    let label = self.t("隱藏", "隐藏", "Hidden", "숨김", "隠し");
                    d.child(chip(format!("{label} +{hidden_n}"), tok::ROLL_SOFT, tok::ROLL_INK))
                }))
    }

    fn duel_card(&self, tuned: bool, cx: &mut Context<Self>) -> AnyElement {
        let sbx = &self.ws.sandbox;
        let (id, target, player, accent, soft) = if tuned {
            ("deck-right-card", SandboxPopover::RightPlayer, sbx.effective_right_player(), tok::PRIMARY, tok::PRIMARY_SOFT)
        } else {
            ("deck-left-card", SandboxPopover::LeftPlayer, &sbx.player, tok::NERF, tok::NERF_SOFT)
        };
        let open = sbx.deck.overlays.popover == Some(target);
        let fill = linear_gradient(if tuned { 270. } else { 90. },
            linear_color_stop(c(soft), 0.), linear_color_stop(c(tok::SURFACE), 0.94));
        div().id(id).relative().flex_1().min_w_0().h(u(68.)).px(u(11.)).rounded(u(7.)).overflow_hidden()
            .bg(fill).when(open, |d| d.bg(c(soft)))
            .border_1().border_color(c(if open { accent } else { tok::LINE }))
            .hover(move |s| s.border_color(c(accent))).cursor(CursorStyle::PointingHand)
            .flex().items_center().gap(u(9.)).when(tuned, |d| d.flex_row_reverse())
            .on_click(cx.listener(move |this, _, _, cx| {
                this.ws.sandbox.deck.overlays.toggle_popover(target);
                cx.notify();
            }))
            .child(div().absolute().top_0().left_0().right_0().h(u(2.)).bg(c(if tuned { tok::GOLD } else { accent })))
            .child(div().absolute().top_0().bottom_0().w(u(2.)).bg(c(accent))
                .map(|d| if tuned { d.right_0() } else { d.left_0() }))
            .child(self.player_identity(player, tuned))
            .child(player_stats(player, if tuned { accent } else { tok::NERF_INK }, self.lang))
            .into_any_element()
    }

    fn duel_status_badge(&self) -> Div {
        let run = &self.ws.sandbox.run;
        let lang = self.lang;
        let (label, bg, border, ink) = match run.duel.as_ref().filter(|_| !run.duel_busy) {
            None => {
                let msg = run.scan_progress.map_or_else(|| text(SandboxText::Computing, lang).to_owned(),
                    |(a, b)| format!("{a}/{b}"));
                (msg, tok::RAIL, tok::LINE, tok::MUTED)
            }
            Some(d) if d.divergent || d.gate_chain.first_divergent_gate.is_some() => {
                let split = d.gate_chain.first_divergent_gate.map_or_else(
                    || text(SandboxText::DivergedChip, lang).to_owned(),
                    |g| self.t("第 {g} 關分歧", "第 {g} 关分歧", "Gate {g} split", "{g}단계 분기", "第{g}段階で分岐")
                        .replace("{g}", &g.to_string()),
                );
                let first = d.gate_chain.first_divergent_gate.unwrap_or(4);
                let split_frame = frame(SandboxPlaybackState::gate_time_sec(run)[usize::from(first - 1)]);
                (format!("◆ {split} · F{split_frame}"), tok::GOLD_SOFT, tok::GOLD, tok::GOLD_INK)
            }
            Some(_) => (stext(StageText::SameTrack5, lang).to_owned(), tok::PRIMARY_SOFT, tok::PRIMARY, tok::PRIMARY),
        };
        chip(label, bg, ink).flex_none().h(u(26.)).px(u(8.)).rounded(u(6.)).text_size(u(11.5))
            .font_weight(FontWeight::BOLD).border_1().border_color(c(border))
    }

    fn render_duel_center_hub(&self, cx: &mut Context<Self>) -> Div {
        let lang = self.lang;
        let sbx = &self.ws.sandbox;
        let sp = scenario_preset_by_id(&sbx.scenario.preset_id, lang);
        let badge = live_scenario_badge(&sp, sbx.scenario.config.defenders.len(), lang);
        let label = if sbx.scenario.preset_id.is_empty() { stext(StageText::CustomPrefix, lang) } else { sp.label_for(lang) };
        let scenario = div().id("deck-scn-chip").min_w_0().h(u(26.)).px(u(6.)).rounded(u(6.))
            .flex().items_center().gap(u(4.)).bg(c(tok::SURFACE)).border_1().border_color(c(tok::LINE_STRONG))
            .hover(|s| s.border_color(c(tok::PRIMARY))).cursor(CursorStyle::PointingHand)
            .on_click(cx.listener(|this, _, _, cx| {
                this.ws.sandbox.deck.overlays.toggle_drawer(SandboxDrawer::ScenarioRadar);
                cx.notify();
            }))
            .child(icon_canvas(IconKind::IconCompass, 13., tok::PRIMARY))
            .child(chip(badge, tok::PRIMARY_SOFT, tok::PRIMARY).flex_none())
            .child(div().min_w_0().max_w(u(106.)).truncate().text_size(u(11.)).text_color(c(tok::INK)).child(label))
            .child(icon_canvas(IconKind::IconChevronDown, 11., tok::MUTED));
        let modes = [StageText::ModeSamePlayer, StageText::ModeDualPk].map(|k| SharedString::from(stext(k, lang)));
        let mode_seg = self.render_seg_control("deck-pk-mode", &modes,
            usize::from(sbx.deck.comparison_mode == ComparisonMode::DualPlayerPk), 29.,
            |this, idx, _, cx| {
                let mode = if idx == 1 { ComparisonMode::DualPlayerPk } else { ComparisonMode::SamePlayer };
                this.sandbox_set_comparison_mode(mode, cx);
            }, cx);
        div().flex_none().w(u(330.)).flex().flex_col().gap(u(6.)).items_center()
            .child(mode_seg.rounded(u(999.)))
            .child(div().max_w_full().flex().items_center().gap(u(6.)).child(scenario).child(self.duel_status_badge()))
    }

    pub(crate) fn render_sandbox_duel_banner(&self, cx: &mut Context<Self>) -> AnyElement {
        div().w_full().h(u(80.)).flex_none().px(u(14.)).flex().items_center().gap(u(10.))
            .bg(c(tok::SURFACE)).border_b_1().border_color(c(tok::LINE))
            .child(self.duel_card(false, cx)).child(self.render_duel_center_hub(cx)).child(self.duel_card(true, cx))
            .into_any_element()
    }
}
