use crate::anim_text::{self, AnimText};
use crate::app::TunerApp;
use crate::i18n::{attr_name, preset_label};
use crate::sandbox_desk::{SANDBOX_ATTR_IDS, SandboxSection};
use crate::sandbox_text::{SandboxText, fill, text};
use crate::star_text::star_mode_chip;
use crate::tokens::{FONT_MONO, c, tok, u};
use crate::ui_kit::{ArmedLabels, ArmedState, ArmedTone, accordion_head, armed_button};
use crate::ui_radar_pad::{RadarEvent, RadarPadView, render_radar_pad};
use crate::ui_ws_switch::rail_frame_w;
use fm27_sandbox::sim::{
    DangerZone, PlayerGender, SANDBOX_PPM_DEFS, compute_multi_defender_pressure, player_presets,
    scenario_presets,
};
use fm27_tuner_core::vocab::{STAR_FLAIR_UI_MODES, hero_mode_name, hero_preset_name, star_flair_mode_name};
use fm27_tuner_core::{BuiltinPreset, HeroMode, HeroPresetKind, StarFlairMode};
use gpui::{AnyElement, Context, CursorStyle, Div, FontWeight, IntoElement, SharedString, div, prelude::*};
use std::rc::Rc;
use std::time::Instant;

pub(crate) fn sandbox_pill_btn(
    id: SharedString,
    label: impl Into<SharedString>,
    active: bool,
    mono: bool,
    on_click: impl Fn(&gpui::ClickEvent, &mut gpui::Window, &mut gpui::App) + 'static,
) -> AnyElement {
    div()
        .id(id).h(u(if mono { 20. } else { 22. })).px(u(6.)).rounded(u(if mono { 5. } else { 6. })).border_1()
        .flex().items_center().justify_center().text_size(u(if mono { 10. } else { 10.5 })).whitespace_nowrap()
        .when(mono, |d| d.font_family(FONT_MONO))
        .cursor(CursorStyle::PointingHand)
        .when(active, |d| {
            d.bg(c(tok::PRIMARY_SOFT)).border_color(c(tok::PRIMARY))
                .text_color(c(tok::PRIMARY)).font_weight(FontWeight::SEMIBOLD)
        })
        .when(!active, |d| {
            d.bg(c(tok::SURFACE)).border_color(c(tok::LINE))
                .text_color(c(tok::MUTED)).hover(|s| s.border_color(c(tok::PRIMARY)))
        })
        .on_click(on_click).child(label.into()).into_any_element()
}

fn pill_btn(
    id: SharedString,
    label: impl Into<SharedString>,
    active: bool,
    on_click: impl Fn(&gpui::ClickEvent, &mut gpui::Window, &mut gpui::App) + 'static,
) -> AnyElement {
    sandbox_pill_btn(id, label, active, false, on_click)
}

pub(crate) fn mini_step(
    id_base: String,
    label: String,
    val: String,
    on_dec: impl Fn(&gpui::ClickEvent, &mut gpui::Window, &mut gpui::App) + 'static,
    on_inc: impl Fn(&gpui::ClickEvent, &mut gpui::Window, &mut gpui::App) + 'static,
) -> Div {
    div()
        .flex().items_center().justify_between().gap(u(4.)).px(u(5.)).py(u(3.))
        .rounded(u(5.)).bg(c(tok::SURFACE)).border_1().border_color(c(tok::LINE))
        .child(div().flex_1().min_w_0().overflow_hidden().whitespace_nowrap().text_size(u(10.)).text_color(c(tok::MUTED)).child(label))
        .child(
            div().flex_none().flex().items_center().gap(u(2.))
                .child(div().id(SharedString::from(format!("{id_base}-m"))).w(u(16.)).h(u(16.)).rounded(u(4.)).bg(c(tok::FILL)).hover(|s| s.bg(c(tok::PRIMARY_SOFT))).flex().items_center().justify_center().text_size(u(11.)).text_color(c(tok::INK)).cursor(CursorStyle::PointingHand).on_click(on_dec).child("−"))
                .child(div().min_w(u(22.)).text_center().font_family(FONT_MONO).text_size(u(10.5)).font_weight(FontWeight::SEMIBOLD).text_color(c(tok::INK)).child(val))
                .child(div().id(SharedString::from(format!("{id_base}-p"))).w(u(16.)).h(u(16.)).rounded(u(4.)).bg(c(tok::FILL)).hover(|s| s.bg(c(tok::PRIMARY_SOFT))).flex().items_center().justify_center().text_size(u(11.)).text_color(c(tok::INK)).cursor(CursorStyle::PointingHand).on_click(on_inc).child("+")),
        )
}

impl TunerApp {
    pub(crate) fn render_sandbox_rail(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let lang = self.lang;
        let open = self.ws.sandbox.open_sections;
        let hidden_n = self.ws.sianim_patch.resolved_hidden_clips().len();
        let def_n = self.ws.sandbox.scenario.config.defenders.len();
        let sec_row = |sec: SandboxSection, key: SandboxText, aside: Option<(SharedString, u32)>, cx: &mut Context<Self>| {
            let is_open = open[sec as usize];
            accordion_head(SharedString::from(format!("sbx-acc-{sec:?}")), is_open, text(key, lang), aside)
                .px(u(10.)).border_t_1().border_color(c(tok::LINE))
                .when(is_open, |d| d.bg(c(tok::PRIMARY_SOFT)).border_l_2().border_color(c(tok::PRIMARY)))
                .on_click(cx.listener(move |this, _, _, cx| { this.ws.sandbox.toggle_section(sec); cx.notify(); }))
        };

        rail_frame_w(268.)
            .child(self.render_live_sync_card(cx))
            .child(
                div().id("sbx-rail-scroll").track_scroll(&self.ws.sandbox.rail_scroll).flex_1().min_h_0().overflow_y_scroll().flex().flex_col()
                    .child(sec_row(SandboxSection::Player, SandboxText::AccPlayer, Some((SharedString::from(format!("F{}", self.ws.sandbox.player.profile.flair)), tok::MUTED)), cx))
                    .when(open[0], |d| d.child(self.render_player_acc(cx)))
                    .child(sec_row(SandboxSection::Scenario, SandboxText::AccScenario, Some((SharedString::from(format!("1v{def_n}")), tok::MUTED)), cx))
                    .when(open[1], |d| d.child(self.render_scenario_acc(cx)))
                    .child(sec_row(SandboxSection::Weights, SandboxText::AccWeights, None, cx))
                    .when(open[2], |d| d.child(self.render_sandbox_weights_acc(cx)))
                    .child(sec_row(SandboxSection::Hidden, SandboxText::AccHidden, Some((SharedString::from(fill(SandboxText::HiddenEnabledCount, lang, &[("n", &hidden_n.to_string())])), if hidden_n > 0 { tok::ROLL_INK } else { tok::MUTED })), cx))
                    .when(open[3], |d| d.child(self.render_sandbox_hidden_acc(cx))),
            )
            .into_any_element()
    }

    pub(crate) fn render_live_sync_card(&self, cx: &mut Context<Self>) -> Div {
        self.render_live_sync_card_opts(true, cx)
    }

    pub(crate) fn sandbox_write_back_button(&self, footer: bool, cx: &mut Context<Self>) -> AnyElement {
        let sbx = &self.ws.sandbox;
        let state = if sbx.what_if.overrides.is_empty() {
            ArmedState::Disabled
        } else if let Some(secs) = sbx.remaining_secs(Instant::now()) {
            ArmedState::Armed { secs_left: secs as u8 }
        } else {
            ArmedState::Idle
        };
        let label = SharedString::from(if footer {
            self.t("寫回主調校台", "写回主调校台", "Write to Workbench", "작업대에 반영", "調整台へ反映")
        } else { text(SandboxText::WriteBack, self.lang) });
        armed_button("sbx-write-back", state, ArmedTone::PrimaryCommit, ArmedLabels {
            idle: label.clone(), armed: label, busy: text(SandboxText::Computing, self.lang).into(),
        }, if footer { 30. } else { 24. })
            .when(footer && state == ArmedState::Idle, |b| b.bg(c(tok::GOLD_SOFT)).text_color(c(tok::GOLD_INK))
                .border_1().border_color(c(tok::GOLD)).hover(|s| s.bg(c(tok::GOLD)).text_color(c(tok::KIT_OUTLINE))))
            .when(state != ArmedState::Disabled, |b| b.on_click(cx.listener(|this, _, _, cx| this.sandbox_press_write_back(cx))))
            .into_any_element()
    }

    pub(crate) fn render_live_sync_card_opts(&self, allow_inline_expand: bool, cx: &mut Context<Self>) -> Div {
        let lang = self.lang;
        let sbx = &self.ws.sandbox;
        let ov_n = sbx.what_if_override_count();
        let active = ov_n > 0;
        let hero_mode = self.ws.hero.config().map_or(HeroMode::Off, |h| h.mode);
        let mut summary = format!("{} · {}", star_mode_chip(self.config.star_flair.mode, lang), hero_mode_name(hero_mode, lang));
        if sbx.effective_right_player().hero_target.zone_preview_active {
            summary.push_str(&format!(" · {}", text(SandboxText::WhatIfZone, lang)));
        }
        let mut chips: Vec<String> = Vec::new();
        let wi = &sbx.what_if.overrides;
        if let Some(p) = wi.curve_preset { chips.push(preset_label(p, lang).to_owned()); }
        if let Some(m) = wi.star_mode { chips.push(star_mode_chip(m, lang)); }
        if let Some(m) = wi.hero_mode { chips.push(format!("H:{}", hero_mode_name(m, lang))); }
        if let Some(p) = wi.hero_preset { chips.push(hero_preset_name(p, lang).to_owned()); }
        if let Some(z) = wi.hero_zone_preview {
            chips.push(if z { text(SandboxText::WhatIfZone, lang).to_owned() } else { format!("✕ {}", text(SandboxText::WhatIfZone, lang)) });
        }

        div()
            .flex_none().m(u(8.)).p(u(8.)).rounded(u(8.))
            .bg(c(if active { tok::BOOST_SOFT } else { tok::PRIMARY_SOFT }))
            .when(active, |d| d.border_2().border_color(c(tok::BOOST)))
            .when(!active, |d| d.border_1().border_color(c(tok::PRIMARY)))
            .flex().flex_col().gap(u(5.))
            .child(
                div().flex().items_center().justify_between().gap(u(6.))
                    .child(div().text_size(u(11.5)).font_weight(FontWeight::BOLD).text_color(c(if active { tok::BOOST_INK } else { tok::PRIMARY }))
                        .child(if active { fill(SandboxText::WhatIfActiveTitle, lang, &[("n", &ov_n.to_string())]) } else { text(SandboxText::SyncLiveTitle, lang).to_owned() }))
                    .when(allow_inline_expand, |d| d.child(
                        div().id("sbx-whatif-toggle").h(u(20.)).px(u(7.)).rounded(u(5.)).bg(c(tok::SURFACE))
                            .border_1().border_color(c(tok::LINE_STRONG)).hover(|s| s.border_color(c(tok::PRIMARY)))
                            .flex().items_center().text_size(u(10.)).font_weight(FontWeight::SEMIBOLD).text_color(c(tok::INK))
                            .cursor(CursorStyle::PointingHand)
                            .on_click(cx.listener(|this, _, _, cx| { this.ws.sandbox.what_if.expanded = !this.ws.sandbox.what_if.expanded; cx.notify(); }))
                            .child(text(if sbx.what_if.expanded { SandboxText::WhatIfClose } else { SandboxText::WhatIfBtn }, lang)),
                    )),
            )
            .when(!active, |d| d.child(div().text_size(u(10.5)).text_color(c(tok::MUTED)).child(summary)))
            .when(active, |d| {
                d.child(div().flex().flex_wrap().gap(u(3.)).children(chips.into_iter().map(|ch| {
                    div().px(u(5.)).py(u(1.)).rounded(u(4.)).bg(c(tok::SURFACE)).border_1().border_color(c(tok::BOOST))
                        .text_size(u(10.)).font_weight(FontWeight::SEMIBOLD).text_color(c(tok::BOOST_INK)).child(ch)
                })))
                .child(
                    div().flex().items_center().gap(u(5.))
                        .when(allow_inline_expand, |d| d.child(self.sandbox_write_back_button(false, cx)))
                        .child(
                            div().id("sbx-whatif-reset").h(u(24.)).px(u(8.)).rounded(u(7.)).bg(c(tok::SURFACE))
                                .border_1().border_color(c(tok::LINE_STRONG)).hover(|s| s.border_color(c(tok::PRIMARY)))
                                .flex().items_center().text_size(u(11.)).text_color(c(tok::INK)).cursor(CursorStyle::PointingHand)
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.ws.sandbox.what_if.overrides = Default::default();
                                    this.ws.sandbox.what_if.armed_write_back = None;
                                    this.sandbox_refresh_all(cx);
                                }))
                                .child(text(SandboxText::ResetWhatIf, lang)),
                        ),
                )
            })
            .when(allow_inline_expand && sbx.what_if.expanded, |d| d.child(self.render_what_if_controls(cx)))
    }

    pub(crate) fn render_what_if_controls(&self, cx: &mut Context<Self>) -> Div {
        let lang = self.lang;
        let wi = &self.ws.sandbox.what_if.overrides;
        let curves: [Option<BuiltinPreset>; 4] = [None, Some(BuiltinPreset::Realism), Some(BuiltinPreset::VanillaPace), Some(BuiltinPreset::VanillaOff)];
        let stars: [Option<StarFlairMode>; 4] = [None, Some(STAR_FLAIR_UI_MODES[0]), Some(STAR_FLAIR_UI_MODES[1]), Some(STAR_FLAIR_UI_MODES[2])];
        let heroes: [Option<HeroMode>; 3] = [None, Some(HeroMode::Off), Some(HeroMode::On)];
        let h_presets = [HeroPresetKind::Steady, HeroPresetKind::Showman, HeroPresetKind::Overload];
        div()
            .pt(u(5.)).border_t_1().border_color(c(tok::LINE)).flex().flex_col().gap(u(4.))
            .child(div().text_size(u(10.)).text_color(c(tok::MUTED)).child(text(SandboxText::WhatIfCurve, lang)))
            .child(div().flex().flex_wrap().gap(u(3.)).children(curves.into_iter().enumerate().map(|(i, p)| {
                let lbl = p.map_or(text(SandboxText::WhatIfInherit, lang), |pr| preset_label(pr, lang));
                pill_btn(SharedString::from(format!("sbx-wi-cv-{i}")), lbl, wi.curve_preset == p, cx.listener(move |this, _, _, cx| {
                    this.ws.sandbox.what_if.overrides.curve_preset = p;
                    this.sandbox_refresh_all(cx);
                }))
            })))
            .child(div().text_size(u(10.)).text_color(c(tok::MUTED)).child(text(SandboxText::WhatIfStar, lang)))
            .child(div().flex().flex_wrap().gap(u(3.)).children(stars.into_iter().enumerate().map(|(i, m)| {
                let lbl = m.and_then(|mm| star_flair_mode_name(mm, lang)).unwrap_or(text(SandboxText::WhatIfInherit, lang));
                pill_btn(SharedString::from(format!("sbx-wi-st-{i}")), lbl, wi.star_mode == m, cx.listener(move |this, _, _, cx| {
                    this.ws.sandbox.what_if.overrides.star_mode = m;
                    this.sandbox_refresh_all(cx);
                }))
            })))
            .child(div().text_size(u(10.)).text_color(c(tok::MUTED)).child(text(SandboxText::WhatIfHero, lang)))
            .child(div().flex().flex_wrap().gap(u(3.)).children(heroes.into_iter().enumerate().map(|(i, m)| {
                let lbl = m.map_or(text(SandboxText::WhatIfInherit, lang), |mm| hero_mode_name(mm, lang));
                pill_btn(SharedString::from(format!("sbx-wi-hm-{i}")), lbl, wi.hero_mode == m, cx.listener(move |this, _, _, cx| {
                    this.ws.sandbox.what_if.overrides.hero_mode = m;
                    this.sandbox_refresh_all(cx);
                }))
            })))
            .child(div().text_size(u(10.)).text_color(c(tok::MUTED)).child(text(SandboxText::WhatIfHeroPreset, lang)))
            .child(div().flex().flex_wrap().gap(u(3.)).children(h_presets.into_iter().enumerate().map(|(i, hp)| {
                pill_btn(SharedString::from(format!("sbx-wi-hp-{i}")), hero_preset_name(hp, lang), wi.hero_preset == Some(hp), cx.listener(move |this, _, _, cx| {
                    this.ws.sandbox.what_if.overrides.hero_preset = if this.ws.sandbox.what_if.overrides.hero_preset == Some(hp) { None } else { Some(hp) };
                    this.sandbox_refresh_all(cx);
                }))
            })).child(pill_btn(
                SharedString::from("sbx-wi-zone"),
                text(SandboxText::WhatIfZone, lang),
                wi.hero_zone_preview.unwrap_or(self.ws.sandbox.effective_right_player().hero_target.zone_preview_active),
                cx.listener(|this, _, _, cx| {
                    let base = this.ws.sandbox.effective_right_player().hero_target.zone_preview_active;
                    this.ws.sandbox.what_if.overrides.hero_zone_preview =
                        toggle_what_if_zone(this.ws.sandbox.what_if.overrides.hero_zone_preview, base);
                    this.sandbox_refresh_all(cx);
                }),
            )))
            .child(self.render_seg_control("sbx-wi-watch", &[SharedString::from(text(SandboxText::WatchedMatch, lang)), SharedString::from(text(SandboxText::UnwatchedMatch, lang))], usize::from(!self.ws.sandbox.what_if.is_watched_match), 24., |this, i, _, cx| {
                this.ws.sandbox.what_if.is_watched_match = i == 0;
                this.sandbox_refresh_all(cx);
            }, cx))
    }

    fn render_player_acc(&self, cx: &mut Context<Self>) -> Div {
        let lang = self.lang;
        let pl = &self.ws.sandbox.player;
        let presets = player_presets(lang);
        let hero_players: Vec<(u32, String)> = self.ws.hero.config().map(|cfg| {
            cfg.players.iter().map(|p| {
                let note = p.note.as_deref().filter(|s| !s.trim().is_empty()).unwrap_or("");
                let lbl = if note.is_empty() { format!("#{} · {}", p.uid, hero_preset_name(p.preset, lang)) } else { format!("{note} (#{})", p.uid) };
                (p.uid, lbl)
            }).collect()
        }).unwrap_or_default();
        let bound_lbl = pl.hero_target.selected_uid
            .and_then(|uid| hero_players.iter().find(|(id, _)| *id == uid).map(|(_, l)| l.clone()))
            .unwrap_or_else(|| text(if hero_players.is_empty() { SandboxText::HeroRosterEmpty } else { SandboxText::HeroPickNone }, lang).to_owned());

        div()
            .px(u(8.)).pb(u(8.)).flex().flex_col().gap(u(6.))
            .child(div().text_size(u(10.)).text_color(c(tok::MUTED)).child(text(SandboxText::PresetsLbl, lang)))
            .child(div().flex().flex_wrap().gap(u(3.)).children(presets.into_iter().map(|p| {
                let pid = p.id;
                pill_btn(SharedString::from(format!("sbx-pp-{pid}")), p.label_for(lang), pl.preset_id == pid, cx.listener(move |this, _, _, cx| {
                    this.ws.sandbox.player.apply_preset(pid, this.lang);
                    this.sandbox_refresh_all(cx);
                }))
            })))
            .child(
                div().flex().flex_col().gap(u(3.))
                    .child(
                        div().id("sbx-hero-pick-btn").h(u(24.)).px(u(8.)).rounded(u(6.)).bg(c(tok::SURFACE))
                            .border_1().border_color(c(if pl.hero_target.selected_uid.is_some() { tok::PRIMARY } else { tok::LINE_STRONG }))
                            .flex().items_center().justify_between().text_size(u(10.5)).text_color(c(tok::INK)).cursor(CursorStyle::PointingHand)
                            .on_click(cx.listener(|this, _, _, cx| { this.ws.sandbox.player.hero_picker_open = !this.ws.sandbox.player.hero_picker_open; cx.notify(); }))
                            .child(div().overflow_hidden().whitespace_nowrap().child(format!("{}: {bound_lbl}", text(SandboxText::HeroPickLbl, lang))))
                            .child(div().text_color(c(tok::MUTED)).child("▾")),
                    )
                    .when(pl.hero_picker_open, |d| {
                        d.child(
                            div().p(u(4.)).rounded(u(6.)).bg(c(tok::SURFACE)).border_1().border_color(c(tok::LINE))
                                .flex().flex_col().gap(u(2.))
                                .child(pill_btn(SharedString::from("sbx-hp-none"), text(SandboxText::HeroPickNone, lang), pl.hero_target.selected_uid.is_none(), cx.listener(|this, _, _, cx| {
                                    this.ws.sandbox.player.bind_hero(None, None);
                                    this.sandbox_refresh_all(cx);
                                })))
                                .children(hero_players.into_iter().map(|(uid, lbl)| {
                                    pill_btn(SharedString::from(format!("sbx-hp-{uid}")), lbl, pl.hero_target.selected_uid == Some(uid), cx.listener(move |this, _, _, cx| {
                                        let cfg = this.ws.hero.config().cloned();
                                        this.ws.sandbox.player.bind_hero(cfg.as_ref(), Some(uid));
                                        this.sandbox_refresh_all(cx);
                                    }))
                                })),
                        )
                    }),
            )
            .child(div().text_size(u(10.)).text_color(c(tok::MUTED)).child(text(SandboxText::AttrsLbl, lang)))
            .child(div().flex().flex_col().gap(u(3.)).children((0..6).map(|row| {
                let a = SANDBOX_ATTR_IDS[row * 2];
                let b = SANDBOX_ATTR_IDS[row * 2 + 1];
                div().flex().gap(u(4.))
                    .child(div().flex_1().min_w_0().child(mini_step(format!("sbx-a-{a}"), attr_name(a, lang).to_owned(), pl.attr_value(a).to_string(), cx.listener(move |this, _, _, cx| { this.ws.sandbox.player.step_attr(a, -1); this.sandbox_refresh_all(cx); }), cx.listener(move |this, _, _, cx| { this.ws.sandbox.player.step_attr(a, 1); this.sandbox_refresh_all(cx); }))))
                    .child(div().flex_1().min_w_0().child(mini_step(format!("sbx-a-{b}"), attr_name(b, lang).to_owned(), pl.attr_value(b).to_string(), cx.listener(move |this, _, _, cx| { this.ws.sandbox.player.step_attr(b, -1); this.sandbox_refresh_all(cx); }), cx.listener(move |this, _, _, cx| { this.ws.sandbox.player.step_attr(b, 1); this.sandbox_refresh_all(cx); }))))
            })))
            .child(
                div().flex().flex_col().gap(u(3.))
                    .child(mini_step("sbx-ca".into(), text(SandboxText::CaLbl, lang).to_owned(), pl.profile.ca.to_string(), cx.listener(|this, _, _, cx| { this.ws.sandbox.player.step_meta(0, -5); this.sandbox_refresh_all(cx); }), cx.listener(|this, _, _, cx| { this.ws.sandbox.player.step_meta(0, 5); this.sandbox_refresh_all(cx); })))
                    .child(mini_step("sbx-rep".into(), text(SandboxText::RepLbl, lang).to_owned(), pl.profile.reputation.to_string(), cx.listener(|this, _, _, cx| { this.ws.sandbox.player.step_meta(1, -250); this.sandbox_refresh_all(cx); }), cx.listener(|this, _, _, cx| { this.ws.sandbox.player.step_meta(1, 250); this.sandbox_refresh_all(cx); })))
                    .child(mini_step("sbx-cf".into(), text(SandboxText::CfLbl, lang).to_owned(), pl.profile.creative_freedom.to_string(), cx.listener(|this, _, _, cx| { this.ws.sandbox.player.step_meta(2, -1); this.sandbox_refresh_all(cx); }), cx.listener(|this, _, _, cx| { this.ws.sandbox.player.step_meta(2, 1); this.sandbox_refresh_all(cx); })))
                    .child(
                        div().flex().gap(u(4.)).items_center()
                            .child(div().flex_1().min_w_0().child(self.render_seg_control("sbx-gender-seg", &[SharedString::from(anim_text::text(AnimText::GenderMale, lang)), SharedString::from(anim_text::text(AnimText::GenderFemale, lang))], usize::from(pl.profile.gender == PlayerGender::Female), 22., |this, i, _, cx| {
                                this.ws.sandbox.player.set_gender(if i == 1 { PlayerGender::Female } else { PlayerGender::Male });
                                this.sandbox_refresh_all(cx);
                            }, cx)))
                            .child(pill_btn(SharedString::from("sbx-gk-flag"), text(SandboxText::GkFlag, lang), pl.profile.is_goalkeeper, cx.listener(|this, _, _, cx| {
                                this.ws.sandbox.player.set_goalkeeper(!this.ws.sandbox.player.profile.is_goalkeeper);
                                this.sandbox_refresh_all(cx);
                            }))),
                    ),
            )
            .child(div().text_size(u(10.)).text_color(c(tok::MUTED)).child(text(SandboxText::PpmLbl, lang)))
            .child(div().flex().flex_wrap().gap(u(3.)).children(SANDBOX_PPM_DEFS.iter().map(|ppm| {
                let on = (pl.profile.ppm_mask & ppm.mask()) != 0;
                let bit = ppm.bit;
                pill_btn(SharedString::from(format!("sbx-ppm-{bit}")), ppm.label_for(lang), on, cx.listener(move |this, _, _, cx| {
                    this.ws.sandbox.player.toggle_ppm(bit);
                    this.sandbox_refresh_all(cx);
                }))
            })))
    }

    pub(crate) fn render_scenario_acc(&self, cx: &mut Context<Self>) -> Div {
        let presets = scenario_presets(self.lang);
        div().flex().flex_col().gap(u(6.))
            .children(presets.chunks(2).map(|pair| div().flex().gap(u(4.)).children(pair.iter().map(|p| {
                let id = p.id;
                div().flex_1().min_w_0().child(pill_btn(format!("sbx-sc-{id}").into(), p.label_for(self.lang),
                    self.ws.sandbox.scenario.preset_id == id, cx.listener(move |this, _, _, cx| this.sandbox_select_scenario(id, cx))))
            }))))
            .child(self.render_scenario_acc_compact(cx))
    }

    pub(crate) fn render_scenario_acc_compact(&self, cx: &mut Context<Self>) -> Div {
        let lang = self.lang;
        let sc = &self.ws.sandbox.scenario;
        let pressure = compute_multi_defender_pressure(&sc.config.defenders, sc.config.exit_angle_deg, sc.config.danger_zone);
        let entity = cx.entity().clone();
        let radar = render_radar_pad(
            RadarPadView {
                id: SharedString::from("sbx-radar"),
                defenders: sc.config.defenders.clone(),
                exit_angle_deg: sc.config.exit_angle_deg,
                danger_zone: sc.config.danger_zone,
                narrow_veto_active: pressure.narrow_veto_primary,
                selected_defender: Some(sc.selected_defender),
                lang,
            },
            sc.radar_state.clone(),
            Rc::new(move |ev, _window, cx| {
                let _ = entity.update(cx, |this, cx| match ev {
                    RadarEvent::SelectDefender(i) => { this.ws.sandbox.scenario.selected_defender = i; cx.notify(); }
                    RadarEvent::MoveDefender { index, angle_deg, dist_m } => { this.ws.sandbox.scenario.update_defender_polar(index, angle_deg, dist_m); cx.notify(); }
                    RadarEvent::MoveExitAngle { exit_angle_deg } => { this.ws.sandbox.scenario.config.exit_angle_deg = exit_angle_deg; cx.notify(); }
                    RadarEvent::DragEnd => { this.sandbox_refresh_all(cx); }
                });
            }),
        );
        let dz = sc.config.danger_zone;

        div()
            .px(u(8.)).pb(u(8.)).flex().flex_col().gap(u(6.))
            .child(div().w_full().flex().justify_center().child(radar))
            .child(
                div().flex().items_center().justify_between()
                    .child(div().text_size(u(10.5)).font_weight(FontWeight::SEMIBOLD).text_color(c(tok::INK)).child(fill(SandboxText::DefendersLbl, lang, &[("n", &sc.config.defenders.len().to_string())])))
                    .when(sc.config.defenders.len() < 3, |d| {
                        d.child(pill_btn(SharedString::from("sbx-add-def"), text(SandboxText::AddDefender, lang), false, cx.listener(|this, _, _, cx| { this.ws.sandbox.scenario.add_defender(this.lang); this.sandbox_refresh_all(cx); })))
                    }),
            )
            .children(sc.config.defenders.iter().enumerate().map(|(i, def)| {
                let can_rm = sc.config.defenders.len() > 1;
                div().px(u(6.)).py(u(4.)).rounded(u(6.)).bg(c(tok::SURFACE)).border_1()
                    .border_color(c(if sc.selected_defender == i { tok::BOOST } else { tok::LINE }))
                    .flex().flex_wrap().items_center().gap(u(4.))
                    .child(div().font_family(FONT_MONO).text_size(u(10.)).font_weight(FontWeight::BOLD).text_color(c(tok::DEF_INK)).child(format!("#{} {:.0}° {:.1}m", i + 1, def.angle_deg, def.dist_m)))
                    .child(pill_btn(SharedString::from(format!("sbx-dr-{i}")), def.role.label(lang), false, cx.listener(move |this, _, _, cx| { this.ws.sandbox.scenario.cycle_defender_role(i, this.lang); this.sandbox_refresh_all(cx); })))
                    .child(pill_btn(SharedString::from(format!("sbx-dp-{i}")), def.profile.label(lang), false, cx.listener(move |this, _, _, cx| { this.ws.sandbox.scenario.cycle_defender_profile(i); this.sandbox_refresh_all(cx); })))
                    .when(can_rm, |d| d.child(pill_btn(SharedString::from(format!("sbx-dx-{i}")), "✕", false, cx.listener(move |this, _, _, cx| { this.ws.sandbox.scenario.remove_defender(i); this.sandbox_refresh_all(cx); }))))
            }))
            .child(mini_step("sbx-spd".into(), text(SandboxText::CarrySpeed, lang).to_owned(), format!("{:.1}", sc.config.carry_speed), cx.listener(|this, _, _, cx| { this.ws.sandbox.scenario.config.carry_speed = (this.ws.sandbox.scenario.config.carry_speed - 0.4).clamp(0.5, 9.5); this.sandbox_refresh_all(cx); }), cx.listener(|this, _, _, cx| { this.ws.sandbox.scenario.config.carry_speed = (this.ws.sandbox.scenario.config.carry_speed + 0.4).clamp(0.5, 9.5); this.sandbox_refresh_all(cx); })))
            .child(mini_step("sbx-ang".into(), text(SandboxText::ExitAngle, lang).to_owned(), format!("{:.0}°", sc.config.exit_angle_deg), cx.listener(|this, _, _, cx| { this.ws.sandbox.scenario.config.exit_angle_deg = (this.ws.sandbox.scenario.config.exit_angle_deg - 10.0).clamp(-180.0, 180.0); this.sandbox_refresh_all(cx); }), cx.listener(|this, _, _, cx| { this.ws.sandbox.scenario.config.exit_angle_deg = (this.ws.sandbox.scenario.config.exit_angle_deg + 10.0).clamp(-180.0, 180.0); this.sandbox_refresh_all(cx); })))
            .child(mini_step("sbx-bh".into(), text(SandboxText::BallHeight, lang).to_owned(), format!("{:.2}m", sc.config.ball_height_m), cx.listener(|this, _, _, cx| { this.ws.sandbox.scenario.config.ball_height_m = (this.ws.sandbox.scenario.config.ball_height_m - 0.2).clamp(0.1, 2.5); this.sandbox_refresh_all(cx); }), cx.listener(|this, _, _, cx| { this.ws.sandbox.scenario.config.ball_height_m = (this.ws.sandbox.scenario.config.ball_height_m + 0.2).clamp(0.1, 2.5); this.sandbox_refresh_all(cx); })))
            .child(div().text_size(u(10.)).text_color(c(tok::MUTED)).child(text(SandboxText::DangerZoneLbl, lang)))
            .child(div().flex().flex_col().gap(u(3.)).children((0..2).map(|r| {
                let (za, zb) = (DangerZone::ALL[r * 2], DangerZone::ALL[r * 2 + 1]);
                div().flex().gap(u(4.))
                    .child(div().flex_1().min_w_0().child(pill_btn(SharedString::from(format!("sbx-dz-{}", za.as_str())), za.label(lang), dz == za, cx.listener(move |this, _, _, cx| { this.ws.sandbox.scenario.set_danger_zone(za); this.sandbox_refresh_all(cx); }))))
                    .child(div().flex_1().min_w_0().child(pill_btn(SharedString::from(format!("sbx-dz-{}", zb.as_str())), zb.label(lang), dz == zb, cx.listener(move |this, _, _, cx| { this.ws.sandbox.scenario.set_danger_zone(zb); this.sandbox_refresh_all(cx); }))))
            })))
    }
}

fn toggle_what_if_zone(current: Option<bool>, base_active: bool) -> Option<bool> {
    let next = !current.unwrap_or(base_active);
    (next != base_active).then_some(next)
}

#[cfg(test)]
mod tests {
    use super::toggle_what_if_zone;
    use crate::sandbox_desk::plan_what_if_write_back;
    use fm27_sandbox::sim::{SandboxHeroEvalTarget, SandboxWhatIfOverrides};

    #[test]
    fn toggle_what_if_zone_supports_full_on_writeback_off_writeback_cycle() {
        let mut target = SandboxHeroEvalTarget::default();
        let mut ov = SandboxWhatIfOverrides::default();
        ov.hero_zone_preview = toggle_what_if_zone(ov.hero_zone_preview, target.zone_preview_active);
        assert_eq!(ov.hero_zone_preview, Some(true));
        let (_, plan1) = plan_what_if_write_back(&mut ov, &mut target, false, None);
        assert!(!plan1.hero_skipped && !plan1.mutates_levers && target.zone_preview_active && ov.is_empty());

        ov.hero_zone_preview = toggle_what_if_zone(ov.hero_zone_preview, target.zone_preview_active);
        assert_eq!(ov.hero_zone_preview, Some(false));
        assert_eq!(toggle_what_if_zone(ov.hero_zone_preview, target.zone_preview_active), None);
        let (_, plan2) = plan_what_if_write_back(&mut ov, &mut target, false, None);
        assert!(!plan2.hero_skipped && !target.zone_preview_active && ov.is_empty());
    }
}
