//! One recommendation per session, with separate local and verified game installation paths.

use crate::anim_text::{self, AnimText};
use crate::app::{OpenModal, ToastKind, TunerApp};
use crate::settings::{AppSettings, default_sandbox_path, save_sandbox_patch_to_path, save_settings_to_path};
use crate::sianim_prompt_text::{PromptText as CopyKey, text};
use crate::tokens::{FONT_MONO, c, floating_shadow_scaled, tok, u};
use crate::ui_deploy_sianim::render_checkbox;
use crate::ws::Workspace;
use fm27_sandbox::patch::{HIDDEN_PATCH_SPECS, SchemaTier, SianimDiskStatus, SianimPatchConfig, apply_recommended_sianim_patches};
use gpui::{AnyElement, Context, CursorStyle, Div, FontWeight, IntoElement, div, prelude::*, px};

#[derive(Clone, Copy)]
pub(crate) enum SianimPromptTrigger { StarMode, HeroMode, Sandbox }

pub(crate) struct SianimPromptState {
    pub(crate) pending_sandbox_trigger: bool,
    pub(crate) pending_hero_trigger: bool,
    dismissed_forever: bool,
    shown_this_session: bool,
    trigger: SianimPromptTrigger,
    want_hidden: bool,
    want_schema_9999: bool,
    dont_ask_again: bool,
    apply_busy: bool,
    apply_error: Option<String>,
}

impl SianimPromptState {
    pub(crate) fn new(dismissed_forever: bool) -> Self {
        Self {
            pending_sandbox_trigger: false, pending_hero_trigger: false,
            dismissed_forever, shown_this_session: false,
            trigger: SianimPromptTrigger::Sandbox, want_hidden: true, want_schema_9999: true,
            dont_ask_again: false, apply_busy: false, apply_error: None,
        }
    }

    fn should_auto_prompt(&self, patch: &SianimPatchConfig, modal_active: bool) -> bool {
        !self.dismissed_forever && !self.shown_this_session && !modal_active
            && !(all_hidden_enabled(patch) && all_schemas_9999(patch))
    }

    fn can_apply(&self) -> bool {
        !self.apply_busy && (self.want_hidden || self.want_schema_9999)
    }
}

fn all_hidden_enabled(patch: &SianimPatchConfig) -> bool {
    HIDDEN_PATCH_SPECS.iter().all(|s| patch.is_hidden_enabled(s.id))
}

fn all_schemas_9999(patch: &SianimPatchConfig) -> bool {
    SchemaTier::ALL.into_iter().all(|tier| {
        patch.schema_override(tier).fallback_cost_threshold.is_some_and(|v| v >= 9999.0)
    })
}

impl TunerApp {
    pub(crate) fn current_app_settings(&self) -> AppSettings {
        AppSettings {
            lang_pref: self.lang_pref, ui_zoom: self.ui_zoom, auto_scale: self.auto_scale, theme: self.theme,
            sianim_prompt_dismissed: self.sianim_prompt.dismissed_forever,
        }
    }

    pub(crate) fn maybe_open_sianim_prompt(&mut self, trigger: SianimPromptTrigger, cx: &mut Context<Self>) {
        let blocked = self.modal.is_some() || self.ws.hero.modal().is_some();
        if !self.sianim_prompt.should_auto_prompt(&self.ws.sianim_patch, blocked) { return; }
        self.sianim_prompt = SianimPromptState {
            trigger, shown_this_session: true, ..SianimPromptState::new(false)
        };
        self.modal = Some(OpenModal::SianimPrompt);
        self.refresh_sianim_disk_status(cx);
        cx.notify();
    }

    pub(crate) fn close_active_modal(&mut self, cx: &mut Context<Self>) {
        if self.modal == Some(OpenModal::SianimPrompt) {
            self.dismiss_sianim_prompt(cx);
        } else {
            self.modal = None;
            self.armed_delete_id = None;
        }
    }

    fn remember_sianim_preference(&mut self) {
        if self.sianim_prompt.dont_ask_again && !self.sianim_prompt.dismissed_forever {
            self.sianim_prompt.dismissed_forever = true;
            self.settings_save_gen = self.settings_save_gen.wrapping_add(1);
            let _ = save_settings_to_path(&self.settings_path, &self.current_app_settings());
        }
    }

    fn dismiss_sianim_prompt(&mut self, cx: &mut Context<Self>) {
        if self.sianim_prompt.apply_busy { return; }
        self.remember_sianim_preference();
        self.modal = None;
        self.armed_delete_id = None;
        cx.notify();
    }

    fn confirm_sianim_prompt(&mut self, install_to_game: bool, cx: &mut Context<Self>) {
        let prompt = &self.sianim_prompt;
        if !prompt.can_apply() { return; }
        let (hidden, schema) = (prompt.want_hidden, prompt.want_schema_9999);
        let lang = self.lang;
        if !install_to_game {
            let mut next_patch = self.ws.sianim_patch.clone();
            next_patch.apply_recommended(hidden, schema);
            if let Err(e) = save_sandbox_patch_to_path(&default_sandbox_path(), &next_patch) {
                let msg = format!("{e:#}");
                self.sianim_prompt.apply_error = Some(msg.clone());
                self.set_toast(ToastKind::Error, msg, None, cx);
                cx.notify();
                return;
            }
            self.ws.sianim_patch = next_patch;
            self.sianim_prompt.apply_error = None;
            self.remember_sianim_preference();
            self.modal = None;
            if self.ws.sandbox.run.initialized || self.ws.active == Workspace::Sandbox {
                self.sandbox_refresh_preserving_handoff(cx);
            }
            let saved = if self.ws.anim.deploy.is_read_only() { CopyKey::PreviewSaved } else { CopyKey::LocalSaved };
            self.set_toast(ToastKind::Success, text(saved, lang), None, cx);
            cx.notify();
            return;
        }
        if !self.ws.anim.deploy.can_opt_in() { return; }
        let Some(game_dir) = self.fm27_info.as_ref().map(|i| i.path.clone()) else { return; };
        let target_dir = game_dir.clone();
        let draft = self.ws.sianim_patch.clone();
        self.sianim_prompt.apply_busy = true;
        self.sianim_prompt.apply_error = None;
        cx.notify();
        let task = cx.background_executor().spawn(async move {
            apply_recommended_sianim_patches(&game_dir, &draft, hidden, schema, lang)
        });
        cx.spawn(async move |this, cx| {
            let result = task.await;
            let _ = this.update(cx, |app, cx| {
                app.sianim_prompt.apply_busy = false;
                match result {
                    Err(e) => {
                        let msg = format!("{e:#}");
                        app.sianim_prompt.apply_error = Some(msg.clone());
                        app.set_toast(ToastKind::Error, msg, None, cx);
                        app.refresh_sianim_disk_status(cx);
                    }
                    Ok(_report) => {
                        app.ws.sianim_patch.apply_recommended(hidden, schema);
                        let save_err = save_sandbox_patch_to_path(&default_sandbox_path(), &app.ws.sianim_patch).err();
                        app.remember_sianim_preference();
                        if app.modal == Some(OpenModal::SianimPrompt) { app.modal = None; }
                        if app.fm27_info.as_ref().is_some_and(|i| i.path == target_dir) {
                            app.reload_anim_catalog(false, cx);
                        } else {
                            app.refresh_sianim_disk_status(cx);
                            if app.ws.sandbox.run.initialized || app.ws.active == Workspace::Sandbox {
                                app.sandbox_refresh_preserving_handoff(cx);
                            }
                        }
                        let items = match (hidden, schema) {
                            (true, true) => CopyKey::Both,
                            (true, false) => CopyKey::HiddenOnly,
                            _ => CopyKey::SchemaOnly,
                        };
                        let msg = text(CopyKey::Installed, lang).replace("{items}", text(items, lang));
                        if let Some(e) = save_err {
                            app.set_toast(ToastKind::Warning, format!("{msg}\n{e:#}"), None, cx);
                        } else {
                            app.set_toast(ToastKind::Success, msg, None, cx);
                        }
                    }
                }
                cx.notify();
            });
        }).detach();
    }
}

#[derive(Clone, Copy)]
enum Choice { Hidden, Schema, DontAsk }

#[derive(Clone, Copy, PartialEq, Eq)]
enum Action { Close, Later, Local, Install }

impl TunerApp {
    fn prompt_choice(&self, choice: Choice, cx: &mut Context<Self>) -> AnyElement {
        let prompt = &self.sianim_prompt;
        let cfg = &self.ws.sianim_patch;
        let lang = self.lang;
        let enabled = !prompt.apply_busy;
        let (id, checked) = match choice {
            Choice::Hidden => ("prompt-hidden", prompt.want_hidden),
            Choice::Schema => ("prompt-schema", prompt.want_schema_9999),
            Choice::DontAsk => ("prompt-dont-ask", prompt.dont_ask_again),
        };
        let row = div().id(id).flex_none().flex().gap(u(7.)).rounded(u(8.))
            .when(enabled, |d| d.cursor(CursorStyle::PointingHand).on_click(cx.listener(move |this, _, _, cx| {
                let state = &mut this.sianim_prompt;
                let flag = match choice {
                    Choice::Hidden => &mut state.want_hidden,
                    Choice::Schema => &mut state.want_schema_9999,
                    Choice::DontAsk => &mut state.dont_ask_again,
                };
                *flag = !*flag;
                cx.notify();
            })));
        let (title, body, complete, badge) = match choice {
            Choice::DontAsk => return row.items_center().whitespace_nowrap().text_color(c(tok::MUTED))
                .child(render_checkbox(checked, enabled)).child(text(CopyKey::DontAsk, lang)).into_any_element(),
            Choice::Hidden => {
                let complete = all_hidden_enabled(cfg);
                let badge = if complete {
                    text(CopyKey::Unlocked, lang).to_owned()
                } else {
                    let cur = HIDDEN_PATCH_SPECS.iter().filter(|s| cfg.is_hidden_enabled(s.id)).count();
                    text(CopyKey::RecommendHidden, lang).replace("{cur}", &cur.to_string())
                };
                (CopyKey::HiddenTitle, CopyKey::HiddenBody, complete, badge)
            }
            Choice::Schema => {
                let complete = all_schemas_9999(cfg);
                let key = if complete { CopyKey::Enabled } else { CopyKey::Recommend };
                (CopyKey::SchemaTitle, CopyKey::SchemaBody, complete, text(key, lang).to_owned())
            }
        };
        let (bg, ink) = if complete { (tok::PRIMARY_SOFT, tok::PRIMARY) } else { (tok::GOLD_SOFT, tok::GOLD_INK) };
        row.flex_col().p(u(11.)).border_1().border_color(c(if checked { tok::PRIMARY } else { tok::LINE_STRONG }))
            .when(enabled, |d| d.hover(|s| s.bg(c(tok::SURFACE_SUBTLE)).border_color(c(tok::PRIMARY))))
            .child(div().flex().items_center().gap(u(8.)).font_weight(FontWeight::SEMIBOLD)
                .child(render_checkbox(checked, enabled))
                .child(div().flex_1().min_w_0().text_size(u(13.)).child(text(title, lang)))
                .child(div().flex_none().rounded(u(999.)).px(u(8.)).py(u(2.)).bg(c(bg)).text_color(c(ink))
                    .text_size(u(11.)).whitespace_nowrap().child(badge)))
            .child(div().text_color(c(tok::MUTED)).line_height(u(17.)).child(text(body, lang)))
            .into_any_element()
    }

    fn prompt_safety(&self) -> Div {
        let deploy = &self.ws.anim.deploy;
        let lang = self.lang;
        let panel = div().flex_none().flex().flex_col().gap(u(3.)).rounded(u(8.)).p(u(10.))
            .bg(c(tok::SURFACE_SUBTLE)).text_size(u(11.5)).line_height(u(16.)).text_color(c(tok::MUTED));
        if deploy.is_read_only() {
            return panel.child(anim_text::text(AnimText::ReadOnlyDetail, lang));
        }
        let reason = if self.fm27_info.is_none() {
            Some(CopyKey::Missing)
        } else if deploy.disk_status_loading {
            Some(CopyKey::CheckingFiles)
        } else if deploy.revert_busy {
            Some(CopyKey::Restoring)
        } else if deploy.can_opt_in() {
            None
        } else if deploy.backup_corrupted || deploy.is_patched() {
            Some(CopyKey::BadBackup)
        } else if matches!(deploy.disk_status, SianimDiskStatus::MissingSianim) {
            Some(CopyKey::Missing)
        } else {
            Some(CopyKey::Mismatch)
        };
        panel.child(text(CopyKey::Safety, lang))
            .child(div().font_family(FONT_MONO).text_size(u(11.)).child(format!("{}/", fm27_sandbox::patch::BACKUP_SUBDIR_REL)))
            .when_some(reason, |d, key| d.child(div().text_color(c(tok::GOLD_INK))
                .child(format!("{} {}", text(key, lang), text(CopyKey::LocalReady, lang)))))
    }

    fn prompt_action(&self, action: Action, cx: &mut Context<Self>) -> AnyElement {
        let prompt = &self.sianim_prompt;
        let deploy = &self.ws.anim.deploy;
        let (id, label, enabled) = match action {
            Action::Close => ("prompt-close", "✕", !prompt.apply_busy),
            Action::Later => ("prompt-later", text(CopyKey::Later, self.lang), !prompt.apply_busy),
            Action::Local => {
                let key = if deploy.is_read_only() { CopyKey::PreviewOnly } else { CopyKey::Local };
                ("prompt-local", text(key, self.lang), prompt.can_apply())
            }
            Action::Install => {
                let key = if prompt.apply_busy { CopyKey::Installing }
                    else if deploy.disk_status_loading { CopyKey::Checking } else { CopyKey::Install };
                let ready = prompt.can_apply() && self.fm27_info.is_some() && deploy.can_opt_in();
                ("prompt-install", text(key, self.lang), ready)
            }
        };
        let primary = enabled && (action == Action::Install || (action == Action::Local && deploy.is_read_only()));
        div().id(id).flex_none().flex().justify_center().items_center().h(u(30.)).px(u(8.))
            .whitespace_nowrap().rounded(u(6.)).font_weight(FontWeight::SEMIBOLD).text_color(c(tok::MUTED))
            .when(action == Action::Local, |d| d.border_1().border_color(c(tok::LINE_STRONG)).text_color(c(tok::INK)))
            .when(primary, |d| d.bg(c(tok::PRIMARY)).text_color(c(tok::PRIMARY_INK)))
            .when(!enabled, |d| d.bg(c(tok::FILL)).text_color(c(tok::MUTED)))
            .when(enabled, |d| d.cursor(CursorStyle::PointingHand)
                .hover(move |s| s.bg(c(if primary { tok::PRIMARY_HOVER } else { tok::PRIMARY_SOFT })))
                .on_click(cx.listener(move |this, _, _, cx| match action {
                    Action::Close | Action::Later => this.dismiss_sianim_prompt(cx),
                    Action::Local | Action::Install => this.confirm_sianim_prompt(action == Action::Install, cx),
                })))
            .child(label).into_any_element()
    }

    pub(crate) fn render_sianim_prompt_modal(&self, cx: &mut Context<Self>) -> AnyElement {
        let scale = self.last_scale_out.effective_scale;
        let subtitle = match self.sianim_prompt.trigger {
            SianimPromptTrigger::StarMode => CopyKey::Star,
            SianimPromptTrigger::HeroMode => CopyKey::Hero,
            SianimPromptTrigger::Sandbox => CopyKey::Sandbox,
        };
        let header = div().flex_none().flex().items_center().gap(u(8.))
            .child(div().flex_1().min_w_0().text_size(u(16.)).font_weight(FontWeight::BOLD)
                .child(text(CopyKey::Title, self.lang)))
            .child(self.prompt_action(Action::Close, cx));
        let body = div().id("prompt-body").min_h_0().overflow_y_scroll().flex().flex_col().gap(u(10.))
            .when(!self.ws.anim.deploy.is_read_only(), |d| d.child(
                div().flex_none().line_height(u(17.)).text_color(c(tok::MUTED)).child(text(subtitle, self.lang))))
            .child(self.prompt_choice(Choice::Hidden, cx))
            .child(self.prompt_choice(Choice::Schema, cx))
            .child(self.prompt_safety());
        let footer = div().flex_none().flex().flex_wrap().items_center().justify_between().gap(u(8.)).text_size(u(11.5))
            .child(self.prompt_choice(Choice::DontAsk, cx))
            .child(div().flex().flex_wrap().items_center().gap(u(6.))
                .children([Action::Later, Action::Local, Action::Install].map(|action| self.prompt_action(action, cx))));
        let max_width = (self.window_size.0 - 32. * scale).max(320. * scale);
        let max_height = (self.window_size.1 - 32. * scale).clamp(240. * scale, 680. * scale);
        let card = div().id("sianim-prompt").occlude().w(u(600.)).max_w(px(max_width)).max_h(px(max_height))
            .rounded(u(12.)).bg(c(tok::SURFACE)).border_1().border_color(c(tok::LINE_STRONG))
            .shadow(floating_shadow_scaled(scale)).text_color(c(tok::INK)).text_size(u(12.))
            .flex().flex_col().gap(u(12.)).p(u(18.)).child(header).child(body)
            .when_some(self.sianim_prompt.apply_error.clone(), |d, err| d.child(
                div().id("prompt-error").max_h(u(82.)).overflow_y_scroll().rounded(u(6.)).p(u(8.))
                    .bg(c(tok::ERR_SOFT)).text_color(c(tok::ERR)).line_height(u(16.)).child(err)))
            .child(footer);
        div().absolute().inset_0().flex().items_center().justify_center().child(card).into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn auto_prompt_requires_incomplete_config_and_no_other_dialog() {
        let mut cfg = SianimPatchConfig::default();
        let prompt = SianimPromptState::new(false);
        assert!(prompt.should_auto_prompt(&cfg, false));
        assert!(!prompt.should_auto_prompt(&cfg, true));
        cfg.apply_recommended(true, false);
        assert!(prompt.should_auto_prompt(&cfg, false));
        cfg.apply_recommended(false, true);
        assert!(!prompt.should_auto_prompt(&cfg, false));
        cfg.basic.fallback_cost_threshold = Some(10000.0);
        assert!(!prompt.should_auto_prompt(&cfg, false));
        cfg.toggle_hidden(HIDDEN_PATCH_SPECS[0].id);
        assert!(prompt.should_auto_prompt(&cfg, false));
        cfg.toggle_hidden(HIDDEN_PATCH_SPECS[0].id);
        cfg.rare.fallback_cost_threshold = Some(9998.0);
        assert!(prompt.should_auto_prompt(&cfg, false));
    }

    #[test]
    fn session_and_persisted_dismissal_each_suppress_incomplete_config() {
        let cfg = SianimPatchConfig::default();
        let mut prompt = SianimPromptState::new(false);
        prompt.shown_this_session = true;
        assert!(!prompt.should_auto_prompt(&cfg, false));
        assert!(!SianimPromptState::new(true).should_auto_prompt(&cfg, false));
    }

    #[test]
    fn recommendations_preserve_custom_weights_and_unchecked_options() {
        let mut cfg = SianimPatchConfig::default();
        let id = HIDDEN_PATCH_SPECS[2].id;
        cfg.toggle_hidden(id);
        cfg.flair.root_pos_dir_weight = Some(2.5);
        cfg.rare.feature_weights.insert(3, 1.25);
        cfg.basic.fallback_cost_threshold = Some(12345.0);
        cfg.apply_recommended(true, false);
        assert_eq!(cfg.basic.fallback_cost_threshold, Some(12345.0));
        assert_eq!(cfg.flair.fallback_cost_threshold, None);
        assert_eq!(cfg.enabled_hidden_ids.len(), 7);
        assert!(all_hidden_enabled(&cfg));
        cfg.apply_recommended(true, true);
        assert_eq!(cfg.basic.fallback_cost_threshold, Some(12345.0));
        assert_eq!(cfg.flair.fallback_cost_threshold, Some(9999.0));
        assert_eq!(cfg.rare.fallback_cost_threshold, Some(9999.0));
        assert_eq!(cfg.flair.root_pos_dir_weight, Some(2.5));
        assert_eq!(cfg.rare.feature_weights.get(&3), Some(&1.25));
        let done = cfg.clone();
        cfg.apply_recommended(true, true);
        assert_eq!(cfg, done);
        cfg.apply_recommended(false, false);
        assert_eq!(cfg, done);
        cfg.toggle_hidden(id);
        let ids = cfg.enabled_hidden_ids.clone();
        cfg.apply_recommended(false, true);
        assert_eq!(cfg.enabled_hidden_ids, ids);
    }
}
