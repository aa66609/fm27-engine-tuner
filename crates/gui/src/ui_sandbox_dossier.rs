//! Sandbox (`Ctrl+4`) right dossier (`420/444px`): 5-Gate Causal Chain, side-by-side Pod cards,
//! 10,000-trial paired comparison bars, Hero 4-tier ladder, 16-D cost breakdown, and Patch Diff tab.

use crate::app::TunerApp;
use crate::sandbox_desk::{CostViewMode, SandboxDossierTab};
use crate::sandbox_text::{SandboxText, fill, text};
use crate::tokens::{FONT_MONO, c, tok, u};
use crate::ui_kit::{card, card_title, note, tier_badge};
use crate::ui_ws_switch::{dossier_frame_w, side_width};
use fm27_sandbox::patch::build_schema_diffs;
use fm27_sandbox::sianim::AnimTier;
use fm27_sandbox::sim::{DecisionBranch, DecisionTrace, DivergenceGateChain, GateStatus, SimResult};
use fm27_tuner_core::Lang;
use gpui::{AnyElement, Context, CursorStyle, Div, FontWeight, IntoElement, SharedString, Window, div, prelude::*};

fn branch_tier(branch: DecisionBranch, hidden: bool) -> AnimTier {
    if hidden { return AnimTier::Hidden; }
    match branch {
        DecisionBranch::Rare => AnimTier::Rare,
        DecisionBranch::Flair => AnimTier::Flair,
        DecisionBranch::Basic => AnimTier::Basic,
        DecisionBranch::Rabona => AnimTier::Rabona,
        DecisionBranch::Overhead => AnimTier::Overhead,
        DecisionBranch::Dispossessed => AnimTier::Defend,
        _ => AnimTier::Standard,
    }
}

fn render_pod_trace_card(trace: &DecisionTrace, is_tuned: bool, divergent: bool, lang: Lang) -> Div {
    let accent = if is_tuned { if divergent { tok::BOOST } else { tok::PRIMARY } } else { tok::NERF };
    let title = text(if is_tuned { SandboxText::PodTuned } else { SandboxText::PodVanilla }, lang);
    let cost_frac = if trace.cost_threshold > 0.0 && trace.cost_threshold < 9000.0 {
        ((trace.best_cost / trace.cost_threshold) as f32).clamp(0.0, 1.0)
    } else {
        0.0
    };
    let cost_lbl = if trace.cost_threshold >= 9000.0 {
        format!("{:.2} / ∞", trace.best_cost)
    } else {
        format!("{:.2} / {:.1}", trace.best_cost, trace.cost_threshold)
    };
    div()
        .flex_1().min_w_0().p(u(8.)).rounded(u(7.)).bg(c(tok::SURFACE_SUBTLE))
        .border_1().border_color(c(accent)).flex().flex_col().gap(u(4.))
        .child(
            div().flex().items_center().justify_between().gap(u(4.))
                .child(div().text_size(u(10.5)).font_weight(FontWeight::BOLD).text_color(c(if is_tuned { tok::PRIMARY } else { tok::NERF_INK })).child(title))
                .child(tier_badge(branch_tier(trace.chosen_branch, trace.is_hidden_clip), lang)),
        )
        .child(div().text_size(u(11.5)).font_weight(FontWeight::SEMIBOLD).text_color(c(tok::INK)).child(trace.chosen_branch.short_label(lang)))
        .child(div().text_size(u(10.5)).text_color(c(tok::MUTED)).child(trace.chosen_clip_label.clone()))
        .child(
            div().flex().flex_wrap().gap(u(3.))
                .when(trace.is_hidden_clip, |d| d.child(div().px(u(5.)).py(u(1.)).rounded(u(4.)).bg(c(tok::TOAST_BG)).text_size(u(9.5)).font_weight(FontWeight::BOLD).text_color(c(tok::GOLD)).child(text(SandboxText::HiddenTag, lang))))
                .when(trace.demoted, |d| d.child(div().px(u(5.)).py(u(1.)).rounded(u(4.)).bg(c(tok::BOOST_SOFT)).text_size(u(9.5)).font_weight(FontWeight::SEMIBOLD).text_color(c(tok::BOOST_INK)).child(text(SandboxText::DemotedTag, lang))))
                .when(trace.chosen_mirror, |d| d.child(div().px(u(5.)).py(u(1.)).rounded(u(4.)).bg(c(tok::FILL)).text_size(u(9.5)).text_color(c(tok::MUTED)).child(text(SandboxText::MirrorTag, lang)))),
        )
        .when(!trace.demotion_path.is_empty(), |d| {
            let last = trace.demotion_path.len().saturating_sub(1);
            d.child(div().flex().flex_wrap().gap(u(2.)).children(trace.demotion_path.iter().enumerate().map(|(i, step)| {
                let kept = i == last;
                let short = step.split_whitespace().next().unwrap_or(step);
                div().px(u(4.)).py(u(1.)).rounded(u(3.))
                    .bg(c(if kept { tok::PRIMARY_SOFT } else { tok::FILL }))
                    .text_color(c(if kept { tok::PRIMARY } else { tok::MUTED }))
                    .font_family(FONT_MONO).text_size(u(9.))
                    .child(format!("{} {short}", if kept { "✓" } else { "✕" }))
            })))
        })
        .when(trace.best_cost > 0.0 || trace.cost_threshold < 9000.0, |d| {
            d.child(
                div().flex().flex_col().gap(u(2.))
                    .child(div().flex().justify_between().text_size(u(9.5)).text_color(c(tok::MUTED)).child(text(SandboxText::CostVsThresh, lang)).child(div().font_family(FONT_MONO).text_color(c(tok::INK)).child(cost_lbl)))
                    .child(div().w_full().h(u(4.)).rounded(u(999.)).bg(c(tok::TRACK)).overflow_hidden().child(div().h_full().w(gpui::relative(cost_frac)).bg(c(if trace.demoted { tok::BOOST } else { tok::PRIMARY })))),
            )
        })
        .children(trace.defender_outcomes.iter().map(|o| {
            div().text_size(u(10.)).text_color(c(tok::DEF_INK)).child(format!("• {}: {}", o.label, o.outcome_label))
        }))
        .child(div().font_family(FONT_MONO).text_size(u(9.5)).text_color(c(tok::MUTED)).child(trace.rva_tag.clone()))
}

fn mc_row(label: &str, van: f64, tun: f64, mult: Option<f64>) -> Div {
    let diff = tun - van;
    let diff_str = if diff.abs() < 0.05 { "±0.0pp".to_owned() } else if diff > 0.0 { format!("+{diff:.1}pp") } else { format!("−{:.1}pp", diff.abs()) };
    let diff_col = if diff > 0.2 { tok::PRIMARY } else if diff < -0.2 { tok::DEF_INK } else { tok::MUTED };
    let max_v = van.max(tun).max(1.0);
    let vw = ((van / max_v) as f32).clamp(0.0, 1.0);
    let tw = ((tun / max_v) as f32).clamp(0.0, 1.0);
    let mult_str = mult.filter(|&m| (m - 1.0).abs() > 0.05).map(|m| format!("{m:.2}×"));
    div()
        .flex().flex_col().gap(u(2.))
        .child(
            div().flex().items_center().justify_between().gap(u(4.))
                .child(div().text_size(u(10.5)).text_color(c(tok::INK)).child(label.to_owned()))
                .child(
                    div().flex().items_center().gap(u(5.)).font_family(FONT_MONO).text_size(u(10.))
                        .child(div().text_color(c(tok::NERF_INK)).child(format!("{van:.1}%")))
                        .child(div().text_color(c(tok::MUTED)).child("→"))
                        .child(div().font_weight(FontWeight::SEMIBOLD).text_color(c(tok::PRIMARY)).child(format!("{tun:.1}%")))
                        .child(div().text_color(c(diff_col)).child(diff_str))
                        .children(mult_str.map(|m| div().px(u(4.)).rounded(u(4.)).bg(c(tok::PRIMARY_SOFT)).text_color(c(tok::PRIMARY)).font_weight(FontWeight::BOLD).child(m))),
                ),
        )
        .child(div().w_full().h(u(4.)).rounded(u(999.)).bg(c(tok::TRACK)).overflow_hidden().child(div().h_full().w(gpui::relative(vw)).bg(c(tok::NERF))))
        .child(div().w_full().h(u(4.)).rounded(u(999.)).bg(c(tok::TRACK)).overflow_hidden().child(div().h_full().w(gpui::relative(tw)).bg(c(tok::PRIMARY))))
}

/// Resolves the Tuned pod's primary contact timestamp shared by scrubber markers and Gate 4 jump.
pub(crate) fn duel_primary_contact_sec(run: &crate::sandbox_desk::SandboxRunState) -> f64 {
    run.duel_runtime
        .as_deref()
        .map(|r| r.primary_contact_sec(fm27_sandbox::sim::PodVariant::Tuned))
        .or_else(|| run.duel.as_ref().map(|d| d.tuned.tackle_contact_sec.unwrap_or(d.tuned.contact_sec)))
        .unwrap_or_else(|| run.duel_total_sec() * 0.45)
}

impl TunerApp {
    /// Renders the responsive Sandbox right dossier (`420px` or `444px`).
    pub(crate) fn render_sandbox_dossier(&mut self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let lang = self.lang;
        let (sbx_w, _) = side_width(window);
        let tab = self.ws.sandbox.dossier_tab;
        let patch_cnt = self.ws.sianim_patch.resolved_hidden_clips().len()
            + build_schema_diffs(&self.ws.sianim_patch, None).iter().filter(|d| d.changed).count();
        let patch_lbl = if patch_cnt > 0 {
            format!("{} {patch_cnt}", text(SandboxText::TabPatch, lang))
        } else {
            text(SandboxText::TabPatch, lang).to_owned()
        };
        let head = div()
            .flex_none().px(u(12.)).py(u(8.)).border_b_1().border_color(c(tok::LINE))
            .flex().gap(u(6.))
            .child(self.render_tab_btn("sbx-tab-stats", text(SandboxText::TabStats, lang).to_owned(), tab == SandboxDossierTab::Stats, cx.listener(|this, _, _, cx| {
                this.ws.sandbox.dossier_tab = SandboxDossierTab::Stats;
                cx.notify();
            })))
            .child(self.render_tab_btn("sbx-tab-patch", patch_lbl, tab == SandboxDossierTab::Patch, cx.listener(|this, _, _, cx| {
                this.ws.sandbox.dossier_tab = SandboxDossierTab::Patch;
                this.refresh_sianim_disk_status(cx);
                cx.notify();
            })));

        let body = match tab {
            SandboxDossierTab::Stats => self.render_stats_tab(cx),
            SandboxDossierTab::Patch => self.render_sandbox_diff_tab(cx),
        };
        dossier_frame_w(sbx_w)
            .child(head)
            .child(div().id(SharedString::from(format!("sbx-dos-{tab:?}"))).flex_1().min_h_0().overflow_y_scroll().px(u(12.)).py(u(10.)).flex().flex_col().gap(u(10.)).child(body))
            .into_any_element()
    }

    fn render_stats_tab(&self, cx: &mut Context<Self>) -> AnyElement {
        let lang = self.lang;
        let run = &self.ws.sandbox.run;
        let duel = run.duel.as_ref();
        let sim = run.sim_result.as_ref();
        div()
            .flex().flex_col().gap(u(10.))
            .when(run.is_synthetic(), |d| {
                d.child(div().px(u(8.)).py(u(6.)).rounded(u(7.)).bg(c(tok::FILL)).text_size(u(10.5)).text_color(c(tok::MUTED)).child(text(SandboxText::SyntheticBanner, lang)))
            })
            .children(duel.map(|d| self.render_gate_chain_card(&d.gate_chain, d.seed, cx)))
            .children(duel.map(|d| {
                card()
                    .child(card_title(text(SandboxText::PodCardsTitle, lang).to_owned(), None))
                    .child(
                        div().flex().gap(u(8.))
                            .child(render_pod_trace_card(&d.vanilla.trace, false, d.divergent, lang))
                            .child(render_pod_trace_card(&d.tuned.trace, true, d.divergent, lang)),
                    )
            }))
            .children(sim.map(|s| self.render_mc_card(s)))
            .children(sim.map(|s| self.render_hero_ladder_card(s)))
            .children(duel.map(|d| self.render_cost16_card(&d.vanilla.trace, &d.tuned.trace, cx)))
            .into_any_element()
    }

    fn render_gate_chain_card(&self, chain: &DivergenceGateChain, seed: u32, cx: &mut Context<Self>) -> Div {
        let lang = self.lang;
        let seed_aside = format!("{} #{seed:08X}", text(SandboxText::SeedLabel, lang));
        let foot = match chain.first_divergent_gate {
            Some(g) => fill(SandboxText::ChainFootSplit, lang, &[("g", &g.to_string())]),
            None => text(SandboxText::ChainFootMatch, lang).to_owned(),
        };
        card()
            .child(card_title(text(SandboxText::ChainTitle, lang).to_owned(), Some(seed_aside)))
            .children(chain.gates.iter().enumerate().map(|(idx, g)| {
                let g_idx = g.gate_index;
                let is_first = g.status == GateStatus::FirstDivergence;
                let is_down = g.status == GateStatus::Downstream;
                let (circ_bg, circ_fg, circ_bd) = match g.status {
                    GateStatus::FirstDivergence => (tok::BOOST_INK, tok::SURFACE, tok::BOOST_INK),
                    GateStatus::Downstream => (tok::SURFACE, tok::BOOST_INK, tok::BOOST),
                    GateStatus::Match => (tok::FILL, tok::MUTED, tok::LINE),
                };
                div().flex().flex_col().gap(u(2.))
                    .when(idx > 0, |d| {
                        d.child(
                            div().pl(u(15.)).h(u(8.)).flex().items_center().child(
                                div().w(u(2.)).h_full().border_l_1()
                                    .when(is_first || is_down, |b| b.border_dashed().border_color(c(tok::BOOST)))
                                    .when(!is_first && !is_down, |b| b.border_color(c(tok::GRID))),
                            ),
                        )
                    })
                    .child(
                        div().id(SharedString::from(format!("sbx-gate-{g_idx}")))
                            .px(u(8.)).py(u(6.)).rounded(u(7.)).cursor(CursorStyle::PointingHand)
                            .when(is_first, |d| d.bg(c(tok::BOOST_SOFT)).border_1().border_color(c(tok::BOOST)).border_l_4())
                            .when(!is_first, |d| d.hover(|s| s.bg(c(tok::SURFACE_SUBTLE))))
                            .on_click(cx.listener(move |this, _, _, cx| {
                                let total = this.ws.sandbox.run.duel_total_sec();
                                let contact = duel_primary_contact_sec(&this.ws.sandbox.run);
                                this.ws.sandbox.playback.jump_to_gate_frame(g_idx, contact, total);
                                cx.spawn(async move |entity, cx| {
                                    cx.background_executor().timer(std::time::Duration::from_millis(1250)).await;
                                    let _ = entity.update(cx, |_, cx| cx.notify());
                                }).detach();
                                cx.notify();
                            }))
                            .flex().flex_col().gap(u(2.))
                            .child(
                                div().flex().items_center().gap(u(6.))
                                    .child(div().flex_none().w(u(18.)).h(u(18.)).rounded(u(999.)).bg(c(circ_bg)).border_1().border_color(c(circ_bd)).flex().items_center().justify_center().font_family(FONT_MONO).text_size(u(10.)).font_weight(FontWeight::BOLD).text_color(c(circ_fg)).child(g_idx.to_string()))
                                    .child(div().flex_1().min_w_0().text_size(u(11.)).font_weight(FontWeight::SEMIBOLD).text_color(c(tok::INK)).child(g.title.clone()))
                                    .when(is_first, |d| d.child(div().px(u(5.)).py(u(1.)).rounded(u(4.)).bg(c(tok::BOOST_INK)).text_size(u(9.5)).font_weight(FontWeight::BOLD).text_color(c(tok::SURFACE)).child(text(SandboxText::FirstDivBadge, lang))))
                                    .when(is_down, |d| d.child(div().px(u(5.)).py(u(1.)).rounded(u(4.)).bg(c(tok::BOOST_SOFT)).text_size(u(9.5)).font_weight(FontWeight::SEMIBOLD).text_color(c(tok::BOOST_INK)).child(text(SandboxText::DownstreamBadge, lang)))),
                            )
                            .child(
                                div().pl(u(24.)).flex().items_center().justify_between().gap(u(6.)).font_family(FONT_MONO).text_size(u(10.5))
                                    .child(div().text_color(c(tok::NERF_INK)).child(g.vanilla_value.clone()))
                                    .child(div().text_color(c(if is_first || is_down { tok::BOOST_INK } else { tok::MUTED })).child(if is_first || is_down { "→" } else { "=" }))
                                    .child(div().font_weight(FontWeight::SEMIBOLD).text_color(c(if is_first || is_down { tok::PRIMARY } else { tok::MUTED })).child(g.tuned_value.clone())),
                            )
                            .child(div().pl(u(24.)).text_size(u(10.)).text_color(c(tok::MUTED)).child(format!("{} · {}", g.detail, g.rva))),
                    )
            }))
            .child(div().pt(u(4.)).border_t_1().border_color(c(tok::LINE)).child(note(foot, tok::MUTED)))
    }

    fn render_mc_card(&self, sim: &SimResult) -> Div {
        let lang = self.lang;
        let aside = fill(SandboxText::McDivergeRate, lang, &[("p", &format!("{:.1}", sim.single_duel_divergence_pct))]);
        let van_beaten = sim.vanilla.defender_slip_pct + sim.vanilla.defender_dummy_pct;
        let tun_beaten = sim.tuned.defender_slip_pct + sim.tuned.defender_dummy_pct;
        card()
            .child(card_title(text(SandboxText::McTitle, lang).to_owned(), Some(aside)))
            .child(mc_row(text(SandboxText::BucketRare, lang), sim.vanilla.rare_pct, sim.tuned.rare_pct, Some(sim.multipliers.rare)))
            .child(mc_row(text(SandboxText::BucketFlair, lang), sim.vanilla.flair_pct, sim.tuned.flair_pct, None))
            .child(mc_row(text(SandboxText::BucketBasic, lang), sim.vanilla.basic_pct, sim.tuned.basic_pct, None))
            .child(mc_row(text(SandboxText::BucketSpecial, lang), sim.vanilla.special_kick_pct, sim.tuned.special_kick_pct, Some(sim.multipliers.special_kick)))
            .child(mc_row(text(SandboxText::BucketBeaten, lang), van_beaten, tun_beaten, Some(sim.multipliers.defender_beaten)))
            .child(mc_row(text(SandboxText::BucketDisp, lang), sim.vanilla.dispossessed_pct, sim.tuned.dispossessed_pct, None))
            .child(mc_row(text(SandboxText::BucketDemote, lang), sim.vanilla.rare_demoted_pct, sim.tuned.rare_demoted_pct, None))
            .children(sim.no_op_reason.clone().map(|m| note(m, tok::BOOST_INK)))
            .children(sim.scenario_divergence_note.clone().map(|m| note(m, tok::MUTED)))
    }

    fn render_hero_ladder_card(&self, sim: &SimResult) -> Div {
        let lang = self.lang;
        card()
            .child(card_title(text(SandboxText::HeroLadderTitle, lang).to_owned(), Some(format!("{:.2}× RARE", sim.hero_arena_comparison.hero_vs_t3_rare_mult))))
            .child(
                div().flex().items_center().gap(u(4.)).pb(u(3.)).border_b_1().border_color(c(tok::LINE))
                    .text_size(u(10.)).font_weight(FontWeight::SEMIBOLD).text_color(c(tok::MUTED))
                    .child(div().flex_1().child(text(SandboxText::ColTier, lang)))
                    .child(div().w(u(56.)).text_right().child(text(SandboxText::ColFlairMean, lang)))
                    .child(div().w(u(54.)).text_right().child("FLAIR+"))
                    .child(div().w(u(52.)).text_right().child("RARE")),
            )
            .children(sim.hero_arena_comparison.rows.iter().map(|r| {
                let is_hero = r.id == "hero";
                div().px(u(4.)).py(u(3.)).rounded(u(5.)).when(is_hero, |d| d.bg(c(tok::PRIMARY_SOFT)))
                    .flex().items_center().gap(u(4.)).text_size(u(10.5))
                    .child(div().flex_1().min_w_0().overflow_hidden().whitespace_nowrap().font_weight(if is_hero { FontWeight::SEMIBOLD } else { FontWeight::NORMAL }).text_color(c(if is_hero { tok::PRIMARY } else { tok::INK })).child(r.label.clone()))
                    .child(div().w(u(56.)).text_right().font_family(FONT_MONO).text_color(c(tok::MUTED)).child(format!("{:.1}", r.flair_rolled_mean)))
                    .child(div().w(u(54.)).text_right().font_family(FONT_MONO).text_color(c(tok::INK)).child(format!("{:.1}%", r.flair_plus_pct)))
                    .child(div().w(u(52.)).text_right().font_family(FONT_MONO).font_weight(FontWeight::SEMIBOLD).text_color(c(if is_hero { tok::PRIMARY } else { tok::GOLD_INK })).child(format!("{:.1}%", r.rare_pct)))
            }))
    }

    fn render_cost16_card(&self, van: &DecisionTrace, tun: &DecisionTrace, cx: &mut Context<Self>) -> Div {
        let lang = self.lang;
        let mode = self.ws.sandbox.cost_mode;
        let mode_idx = match mode { CostViewMode::Tuned => 0, CostViewMode::Vanilla => 1, CostViewMode::Both => 2 };
        let lbls = [SandboxText::CostModeTuned, SandboxText::CostModeVanilla, SandboxText::CostModeBoth].map(|k| SharedString::from(text(k, lang)));
        let empty = tun.feature_breakdown.is_empty() && van.feature_breakdown.is_empty();
        let mut rows: Vec<(String, f64, f64)> = (0..tun.feature_breakdown.len().max(van.feature_breakdown.len())).map(|i| {
            let name = tun.feature_breakdown.get(i).or_else(|| van.feature_breakdown.get(i)).map_or_else(String::new, |f| f.name.clone());
            let tc = tun.feature_breakdown.get(i).map_or(0.0, |f| f.cost);
            let vc = van.feature_breakdown.get(i).map_or(0.0, |f| f.cost);
            (name, vc, tc)
        }).collect();
        rows.sort_by(|a, b| b.2.max(b.1).total_cmp(&a.2.max(a.1)));
        let max_c = rows.iter().map(|r| r.1.max(r.2)).fold(0.01_f64, f64::max);

        card()
            .child(card_title(text(SandboxText::Cost16Title, lang).to_owned(), None))
            .child(self.render_seg_control("sbx-cost-seg", &lbls, mode_idx, 24., |this, i, _, cx| {
                this.ws.sandbox.cost_mode = match i { 1 => CostViewMode::Vanilla, 2 => CostViewMode::Both, _ => CostViewMode::Tuned };
                cx.notify();
            }, cx))
            .when(empty, |d| d.child(note(text(SandboxText::CostEmpty, lang).to_owned(), tok::MUTED)))
            .children(rows.into_iter().map(|(name, vc, tc)| {
                let show_v = matches!(mode, CostViewMode::Vanilla | CostViewMode::Both);
                let show_t = matches!(mode, CostViewMode::Tuned | CostViewMode::Both);
                let val_txt = match mode {
                    CostViewMode::Tuned => format!("{tc:.3}"),
                    CostViewMode::Vanilla => format!("{vc:.3}"),
                    CostViewMode::Both => format!("{vc:.2} → {tc:.2}"),
                };
                div().flex().flex_col().gap(u(1.))
                    .child(div().flex().justify_between().text_size(u(10.)).child(div().text_color(c(tok::INK)).child(name)).child(div().font_family(FONT_MONO).text_color(c(tok::MUTED)).child(val_txt)))
                    .when(show_v, |d| d.child(div().w_full().h(u(3.)).rounded(u(999.)).bg(c(tok::TRACK)).overflow_hidden().child(div().h_full().w(gpui::relative((vc / max_c) as f32)).bg(c(tok::NERF)))))
                    .when(show_t, |d| d.child(div().w_full().h(u(3.)).rounded(u(999.)).bg(c(tok::TRACK)).overflow_hidden().child(div().h_full().w(gpui::relative((tc / max_c) as f32)).bg(c(tok::PRIMARY)))))
            }))
    }
}
