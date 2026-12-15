use crate::anim_text::{self, AnimText};
use crate::app::TunerApp;
use crate::i18n::{attr_name, preset_label};
use crate::sandbox_deck_state::{ComparisonMode, SandboxPopover};
use crate::sandbox_desk::{SANDBOX_ATTR_IDS, SandboxPlayerState};
use crate::sandbox_text::{SandboxText, short_side_labels, text};
use crate::stage25d::{IconKind, icon_canvas};
use crate::stage_text::{StageText, stext};
use crate::star_text::star_mode_chip;
use crate::tokens::{FONT_MONO, c, ca, floating_shadow_scaled, rem_scale, tok, u};
use crate::ui_sandbox_drawers::{gate_pill, share_meter};
use crate::ui_sandbox_rail::{mini_step, sandbox_pill_btn};
use fm27_sandbox::sim::{DecisionBranch, DecisionTrace, DuelPayload, PlayerGender, SANDBOX_PPM_DEFS, SandboxWhatIfOverrides, player_presets};
use fm27_tuner_core::vocab::{hero_mode_name, hero_preset_name};
use fm27_tuner_core::{BuiltinPreset, HeroMode, HeroPresetKind, StarFlairMode};
use gpui::{AnyElement, Context, CursorStyle, Div, FontWeight, IntoElement, SharedString, Stateful, Window, div, prelude::*, relative};

fn action(id: &'static str, label: &'static str, primary: bool) -> Stateful<Div> {
    div().id(id).flex_none().h(u(30.)).px(u(10.)).rounded(u(7.)).border_1()
        .flex().items_center().justify_center().gap(u(5.)).text_size(u(11.5)).whitespace_nowrap()
        .cursor(CursorStyle::PointingHand).font_weight(FontWeight::SEMIBOLD)
        .when(primary, |b| b.bg(c(tok::PRIMARY)).border_color(c(tok::PRIMARY)).text_color(c(tok::PRIMARY_INK)).hover(|s| s.bg(c(tok::PRIMARY_HOVER))))
        .when(!primary, |b| b.bg(c(tok::SURFACE)).border_color(c(tok::LINE)).text_color(c(tok::INK)).hover(|s| s.border_color(c(tok::PRIMARY))))
        .child(label)
}

fn footer() -> Div {
    div().flex_none().px(u(12.)).py(u(9.)).border_t_1().border_color(c(tok::LINE))
        .flex().items_center().gap(u(8.)).text_size(u(11.)).text_color(c(tok::MUTED))
}

fn stack() -> Div { div().flex().flex_col().min_w_0().gap(u(6.)) }

fn rare(trace: &DecisionTrace) -> bool { trace.chosen_branch == DecisionBranch::Rare || trace.final_action_id == 6 }

fn recipes() -> [(StageText, StageText, SandboxWhatIfOverrides); 6] {
    use StageText::*;
    let recipe = |curve_preset, star_mode, hero_mode, hero_preset| SandboxWhatIfOverrides {
        curve_preset, star_mode, hero_mode, hero_preset, ..Default::default()
    };
    let balanced = Some(BuiltinPreset::Balanced);
    let (cap, beyond) = (Some(StarFlairMode::VanillaCap), Some(StarFlairMode::BeyondCap));
    let (off, on) = (Some(HeroMode::Off), Some(HeroMode::On));
    let overload = Some(HeroPresetKind::Overload);
    [
        (RecipeWorkbench, RcpDescFollow, Default::default()),
        (RecipeBalanced, RcpDescBalanced, recipe(balanced, cap, off, None)),
        (RecipeBeyondCap, RcpDescBeyondCap, recipe(None, beyond, off, None)),
        (RecipeHeroShowman, RcpDescShowman, recipe(None, cap, on, Some(HeroPresetKind::Showman))),
        (RecipeHeroOverload, RcpDescOverload, recipe(None, beyond, on, overload)),
        (RecipeHidden5098, RcpDescHidden5098, recipe(balanced, beyond, on, overload)),
    ]
}

impl TunerApp {
    pub(crate) fn render_sandbox_active_popover(&self, window: &Window, cx: &mut Context<Self>) -> Option<AnyElement> {
        let pop = self.ws.sandbox.deck.overlays.popover?;
        let anchor = div().absolute().flex().flex_col().bottom(u(8.));
        let (width, color, anchor, panel) = match pop {
            SandboxPopover::LeftPlayer => (560., tok::NERF, anchor.top(u(126.)).left(u(16.)), self.player_popover(false, cx)),
            SandboxPopover::RightPlayer => (600., tok::PRIMARY, anchor.top(u(126.)).right(u(16.)), self.player_popover(true, cx)),
            SandboxPopover::SyncWhatIf => (360., tok::PRIMARY, anchor.top(u(48.)).right(u(218.)), self.sync_popover(cx)),
            SandboxPopover::Reel => (680., tok::GOLD, anchor.top(u(8.)).bottom(u(88.)).left(relative(0.5)).ml(u(-340.)).justify_end(), self.reel_popover(cx)),
        };
        let scrim = div().id("deck-pop-scrim").absolute().inset_0().occlude().bg(ca(tok::SCRIM_A))
            .on_scroll_wheel(|_, _, cx| cx.stop_propagation())
            .on_click(cx.listener(|this, _, _, cx| { this.ws.sandbox.deck.overlays.popover = None; cx.notify(); }));
        let card = div().id("deck-pop-card").occlude().min_h_0().max_h(u(586.)).rounded(u(10.))
            .bg(c(tok::SURFACE)).border_1().border_color(c(tok::LINE_STRONG)).shadow(floating_shadow_scaled(rem_scale(window)))
            .flex().flex_col().overflow_hidden().text_color(c(tok::INK)).text_size(u(11.))
            .on_scroll_wheel(|_, _, cx| cx.stop_propagation())
            .child(div().flex_none().h(u(3.)).bg(c(color))).child(panel);
        Some(div().absolute().inset_0().child(scrim).child(anchor.w(u(width)).child(card)).into_any_element())
    }

    fn panel(&self, title: SandboxText, subtitle: String, icon: IconKind, cx: &mut Context<Self>) -> Div {
        let label = text(title, self.lang);
        stack().min_h_0().gap(u(0.))
            .child(div().flex_none().px(u(12.)).pt(u(8.)).flex().items_center().gap(u(8.))
                .child(icon_canvas(icon, 15., tok::INK))
                .child(div().text_size(u(13.)).font_weight(FontWeight::BOLD).child(label))
                .child(div().flex_1().text_right().text_color(c(tok::SUBTLE)).child(subtitle))
                .child(action("deck-pop-close", "✕", false).h(u(23.)).px(u(6.))
                    .on_click(cx.listener(|this, _, _, cx| { this.ws.sandbox.deck.overlays.popover = None; cx.notify(); }))))
    }

    fn player_popover(&self, right: bool, cx: &mut Context<Self>) -> Div {
        let lang = self.lang;
        let sbx = &self.ws.sandbox;
        let pk = sbx.deck.comparison_mode == ComparisonMode::DualPlayerPk;
        let subtitle = if pk {
            format!("{} · {}", stext(StageText::ModeDualPk, lang), self.t("獨立設定", "独立设置", "Independent", "개별 설정", "個別設定"))
        } else { stext(StageText::ModeSamePlayer, lang).to_owned() };
        let (title, icon, body) = if right {
            let player = if pk { self.player_fields(&sbx.right_player, true, cx) } else { self.follow_preview(cx) };
            let columns = div().flex().items_start().gap(u(12.))
                .child(stack().flex_1().child(player).children(self.hero_picker(cx)))
                .child(stack().flex_1().child(self.quick_recipes(cx)).child(self.render_what_if_controls(cx)));
            let body = stack().children(self.flair_meter()).child(columns)
                .when(!sbx.what_if.overrides.is_empty(), |d| d.child(self.render_live_sync_card_opts(false, cx)));
            (SandboxText::PodTuned, IconKind::IconStar, body)
        } else {
            (SandboxText::PodVanilla, IconKind::IconSliders, self.player_fields(&sbx.player, false, cx))
        };
        self.panel(title, subtitle, icon, cx)
            .child(div().id(if right { "pop-right-scroll" } else { "pop-left-scroll" }).min_h_0().overflow_y_scroll().p(u(12.)).child(body))
            .child(footer()
                .when(!right, |d| d.child(icon_canvas(IconKind::IconLock, 13., tok::NERF_INK))
                    .child(div().flex_1().text_color(c(tok::NERF_INK)).child(stext(StageText::VanillaLockBadge, lang))))
                .child(action("pop-reset", stext(StageText::ResetSide, lang), false).on_click(cx.listener(move |this, _, _, cx| {
                    this.ws.sandbox.reset_side_to_default(right, this.lang);
                    this.sandbox_refresh_all(cx);
                })))
                .when(right, |d| d.child(div().flex_1()).child(self.sandbox_write_back_button(true, cx)))
                .child(action("pop-apply", stext(StageText::ApplyAndReplay, lang), true).on_click(cx.listener(|this, _, _, cx| {
                    this.ws.sandbox.deck.overlays.popover = None;
                    this.ws.sandbox.playback.restart();
                    this.sandbox_refresh_all(cx);
                }))))
    }

    fn player_fields(&self, pl: &SandboxPlayerState, right: bool, cx: &mut Context<Self>) -> Div {
        let lang = self.lang;
        let presets = stack().when(!right, |d| d.flex_1()).child(text(SandboxText::PresetsLbl, lang))
            .children(player_presets(lang).into_iter().map(|p| {
                let pid = p.id;
                let selected = pl.preset_id == pid;
                let accent = if right { tok::PRIMARY } else { tok::NERF };
                div().id(SharedString::from(format!("pop-pp-{pid}"))).flex().items_center().h(u(30.)).gap(u(4.))
                    .rounded(u(7.)).border_1().px(u(7.)).cursor(CursorStyle::PointingHand)
                    .border_color(c(if selected { accent } else { tok::LINE })).hover(move |s| s.border_color(c(accent)))
                    .when(selected, |d| d.bg(c(if right { tok::PRIMARY_SOFT } else { tok::NERF_SOFT })))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        let sbx = &mut this.ws.sandbox;
                        if right { sbx.right_player.apply_preset(pid, this.lang); } else { sbx.player.apply_preset(pid, this.lang); }
                        this.sandbox_refresh_all(cx);
                    }))
                    .child(div().flex_1().min_w_0().truncate().child(p.label_for(lang)))
                    .child(div().font_family(FONT_MONO).text_color(c(tok::MUTED)).child(format!("CA {}", p.profile.ca)))
            }));
        let fields = stack().when(!right, |d| d.flex_1()).child(text(SandboxText::AttrsLbl, lang))
            .children(SANDBOX_ATTR_IDS.chunks(2).map(|pair| div().flex().gap(u(4.)).children(pair.iter().map(|&id| {
                let step = move |delta, app: &mut Self, cx: &mut Context<Self>| {
                    let sbx = &mut app.ws.sandbox;
                    if right { sbx.right_player.step_attr(id, delta); } else { sbx.player.step_attr(id, delta); }
                    app.sandbox_refresh_all(cx);
                };
                div().flex_1().min_w_0().child(mini_step(format!("pop-a-{id}"), attr_name(id, lang), pl.attr_value(id).to_string(),
                    cx.listener(move |this, _, _, cx| step(-1, this, cx)), cx.listener(move |this, _, _, cx| step(1, this, cx))))
            }))))
            .children([
                (0, SandboxText::CaLbl, pl.profile.ca.to_string(), 5),
                (1, SandboxText::RepLbl, pl.profile.reputation.to_string(), 250),
                (2, SandboxText::CfLbl, pl.profile.creative_freedom.to_string(), 1),
            ].into_iter().map(|(kind, label, value, amount)| {
                let step = move |delta, app: &mut Self, cx: &mut Context<Self>| {
                    let sbx = &mut app.ws.sandbox;
                    if right { sbx.right_player.step_meta(kind, delta); } else { sbx.player.step_meta(kind, delta); }
                    app.sandbox_refresh_all(cx);
                };
                mini_step(format!("pop-meta-{kind}"), text(label, lang).to_owned(), value,
                    cx.listener(move |this, _, _, cx| step(-amount, this, cx)), cx.listener(move |this, _, _, cx| step(amount, this, cx)))
            }));
        stack().child(div().flex().gap(u(12.)).when(right, |d| d.flex_col()).child(presets).child(fields))
            .child(div().flex().items_center().gap(u(5.))
                .child(div().flex_1().child(self.render_seg_control("pop-gen", &[AnimText::GenderMale, AnimText::GenderFemale].map(|k| anim_text::text(k, lang).into()),
                    usize::from(pl.profile.gender == PlayerGender::Female), 22., move |this, i, _, cx| {
                        let sbx = &mut this.ws.sandbox;
                        let target = if right { &mut sbx.right_player } else { &mut sbx.player };
                        target.set_gender(if i == 1 { PlayerGender::Female } else { PlayerGender::Male });
                        this.sandbox_refresh_all(cx);
                    }, cx)))
                .child(sandbox_pill_btn("pop-gk".into(), text(SandboxText::GkFlag, lang), pl.profile.is_goalkeeper, false, cx.listener(move |this, _, _, cx| {
                    let sbx = &mut this.ws.sandbox;
                    let target = if right { &mut sbx.right_player } else { &mut sbx.player };
                    target.set_goalkeeper(!target.profile.is_goalkeeper);
                    this.sandbox_refresh_all(cx);
                }))))
            .child(text(SandboxText::PpmLbl, lang))
            .child(div().flex().flex_wrap().gap(u(3.)).children(SANDBOX_PPM_DEFS.iter().map(|ppm| {
                let bit = ppm.bit;
                sandbox_pill_btn(format!("pop-ppm-{bit}").into(), ppm.label_for(lang), pl.profile.ppm_mask & ppm.mask() != 0, false,
                    cx.listener(move |this, _, _, cx| {
                        let sbx = &mut this.ws.sandbox;
                        if right { sbx.right_player.toggle_ppm(bit); } else { sbx.player.toggle_ppm(bit); }
                        this.sandbox_refresh_all(cx);
                    }))
            })))
    }

    fn follow_preview(&self, cx: &mut Context<Self>) -> Div {
        let pl = &self.ws.sandbox.player;
        stack().child(div().p(u(8.)).rounded(u(7.)).bg(c(tok::NERF_SOFT)).flex().items_center().gap(u(5.))
            .child(icon_canvas(IconKind::IconLock, 13., tok::NERF_INK))
            .child(div().text_color(c(tok::NERF_INK)).child(format!("{} · {}", stext(StageText::FollowLeftBadge, self.lang), pl.display_name(self.lang)))))
            .child(action("pop-unlock-pk", stext(StageText::UnlockDualPk, self.lang), false)
                .on_click(cx.listener(|this, _, _, cx| this.sandbox_set_comparison_mode(ComparisonMode::DualPlayerPk, cx))))
            .children(SANDBOX_ATTR_IDS[..6].chunks(2).map(|pair| {
                div().flex().gap(u(5.)).opacity(0.72).children(pair.iter().map(|&id| {
                    div().flex_1().flex().justify_between().p(u(6.)).bg(c(tok::RAIL)).rounded(u(5.))
                        .child(attr_name(id, self.lang))
                        .child(div().font_family(FONT_MONO).font_weight(FontWeight::BOLD).child(pl.attr_value(id).to_string()))
                }))
            }))
    }

    fn hero_picker(&self, cx: &mut Context<Self>) -> Option<Div> {
        let roster = &self.ws.hero.config()?.players;
        if roster.is_empty() { return None; }
        let selected = self.ws.sandbox.effective_right_player().hero_target.selected_uid;
        let choices = std::iter::once((None, text(SandboxText::HeroPickNone, self.lang).to_owned())).chain(roster.iter().map(|p| {
            let title = p.note.as_deref().filter(|s| !s.trim().is_empty()).unwrap_or_else(|| hero_preset_name(p.preset, self.lang));
            (Some(p.uid), format!("{title} · #{}", p.uid))
        }));
        Some(stack().child(text(SandboxText::HeroPickLbl, self.lang)).child(div().flex().flex_wrap().gap(u(4.)).children(choices.map(|(uid, title)| {
            sandbox_pill_btn(format!("pop-hr-{uid:?}").into(), title, selected == uid, false, cx.listener(move |this, _, _, cx| {
                this.ws.sandbox.effective_right_player_mut().bind_hero(this.ws.hero.config(), uid);
                this.sandbox_refresh_all(cx);
            }))
        }))))
    }

    fn quick_recipes(&self, cx: &mut Context<Self>) -> Div {
        stack().child(stext(StageText::QuickRecipes, self.lang)).children(recipes().into_iter().map(|(key, desc, recipe)| {
            let hidden = key == StageText::RecipeHidden5098;
            let on = self.ws.sandbox.what_if.overrides == recipe && (!hidden || self.ws.sianim_patch.is_hidden_enabled(5098));
            let accent = if hidden { tok::GOLD } else { tok::PRIMARY };
            div().id(SharedString::from(format!("rcp-{key:?}"))).flex().items_center().gap(u(4.)).px(u(8.)).py(u(4.)).rounded(u(7.)).border_1()
                .border_color(c(if on { accent } else { tok::LINE })).hover(move |s| s.border_color(c(accent))).cursor(CursorStyle::PointingHand)
                .when(on, |d| d.bg(c(if hidden { tok::GOLD_SOFT } else { tok::PRIMARY_SOFT })))
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.ws.sandbox.what_if.overrides = recipe.clone();
                    this.ws.sandbox.what_if.armed_write_back = None;
                    if hidden && !this.ws.sianim_patch.is_hidden_enabled(5098) {
                        this.ws.sianim_patch.toggle_hidden(5098);
                        this.persist_sianim_patch_config();
                    }
                    this.sandbox_refresh_all(cx);
                }))
                .child(stack().flex_1().gap(u(0.)).child(div().font_weight(FontWeight::BOLD).child(stext(key, self.lang)))
                    .child(div().text_size(u(10.5)).text_color(c(tok::MUTED)).child(stext(desc, self.lang))))
                .when(hidden, |d| d.child(div().px(u(5.)).rounded(u(8.)).bg(c(tok::GOLD)).text_color(c(tok::TOAST_BG)).child("RARE")))
        }))
    }

    fn flair_meter(&self) -> Option<Div> {
        let run = &self.ws.sandbox.run;
        if run.sim_busy { return Some(div().text_color(c(tok::MUTED)).child(text(SandboxText::Computing, self.lang))); }
        let sim = run.sim_result.as_ref()?;
        let [vanilla, tuned] = short_side_labels(self.lang);
        let cap = self.t("原版上限 50", "原版上限 50", "Vanilla cap 50", "기본 상한 50", "標準上限 50");
        Some(div().flex().items_center().gap(u(8.)).py(u(5.))
            .child(format!("{} eff", attr_name(41, self.lang)))
            .child(div().font_family(FONT_MONO).text_color(c(tok::NERF_INK)).child(format!("{vanilla} {}", sim.vanilla_eff_flair)))
            .child(div().flex_1().relative().child(share_meter(sim.tuned_eff_flair as f32 / 90., tok::GOLD, 8.))
                .child(div().absolute().left(relative(50. / 90.)).top(u(-2.)).h(u(12.)).w(u(2.)).bg(c(tok::INK))))
            .child(div().font_family(FONT_MONO).font_weight(FontWeight::BOLD).text_color(c(tok::GOLD_INK)).child(format!("{tuned} {}", sim.tuned_eff_flair)))
            .child(div().text_color(c(tok::MUTED)).child(cap)))
    }

    fn sync_popover(&self, cx: &mut Context<Self>) -> Div {
        let lang = self.lang;
        let star = self.config.star_flair.mode;
        let hero = self.ws.hero.config();
        let mode = hero.map_or(HeroMode::Off, |cfg| cfg.mode);
        let curve = self.active_preset.map_or(stext(StageText::CustomPrefix, lang), |p| preset_label(p, lang));
        let rows = [
            (StageText::SyncRowLevers, format!("{curve} · {}", stext(StageText::SyncedNow, lang)), true),
            (StageText::SyncRowStarGate, star_mode_chip(star, lang), star.is_enabled()),
            (StageText::SyncRowBeyondCap, hero_mode_name(if star.uses_live_boost() { HeroMode::On } else { HeroMode::Off }, lang).to_owned(), star.uses_live_boost()),
            (StageText::SyncRowHero, format!("{} · {}", hero_mode_name(mode, lang), hero.map_or(0, |cfg| cfg.players.len())), mode == HeroMode::On),
        ];
        self.panel(SandboxText::SyncLiveTitle, "What-If".into(), IconKind::IconRepeat, cx)
            .child(div().id("pop-sync-scroll").min_h_0().overflow_y_scroll().p(u(6.)).child(stack().gap(u(0.))
                .children(rows.into_iter().map(|(key, value, on)| {
                    div().mx(u(8.)).py(u(6.)).flex().items_center().justify_between().gap(u(6.)).border_b_1().border_color(c(tok::LINE))
                        .child(stext(key, lang)).child(div().text_right().font_weight(FontWeight::SEMIBOLD)
                            .text_color(c(if on { tok::PRIMARY } else { tok::MUTED })).child(value))
                })).child(self.render_live_sync_card_opts(true, cx))))
            .child(footer().child(stext(StageText::SyncNoAutoWrite, lang)))
    }

    fn reel_card(&self, i: usize, duel: &DuelPayload, cx: &mut Context<Self>) -> Stateful<Div> {
        let active = i == self.ws.sandbox.run.reel_index;
        let gold = rare(&duel.tuned.trace) || duel.tuned.trace.is_hidden_clip;
        let ball = self.t("第 {n} 球", "第 {n} 球", "Ball {n}", "{n}번째", "第 {n} 球").replace("{n}", &(i + 1).to_string());
        let [vanilla, tuned] = short_side_labels(self.lang);
        let branch = |side: &str, trace: &DecisionTrace, ink| div().truncate().text_size(u(10.5)).text_color(c(ink))
            .child(format!("{side}: {}", trace.chosen_branch.short_label(self.lang)));
        stack().id(SharedString::from(format!("pop-reel-row-{i}"))).flex_1().min_w_0().gap(u(3.)).p(u(6.)).rounded(u(8.)).border_1()
            .bg(c(if active { tok::GOLD_SOFT } else { tok::SURFACE })).border_color(c(if active || gold { tok::GOLD } else { tok::LINE }))
            .cursor(CursorStyle::PointingHand).hover(|s| s.border_color(c(tok::GOLD)))
            .on_click(cx.listener(move |this, _, _, cx| {
                if this.sandbox_seed_locked(cx) { return; }
                this.clear_sandbox_seed_editor();
                this.ws.sandbox.deck.overlays.reel_auto_playing = false;
                this.ws.sandbox.select_reel_step(i);
                cx.notify();
            }))
            .child(div().flex().items_center().justify_between().font_weight(FontWeight::BOLD).child(ball).child(gate_pill(duel.gate_chain.first_divergent_gate)))
            .child(div().font_family(FONT_MONO).text_size(u(10.)).text_color(c(tok::MUTED)).child(format!("#{:08X}", duel.seed)))
            .child(branch(vanilla, &duel.vanilla.trace, tok::NERF_INK))
            .child(branch(tuned, &duel.tuned.trace, if gold { tok::GOLD_INK } else { tok::PRIMARY }))
    }

    fn reel_popover(&self, cx: &mut Context<Self>) -> Div {
        let run = &self.ws.sandbox.run;
        let playing = self.ws.sandbox.deck.overlays.reel_auto_playing;
        let duels = run.reel.as_ref().map_or(&[][..], |r| r.payload.duels.as_slice());
        let base = duels.first().map_or(run.seed.wrapping_add(1), |d| d.seed);
        let subtitle = format!("{} #{base:08X} {}", stext(StageText::SeedLabel, self.lang), self.t("起連續 10 球", "起连续 10 球", "· 10 plays", "· 10회 연속", "から連続10球"));
        let summary = stext(StageText::ReelSummaryFmt, self.lang)
            .replace("{div}", &duels.iter().filter(|d| d.divergent).count().to_string())
            .replace("{rare}", &duels.iter().filter(|d| rare(&d.tuned.trace)).count().to_string())
            .replace("{total}", &duels.len().to_string());
        let status = if run.duel_busy { SandboxText::Computing } else { SandboxText::MatchedChip };
        let play = if playing { StageText::StopReel } else { StageText::PlayAllReel };
        self.panel(SandboxText::DivergentReel, subtitle, IconKind::IconReel, cx)
            .child(stack().p(u(12.)).when(duels.is_empty(), |d| d.child(div().text_center().child(text(status, self.lang))))
                .children(duels.chunks(5).enumerate().map(|(row, chunk)| {
                    div().flex().gap(u(6.)).children(chunk.iter().enumerate().map(|(col, duel)| self.reel_card(row * 5 + col, duel, cx)))
                })))
            .child(footer().child(div().flex_1().when(!duels.is_empty(), |d| d.child(summary)))
                .child(action("pop-reel-regen", self.t("重新產生", "重新生成", "Regenerate", "다시 생성", "再生成"), false)
                    .when(run.duel_busy, |b| b.opacity(0.5)).on_click(cx.listener(|this, _, _, cx| {
                        if this.sandbox_seed_locked(cx) || this.ws.sandbox.run.duel_busy { return; }
                        this.ws.sandbox.deck.overlays.reel_auto_playing = false;
                        this.ws.sandbox.run.reel = None;
                        this.sandbox_generate_reel(cx);
                    })))
                .when(!duels.is_empty(), |d| d.child(action("pop-reel-play", stext(play, self.lang), true)
                    .on_click(cx.listener(|this, _, _, cx| {
                        if this.sandbox_seed_locked(cx) { return; }
                        this.clear_sandbox_seed_editor();
                        this.ws.sandbox.toggle_reel_autoplay();
                        cx.notify();
                    })))))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn recipe_states_are_unique_and_do_not_include_manual_overrides() {
        let choices = recipes();
        assert!(choices[0].2.is_empty());
        for (i, (_, _, state)) in choices.iter().enumerate() {
            assert!(choices[..i].iter().all(|(_, _, other)| other != state));
            assert_eq!(state.override_count(), [state.curve_preset.is_some(), state.star_mode.is_some(),
                state.hero_mode.is_some(), state.hero_preset.is_some()].into_iter().filter(|v| *v).count());
        }
    }
}
