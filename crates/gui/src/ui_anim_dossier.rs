//! Right technical dossier (`340/360px`) for the Official Animation Library workspace (`Ctrl+5`).

use crate::anim_text::{self, AnimText};
use crate::app::TunerApp;
use crate::stage25d::{IconKind, icon_canvas};
use crate::tokens::{FONT_MONO, c, tok, u};
use crate::ui_kit::{card, card_title, note, tier_badge};
use crate::ui_ws_switch::{dossier_frame_w, side_width};
use fm27_sandbox::patch::{HiddenPatchSpec, PassSkillTarget, SkillsLongMode, hidden_patch_spec};
use fm27_sandbox::pose::mirror_contact_node_name;
use fm27_sandbox::sianim::{AnimBankId, AnimClipData, AnimClipMeta, BallKinematics};
use gpui::{
    AnyElement, Context, CursorStyle, Div, FontWeight, IntoElement, SharedString, Window, div,
    prelude::*, relative,
};

fn meta_row(label: &'static str, value: String, mono: bool) -> Div {
    div()
        .flex().items_start().justify_between().gap(u(8.)).py(u(2.5))
        .border_b_1().border_color(c(tok::GRID))
        .child(div().flex_none().text_size(u(11.)).text_color(c(tok::MUTED)).child(label))
        .child(
            div()
                .flex_1().min_w_0().text_right().text_size(u(11.)).text_color(c(tok::INK))
                .when(mono, |d| d.font_family(FONT_MONO).text_size(u(10.5)))
                .child(value),
        )
}

fn kin_cell(label: &'static str, value: String) -> Div {
    div()
        .flex_1().min_w_0().px(u(7.)).py(u(6.)).rounded(u(6.)).bg(c(tok::CODE_BG))
        .border_1().border_color(c(tok::LINE))
        .flex().flex_col().gap(u(2.))
        .child(div().text_size(u(10.)).text_color(c(tok::MUTED)).whitespace_nowrap().child(label))
        .child(div().font_family(FONT_MONO).text_size(u(12.)).font_weight(FontWeight::BOLD).text_color(c(tok::INK)).child(value))
}

impl TunerApp {
    /// Renders the responsive (`340/360px`) Animation Library technical dossier column.
    pub(crate) fn render_anim_dossier(&self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let width = side_width(window).1;
        let Some(meta) = self.ws.anim.selected_meta() else {
            return dossier_frame_w(width).into_any_element();
        };
        let clip = self.ws.anim.peek_selected_clip();
        let unlock_spec = (meta.bank == AnimBankId::Pack)
            .then(|| hidden_patch_spec(meta.id as u32))
            .flatten();

        dossier_frame_w(width)
            .child(
                div()
                    .id("anim-dossier-scroll")
                    .flex_1().min_h_0().overflow_y_scroll().p(u(12.))
                    .flex().flex_col().gap(u(10.))
                    .child(self.render_anim_meta_card(meta))
                    .child(self.render_anim_contact_card(meta, clip, cx))
                    .child(self.render_anim_ball_card(meta, clip))
                    .when(!meta.ppm_hint_for(self.lang).trim().is_empty(), |d| d.child(self.render_anim_ppm_card(meta)))
                    .when_some(unlock_spec, |d, spec| d.child(self.render_anim_unlock_card(spec, cx))),
            )
            .into_any_element()
    }

    fn render_anim_meta_card(&self, meta: &AnimClipMeta) -> Div {
        let lang = self.lang;
        let enums = if meta.action_names.is_empty() {
            "0:NONE".to_owned()
        } else {
            meta.action_names.join(", ")
        };
        let bank_str = format!("{} · #{}", meta.bank.as_str(), meta.id);
        let dur_str = format!("{:.2}s · {}f (60 fps)", meta.duration_sec, meta.frames);
        card()
            .child(
                div()
                    .flex().items_center().justify_between().gap(u(6.))
                    .child(
                        div()
                            .flex_1().min_w_0().text_size(u(13.5)).font_weight(FontWeight::BOLD)
                            .text_color(c(tok::INK)).child(meta.label(lang).to_owned()),
                    )
                    .child(tier_badge(meta.tier, lang)),
            )
            .child(div().text_size(u(11.)).font_weight(FontWeight::SEMIBOLD).text_color(c(tok::MUTED)).child(anim_text::text(AnimText::DossierMetaTitle, lang)))
            .child(
                div().flex().flex_col()
                    .child(meta_row(anim_text::text(AnimText::FieldFile, lang), meta.path.clone(), true))
                    .child(meta_row(anim_text::text(AnimText::FieldBank, lang), bank_str, true))
                    .child(meta_row(anim_text::text(AnimText::FieldEnum, lang), enums, true))
                    .child(meta_row(anim_text::text(AnimText::FieldDuration, lang), dur_str, true)),
            )
    }

    fn render_anim_contact_card(
        &self,
        meta: &AnimClipMeta,
        clip: Option<&AnimClipData>,
        cx: &mut Context<Self>,
    ) -> Div {
        let lang = self.lang;
        let total = meta.frames.max(1);
        let denom = total.saturating_sub(1).max(1) as f32;
        let cur_frac = (self.ws.anim.play.frame / denom).clamp(0.0, 1.0);
        let mirrored = self.ws.anim.play.mirror;
        let fmt_node = |raw: &str| if mirrored { mirror_contact_node_name(raw) } else { raw.to_owned() };
        let items: Vec<(u32, String)> = match clip {
            Some(c) => c.genuine_contacts().map(|ev| {
                let raw = if ev.node_name.is_empty() { ev.action_name.as_str() } else { ev.node_name.as_str() };
                (ev.frame, fmt_node(raw))
            }).collect(),
            None => meta.contact_frames.iter().enumerate().map(|(i, &f)| {
                let nm = meta.contact_nodes.get(i).map(|s| fmt_node(s)).unwrap_or_else(|| format!("F{f}"));
                (f, nm)
            }).collect(),
        };
        let count_aside = (!items.is_empty()).then(|| format!("{}×", items.len()));
        let mut box_el = card().child(card_title(anim_text::text(AnimText::ContactTitle, lang).to_owned(), count_aside));
        if items.is_empty() {
            return box_el.child(note(anim_text::text(AnimText::ContactEmpty, lang).to_owned(), tok::MUTED));
        }
        let ticks: Vec<f32> = items.iter().map(|(f, _)| (*f as f32 / denom).clamp(0.0, 1.0)).collect();
        let timeline = div()
            .relative().w_full().h(u(16.)).rounded(u(4.)).bg(c(tok::TRACK)).overflow_hidden()
            .children(ticks.into_iter().map(|tf| {
                div().absolute().left(relative(tf)).top(u(1.)).bottom(u(1.)).w(u(2.)).bg(c(tok::GOLD_INK))
            }))
            .child(div().absolute().left(relative(cur_frac)).top_0().bottom_0().w(u(2.)).bg(c(tok::PRIMARY)));

        let cur_frame = self.ws.anim.play.frame;
        let chips = div()
            .flex().flex_wrap().gap(u(4.))
            .children(items.into_iter().enumerate().map(|(ix, (f, label))| {
                let near = (f as f32 - cur_frame).abs() <= 6.0;
                div()
                    .id(SharedString::from(format!("anim-contact-{ix}")))
                    .h(u(22.)).px(u(7.)).rounded(u(999.)).border_1()
                    .flex().items_center().gap(u(4.)).cursor(CursorStyle::PointingHand)
                    .font_family(FONT_MONO).text_size(u(10.5)).font_weight(FontWeight::SEMIBOLD)
                    .when(near, |d| d.bg(c(tok::GOLD_SOFT)).border_color(c(tok::GOLD)).text_color(c(tok::GOLD_INK)))
                    .when(!near, |d| {
                        d.bg(c(tok::SURFACE_SUBTLE)).border_color(c(tok::LINE)).text_color(c(tok::INK))
                            .hover(|s| s.border_color(c(tok::PRIMARY)).text_color(c(tok::PRIMARY)))
                    })
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.ws.anim.play.jump_to_frame_and_pause(f as f32, total);
                        cx.notify();
                    }))
                    .child(format!("F{f}"))
                    .when(!label.is_empty() && label != format!("F{f}"), |d| {
                        d.child(div().text_size(u(10.)).font_weight(FontWeight::NORMAL).child(label))
                    })
            }));
        box_el = box_el.child(timeline)
            .child(chips)
            .child(note(anim_text::text(AnimText::ContactHint, lang).to_owned(), tok::MUTED));
        box_el
    }

    fn render_anim_ball_card(&self, meta: &AnimClipMeta, clip: Option<&AnimClipData>) -> Div {
        let lang = self.lang;
        let ball = clip.map(|c| c.ball).unwrap_or(BallKinematics {
            out_speed: meta.ball_speed_out,
            out_elev_deg: meta.ball_elev_out,
            ..Default::default()
        });
        let has_release = !ball.is_zero() || ball.out_speed.abs() > 1e-3 || ball.in_speed.abs() > 1e-3;
        let mut box_c = card().child(card_title(anim_text::text(AnimText::BallKinTitle, lang).to_owned(), None));
        if !has_release {
            return box_c.child(
                div().flex().items_center().gap(u(6.))
                    .child(icon_canvas(IconKind::IconBall, 12., tok::MUTED))
                    .child(note(anim_text::text(AnimText::NoBallRelease, lang).to_owned(), tok::MUTED)),
            );
        }
        box_c = box_c.child(
            div().flex().gap(u(6.))
                .child(kin_cell(anim_text::text(AnimText::BallOutSpeed, lang), format!("{:.1} m/s", ball.out_speed)))
                .child(kin_cell(anim_text::text(AnimText::BallOutElev, lang), format!("{:.1}°", ball.out_elev_deg)))
                .child(kin_cell(anim_text::text(AnimText::BallInSpeed, lang), format!("{:.1} m/s", ball.in_speed))),
        );
        box_c
    }

    fn render_anim_ppm_card(&self, meta: &AnimClipMeta) -> Div {
        card()
            .child(card_title(anim_text::text(AnimText::PpmHintTitle, self.lang).to_owned(), None))
            .child(note(meta.ppm_hint_for(self.lang).to_owned(), tok::INK))
    }

    fn render_anim_unlock_card(&self, spec: &'static HiddenPatchSpec, cx: &mut Context<Self>) -> Div {
        let lang = self.lang;
        let enabled = self.ws.sianim_patch.is_hidden_enabled(spec.id);
        let clip_id = spec.id;
        let target_lbl = spec.target_action_label(self.ws.sianim_patch.pass_skill_target);

        let mut box_c = card()
            .border_color(c(if enabled { tok::ROLL } else { tok::LINE_STRONG }))
            .when(enabled, |d| d.bg(c(tok::ROLL_SOFT)))
            .child(
                div()
                    .flex().items_center().justify_between().gap(u(6.))
                    .child(
                        div().text_size(u(13.)).font_weight(FontWeight::SEMIBOLD).text_color(c(tok::INK))
                            .child(anim_text::text(AnimText::UnlockBridgeTitle, lang)),
                    )
                    .child(
                        div().font_family(FONT_MONO).text_size(u(10.5)).font_weight(FontWeight::SEMIBOLD)
                            .text_color(c(if enabled { tok::ROLL_INK } else { tok::MUTED }))
                            .child(target_lbl),
                    ),
            )
            .child(note(spec.note(lang).to_owned(), tok::INK));

        if clip_id == 5130 {
            let mode_idx = usize::from(self.ws.sianim_patch.skills_long_mode == SkillsLongMode::ModeA);
            let seg = self.render_seg_control(
                "anim-unlock-5130-mode",
                &[SharedString::from("Mode B (0.37s)"), SharedString::from("Mode A (5.60s)")],
                mode_idx,
                24.,
                |this, idx, _, cx| {
                    this.ws.sianim_patch.skills_long_mode = if idx == 1 { SkillsLongMode::ModeA } else { SkillsLongMode::ModeB };
                    this.persist_sianim_patch_config();
                    this.mark_workbench_dirty();
                    cx.notify();
                },
                cx,
            );
            box_c = box_c.child(
                div().flex().flex_col().gap(u(4.))
                    .child(div().text_size(u(10.5)).font_weight(FontWeight::SEMIBOLD).text_color(c(tok::MUTED)).child(anim_text::text(AnimText::ModeOptLabel, lang)))
                    .child(seg),
            );
        } else if clip_id == 4716 {
            let tgt_idx = usize::from(self.ws.sianim_patch.pass_skill_target == PassSkillTarget::Kick);
            let seg = self.render_seg_control(
                "anim-unlock-4716-tgt",
                &[SharedString::from("6:KICK_SKILL_RARE"), SharedString::from("1:KICK")],
                tgt_idx,
                24.,
                |this, idx, _, cx| {
                    this.ws.sianim_patch.pass_skill_target = if idx == 1 { PassSkillTarget::Kick } else { PassSkillTarget::KickSkillRare };
                    this.persist_sianim_patch_config();
                    this.mark_workbench_dirty();
                    cx.notify();
                },
                cx,
            );
            box_c = box_c.child(
                div().flex().flex_col().gap(u(4.))
                    .child(div().text_size(u(10.5)).font_weight(FontWeight::SEMIBOLD).text_color(c(tok::MUTED)).child(anim_text::text(AnimText::TargetOptLabel, lang)))
                    .child(seg),
            );
        }

        let toggle_btn = div()
            .id("anim-unlock-toggle").flex_1().h(u(28.)).px(u(10.)).rounded(u(7.)).border_1()
            .flex().items_center().justify_center().text_size(u(11.5)).font_weight(FontWeight::SEMIBOLD)
            .whitespace_nowrap().cursor(CursorStyle::PointingHand)
            .when(enabled, |d| {
                d.bg(c(tok::SURFACE)).border_color(c(tok::ROLL)).text_color(c(tok::ROLL_INK))
                    .hover(|s| s.border_color(c(tok::ERR)).text_color(c(tok::ERR)))
            })
            .when(!enabled, |d| {
                d.bg(c(tok::SURFACE)).border_color(c(tok::LINE_STRONG)).text_color(c(tok::INK))
                    .hover(|s| s.border_color(c(tok::PRIMARY)).text_color(c(tok::PRIMARY)))
            })
            .on_click(cx.listener(move |this, _, _, cx| {
                this.ws.sianim_patch.toggle_hidden(clip_id);
                this.persist_sianim_patch_config();
                this.mark_workbench_dirty();
                cx.notify();
            }))
            .child(anim_text::text(if enabled { AnimText::UnlockRemove } else { AnimText::UnlockAdd }, lang));

        let sandbox_btn = div()
            .id("anim-unlock-sandbox").flex_1().h(u(28.)).px(u(10.)).rounded(u(7.))
            .bg(c(tok::PRIMARY)).hover(|s| s.bg(c(tok::PRIMARY_HOVER)))
            .text_size(u(11.5)).font_weight(FontWeight::SEMIBOLD).text_color(c(tok::PRIMARY_INK))
            .whitespace_nowrap().flex().items_center().justify_center().cursor(CursorStyle::PointingHand)
            .on_click(cx.listener(move |this, _, _, cx| {
                this.jump_to_hidden_clip(clip_id, cx);
            }))
            .child(anim_text::text(AnimText::TestInSandbox, lang));

        box_c.child(div().flex().gap(u(6.)).pt(u(2.)).child(toggle_btn).child(sandbox_btn))
    }
}
