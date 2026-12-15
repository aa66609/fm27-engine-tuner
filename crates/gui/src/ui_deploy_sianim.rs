//! Opt-in `shared/data/sianim/` Deploy Confirm section, SHA-256 disk status refresh, and shared 4s revert control.

use crate::anim_desk::{REVERT_ARM_SECS, SianimDeployState};
use crate::anim_text::{self, AnimText};
use crate::app::{ToastKind, TunerApp};
use crate::settings::{default_sandbox_path, save_sandbox_patch_to_path};
use crate::stage25d::{IconKind, icon_canvas};
use crate::tokens::{FONT_MONO, c, tok, u};
use crate::ui_kit::{
    ArmedLabels, ArmedState, ArmedTone, StatusChipKind, armed_button, error_summary_box, note,
    status_chip, status_chip_with_icon,
};
use fm27_sandbox::patch::{
    BackupStatus, SchemaFileDiff, SchemaTier, SianimDiskStatus, SkillFeature, SkillSchema,
    build_schema_diffs, builtin_vanilla_schema, inspect_backup_status, inspect_sianim_disk_status,
    revert_sianim_to_vanilla, schemas_dir, schemas_numerically_differ,
};
use fm27_sandbox::sianim::skeleton::load_schema_file;
use fm27_tuner_core::Lang;
use gpui::{AnyElement, Context, CursorStyle, Div, FontWeight, IntoElement, SharedString, div, prelude::*};
use std::path::Path;
use std::time::{Duration, Instant};

fn inspect_disk_modified_schemas(game_dir: &Path, status: &SianimDiskStatus) -> [bool; 3] {
    let dir = schemas_dir(game_dir);
    let patched = matches!(status, SianimDiskStatus::PatchedByTuner { .. });
    let mut out = [false; 3];
    for (idx, tier) in [SchemaTier::Basic, SchemaTier::Flair, SchemaTier::Rare].into_iter().enumerate() {
        out[idx] = match load_schema_file(&dir.join(tier.file_name())) {
            Ok(def) => {
                let parsed = SkillSchema {
                    fallback_cost_threshold: def.fallback_cost_threshold,
                    features: def.features.into_iter().map(|f| SkillFeature { name: f.name, weight: f.weight }).collect(),
                };
                schemas_numerically_differ(&parsed, &builtin_vanilla_schema(tier))
            }
            Err(_) => patched,
        };
    }
    out
}

fn pack_deploy_row_label(deploy: &SianimDeployState, clip_count: usize, byte_count: usize, lang: Lang) -> (String, bool) {
    if clip_count > 0 { (anim_text::pack_patch_summary(lang, clip_count, byte_count), true) }
    else if deploy.can_opt_in() && deploy.disk_pack_has_patched_clips() { (anim_text::text(AnimText::RestoreVanillaRow, lang).to_owned(), true) }
    else { (anim_text::text(AnimText::UnchangedRow, lang).to_owned(), false) }
}

fn schema_deploy_row_label(deploy: &SianimDeployState, d: &SchemaFileDiff, lang: Lang) -> (String, bool) {
    let code = match d.tier { SchemaTier::Rare => "RARE", SchemaTier::Flair => "FLAIR", SchemaTier::Basic => "BASIC" };
    if d.changed { (anim_text::schema_change_summary(lang, code, d.vanilla_threshold, d.tuned_threshold, d.vanilla_rpd, d.tuned_rpd, true), true) }
    else if deploy.can_opt_in() && deploy.disk_schema_modified(d.tier) { (anim_text::text(AnimText::RestoreVanillaRow, lang).to_owned(), true) }
    else { (anim_text::text(AnimText::UnchangedRow, lang).to_owned(), false) }
}

fn sianim_status_chip(status: &SianimDiskStatus, backup_corrupted: bool, loading: bool, lang: Lang) -> Div {
    if loading { return status_chip(StatusChipKind::Neutral, anim_text::text(AnimText::StatusChecking, lang)); }
    match status {
        SianimDiskStatus::Vanilla2720 if backup_corrupted => status_chip(StatusChipKind::Warning, anim_text::text(AnimText::StatusLocked, lang)),
        SianimDiskStatus::Vanilla2720 => status_chip(StatusChipKind::Vanilla, anim_text::text(AnimText::StatusVanilla, lang)),
        SianimDiskStatus::PatchedByTuner { backup_valid: true, .. } => status_chip(StatusChipKind::Patched, anim_text::text(AnimText::StatusPatched, lang)),
        SianimDiskStatus::PatchedByTuner { backup_valid: false, .. } => status_chip(StatusChipKind::Warning, anim_text::text(AnimText::StatusPatched, lang)),
        SianimDiskStatus::UnsupportedVersionLocked { .. } => status_chip_with_icon(StatusChipKind::Locked, icon_canvas(IconKind::IconLock, 10., tok::ERR), anim_text::text(AnimText::StatusLocked, lang)),
        SianimDiskStatus::CodeSignedReadOnly => status_chip(StatusChipKind::Neutral, anim_text::text(AnimText::StatusReadOnly, lang)),
        SianimDiskStatus::MissingSianim => status_chip(StatusChipKind::Neutral, anim_text::text(AnimText::StatusMissing, lang)),
    }
}

fn sianim_file_row(name: &'static str, detail: String, active: bool, checked: bool, lang: Lang) -> Div {
    let (shown, ink) = match (active, checked) {
        (false, _) => (detail, tok::MUTED),
        (true, true) => (detail, tok::ROLL_INK),
        (true, false) => (format!("{detail} ({})", anim_text::text(AnimText::UncheckedHint, lang)), tok::MUTED),
    };
    div()
        .flex().items_start().gap(u(8.)).py(u(3.5)).border_b_1().border_color(c(tok::GRID))
        .child(div().w(u(156.)).flex_none().font_family(FONT_MONO).text_size(u(10.5)).line_height(u(15.5)).text_color(c(tok::INK)).child(name))
        .child(div().flex_1().min_w_0().text_size(u(11.)).line_height(u(15.5)).text_color(c(ink)).when(active && checked, |d| d.font_weight(FontWeight::SEMIBOLD)).child(shown))
}

pub(crate) fn render_checkbox(checked: bool, enabled: bool) -> Div {
    div()
        .flex_none().w(u(15.)).h(u(15.)).rounded(u(4.)).border_1()
        .border_color(c(if checked { tok::PRIMARY } else { tok::SUBTLE }))
        .bg(c(if checked { tok::PRIMARY } else { tok::SURFACE }))
        .when(!enabled, |d| d.opacity(0.45))
        .flex().items_center().justify_center()
        .text_size(u(10.5)).font_weight(FontWeight::BOLD).text_color(c(tok::PRIMARY_INK))
        .when(checked, |d| d.child("✓"))
}

impl TunerApp {
    /// Resets the Deploy Confirm `sianim` opt-in checkbox to unchecked and refreshes SHA-256 status.
    pub(crate) fn prepare_deploy_sianim(&mut self, cx: &mut Context<Self>) {
        self.ws.anim.deploy.opt_in = false;
        self.ws.anim.deploy.disarm_revert();
        self.refresh_sianim_disk_status(cx);
    }

    /// Persists the current `SianimPatchConfig` draft cleanly to `%APPDATA%\FM27EngineTuner\sandbox.json`.
    pub(crate) fn persist_sianim_patch_config(&self) {
        let _ = save_sandbox_patch_to_path(&default_sandbox_path(), &self.ws.sianim_patch);
    }

    /// Inspects the FM27 `shared/data/sianim/` SHA-256 fingerprint on a background thread.
    pub(crate) fn refresh_sianim_disk_status(&mut self, cx: &mut Context<Self>) {
        self.ws.anim.deploy.disk_status_gen = self.ws.anim.deploy.disk_status_gen.wrapping_add(1);
        let gen_id = self.ws.anim.deploy.disk_status_gen;
        let Some(game_dir) = self.fm27_info.as_ref().map(|i| i.path.clone()) else {
            self.ws.anim.deploy.disk_status = SianimDiskStatus::MissingSianim;
            self.ws.anim.deploy.backup_corrupted = false;
            self.ws.anim.deploy.disk_modified_schemas = [false; 3];
            self.ws.anim.deploy.disk_status_loading = false;
            self.ws.anim.deploy.opt_in = false;
            return;
        };
        self.ws.anim.deploy.disk_status_loading = true;
        cx.spawn(async move |this, cx| {
            let (status, backup_corrupted, modified_schemas) = cx.background_executor().spawn(async move {
                let status = inspect_sianim_disk_status(&game_dir);
                if matches!(status, SianimDiskStatus::CodeSignedReadOnly) {
                    return (status, false, [false; 3]);
                }
                let corrupted = !matches!(status, SianimDiskStatus::PatchedByTuner { backup_valid: true, .. })
                    && matches!(inspect_backup_status(&game_dir), BackupStatus::Corrupted { .. });
                let mods = inspect_disk_modified_schemas(&game_dir, &status);
                (status, corrupted, mods)
            }).await;
            let _ = this.update(cx, |app, cx| {
                if app.ws.anim.deploy.disk_status_gen == gen_id {
                    app.ws.anim.deploy.disk_status = status;
                    app.ws.anim.deploy.backup_corrupted = backup_corrupted;
                    app.ws.anim.deploy.disk_modified_schemas = modified_schemas;
                    app.ws.anim.deploy.disk_status_loading = false;
                    if !app.ws.anim.deploy.can_opt_in() { app.ws.anim.deploy.opt_in = false; }
                    cx.notify();
                }
            });
        }).detach();
    }

    /// Handles the two-stage 4-second armed confirmation flow for reverting vanilla `sianim`.
    fn press_sianim_revert(&mut self, cx: &mut Context<Self>) {
        if self.ws.anim.deploy.revert_busy || !self.ws.anim.deploy.can_revert() { return; }
        let now = Instant::now();
        if self.ws.anim.deploy.revert_secs_left(now).is_some() {
            self.ws.anim.deploy.disarm_revert();
            self.action_revert_sianim(cx);
            return;
        }
        self.ws.anim.deploy.revert_armed_at = Some(now);
        cx.notify();
        cx.spawn(async move |this, cx| {
            for step in 1..=REVERT_ARM_SECS {
                cx.background_executor().timer(Duration::from_secs(1)).await;
                let keep_going = this.update(cx, |app, cx| {
                    if app.ws.anim.deploy.revert_armed_at != Some(now) { return false; }
                    if step >= REVERT_ARM_SECS { app.ws.anim.deploy.disarm_revert(); }
                    cx.notify();
                    step < REVERT_ARM_SECS
                }).unwrap_or(false);
                if !keep_going { break; }
            }
        }).detach();
    }

    /// Executes verified vanilla `sianim` restoration on a background thread and reports via toast.
    pub(crate) fn action_revert_sianim(&mut self, cx: &mut Context<Self>) {
        if self.ws.anim.deploy.revert_busy {
            return;
        }
        let Some(game_dir) = self.fm27_info.as_ref().map(|i| i.path.clone()) else {
            return;
        };
        let lang = self.lang;
        let target_dir = game_dir.clone();
        self.ws.anim.deploy.revert_busy = true;
        self.ws.anim.deploy.opt_in = false;
        self.ws.anim.deploy.disarm_revert();
        cx.notify();
        cx.spawn(async move |this, cx| {
            let outcome = cx.background_executor().spawn(async move { revert_sianim_to_vanilla(&game_dir, lang) }).await;
            let _ = this.update(cx, |app, cx| {
                app.ws.anim.deploy.revert_busy = false;
                app.ws.anim.deploy.opt_in = false;
                let same_dir = app.fm27_info.as_ref().is_some_and(|i| i.path == target_dir);
                let reloaded = match outcome {
                    Ok(_) => {
                        if same_dir {
                            app.ws.anim.deploy.disk_status = SianimDiskStatus::Vanilla2720;
                            app.ws.anim.deploy.backup_corrupted = false;
                            app.ws.anim.deploy.disk_modified_schemas = [false; 3];
                        }
                        app.set_toast(ToastKind::Success, anim_text::text(AnimText::RevertSuccessToast, app.lang), None, cx);
                        same_dir
                    }
                    Err(e) => {
                        app.set_toast(ToastKind::Error, format!("{e:#}"), None, cx);
                        false
                    }
                };
                if reloaded { app.reload_anim_catalog(false, cx); } else { app.refresh_sianim_disk_status(cx); }
                cx.notify();
            });
        }).detach();
    }

    /// Shared 4-second two-stage armed "Revert Vanilla sianim" button used in both Deploy modal and Sandbox Diff tab.
    pub(crate) fn render_sianim_revert(
        &self,
        id_prefix: &'static str,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let deploy = &self.ws.anim.deploy;
        if !deploy.is_patched() && !deploy.revert_busy {
            return None;
        }
        let state = if deploy.revert_busy {
            ArmedState::Busy
        } else if !deploy.can_revert() {
            ArmedState::Disabled
        } else if let Some(secs_left) = deploy.revert_secs_left(Instant::now()) {
            ArmedState::Armed { secs_left }
        } else {
            ArmedState::Idle
        };
        let labels = ArmedLabels {
            idle: anim_text::text(AnimText::RevertIdle, self.lang).into(),
            armed: anim_text::text(AnimText::RevertArmed, self.lang).into(),
            busy: anim_text::text(AnimText::RevertBusy, self.lang).into(),
        };
        let armed = matches!(state, ArmedState::Armed { .. });
        let interactive = matches!(state, ArmedState::Idle | ArmedState::Armed { .. });
        let btn = armed_button(
            SharedString::from(format!("{id_prefix}-sianim-revert")),
            state,
            ArmedTone::DangerRevert,
            labels,
            28.,
        )
        .when(interactive, |d| {
            d.on_click(cx.listener(|this, _, _, cx| {
                this.press_sianim_revert(cx);
            }))
        })
        .when(armed, |d| {
            d.on_mouse_down_out(cx.listener(|this, _, _, cx| {
                this.ws.anim.deploy.disarm_revert();
                cx.notify();
            }))
        });
        Some(btn.into_any_element())
    }

    /// Renders the opt-in `shared/data/sianim/` patch card inside the Deploy Confirm modal.
    pub(crate) fn render_deploy_sianim(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let has_changes = self.ws.sianim_patch.has_any_changes();
        let deploy = &self.ws.anim.deploy;
        let lang = self.lang;
        if deploy.is_read_only() && !deploy.disk_status_loading {
            return Some(div().flex_none().flex().flex_col().gap(u(7.)).p(u(10.)).rounded(u(8.))
                .bg(c(tok::SURFACE_SUBTLE))
                .child(sianim_status_chip(&deploy.disk_status, false, false, lang))
                .child(note(anim_text::text(AnimText::ReadOnlyDetail, lang).to_owned(), tok::MUTED))
                .into_any_element());
        }
        if !has_changes && !deploy.is_patched() {
            return None;
        }
        let can_toggle = has_changes && deploy.can_opt_in();
        let checked = can_toggle && deploy.opt_in;
        let clips = self.ws.sianim_patch.resolved_hidden_clips();
        let bytes = self.ws.sianim_patch.resolved_byte_patches();
        let diffs = build_schema_diffs(&self.ws.sianim_patch, None);

        let (pack_txt, pack_active) = pack_deploy_row_label(deploy, clips.len(), bytes.len(), lang);
        let mut rows = vec![sianim_file_row("pack.cat", pack_txt, pack_active, checked, lang)];
        for tier in [SchemaTier::Rare, SchemaTier::Flair, SchemaTier::Basic] {
            if let Some(d) = diffs.iter().find(|x| x.tier == tier) {
                let (summary, active) = schema_deploy_row_label(deploy, d, lang);
                rows.push(sianim_file_row(tier.file_name(), summary, active, checked, lang));
            }
        }

        let lock_box = match &deploy.disk_status {
            SianimDiskStatus::UnsupportedVersionLocked { .. } => Some(error_summary_box(
                anim_text::text(AnimText::LockedHead, lang).to_owned(),
                vec![anim_text::text(AnimText::LockedDetail, lang).to_owned()],
            )),
            SianimDiskStatus::PatchedByTuner { backup_valid: false, .. } => Some(error_summary_box(
                anim_text::text(AnimText::StatusPatched, lang).to_owned(),
                vec![anim_text::text(AnimText::BackupMissingDetail, lang).to_owned()],
            )),
            _ if deploy.backup_corrupted => Some(error_summary_box(
                anim_text::text(AnimText::StatusLocked, lang).to_owned(),
                vec![anim_text::text(AnimText::BackupMissingDetail, lang).to_owned()],
            )),
            _ => None,
        };
        let revert_btn = self.render_sianim_revert("dep", cx);

        Some(
            div()
                .flex_none().p(u(10.)).rounded(u(8.))
                .bg(c(if checked { tok::ROLL_SOFT } else { tok::SURFACE_SUBTLE }))
                .border_1().border_color(c(if checked { tok::ROLL } else { tok::LINE }))
                .flex().flex_col().gap(u(7.))
                .child(
                    div()
                        .id("dep-sianim-toggle")
                        .flex().items_center().justify_between().gap(u(8.))
                        .when(can_toggle, |d| {
                            d.cursor(CursorStyle::PointingHand).on_click(cx.listener(|this, _, _, cx| {
                                this.ws.anim.deploy.opt_in = !this.ws.anim.deploy.opt_in;
                                cx.notify();
                            }))
                        })
                        .child(
                            div()
                                .flex().flex_wrap().items_center().gap_x(u(6.)).gap_y(u(2.)).min_w_0().flex_1()
                                .child(render_checkbox(checked, can_toggle))
                                .child(
                                    div().text_size(u(12.)).font_weight(FontWeight::SEMIBOLD).text_color(c(tok::INK))
                                        .child(anim_text::text(AnimText::DeploySianimToggle, lang)),
                                )
                                .child(
                                    div().font_family(FONT_MONO).text_size(u(10.5)).text_color(c(tok::MUTED))
                                        .child("shared/data/sianim/"),
                                ),
                        )
                        .child(sianim_status_chip(&deploy.disk_status, deploy.backup_corrupted, deploy.disk_status_loading, lang)),
                )
                .when(has_changes, |d| d.child(div().flex().flex_col().children(rows)))
                .children(lock_box)
                .child(
                    div()
                        .flex().items_start().gap(u(6.)).pt(u(2.))
                        .child(div().pt(u(2.)).child(icon_canvas(IconKind::IconShield, 13., tok::PRIMARY)))
                        .child(
                            div().flex_1().min_w_0().flex().flex_col().gap(u(1.))
                                .child(div().font_family(FONT_MONO).text_size(u(10.5)).text_color(c(tok::INK)).child(anim_text::text(AnimText::BackupLine1, lang)))
                                .child(note(anim_text::text(AnimText::BackupLine2, lang).to_owned(), tok::MUTED)),
                        ),
                )
                .when_some(revert_btn, |d, btn| {
                    d.child(div().pt(u(4.)).border_t_1().border_color(c(tok::LINE)).flex().child(btn))
                })
                .into_any_element(),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use fm27_sandbox::patch::{SianimPatchConfig, format_fm27_schema_json};

    #[test]
    fn deploy_rows_show_restore_to_vanilla_for_reverted_pack_and_schemas() {
        let mut st = SianimDeployState::default();
        st.disk_status = SianimDiskStatus::PatchedByTuner { backup_valid: true, patched_clips: vec![5098] };
        st.disk_modified_schemas = [false, true, false];
        let (ptxt, pactive) = pack_deploy_row_label(&st, 0, 0, Lang::En);
        assert_eq!((ptxt.as_str(), pactive), ("Restore to vanilla", true));
        let diffs = build_schema_diffs(&SianimPatchConfig::default(), None);
        let flair = diffs.iter().find(|d| d.tier == SchemaTier::Flair).unwrap();
        let basic = diffs.iter().find(|d| d.tier == SchemaTier::Basic).unwrap();
        assert_eq!(schema_deploy_row_label(&st, flair, Lang::En), ("Restore to vanilla".into(), true));
        assert_eq!(schema_deploy_row_label(&st, basic, Lang::En), ("Unchanged".into(), false));
        st.disk_status = SianimDiskStatus::UnsupportedVersionLocked { observed_sha256: "abc".into() };
        assert_eq!(pack_deploy_row_label(&st, 0, 0, Lang::En), ("Unchanged".into(), false));
        assert_eq!(schema_deploy_row_label(&st, flair, Lang::En), ("Unchanged".into(), false));
        st.disk_status = SianimDiskStatus::PatchedByTuner { backup_valid: false, patched_clips: vec![5098] };
        assert_eq!(pack_deploy_row_label(&st, 0, 0, Lang::En), ("Unchanged".into(), false));
        assert_eq!(schema_deploy_row_label(&st, flair, Lang::En), ("Unchanged".into(), false));

        let tmp = std::env::temp_dir().join(format!("fm27_ui_sianim_mod_schema_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&tmp);
        std::fs::create_dir_all(schemas_dir(&tmp)).unwrap();
        for tier in SchemaTier::ALL {
            let mut sc = builtin_vanilla_schema(tier);
            if tier == SchemaTier::Rare { sc.fallback_cost_threshold = 9999.0; }
            std::fs::write(schemas_dir(&tmp).join(tier.file_name()), format_fm27_schema_json(&sc)).unwrap();
        }
        assert_eq!(inspect_disk_modified_schemas(&tmp, &SianimDiskStatus::Vanilla2720), [false, false, true]);
        let _ = std::fs::remove_dir_all(&tmp);
    }
}
