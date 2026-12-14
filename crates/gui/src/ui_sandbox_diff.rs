use crate::anim_text::{self, AnimText};
use crate::app::TunerApp;
use crate::sandbox_text::{SandboxText, fill, text};
use crate::stage25d::{IconKind, icon_canvas};
use crate::stage_text::{StageText, stext};
use crate::ui_sandbox_drawers::share_meter;
use crate::tokens::{FONT_MONO, c, tok, u};
use crate::ui_kit::{StatusChipKind, card, card_title, note, status_chip, status_chip_with_icon};
use crate::ui_sandbox_rail::sandbox_pill_btn;
use crate::ui_tip::text_tip;
use fm27_sandbox::patch::{
    DiffLineKind, HIDDEN_PATCH_SPECS, PassSkillTarget, ROOT_POS_DIR_FEATURE_INDEX, SchemaTier,
    SianimDiskStatus, SkillsLongMode, VANILLA_FALLBACK_COST_THRESHOLD, build_schema_diffs,
    builtin_vanilla_schema, detect_renorm_paradox,
};
use gpui::{AnyElement, Context, CursorStyle, Div, FontWeight, IntoElement, SharedString, div, prelude::*};

fn tiny_chip(id: &str, label: impl Into<SharedString>, active: bool, on_click: impl Fn(&gpui::ClickEvent, &mut gpui::Window, &mut gpui::App) + 'static) -> AnyElement {
    sandbox_pill_btn(SharedString::from(id.to_owned()), label, active, true, on_click)
}

impl TunerApp {
    pub(crate) fn render_sandbox_diff_tab(&self, cx: &mut Context<Self>) -> AnyElement {
        let lang = self.lang;
        let disk = self.ws.anim.disk_status().clone();
        let chip = match &disk {
            SianimDiskStatus::Vanilla2720 => {
                status_chip(StatusChipKind::Vanilla, text(SandboxText::DiskVanilla, lang))
            }
            SianimDiskStatus::PatchedByTuner { patched_clips, .. } => status_chip(
                StatusChipKind::Patched,
                fill(SandboxText::DiskPatched, lang, &[("n", &patched_clips.len().to_string())]),
            ),
            SianimDiskStatus::UnsupportedVersionLocked { .. } => status_chip_with_icon(
                StatusChipKind::Locked,
                icon_canvas(IconKind::IconLock, 10., tok::ERR),
                text(SandboxText::DiskLocked, lang),
            ),
            SianimDiskStatus::CodeSignedReadOnly => {
                status_chip(StatusChipKind::Neutral, anim_text::text(AnimText::StatusReadOnly, lang))
            }
            SianimDiskStatus::MissingSianim => {
                status_chip(StatusChipKind::Neutral, text(SandboxText::DiskMissing, lang))
            }
        };
        let extra_disk = match &disk {
            SianimDiskStatus::PatchedByTuner { backup_valid: true, .. } => {
                Some(status_chip(StatusChipKind::Vanilla, text(SandboxText::BackupValidBadge, lang)).into_any_element())
            }
            SianimDiskStatus::UnsupportedVersionLocked { observed_sha256 } => Some(
                div().font_family(FONT_MONO).text_size(u(10.)).text_color(c(tok::ERR))
                    .child(format!("SHA-256: {}…", &observed_sha256[..observed_sha256.len().min(16)]))
                    .into_any_element(),
            ),
            _ => None,
        };
        let recheck_btn = div()
            .id("sbx-diff-recheck").h(u(22.)).px(u(8.)).rounded(u(6.))
            .bg(c(tok::SURFACE)).border_1().border_color(c(tok::LINE_STRONG))
            .hover(|s| s.border_color(c(tok::PRIMARY))).text_size(u(10.5)).text_color(c(tok::INK))
            .flex().items_center().cursor(CursorStyle::PointingHand)
            .on_click(cx.listener(|this, _, _, cx| { this.refresh_sianim_disk_status(cx); }))
            .child(text(SandboxText::RescanDisk, lang));
        let disk_card = card()
            .child(card_title(text(SandboxText::DiskStatusTitle, lang).to_owned(), None))
            .child(div().flex().flex_wrap().items_center().gap(u(6.)).child(chip).children(extra_disk).child(div().flex_1()).child(recheck_btn))
            .when(self.ws.anim.deploy.is_read_only(), |d| d.child(note(anim_text::text(AnimText::ReadOnlyDetail, lang).to_owned(), tok::MUTED)))
            .children(self.render_sianim_revert("sbx-diff-revert", cx));

        let has_changes = self.ws.sianim_patch.has_any_changes();
        let diffs = build_schema_diffs(&self.ws.sianim_patch, None);
        let changed_diffs: Vec<_> = diffs.into_iter().filter(|d| d.changed).collect();
        let (empty_schema_key, empty_schema_tone) = empty_schema_note(&self.ws.anim.deploy, has_changes);
        let schema_card = card()
            .child(card_title(text(SandboxText::SchemaDiffTitle, lang).to_owned(), Some(format!("{}/3", changed_diffs.len()))))
            .when(changed_diffs.is_empty(), |d| d.child(note(text(empty_schema_key, lang).to_owned(), empty_schema_tone)))
            .children(changed_diffs.into_iter().map(|df| {
                div().flex().flex_col().gap(u(4.)).child(
                    div().flex().items_center().justify_between().gap(u(6.))
                        .child(div().font_family(FONT_MONO).text_size(u(11.)).font_weight(FontWeight::SEMIBOLD).text_color(c(tok::INK)).child(df.file_name))
                        .child(div().font_family(FONT_MONO).text_size(u(10.)).text_color(c(tok::ROLL_INK))
                            .child(format!("thr {:.0}→{:.0} · rpd {:.2}→{:.2}", df.vanilla_threshold, df.tuned_threshold, df.vanilla_rpd, df.tuned_rpd))),
                ).child(
                    div().p(u(6.)).rounded(u(6.)).bg(c(tok::CODE_BG)).border_1().border_color(c(tok::LINE))
                        .flex().flex_col().gap(u(1.)).overflow_hidden()
                        .children(df.lines.into_iter().map(|ln| {
                            let (bg, fg, pfx) = match ln.kind {
                                DiffLineKind::Added => (Some(tok::PRIMARY_SOFT), tok::PRIMARY, "+"),
                                DiffLineKind::Removed => (Some(tok::ERR_SOFT), tok::ERR, "-"),
                                DiffLineKind::Context => (None, tok::MUTED, " "),
                            };
                            div().px(u(4.)).rounded(u(3.)).when_some(bg, |d, b| d.bg(c(b)))
                                .font_family(FONT_MONO).text_size(u(10.)).text_color(c(fg)).whitespace_nowrap()
                                .child(format!("{pfx}{}", ln.text))
                        })),
                )
            }));

        let patches = self.ws.sianim_patch.resolved_byte_patches();
        let (empty_pack_key, empty_pack_tone) = empty_pack_note(&self.ws.anim.deploy, has_changes);
        let pack_card = card()
            .child(card_title(text(SandboxText::PackPatchTitle, lang).to_owned(), Some(format!("{} B", patches.len()))))
            .when(patches.is_empty(), |d| d.child(note(text(empty_pack_key, lang).to_owned(), empty_pack_tone)))
            .when(!patches.is_empty(), |d| {
                d.child(
                    div().flex().items_center().gap(u(6.)).pb(u(3.)).border_b_1().border_color(c(tok::LINE))
                        .text_size(u(10.)).font_weight(FontWeight::SEMIBOLD).text_color(c(tok::MUTED))
                        .child(div().flex_1().child(text(SandboxText::ColClip, lang)))
                        .child(div().w(u(76.)).child(text(SandboxText::ColOffset, lang)))
                        .child(div().w(u(74.)).child(text(SandboxText::ColBytes, lang))),
                )
                .children(patches.into_iter().map(|p| {
                    div().flex().items_center().gap(u(6.)).py(u(2.)).border_b_1().border_color(c(tok::GRID))
                        .child(div().flex_1().min_w_0().overflow_hidden().whitespace_nowrap().text_size(u(10.5)).text_color(c(tok::INK)).child(format!("#{} {}", p.clip_id, p.clip_name)))
                        .child(div().w(u(76.)).font_family(FONT_MONO).text_size(u(10.)).text_color(c(tok::MUTED)).child(format!("0x{:X}", p.offset)))
                        .child(div().w(u(74.)).font_family(FONT_MONO).text_size(u(10.)).font_weight(FontWeight::SEMIBOLD).text_color(c(tok::ROLL_INK)).child(format!("{:02X}→{:02X}", p.before, p.after)))
                }))
            });

        div().flex().flex_col().gap(u(10.))
            .child(disk_card).child(schema_card).child(pack_card)
            .child(note(text(SandboxText::DeployHintNote, lang).to_owned(), tok::MUTED))
            .into_any_element()
    }

    fn reset_sianim_schema_weights(&mut self, cx: &mut Context<Self>) {
        self.ws.sianim_patch.basic = Default::default();
        self.ws.sianim_patch.flair = Default::default();
        self.ws.sianim_patch.rare = Default::default();
        self.persist_sianim_patch_config();
        self.sandbox_refresh_all(cx);
    }

    pub(crate) fn render_sandbox_weights_acc(&self, cx: &mut Context<Self>) -> Div {
        let lang = self.lang;
        let paradox = detect_renorm_paradox(&self.ws.sianim_patch);
        let tiers = [SchemaTier::Rare, SchemaTier::Flair, SchemaTier::Basic];
        div()
            .px(u(8.)).pb(u(8.)).flex().flex_col().gap(u(6.))
            .children(paradox.map(|w| {
                let tier = w.tier;
                div().p(u(8.)).rounded(u(7.)).bg(c(tok::BOOST_SOFT))
                    .border_1().border_color(c(tok::BOOST)).border_l_4()
                    .flex().flex_col().gap(u(5.))
                    .child(
                        div().flex().items_start().gap(u(6.))
                            .child(div().pt(u(2.)).child(icon_canvas(IconKind::IconWarn, 12., tok::BOOST_INK)))
                            .child(div().flex_1().text_size(u(10.5)).line_height(u(14.5)).text_color(c(tok::BOOST_INK)).child(w.message(lang))),
                    )
                    .child(
                        div().flex().gap(u(4.))
                            .child(tiny_chip("sbx-fix-paradox", text(SandboxText::FixParadox, lang), true, cx.listener(move |this, _, _, cx| {
                                this.ws.sianim_patch.schema_override_mut(tier).fallback_cost_threshold = Some(9999.0);
                                this.persist_sianim_patch_config();
                                this.sandbox_refresh_all(cx);
                            })))
                            .child(tiny_chip("sbx-paradox-reset", text(SandboxText::ResetWeights, lang), false, cx.listener(|this, _, _, cx| {
                                this.reset_sianim_schema_weights(cx);
                            }))),
                    )
            }))
            .children(tiers.into_iter().map(|tier| self.render_schema_tier_box(tier, cx)))
            .child(
                div().id("sbx-weights-reset").h(u(24.)).rounded(u(6.)).bg(c(tok::SURFACE))
                    .border_1().border_color(c(tok::LINE_STRONG)).hover(|s| s.border_color(c(tok::PRIMARY)))
                    .flex().items_center().justify_center().text_size(u(11.)).text_color(c(tok::INK))
                    .cursor(CursorStyle::PointingHand)
                    .on_click(cx.listener(|this, _, _, cx| { this.reset_sianim_schema_weights(cx); }))
                    .child(text(SandboxText::ResetWeights, lang)),
            )
    }

    fn render_schema_tier_box(&self, tier: SchemaTier, cx: &mut Context<Self>) -> Div {
        let lang = self.lang;
        let base = builtin_vanilla_schema(tier);
        let ov = self.ws.sianim_patch.schema_override(tier);
        let cur_thr = ov.fallback_cost_threshold.unwrap_or(VANILLA_FALLBACK_COST_THRESHOLD);
        let van_rpd = base.features[ROOT_POS_DIR_FEATURE_INDEX].weight;
        let cur_rpd = ov.root_pos_dir_weight.unwrap_or(van_rpd);
        let thr_presets = [150.0_f64, 300.0, 500.0, 9999.0];
        let rpd_presets = [0.0_f64, 2.0, 5.0, van_rpd];

        div().p(u(8.)).rounded(u(7.)).bg(c(tok::SURFACE)).border_1().border_color(c(tok::LINE))
            .flex().flex_col().gap(u(5.))
            .child(div().text_size(u(11.)).font_weight(FontWeight::SEMIBOLD).text_color(c(tok::INK)).child(tier.label(lang)))
            .child(
                div().flex().items_center().justify_between().text_size(u(10.)).text_color(c(tok::MUTED))
                    .child(text(SandboxText::ThresholdLbl, lang))
                    .child(div().font_family(FONT_MONO).text_color(c(if (cur_thr - 150.0).abs() > 0.1 { tok::BOOST_INK } else { tok::INK })).child(format!("{cur_thr:.0}"))),
            )
            .child(div().flex().gap(u(3.)).children(thr_presets.into_iter().map(|val| {
                let on = (cur_thr - val).abs() < 0.5;
                let lbl = if val >= 9000.0 { "9999".to_string() } else { format!("{val:.0}") };
                tiny_chip(&format!("sbx-thr-{}-{lbl}", tier.key()), lbl, on, cx.listener(move |this, _, _, cx| {
                    this.ws.sianim_patch.schema_override_mut(tier).fallback_cost_threshold =
                        ((val - VANILLA_FALLBACK_COST_THRESHOLD).abs() > 0.1).then_some(val);
                    this.persist_sianim_patch_config();
                    this.sandbox_refresh_all(cx);
                }))
            })))
            .child(
                div().flex().items_center().justify_between().text_size(u(10.)).text_color(c(tok::MUTED))
                    .child(text(SandboxText::RpdWeightSub, lang))
                    .child(div().font_family(FONT_MONO).text_color(c(if (cur_rpd - van_rpd).abs() > 0.05 { tok::BOOST_INK } else { tok::INK }))
                        .child(format!("{cur_rpd:.2} ({})", fill(SandboxText::VanillaTick, lang, &[("v", &format!("{van_rpd:.2}"))])))),
            )
            .child(div().flex().gap(u(3.)).children(rpd_presets.into_iter().enumerate().map(|(i, val)| {
                let is_van = i == 3;
                let on = (cur_rpd - val).abs() < 0.05;
                let lbl = if is_van { format!("{van_rpd:.1}*") } else { format!("{val:.0}") };
                tiny_chip(&format!("sbx-rpd-{}-{i}", tier.key()), lbl, on, cx.listener(move |this, _, _, cx| {
                    this.ws.sianim_patch.schema_override_mut(tier).root_pos_dir_weight = (!is_van).then_some(val);
                    this.persist_sianim_patch_config();
                    this.sandbox_refresh_all(cx);
                }))
            })))
    }

    pub(crate) fn render_sandbox_hidden_acc(&self, cx: &mut Context<Self>) -> Div {
        let lang = self.lang;
        let patch = &self.ws.sianim_patch;
        let shares = fm27_sandbox::compute_hidden_move_pool_shares(patch, self.ws.anim.catalog().or(self.ws.sandbox.run.catalog.as_deref()));
        let long_labels = [StageText::Unlock5130ModeB, StageText::Unlock5130ModeA].map(|k| SharedString::from(stext(k, lang)));
        let pass_labels = [StageText::Unlock4716Target6, StageText::Unlock4716Target1].map(|k| SharedString::from(stext(k, lang)));
        let long_idx = usize::from(patch.skills_long_mode == SkillsLongMode::ModeA);
        let pass_idx = usize::from(patch.pass_skill_target == PassSkillTarget::Kick);
        let wide = self.ws.sandbox.deck.overlays.drawer.is_some();
        div().px(u(6.)).pb(u(8.)).flex().flex_col().gap(u(4.))
            .child(card_title(text(SandboxText::AccHidden, lang).to_owned(), Some(stext(StageText::RarePoolWeight, lang).to_owned())))
            .children(HIDDEN_PATCH_SPECS.iter().zip(shares).map(|(spec, (cid, share))| {
                let on = patch.is_hidden_enabled(cid);
                let bytes = spec.patches_for(patch.skills_long_mode, patch.pass_skill_target);
                let change = bytes.first().map_or_else(String::new, |p| format!("{:02X}→{:02X} · {} B", p.before, p.after, bytes.len()));
                let action = spec.target_action_label(patch.pass_skill_target);
                let toggle = div().id(SharedString::from(format!("sbx-hid-chk-{cid}")))
                    .when(wide, |d| d.flex_1()).min_w_0().flex().items_center().gap(u(7.)).cursor(CursorStyle::PointingHand)
                    .tooltip(text_tip(format!("{} · {action}\n{}", spec.label(lang), spec.note(lang)), lang.font(), self.last_scale_out.effective_scale))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.ws.sianim_patch.toggle_hidden(cid);
                        this.persist_sianim_patch_config();
                        this.sandbox_refresh_all(cx);
                    }))
                    .child(div().flex_none().w(u(30.)).h(u(17.)).rounded(u(999.)).p(u(2.)).flex()
                        .bg(c(if on { tok::ROLL } else { tok::LINE_STRONG })).when(on, |d| d.justify_end())
                        .child(div().w(u(13.)).h(u(13.)).rounded(u(999.)).bg(c(tok::SURFACE))))
                    .child(div().flex_1().min_w_0().flex().flex_col()
                        .child(div().truncate().text_size(u(11.)).font_weight(FontWeight::SEMIBOLD)
                            .text_color(c(tok::ROLL_INK)).child(format!("#{cid}  {}", spec.label(lang))))
                        .child(div().truncate().font_family(FONT_MONO).text_size(u(9.5)).text_color(c(tok::MUTED)).child(action)));
                let meter = div().when(wide, |d| d.w(u(132.))).flex().flex_col().gap(u(2.))
                    .child(div().flex().items_center().gap(u(6.))
                        .child(div().flex_1().child(share_meter(share / 100., tok::ROLL, 7.)))
                        .child(div().font_family(FONT_MONO).text_size(u(10.5)).text_color(c(tok::ROLL_INK)).child(format!("{share:.1}%"))))
                    .child(div().font_family(FONT_MONO).text_size(u(9.5)).text_color(c(tok::MUTED)).child(change));
                let options = match cid {
                    5130 => Some(self.render_seg_control("sbx-long-mode", &long_labels, long_idx, 24., |this, i, _, cx| {
                        this.ws.sianim_patch.skills_long_mode = if i == 0 { SkillsLongMode::ModeB } else { SkillsLongMode::ModeA };
                        this.persist_sianim_patch_config();
                        this.sandbox_refresh_all(cx);
                    }, cx)),
                    4716 => Some(self.render_seg_control("sbx-pass-tgt", &pass_labels, pass_idx, 24., |this, i, _, cx| {
                        this.ws.sianim_patch.pass_skill_target = if i == 0 { PassSkillTarget::KickSkillRare } else { PassSkillTarget::Kick };
                        this.persist_sianim_patch_config();
                        this.sandbox_refresh_all(cx);
                    }, cx)),
                    _ => None,
                };
                let preview = div().id(SharedString::from(format!("sbx-hid-play-{cid}")))
                    .flex_none().px(u(6.)).h(u(23.)).rounded(u(5.)).bg(c(tok::SURFACE)).border_1().border_color(c(tok::LINE_STRONG))
                    .hover(|s| s.border_color(c(tok::ROLL))).flex().items_center().justify_center().gap(u(4.)).cursor(CursorStyle::PointingHand)
                    .tooltip(text_tip(text(SandboxText::PreviewInAnimLib, lang).to_owned(), lang.font(), self.last_scale_out.effective_scale))
                    .on_click(cx.listener(move |this, _, _, cx| this.open_anim_clip_by_id(cid, cx)))
                    .child(icon_canvas(IconKind::IconPlay, 11., tok::ROLL)).text_size(u(10.5)).child(stext(StageText::MoveLibPreview, lang));
                div().px(u(7.)).py(u(3.)).rounded(u(7.)).bg(c(if on { tok::ROLL_SOFT } else { tok::SURFACE }))
                    .border_1().border_color(c(if on { tok::ROLL } else { tok::LINE })).flex().gap(u(7.))
                    .when(wide, |d| d.items_center()).when(!wide, |d| d.flex_col())
                    .child(toggle).child(meter).children(options.map(|o| div().when(wide, |d| d.w(u(214.))).child(o))).child(preview)
            }))
    }
}

fn empty_schema_note(deploy: &crate::anim_desk::SianimDeployState, has_any_changes: bool) -> (SandboxText, u32) {
    if has_any_changes && deploy.can_opt_in() && deploy.disk_modified_schemas.into_iter().any(|m| m) {
        (SandboxText::RestoreSchemasNote, tok::ROLL_INK)
    } else {
        (SandboxText::NoSchemaChanges, tok::MUTED)
    }
}

fn empty_pack_note(deploy: &crate::anim_desk::SianimDeployState, has_any_changes: bool) -> (SandboxText, u32) {
    if has_any_changes && deploy.can_opt_in() && deploy.disk_pack_has_patched_clips() {
        (SandboxText::RestorePackNote, tok::ROLL_INK)
    } else {
        (SandboxText::NoPackPatches, tok::MUTED)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::anim_desk::SianimDeployState;

    #[test]
    fn empty_diff_notes_warn_when_opt_in_deploy_will_restore_patched_disk() {
        let mut st = SianimDeployState {
            disk_status: SianimDiskStatus::PatchedByTuner { backup_valid: true, patched_clips: vec![5098] },
            disk_modified_schemas: [false, false, true],
            ..Default::default()
        };
        assert_eq!(empty_schema_note(&st, true), (SandboxText::RestoreSchemasNote, tok::ROLL_INK));
        assert_eq!(empty_pack_note(&st, true), (SandboxText::RestorePackNote, tok::ROLL_INK));
        assert_eq!(empty_schema_note(&st, false), (SandboxText::NoSchemaChanges, tok::MUTED));
        assert_eq!(empty_pack_note(&st, false), (SandboxText::NoPackPatches, tok::MUTED));
        st.disk_status = SianimDiskStatus::PatchedByTuner { backup_valid: false, patched_clips: vec![5098] };
        assert_eq!(empty_schema_note(&st, true), (SandboxText::NoSchemaChanges, tok::MUTED));
        assert_eq!(empty_pack_note(&st, true), (SandboxText::NoPackPatches, tok::MUTED));
        st.disk_status = SianimDiskStatus::UnsupportedVersionLocked { observed_sha256: "abc".into() };
        assert_eq!(empty_schema_note(&st, true), (SandboxText::NoSchemaChanges, tok::MUTED));
        assert_eq!(empty_pack_note(&st, true), (SandboxText::NoPackPatches, tok::MUTED));
        st.disk_status = SianimDiskStatus::Vanilla2720;
        st.disk_modified_schemas = [false; 3];
        assert_eq!(empty_schema_note(&st, true), (SandboxText::NoSchemaChanges, tok::MUTED));
        assert_eq!(empty_pack_note(&st, true), (SandboxText::NoPackPatches, tok::MUTED));
    }
}
