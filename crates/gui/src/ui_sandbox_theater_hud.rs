use crate::app::TunerApp;
use crate::sandbox_deck_state::{ComparisonMode, SandboxStageLayout};
use crate::sandbox_text::{SandboxText, text};
use crate::stage25d::{IconKind, icon_canvas};
use crate::stage_text::{StageText, stext};
use crate::tokens::{FONT_MONO, c, floating_shadow_scaled, rem_scale, tok, u};
use crate::ui_sandbox_drawers::gate_pill;
use crate::ui_sandbox_theater::{TheaterTimeline, frame, glass, theater_button};
use fm27_sandbox::sim::{
    DecisionBranch, DefenderOutcomeKind, EffectiveStarPlan, GateStatus, PodVariant,
    SandboxScenarioPreset, ScenarioMode, live_scenario_badge, pick_lang, player_presets, scenario_presets,
};
use fm27_tuner_core::{HeroMode, HeroPresetKind, Lang, StarFlairMode};
use gpui::{Context, CursorStyle, Div, FontWeight, SharedString, Stateful, Window, div, prelude::*};
use std::time::Instant;

fn row(gap: f32) -> Div { div().flex().items_center().gap(u(gap)) }

fn tag(label: impl Into<SharedString>, bg: u32, ink: u32) -> Div {
    row(0.).flex_none().px(u(6.)).h(u(18.)).rounded(u(4.)).bg(c(bg)).text_color(c(ink))
        .font_weight(FontWeight::BOLD).text_size(u(10.5)).child(label.into())
}

fn scenario_badge(sp: &SandboxScenarioPreset, count: usize, lang: Lang) -> Div {
    let (bg, ink) = if sp.scenario.mode == ScenarioMode::DribbleDuel {
        (tok::DEF_SOFT, tok::DEF_INK)
    } else {
        (tok::GOLD_SOFT, tok::GOLD_INK)
    };
    tag(live_scenario_badge(sp, count, lang), bg, ink).justify_center().min_w(u(42.)).h(u(21.))
}

fn defenders(count: usize) -> Div {
    row(3.).children((0..count.min(4)).map(|_| div().size(u(7.)).rounded(u(4.)).bg(c(tok::KIT_DEF_JERSEY))))
}

fn preset_label(id: &str, lang: Lang) -> &'static str {
    match id {
        "avg" => pick_lang(lang, "普通", "普通", "Avg", "일반", "標準"),
        "low_ability_hero" => pick_lang(lang, "低能英雄", "低能英雄", "Low CA", "저CA", "低CA"),
        "winger" => pick_lang(lang, "一星", "一星", "1★", "1성", "星1"),
        "elite_dribbler" => pick_lang(lang, "二星", "二星", "2★", "2성", "星2"),
        "fenomeno" => pick_lang(lang, "三星爆點", "三星爆点", "3★ F19", "3성 F19", "星3 F19"),
        "superstar" => pick_lang(lang, "三星滿配", "三星满配", "3★ Max", "3성 최대", "星3 最大"),
        _ => pick_lang(lang, "門將", "门将", "GK", "GK", "GK"),
    }
}

impl TunerApp {
    pub(crate) fn theater_hud(&self, line: &TheaterTimeline, idle: bool, window: &Window, cx: &mut Context<Self>) -> Div {
        let sbx = &self.ws.sandbox;
        let hud = &sbx.deck.theater;
        let scenarios = scenario_presets(self.lang);
        let index = scenarios.iter().position(|s| s.id == sbx.scenario.preset_id).unwrap_or(0);
        let current = &scenarios[index];
        let scale = rem_scale(window);
        let top = row(10.).w_full().h(u(64.)).justify_between().flex_none()
            .child(self.theater_score(PodVariant::Vanilla, line, idle, cx).shadow(floating_shadow_scaled(scale)))
            .child(self.theater_clock(line, cx).shadow(floating_shadow_scaled(scale)).opacity(if idle { 0.45 } else { 1. }))
            .child(self.theater_score(PodVariant::Tuned, line, idle, cx).shadow(floating_shadow_scaled(scale)));
        div().absolute().inset_0().p(u(18.)).flex().flex_col().items_center().gap(u(8.))
            .child(top)
            .child(self.theater_selector(current, index, cx).shadow(floating_shadow_scaled(scale)).opacity(if idle { 0.45 } else { 1. }))
            .when(!idle, |d| d.child(div().absolute().left(u(18.)).right(u(18.)).bottom(u(18.))
                .flex().flex_col().items_center().gap(u(8.))
                .when(hud.quick_open, |stack| stack.child(self.theater_director(&scenarios, index, line, scale, cx)))
                .child(self.theater_bar(line, window, cx))))
            .when(hud.scenario_open, |d| d.child(self.theater_list(&scenarios, index, scale, cx)))
    }

    fn theater_score(&self, side: PodVariant, line: &TheaterTimeline, idle: bool, cx: &Context<Self>) -> Stateful<Div> {
        let sbx = &self.ws.sandbox;
        let right = side == PodVariant::Tuned;
        let (id, kit, label, player) = if right {
            ("th-bug-right", tok::PRIMARY, SandboxText::PodTuned, sbx.effective_right_player())
        } else {
            ("th-bug-left", tok::NERF, SandboxText::PodVanilla, &sbx.player)
        };
        let p = &player.profile;
        let stats = format!("F{} / D{} / T{} · CA {} · {}", p.flair, p.dribbling, p.technique, p.ca, p.reputation);
        let single = sbx.deck.stage_layout == SandboxStageLayout::Single;
        let focus = single && sbx.deck.single_side == side;
        let badge = if sbx.deck.comparison_mode == ComparisonMode::DualPlayerPk {
            tag("PK", tok::GOLD, tok::KIT_OUTLINE)
        } else {
            tag(pick_lang(self.lang, "同球員", "同球员", "Same player", "동일 선수", "同じ選手"), tok::NERF_SOFT, tok::NERF_INK)
        };
        let identity = div().flex_1().min_w_0().px(u(10.)).flex().flex_col().justify_center().gap(u(2.))
            .when(right, |d| d.items_end())
            .child(div().max_w_full().truncate().text_size(u(13.)).font_weight(FontWeight::BOLD).child(player.display_name(self.lang)))
            .child(div().max_w_full().truncate().font_family(FONT_MONO).text_size(u(10.5)).text_color(c(tok::MUTED)).child(stats))
            .child(row(6.).when(right, |d| d.flex_row_reverse())
                .child(tag(text(label, self.lang), kit, tok::PRIMARY_INK).rounded(u(999.))).child(badge));
        glass(id, cx).flex_1().min_w_0().max_w(u(412.)).h(u(64.)).overflow_hidden()
            .when(right, |d| d.flex_row_reverse()).when(focus, |d| d.border_2().border_color(c(tok::GOLD)))
            .opacity(if idle || (single && !focus) { 0.45 } else { 1. })
            .child(identity).child(self.theater_outcome(side, line))
    }

    fn theater_outcome(&self, side: PodVariant, line: &TheaterTimeline) -> Div {
        use DecisionBranch::*;
        let run = &self.ws.sandbox.run;
        let result = run.duel.as_ref().filter(|_| !line.busy).and_then(|duel| {
            let pod = if side == PodVariant::Tuned { &duel.tuned } else { &duel.vanilla };
            let contact = run.duel_runtime.as_ref().map_or_else(
                || pod.tackle_contact_sec.unwrap_or(pod.contact_sec), |rt| rt.primary_contact_sec(side));
            (line.current >= frame(contact)).then_some(&pod.trace)
        });
        let chip = if let Some(trace) = result {
            let beaten = trace.defender_outcomes.iter().any(|d| matches!(d.outcome,
                DefenderOutcomeKind::BeatenDummy | DefenderOutcomeKind::BeatenSlip));
            let (bg, ink) = match trace.chosen_branch {
                Dispossessed => (tok::DEF_SOFT, tok::DEF_INK),
                Rare | Flair | Rabona | Overhead | Trivela => (tok::GOLD, tok::KIT_OUTLINE),
                _ if trace.is_hidden_clip => (tok::GOLD, tok::KIT_OUTLINE),
                NormalDribble | HoldUp if !beaten => (tok::BOOST_SOFT, tok::BOOST_INK),
                _ => (tok::PRIMARY_SOFT, tok::PRIMARY),
            };
            tag(trace.chosen_branch.short_label(self.lang), bg, ink)
        } else {
            tag(stext(StageText::JudgingPreContact, self.lang), tok::RAIL, tok::MUTED)
        };
        chip.h_full().px(u(10.)).text_size(u(12.)).rounded(u(0.))
    }

    fn theater_clock(&self, line: &TheaterTimeline, cx: &Context<Self>) -> Stateful<Div> {
        let active = (1u8..=5).rev().find(|&n| !line.busy && line.current >= line.gate(n).0);
        let gates = (1u8..=5).map(|n| {
            let (at, status) = line.gate(n);
            let (bg, ink) = match status {
                GateStatus::FirstDivergence => (tok::GOLD, tok::KIT_OUTLINE),
                GateStatus::Downstream => (tok::RAIL, tok::GOLD_INK),
                GateStatus::Match if !line.busy && line.current >= at => (tok::PRIMARY, tok::PRIMARY_INK),
                GateStatus::Match => (tok::RAIL, tok::MUTED),
            };
            let button = theater_button(format!("th-gate-{n}"), false).px_0().w(u(25.)).h(u(23.))
                .bg(c(bg)).text_color(c(ink)).border_color(c(bg)).font_family(FONT_MONO)
                .when(active == Some(n), |d| d.border_2().border_color(c(tok::INK)))
                .when(status == GateStatus::Downstream, |d| d.border_2().border_color(c(tok::GOLD))
                    .when(active == Some(n), |d| d.bg(c(tok::GOLD_SOFT))))
                .on_click(cx.listener(move |this, _, _, cx| this.theater_seek_to_gate(n, cx)))
                .child(format!("G{n}"));
            row(3.).when(n > 1, |d| d.child(div().w(u(6.)).h(u(1.)).bg(c(tok::LINE_STRONG)))).child(button)
        });
        let separator = || div().w(u(1.)).h(u(24.)).bg(c(tok::LINE_STRONG));
        glass("th-clock-pill", cx).flex_none().h(u(64.)).px(u(12.)).gap(u(9.))
            .child(row(3.).children(gates)).child(separator()).child(line.summary(self.lang)).child(separator())
            .child(div().font_family(FONT_MONO).font_weight(FontWeight::BOLD).text_size(u(13.)).child(format!("F{}", line.current)))
    }

    fn scenario_nav(&self, prev: bool, footer: bool, cx: &Context<Self>) -> Stateful<Div> {
        let (id, icon, label) = if prev {
            (if footer { "th-scn-prev-ft" } else { "th-scn-prev" }, IconKind::IconChevronLeft,
                pick_lang(self.lang, "上一個", "上一个", "Previous", "이전", "前へ"))
        } else {
            (if footer { "th-scn-next-ft" } else { "th-scn-next" }, IconKind::IconChevronRight,
                pick_lang(self.lang, "下一個", "下一个", "Next", "다음", "次へ"))
        };
        theater_button(id, false).when(!footer, |d| d.border_0().rounded(u(16.)).hover(|s| s.bg(c(tok::FILL))))
            .when(!prev, |d| d.flex_row_reverse()).child(icon_canvas(icon, 14., tok::INK))
            .when(footer, |d| d.child(label))
            .on_click(cx.listener(move |this, _, _, cx| this.sandbox_step_scenario(if prev { -1 } else { 1 }, cx)))
    }

    fn toggle_theater_list(&mut self, cx: &mut Context<Self>) {
        let hud = &mut self.ws.sandbox.deck.theater;
        hud.scenario_open = !hud.scenario_open;
        hud.quick_open = false;
        hud.touch(Instant::now());
        cx.notify();
    }

    fn theater_selector(&self, sp: &SandboxScenarioPreset, index: usize, cx: &Context<Self>) -> Stateful<Div> {
        let sbx = &self.ws.sandbox;
        let open = sbx.deck.theater.scenario_open;
        let config = &sbx.scenario.config;
        let count = config.defenders.len();
        glass("th-scen-pill", cx).flex_none().h(u(38.)).px(u(4.)).rounded(u(20.))
            .when(open, |d| d.border_2().border_color(c(tok::GOLD)))
            .child(self.scenario_nav(true, false, cx))
            .child(theater_button("th-scn-open", false).border_0().rounded(u(16.)).gap(u(8.))
                .hover(|s| s.bg(c(tok::FILL))).on_click(cx.listener(|this, _, _, cx| this.toggle_theater_list(cx)))
                .child(icon_canvas(IconKind::IconCompass, 15., tok::GOLD_INK))
                .child(scenario_badge(sp, count, self.lang))
                .child(div().text_size(u(13.)).child(sp.label_for(self.lang))).child(defenders(count))
                .child(div().text_color(c(tok::MUTED)).child(config.danger_zone.label(self.lang)))
                .child(format!("{}/8", index + 1)).child(if open { "⌃" } else { "⌄" }))
            .child(self.scenario_nav(false, false, cx))
    }

    fn theater_list(&self, scenarios: &[SandboxScenarioPreset], index: usize, scale: f32, cx: &Context<Self>) -> Stateful<Div> {
        let rows = scenarios.iter().map(|sp| self.theater_scenario_row(sp, cx));
        let head = row(8.).w_full().flex_none().pb(u(7.)).border_b_1().border_color(c(tok::LINE))
            .child(icon_canvas(IconKind::IconCompass, 15., tok::GOLD_INK))
            .child(div().text_size(u(13.)).font_weight(FontWeight::BOLD).child(stext(StageText::ScenarioListTitle, self.lang)))
            .child(div().flex_1()).child(format!("{} / 8 · {}", index + 1, stext(StageText::ScenarioAll8Bars, self.lang)));
        let foot = row(6.).w_full().flex_none().pt(u(7.)).border_t_1().border_color(c(tok::LINE))
            .child(self.scenario_nav(true, true, cx)).child(self.scenario_nav(false, true, cx))
            .child(div().flex_1()).child(div().text_color(c(tok::MUTED)).child("←→ / ↑↓ / [ ]  ·  Enter / Esc"));
        glass("th-scn-pop", cx).w(u(660.)).max_w_full().max_h(u(520.)).min_h_0().mb(u(105.))
            .p(u(10.)).rounded(u(16.)).shadow(floating_shadow_scaled(scale)).flex_col().gap(u(5.))
            .child(head).child(div().id("th-scn-scroll").w_full().min_h_0().overflow_y_scroll()
                .flex().flex_col().gap(u(2.)).children(rows)).child(foot)
    }

    fn theater_scenario_row(&self, sp: &SandboxScenarioPreset, cx: &Context<Self>) -> Stateful<Div> {
        let sbx = &self.ws.sandbox;
        let id = sp.id;
        let on = sbx.scenario.preset_id == id;
        let config = if on { &sbx.scenario.config } else { &sp.scenario };
        let count = config.defenders.len();
        let preview = sbx.deck.scenario_previews.iter().find(|p| p.id == id).filter(|_| !sbx.run.duel_busy);
        let result = if let Some(p) = preview {
            row(7.).child(format!("{} → {}", p.vanilla_short, p.tuned_short)).child(gate_pill(p.first_divergent_gate))
        } else {
            row(0.).child(text(SandboxText::Computing, self.lang))
        };
        theater_button(format!("th-srow-{id}"), false).w_full().h(u(49.)).gap(u(10.)).border_0()
            .when(on, |d| d.border_1().border_color(c(tok::GOLD)).bg(c(tok::GOLD_SOFT)))
            .hover(|s| s.bg(c(tok::FILL))).on_click(cx.listener(move |this, _, _, cx| this.sandbox_select_scenario(id, cx)))
            .child(scenario_badge(sp, count, self.lang))
            .child(div().flex_1().min_w_0().flex().flex_col().gap(u(2.))
                .child(div().truncate().text_size(u(13.)).child(sp.label_for(self.lang)))
                .child(div().truncate().text_color(c(tok::MUTED)).child(sp.subtitle_for(self.lang))))
            .child(div().w(u(115.)).flex().flex_col().gap(u(5.)).child(defenders(count))
                .child(format!("1v{count} · {}", config.danger_zone.label(self.lang))))
            .child(result.justify_end().min_w(u(152.)))
    }

    fn theater_director(&self, scenarios: &[SandboxScenarioPreset], index: usize, line: &TheaterTimeline,
        scale: f32, cx: &mut Context<Self>) -> Stateful<Div> {
        let sbx = &self.ws.sandbox;
        let lang = self.lang;
        let current = &scenarios[index];
        let count = sbx.scenario.config.defenders.len();
        let chips = scenarios.iter().map(|sp| {
            let id = sp.id;
            let on = current.id == id;
            let n = if on { count } else { sp.scenario.defenders.len() };
            theater_button(format!("th-qsc-{id}"), false).h(u(26.))
                .when(on, |d| d.bg(c(tok::GOLD)).text_color(c(tok::KIT_OUTLINE)).border_color(c(tok::GOLD)))
                .on_click(cx.listener(move |this, _, _, cx| this.sandbox_select_scenario(id, cx)))
                .child(live_scenario_badge(sp, n, lang))
        });
        let scenario = row(6.).w_full().child(icon_canvas(IconKind::IconCompass, 14., tok::MUTED)).children(chips)
            .child(theater_button("th-full-list", false).child(stext(StageText::FullScenarioList, lang))
                .on_click(cx.listener(|this, _, _, cx| this.toggle_theater_list(cx))))
            .child(div().flex_1().min_w_0().flex().flex_col().gap(u(2.))
                .child(row(6.).child(current.label_for(lang)).child(defenders(count)).child(format!("1v{count}")))
                .child(div().truncate().text_color(c(tok::MUTED)).child(current.subtitle_for(lang))));
        let modes = [StageText::ModeSamePlayer, StageText::ModeDualPk].map(|key| SharedString::from(stext(key, lang)));
        let pk = sbx.deck.comparison_mode == ComparisonMode::DualPlayerPk;
        let players = row(10.).w_full().flex_wrap().justify_between()
            .child(self.render_seg_control("th-qpk", &modes, usize::from(pk), 30., |this, i, _, cx| {
                this.sandbox_set_comparison_mode(if i == 1 { ComparisonMode::DualPlayerPk } else { ComparisonMode::SamePlayer }, cx);
            }, cx))
            .child(self.theater_presets(false, cx)).child(self.theater_presets(true, cx));
        glass("th-quick-panel", cx).w_full().flex_none()
            .py(u(12.)).px(u(14.)).rounded(u(16.)).shadow(floating_shadow_scaled(scale)).flex_col().gap(u(10.))
            .child(scenario).child(players).child(self.theater_tuning(line, cx))
    }

    fn theater_presets(&self, right: bool, cx: &Context<Self>) -> Div {
        let sbx = &self.ws.sandbox;
        let locked = right && sbx.deck.comparison_mode == ComparisonMode::SamePlayer;
        let (side, color, label, player) = if right {
            ("tuned", tok::PRIMARY, SandboxText::PodTuned, sbx.effective_right_player())
        } else {
            ("vanilla", tok::NERF, SandboxText::PodVanilla, &sbx.player)
        };
        let pills = player_presets(self.lang).into_iter().map(|p| {
            let id = p.id;
            theater_button(format!("th-q-{side}-{id}"), false).h(u(25.)).px(u(5.))
                .when(player.preset_id == id, |d| d.bg(c(color)).border_color(c(color)).text_color(c(tok::PRIMARY_INK)))
                .when(locked, |d| d.cursor(CursorStyle::Arrow))
                .when(!locked, |d| d.on_click(cx.listener(move |this, _, _, cx| {
                    let sbx = &mut this.ws.sandbox;
                    let state = if right { &mut sbx.right_player } else { &mut sbx.player };
                    state.apply_preset(id, this.lang);
                    this.sandbox_refresh_all(cx);
                }))).child(preset_label(id, self.lang))
        });
        div().flex().flex_col().gap(u(4.))
            .child(row(6.).text_color(c(color)).child(text(label, self.lang))
                .when(locked, |d| d.child(icon_canvas(IconKind::IconLock, 12., tok::MUTED)).child(stext(StageText::FollowLeftBadge, self.lang))))
            .child(row(3.).opacity(if locked { 0.45 } else { 1. }).children(pills))
    }

    fn theater_tuning(&self, line: &TheaterTimeline, cx: &Context<Self>) -> Div {
        let sbx = &self.ws.sandbox;
        let ov = &sbx.what_if.overrides;
        let base = ov.levers_override.as_ref().unwrap_or(&self.config);
        let star = ov.star_mode.unwrap_or(ov.star_flair_override.as_ref().unwrap_or(&base.star_flair).mode);
        let right = sbx.effective_right_player();
        let target = &right.hero_target;
        let bound = target.preset_override.is_some() || target.selected_uid.is_some()
            || right.profile.uid.is_some_and(|uid| self.ws.hero.config().and_then(|h| h.find_player(uid)).is_some());
        let tun_p = self.sandbox_tuned_player_state();
        let hero = tun_p.hero_mode_applied;
        let labels = [
            ("th-qgate", stext(StageText::StarGateLabel, self.lang), star.is_enabled(), tok::ROLL_INK, tok::ROLL_SOFT),
            ("th-qbc", stext(StageText::RecipeBeyondCap, self.lang), star.uses_live_boost(), tok::BOOST_INK, tok::BOOST_SOFT),
            ("th-qho", EffectiveStarPlan::Hero.label(self.lang), hero, tok::GOLD_INK, tok::GOLD_SOFT),
        ];
        let toggles = labels.map(|(id, label, on, ink, bg)| {
            theater_button(id, false).when(on, |d| d.bg(c(bg)).border_color(c(ink)).text_color(c(ink)))
                .on_click(cx.listener(move |this, _, _, cx| {
                    let ov = &mut this.ws.sandbox.what_if.overrides;
                    match id {
                        "th-qgate" => ov.star_mode = Some(if on { StarFlairMode::Off } else { StarFlairMode::VanillaCap }),
                        "th-qbc" => ov.star_mode = Some(if on { StarFlairMode::VanillaCap } else { StarFlairMode::BeyondCap }),
                        _ => {
                            ov.hero_mode = Some(if on { HeroMode::Off } else { HeroMode::On });
                            if !on && !bound { ov.hero_preset.get_or_insert(HeroPresetKind::Overload); }
                        }
                    }
                    this.sandbox_refresh_all(cx);
                })).child(label)
        });
        let find = sbx.run.scan_progress.map_or_else(|| text(SandboxText::FindDivergent, self.lang).to_owned(), |(a,b)| format!("{a}/{b}"));
        row(8.).w_full().flex_wrap().children(toggles)
            .child(div().ml(u(8.)).child(stext(StageText::SeedLabel, self.lang)))
            .when(sbx.run.seed_locked, |d| d.child(icon_canvas(IconKind::IconLock, 13., tok::MUTED)))
            .child(div().font_family(FONT_MONO).child(format!("#{:08X}", sbx.run.seed)))
            .child(theater_button("th-qfind", false).bg(c(tok::GOLD)).border_color(c(tok::GOLD)).text_color(c(tok::KIT_OUTLINE))
                .on_click(cx.listener(|this, _, _, cx| this.sandbox_find_divergent(cx)))
                .child(icon_canvas(IconKind::IconSearch, 14., tok::KIT_OUTLINE)).child(find))
            .child(div().flex_1()).child(stext(StageText::LiveRecompute, self.lang)).child(line.summary(self.lang))
    }
}
