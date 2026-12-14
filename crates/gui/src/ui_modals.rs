use crate::app::{EditTarget, OpenModal, ProfileTab, ToastKind, TunerApp};
use crate::copy_app;
use crate::deploy_text::{self, DeployText};
use crate::{star_text::{star_diff_label, star_mode_chip}, toast::{ToastPlacement, toast_placement}, ws::setting_change_count};
use crate::engine::{GLOSSARY, GlossaryTab, glossary_by_key};
use crate::i18n::{
    Lang, attr_name, format_plain_diff, match_scope_pill_label, match_scope_short_badge,
    option_c_aligned_chip_label, option_c_apply_button_label, option_c_import_preview_note,
    option_c_preview_summary, preset_label, zoom_auto_label, zoom_breakdown, zoom_popover_title,
    zoom_reset_label,
};
use crate::model::{LeverConfig, MatchScope, OptionCOptimizeReport, attr_matches_query};
use crate::packager::{
    ConflictKind, ConflictingPlugin, Fm27DetectSource, has_bundled_plugin, open_in_explorer,
};
use crate::profiles::format_short_time;
use crate::settings::LangPref;
use crate::tokens::{FONT_MONO, c, ca, floating_shadow_scaled, tok, u};
use crate::ui_deploy_heroes::scope_notes;
use crate::ui_scale::{MAX_UI_ZOOM, MIN_UI_ZOOM};
use gpui::{
    AnyElement, Context, CursorStyle, FontWeight, IntoElement, MouseButton, SharedString, div,
    prelude::*, px,
};

pub(crate) fn should_show_option_c_aligned_chip(
    cfg: &LeverConfig,
    opt_preview: OptionCOptimizeReport,
    has_warnings: bool,
) -> bool {
    opt_preview.is_empty() && cfg.active_channel_count() > 0 && !has_warnings
}

impl TunerApp {
    pub(crate) fn render_overlays(&self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let mut out = Vec::new();

        if let Some(modal) = self.modal {
            let dim_bg = modal.is_dimmed();
            out.push(
                div()
                    .id("modal-backdrop")
                    .absolute()
                    .inset_0()
                    .occlude()
                    .when(dim_bg, |d| d.bg(ca(0x10201948)))
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.commit_active_edit_buffer();
                        this.modal = None;
                        this.armed_delete_id = None;
                        cx.notify();
                    }))
                    .into_any_element(),
            );

            match modal {
                OpenModal::Profiles => out.push(self.render_profiles_popover(cx)),
                OpenModal::Glossary => out.push(self.render_glossary_popover(cx)),
                OpenModal::Summary => out.push(self.render_summary_popover(cx)),
                OpenModal::LanguagePicker => out.push(self.render_lang_popover(cx)),
                OpenModal::ZoomPopover => out.push(self.render_zoom_popover(cx)),
                OpenModal::DeployConfirm(pending_scope) => {
                    out.push(self.render_deploy_modal(pending_scope, cx))
                }
                OpenModal::AddMixSource => out.push(self.render_add_mix_modal(cx)),
                OpenModal::HeroDiscard(_) => out.push(self.render_hero_discard(cx)),
            }
        }

        // Hover tooltip (clamped inside live viewport, cursor coords stay in logical px)
        if let Some(key) = self.hover_tip {
            if let Some(g) = glossary_by_key(key) {
                let s = self.last_scale_out.effective_scale;
                let (cx_p, cy_p) = self.cursor_pos;
                let tip_w = 290.0_f32 * s;
                let tip_h = 84.0_f32 * s;
                let margin = 12.0_f32 * s;
                let vw = self.window_size.0.max(tip_w + 2.0 * margin);
                let vh = self.window_size.1.max(tip_h + 2.0 * margin);
                let tx = (cx_p - tip_w * 0.5).clamp(margin, (vw - tip_w - margin).max(margin));
                let ty = if cy_p - tip_h - 14.0 * s >= margin {
                    cy_p - tip_h - 14.0 * s
                } else {
                    (cy_p + 18.0 * s).min((vh - tip_h - margin).max(margin))
                };
                out.push(
                    div()
                        .absolute()
                        .left(px(tx))
                        .top(px(ty))
                        .w(u(290.))
                        .px(u(11.))
                        .py(u(8.))
                        .rounded(u(8.))
                        .bg(c(tok::TOAST_BG))
                        .text_color(c(tok::TOAST_INK))
                        .shadow(floating_shadow_scaled(s))
                        .flex()
                        .flex_col()
                        .gap(u(3.))
                        .child(
                            div()
                                .text_size(u(12.))
                                .font_weight(FontWeight::SEMIBOLD)
                                .child(g.title_for(self.lang)),
                        )
                        .child(
                            div()
                                .text_size(u(11.5))
                                .line_height(u(16.5))
                                .text_color(ca(0xFFFFFFE6))
                                .child(g.tip_for(self.lang)),
                        )
                        .into_any_element(),
                );
            }
        }

        out.extend(self.render_hero_overlays(cx));

        let dimmed_modal = self.modal.is_some_and(OpenModal::is_dimmed) || self.ws.hero.modal().is_some();

        let main_toast = self.toast.current().and_then(|toast| {
            let placement = toast_placement(toast.kind, dimmed_modal);
            if placement == ToastPlacement::Hidden {
                return None;
            }
            let (bg_col, fg_col) = match toast.kind {
                ToastKind::Success => (tok::TOAST_BG, tok::TOAST_INK),
                ToastKind::Warning => (tok::BOOST_INK, tok::TOAST_INK),
                ToastKind::Error => (tok::ERR, tok::TOAST_INK),
            };
            let reveal = toast.reveal_path.clone();
            let card = div()
                .id("toast-bar")
                .occlude()
                .max_w(u(680.))
                .max_h(u(220.))
                .overflow_hidden()
                .px(u(14.))
                .py(u(9.))
                .rounded(u(8.))
                .bg(c(bg_col))
                .text_color(c(fg_col))
                .shadow(floating_shadow_scaled(self.last_scale_out.effective_scale))
                .flex()
                .items_start()
                .gap(u(10.))
                .text_size(u(12.5))
                .child(
                    div()
                        .flex_auto()
                        .min_w_0()
                        .line_height(u(17.))
                        .child(toast.message.clone()),
                )
                .when_some(reveal, |d, p| {
                    d.child(
                        div()
                            .id("toast-open-dir")
                            .flex_none()
                            .px(u(8.))
                            .py(u(2.))
                            .rounded(u(5.))
                            .bg(ca(0xFFFFFF24))
                            .cursor(CursorStyle::PointingHand)
                            .font_weight(FontWeight::SEMIBOLD)
                            .on_click(cx.listener(move |_, _, _, _| {
                                open_in_explorer(&p);
                            }))
                            .child(self.t("開啟位置", "打开位置", "Show in Explorer", "폴더 열기", "フォルダを開く")),
                    )
                })
                .child(
                    div()
                        .id("toast-dismiss")
                        .flex_none()
                        .px(u(6.))
                        .py(u(2.))
                        .cursor(CursorStyle::PointingHand)
                        .text_color(ca(0xFFFFFFCC))
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.dismiss_toast();
                            cx.notify();
                        }))
                        .child("✕"),
                )
                .into_any_element();
            Some((placement, card))
        });

        let mut bottom_toasts = Vec::new();
        if !dimmed_modal && !self.ws.hero.feedback.toasts.is_empty() {
            bottom_toasts.extend(self.render_hero_toast_cards(cx));
        }
        if let Some((placement, card)) = main_toast {
            if placement == ToastPlacement::TopCenter {
                out.push(
                    div()
                        .absolute()
                        .left_0()
                        .right_0()
                        .top(u(16.))
                        .px(u(16.))
                        .flex()
                        .justify_center()
                        .child(card)
                        .into_any_element(),
                );
            } else {
                bottom_toasts.push(card);
            }
        }
        if !bottom_toasts.is_empty() {
            out.push(
                div()
                    .absolute()
                    .left_0()
                    .right_0()
                    .bottom(u(62.))
                    .px(u(16.))
                    .flex()
                    .flex_col()
                    .items_center()
                    .gap(u(6.))
                    .children(bottom_toasts)
                    .into_any_element(),
            );
        }

        out
    }

    /// `我的方案 · 保存與匯入` Popover (NO community demo import — clean file + paste only).
    fn render_profiles_popover(&self, cx: &mut Context<Self>) -> AnyElement {
        let count = self.profiles.len();
        let tab = self.profile_tab;
        let name_val = self.active_input_text(EditTarget::ProfileName, &self.profile_name_input);
        let name_trimmed = name_val.trim();
        let will_overwrite = !name_trimmed.is_empty()
            && self.profiles.iter().any(|p| p.name == name_trimmed);

        let body = if tab == ProfileTab::Saved {
            let mut items = self.profiles.clone();
            items.sort_by(|a, b| b.updated_unix.cmp(&a.updated_unix));

            div()
                .flex_1()
                .min_h_0()
                .flex()
                .flex_col()
                .gap(u(10.))
                .p(u(14.))
                // Save current workbench card
                .child(
                    div()
                        .p(u(10.))
                        .rounded(u(8.))
                        .bg(c(tok::SURFACE_SUBTLE))
                        .border_1()
                        .border_color(c(tok::LINE))
                        .flex()
                        .flex_col()
                        .gap(u(7.))
                        .child(
                            div()
                                .flex()
                                .justify_between()
                                .items_baseline()
                                .text_size(u(11.5))
                                .child(
                                    div()
                                        .font_weight(FontWeight::SEMIBOLD)
                                        .text_color(c(tok::MUTED))
                                        .child(self.t(
                                            "把目前工作台存成方案",
                                            "把当前工作台存成方案",
                                            "Save current workbench",
                                            "현재 설정을 프리셋으로 저장",
                                            "現在の設定をプリセット保存",
                                        )),
                                )
                                .child(
                                    div()
                                        .text_size(u(11.))
                                        .text_color(c(tok::SUBTLE))
                                        .child(self.t("同名會直接覆寫（限 14 字）", "同名会直接覆盖（限 14 字）", "Same name overwrites (max 14)", "같은 이름은 덮어씀", "同名は上書き（14文字まで）")),
                                ),
                        )
                        .child(
                            div()
                                .flex()
                                .gap(u(6.))
                                .child(self.render_text_field(
                                    "pf-name-in",
                                    EditTarget::ProfileName,
                                    &self.profile_name_input,
                                    self.t("輸入方案名稱（如：高控球技術流）", "输入方案名称（如：高控球技术流）", "Profile name (e.g. Tiki-Taka)", "프리셋 이름 입력", "プリセット名を入力"),
                                    32.0,
                                    cx,
                                ))
                                .child(
                                    div()
                                        .id("pf-save-btn")
                                        .h(u(32.))
                                        .px(u(12.))
                                        .rounded(u(7.))
                                        .bg(c(tok::PRIMARY))
                                        .hover(|s| s.bg(c(tok::PRIMARY_HOVER)))
                                        .text_color(c(tok::PRIMARY_INK))
                                        .text_size(u(12.))
                                        .font_weight(FontWeight::SEMIBOLD)
                                        .flex()
                                        .items_center()
                                        .cursor(CursorStyle::PointingHand)
                                        .on_click(cx.listener(|this, _, _, cx| {
                                            this.action_save_profile(cx);
                                        }))
                                        .child(if will_overwrite {
                                            self.t("覆寫同名方案", "覆盖同名方案", "Overwrite", "덮어쓰기", "上書き保存")
                                        } else {
                                            self.t("儲存目前設定", "保存当前设置", "Save Profile", "현재 설정 저장", "現在を保存")
                                        }),
                                ),
                        )
                        .child(self.render_text_field(
                            "pf-note-in",
                            EditTarget::ProfileNote,
                            &self.profile_note_input,
                            self.t("備註（選填，例如：適合控球型球隊）", "备注（选填，例如：适合控球型球队）", "Optional note", "메모 (선택)", "メモ（任意）"),
                            28.0,
                            cx,
                        )),
                )
                // Saved list header
                .child(
                    div()
                        .flex()
                        .justify_between()
                        .items_baseline()
                        .text_size(u(11.5))
                        .child(
                            div()
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(c(tok::MUTED))
                                .child(self.t("已存方案", "已存方案", "Saved Profiles", "저장된 프리셋", "保存済みプリセット")),
                        )
                        .child(
                            div()
                                .text_size(u(11.))
                                .text_color(c(tok::SUBTLE))
                                .child(match self.lang {
                                    Lang::ZhTw => format!("共 {count} 個 · 保存在本機設定資料夾"),
                                    Lang::ZhCn => format!("共 {count} 个 · 保存在本地设置文件夹"),
                                    Lang::En => format!("{count} saved · stored in local app data"),
                                    Lang::Ko => format!("총 {count}개 · 로컬 설정 폴더에 저장"),
                                    Lang::Ja => format!("計{count}件 · ローカル設定フォルダに保存"),
                                }),
                        ),
                )
                // Saved profile rows
                .child(
                    div()
                        .id("pf-list-scroll")
                        .flex_1()
                        .min_h_0()
                        .max_h(u(330.))
                        .overflow_y_scroll()
                        .track_scroll(&self.modal_scroll)
                        .flex()
                        .flex_col()
                        .gap(u(7.))
                        .children(if items.is_empty() {
                            vec![
                                div()
                                    .p(u(14.))
                                    .rounded(u(8.))
                                    .border_1()
                                    .border_color(c(tok::LINE_STRONG))
                                    .bg(c(tok::SURFACE_SUBTLE))
                                    .text_size(u(12.))
                                    .line_height(u(18.))
                                    .text_color(c(tok::MUTED))
                                    .child(self.t(
                                        "尚未保存任何個人方案。在上方輸入名稱按下「儲存目前設定」，就能把你的調校永久收進本機方案庫，隨時切換或匯出分享給朋友。",
                                        "尚未保存任何个人方案。在上方输入名称点击“保存当前设置”，就能把你的调校永久收进本机方案库。",
                                        "No saved profiles yet. Name your current tuning above and click Save Profile to keep it locally.",
                                        "아직 저장된 프리셋이 없습니다. 위에 이름을 입력해 현재 설정을 저장해 보세요.",
                                        "保存済みのプリセットはありません。上で名前を付けて保存できます。",
                                    ))
                                    .into_any_element(),
                            ]
                        } else {
                            items
                                .into_iter()
                                .map(|p| self.render_saved_profile_row(p, cx))
                                .collect()
                        }),
                )
                .into_any_element()
        } else {
            // Tab 2: 匯入設定 (Clean file picker + paste text; NO community demo button!)
            let paste_open = self.import_paste_open;
            let paste_buf = self.active_input_text(EditTarget::ImportPaste, &self.import_paste_input);
            div()
                .id("pf-import-scroll")
                .flex_1()
                .min_h_0()
                .overflow_y_scroll()
                .track_scroll(&self.modal_scroll)
                .p(u(14.))
                .flex()
                .flex_col()
                .gap(u(10.))
                // Clean File Dropzone / Picker Card
                .child(
                    div()
                        .flex_none()
                        .p(u(14.))
                        .rounded(u(9.))
                        .bg(c(tok::SURFACE_SUBTLE))
                        .border_1()
                        .border_color(c(tok::LINE_STRONG))
                        .flex()
                        .flex_col()
                        .items_center()
                        .gap(u(7.))
                        .child(
                            div()
                                .id("pf-pick-file")
                                .h(u(34.))
                                .px(u(16.))
                                .rounded(u(7.))
                                .bg(c(tok::PRIMARY))
                                .hover(|s| s.bg(c(tok::PRIMARY_HOVER)))
                                .text_color(c(tok::PRIMARY_INK))
                                .text_size(u(12.5))
                                .font_weight(FontWeight::SEMIBOLD)
                                .flex()
                                .items_center()
                                .cursor(CursorStyle::PointingHand)
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.action_pick_import_file(cx);
                                }))
                                .child(self.t("選擇檔案匯入", "选择文件导入", "Choose File to Import", "파일 선택하여 가져오기", "ファイルを選択してインポート")),
                        )
                        .child(
                            div()
                                .text_size(u(11.5))
                                .text_color(c(tok::MUTED))
                                .text_center()
                                .child(self.t(
                                    "支援 levers.cfg、Mod 壓縮包 (.zip) 或專屬分享檔 (.rfpreset.json)",
                                    "支持 levers.cfg、Mod 压缩包 (.zip) 或专属分享档 (.rfpreset.json)",
                                    "Supports levers.cfg, Mod archives (.zip), and .rfpreset.json",
                                    "levers.cfg, 모드 압축(.zip), 공유 파일(.rfpreset.json) 지원",
                                    "levers.cfg・Mod(.zip)・共有ファイル(.rfpreset.json)対応",
                                )),
                        ),
                )
                // Paste levers.cfg text box
                .child(
                    div()
                        .flex_none()
                        .rounded(u(8.))
                        .border_1()
                        .border_color(c(tok::LINE))
                        .bg(c(tok::SURFACE))
                        .flex()
                        .flex_col()
                        .child(
                            div()
                                .id("pf-paste-toggle")
                                .px(u(11.))
                                .py(u(8.))
                                .flex()
                                .items_center()
                                .justify_between()
                                .cursor(CursorStyle::PointingHand)
                                .when(paste_open, |d| d.border_b_1().border_color(c(tok::LINE)))
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.commit_active_edit_buffer();
                                    this.import_paste_open = !this.import_paste_open;
                                    cx.notify();
                                }))
                                .child(
                                    div()
                                        .text_size(u(12.))
                                        .font_weight(FontWeight::SEMIBOLD)
                                        .text_color(c(tok::INK))
                                        .child(format!(
                                            "{} {}",
                                            if paste_open { "▾" } else { "▸" },
                                            self.t("貼上 levers.cfg 文字匯入", "粘贴 levers.cfg 文字导入", "Paste levers.cfg Text", "levers.cfg 텍스트 붙여넣기", "levers.cfg テキストを貼り付け")
                                        )),
                                )
                                .child(
                                    div()
                                        .text_size(u(11.))
                                        .text_color(c(tok::SUBTLE))
                                        .child(self.t("直接貼上設定文字", "直接粘贴设置文字", "Paste config text", "설정 텍스트 직접 입력", "設定テキストを直接入力")),
                                ),
                        )
                        .when(paste_open, |d| {
                            d.child(
                                div()
                                    .p(u(10.))
                                    .flex()
                                    .flex_col()
                                    .gap(u(8.))
                                    .child(self.render_multiline_field(
                                        "pf-paste-box",
                                        EditTarget::ImportPaste,
                                        &paste_buf,
                                        "mix 38 38 0.82\nremap 38 1.65 -65 -60 100",
                                        cx,
                                    ))
                                    .child(
                                        div()
                                            .flex()
                                            .justify_between()
                                            .items_center()
                                            .gap(u(6.))
                                            .child(
                                                div()
                                                    .id("pf-paste-clip")
                                                    .h(u(28.))
                                                    .px(u(10.))
                                                    .rounded(u(6.))
                                                    .border_1()
                                                    .border_color(c(tok::LINE_STRONG))
                                                    .bg(c(tok::SURFACE))
                                                    .hover(|s| s.border_color(c(tok::PRIMARY)).text_color(c(tok::PRIMARY)))
                                                    .text_size(u(11.5))
                                                    .text_color(c(tok::INK))
                                                    .flex()
                                                    .items_center()
                                                    .cursor(CursorStyle::PointingHand)
                                                    .on_click(cx.listener(|this, _, _, cx| {
                                                        if let Some(item) = cx.read_from_clipboard() {
                                                            if let Some(txt) = item.text() {
                                                                this.import_paste_input = txt;
                                                                if let Some(ref mut ed) = this.editing {
                                                                    if ed.target == EditTarget::ImportPaste {
                                                                        ed.buffer = this.import_paste_input.clone();
                                                                    }
                                                                }
                                                                cx.notify();
                                                            }
                                                        }
                                                    }))
                                                    .child(self.t("從剪貼簿貼上", "从剪贴板粘贴", "Paste Clipboard", "클립보드 붙여넣기", "クリップボードから貼付")),
                                            )
                                            .child(
                                                div()
                                                    .id("pf-parse-btn")
                                                    .h(u(28.))
                                                    .px(u(12.))
                                                    .rounded(u(6.))
                                                    .bg(c(tok::PRIMARY))
                                                    .hover(|s| s.bg(c(tok::PRIMARY_HOVER)))
                                                    .text_size(u(11.5))
                                                    .font_weight(FontWeight::SEMIBOLD)
                                                    .text_color(c(tok::PRIMARY_INK))
                                                    .flex()
                                                    .items_center()
                                                    .cursor(CursorStyle::PointingHand)
                                                    .on_click(cx.listener(|this, _, _, cx| {
                                                        this.action_parse_pasted_import(cx);
                                                    }))
                                                    .child(self.t("解析文字", "解析文字", "Parse Text", "텍스트 분석", "テキスト解析")),
                                            ),
                                    ),
                            )
                        }),
                )
                // Import Error Card
                .when_some(self.import_error.clone(), |d, err| {
                    d.child(
                        div()
                            .flex_none()
                            .p(u(10.))
                            .rounded(u(8.))
                            .bg(c(tok::ERR_SOFT))
                            .border_1()
                            .border_color(c(tok::ERR))
                            .flex()
                            .flex_col()
                            .gap(u(4.))
                            .text_size(u(11.5))
                            .text_color(c(tok::ERR))
                            .child(
                                div()
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .child(match self.lang {
                                        Lang::ZhTw => format!("無法匯入：{}", err.source_label),
                                        Lang::ZhCn => format!("无法导入：{}", err.source_label),
                                        Lang::En => format!("Import failed: {}", err.source_label),
                                        Lang::Ko => format!("가져오기 실패: {}", err.source_label),
                                        Lang::Ja => format!("インポート失敗：{}", err.source_label),
                                    }),
                            )
                            .children(err.lines.into_iter().take(6).map(|l| div().child(format!("• {l}"))))
                            .child(
                                div()
                                    .pt(u(2.))
                                    .font_weight(FontWeight::MEDIUM)
                                    .child(self.t("目前工作台的設定沒有被更動。", "当前工作台的设置没有被改动。", "Your current workbench settings were not changed.", "현재 작업대 설정은 변경되지 않았습니다.", "現在の設定は変更されていません。")),
                            ),
                    )
                })
                // Import Preview Card
                .when_some(self.import_preview.clone(), |d, prev| {
                    let diffs = prev.config.plain_diffs_from(&self.config);
                    let scope_changed = prev.config.scope != self.config.scope;
                    let total_diffs = diffs.len() + setting_change_count(&prev.config, &self.config);
                    let prev_val = prev.config.validate_lang(self.lang);
                    let prev_warnings = prev_val.warnings;
                    let prev_notices = prev_val.notices;
                    let prev_opt = prev.config.preview_option_c_optimization();
                    let diff_summary = if total_diffs == 0 {
                        self.t("與目前工作台設定完全相同。", "与当前工作台设置完全相同。", "Identical to your current workbench.", "현재 설정과 완전히 동일합니다.", "現在の設定と完全に同一です。").to_string()
                    } else {
                        let mut sample: Vec<String> = Vec::with_capacity(4);
                        if scope_changed {
                            let scope_hdr = fm27_tuner_core::vocab::scope_label(self.lang);
                            let scope_val = match_scope_pill_label(prev.config.scope, self.lang);
                            sample.push(format!("{scope_hdr} {scope_val}"));
                        }
                        sample.extend(star_diff_label(&self.config.star_flair, &prev.config.star_flair, self.lang));
                        let remaining = 4usize.saturating_sub(sample.len());
                        sample.extend(diffs.iter().take(remaining).map(|df| {
                            let nm = attr_name(df.id, self.lang);
                            match df.kind {
                                crate::model::PlainDiffKind::Gap { to, .. } => {
                                    format!("{nm} ×{to:.2}")
                                }
                                crate::model::PlainDiffKind::HelpShare { to_pct } => match self.lang {
                                    Lang::ZhTw => format!("{nm} 關聯 {to_pct:.0}%"),
                                    Lang::ZhCn => format!("{nm} 关联 {to_pct:.0}%"),
                                    Lang::En => format!("{nm} mix {to_pct:.0}%"),
                                    Lang::Ko => format!("{nm} 연계 {to_pct:.0}%"),
                                    Lang::Ja => format!("{nm} 連動 {to_pct:.0}%"),
                                },
                                _ => match self.lang {
                                    Lang::ZhTw => format!("{nm} 調整"),
                                    Lang::ZhCn => format!("{nm} 调整"),
                                    Lang::En => format!("{nm} tweaked"),
                                    Lang::Ko => format!("{nm} 조정"),
                                    Lang::Ja => format!("{nm} 調整"),
                                },
                            }
                        }));
                        let tail = if total_diffs > 4 { "…" } else { "" };
                        let sep = self.t("、", "、", ", ", ", ", "・");
                        let joined = sample.join(sep);
                        match self.lang {
                            Lang::ZhTw => format!("與目前設定有 {total_diffs} 項差異：{joined}{tail}"),
                            Lang::ZhCn => format!("与当前设置共有 {total_diffs} 项差异：{joined}{tail}"),
                            Lang::En => format!("{total_diffs} {} from current: {joined}{tail}", if total_diffs == 1 { "difference" } else { "differences" }),
                            Lang::Ko => format!("현재 설정과 {total_diffs}개 차이: {joined}{tail}"),
                            Lang::Ja => format!("現在の設定と{total_diffs}件の差分：{joined}{tail}"),
                        }
                    };
                    d.child(
                        div()
                            .flex_none()
                            .rounded(u(9.))
                            .bg(c(tok::SURFACE))
                            .border_1()
                            .border_color(c(tok::PRIMARY))
                            .overflow_hidden()
                            .flex()
                            .child(div().w(u(3.)).flex_none().bg(c(tok::PRIMARY)))
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .p(u(10.))
                                    .flex()
                                    .flex_col()
                                    .gap(u(7.))
                                    .child(
                                        div()
                                            .flex()
                                            .items_center()
                                            .justify_between()
                                            .gap(u(6.))
                                            .child(
                                                div()
                                                    .text_size(u(13.))
                                                    .font_weight(FontWeight::SEMIBOLD)
                                                    .text_color(c(tok::INK))
                                                    .child(prev.suggested_name.clone()),
                                            )
                                            .child(
                                                div()
                                                    .px(u(7.))
                                                    .py(u(1.))
                                                    .rounded(u(999.))
                                                    .bg(c(tok::PRIMARY_SOFT))
                                                    .text_size(u(10.5))
                                                    .font_weight(FontWeight::SEMIBOLD)
                                                    .text_color(c(tok::PRIMARY))
                                                    .child(prev.source_label.clone()),
                                            ),
                                    )
                                    .when(!prev.note.is_empty(), |box_d| {
                                        box_d.child(
                                            div()
                                                .text_size(u(11.5))
                                                .text_color(c(tok::MUTED))
                                                .child(prev.note.clone()),
                                        )
                                    })
                                    .child(
                                        div()
                                            .flex()
                                            .flex_wrap()
                                            .gap_x(u(10.))
                                            .gap_y(u(3.))
                                            .text_size(u(11.5))
                                            .text_color(c(tok::MUTED))
                                            .child(match self.lang {
                                                Lang::ZhTw | Lang::ZhCn => format!("{} 通道", prev.channel_count),
                                                Lang::En => format!("{} {}", prev.channel_count, if prev.channel_count == 1 { "channel" } else { "channels" }),
                                                Lang::Ko => format!("{} 채널", prev.channel_count),
                                                Lang::Ja => format!("{} ch", prev.channel_count),
                                            })
                                            .child(match self.lang {
                                                Lang::ZhTw => format!("{} 規則", prev.rule_count),
                                                Lang::ZhCn => format!("{} 规则", prev.rule_count),
                                                Lang::En => format!("{} {}", prev.rule_count, if prev.rule_count == 1 { "rule" } else { "rules" }),
                                                Lang::Ko => format!("{} 규칙", prev.rule_count),
                                                Lang::Ja => format!("{} ルール", prev.rule_count),
                                            })
                                            .child(
                                                div()
                                                    .when(prev.config.scope == MatchScope::WatchedOnly, |s| {
                                                        s.font_weight(FontWeight::SEMIBOLD)
                                                            .text_color(c(tok::PRIMARY))
                                                    })
                                                    .child(match_scope_pill_label(
                                                        prev.config.scope,
                                                        self.lang,
                                                    )),
                                            )
                                            .child(self.t(
                                                "已驗證屬性編號 #15–#68",
                                                "已验证属性编号 #15–#68",
                                                "Verified IDs #15–#68",
                                                "능력치 ID #15–#68 검증됨",
                                                "能力ID #15–#68 検証済",
                                            )),
                                    )
                                    .child(
                                        div()
                                            .px(u(8.))
                                            .py(u(6.))
                                            .rounded(u(6.))
                                            .bg(c(tok::CODE_BG))
                                            .text_size(u(11.5))
                                            .text_color(c(tok::INK))
                                            .child(diff_summary),
                                    )
                                    .when(!prev_opt.is_empty(), |box_d| {
                                        box_d.child(
                                            div()
                                                .px(u(8.))
                                                .py(u(6.))
                                                .rounded(u(6.))
                                                .bg(c(tok::PRIMARY_SOFT))
                                                .border_1()
                                                .border_color(c(tok::PRIMARY))
                                                .text_size(u(11.))
                                                .font_weight(FontWeight::MEDIUM)
                                                .text_color(c(tok::INK))
                                                .child(option_c_import_preview_note(prev_opt, self.lang)),
                                        )
                                    })
                                    .when(!prev_warnings.is_empty(), |box_d| {
                                        box_d.child(self.render_validation_warnings_box(&prev_warnings, 4))
                                    })
                                    .when(!prev_notices.is_empty(), |box_d| {
                                        box_d.child(self.render_validation_notices_box(&prev_notices, 3))
                                    })
                                    .child(self.render_text_field(
                                        "pf-imp-name",
                                        EditTarget::ImportSaveName,
                                        &self.import_save_name,
                                        self.t("存入我的方案時的名稱（限 14 字）", "存入我的方案时的名称（限 14 字）", "Name when saving to profiles", "저장할 프리셋 이름", "保存するプリセット名"),
                                        30.0,
                                        cx,
                                    ))
                                    .child(
                                        div()
                                            .flex()
                                            .items_center()
                                            .gap(u(6.))
                                            .child(
                                                div()
                                                    .id("pf-imp-apply")
                                                    .h(u(30.))
                                                    .px(u(10.))
                                                    .rounded(u(6.))
                                                    .border_1()
                                                    .border_color(c(tok::LINE_STRONG))
                                                    .bg(c(tok::SURFACE))
                                                    .hover(|s| s.border_color(c(tok::PRIMARY)).text_color(c(tok::PRIMARY)))
                                                    .text_size(u(11.5))
                                                    .font_weight(FontWeight::MEDIUM)
                                                    .text_color(c(tok::INK))
                                                    .flex()
                                                    .items_center()
                                                    .cursor(CursorStyle::PointingHand)
                                                    .on_click(cx.listener(|this, _, _, cx| {
                                                        this.action_commit_import(false, cx);
                                                    }))
                                                    .child(self.t("套用到工作台", "应用到工作台", "Apply Only", "작업대에 적용", "設定を適用")),
                                            )
                                            .child(
                                                div()
                                                    .id("pf-imp-save")
                                                    .h(u(30.))
                                                    .px(u(12.))
                                                    .rounded(u(6.))
                                                    .bg(c(tok::PRIMARY))
                                                    .hover(|s| s.bg(c(tok::PRIMARY_HOVER)))
                                                    .text_size(u(11.5))
                                                    .font_weight(FontWeight::SEMIBOLD)
                                                    .text_color(c(tok::PRIMARY_INK))
                                                    .flex()
                                                    .items_center()
                                                    .cursor(CursorStyle::PointingHand)
                                                    .on_click(cx.listener(|this, _, _, cx| {
                                                        this.action_commit_import(true, cx);
                                                    }))
                                                    .child(self.t("套用並存入我的方案", "应用并存入我的方案", "Apply & Save", "적용 후 저장", "適用して保存")),
                                            )
                                            .child(
                                                div()
                                                    .id("pf-imp-cancel")
                                                    .ml_auto()
                                                    .px(u(8.))
                                                    .py(u(4.))
                                                    .text_size(u(11.5))
                                                    .text_color(c(tok::MUTED))
                                                    .cursor(CursorStyle::PointingHand)
                                                    .on_click(cx.listener(|this, _, _, cx| {
                                                        this.commit_active_edit_buffer();
                                                        this.import_preview = None;
                                                        this.import_error = None;
                                                        cx.notify();
                                                    }))
                                                    .child(self.t("取消", "取消", "Cancel", "취소", "キャンセル")),
                                            ),
                                    ),
                            ),
                    )
                })
                .into_any_element()
        };

        div()
            .id("prof-popover")
            .absolute()
            .top(u(50.))
            .right(u(456.))
            .w(u(460.))
            .max_h(u(676.))
            .bg(c(tok::SURFACE))
            .border_1()
            .border_color(c(tok::LINE))
            .rounded(u(12.))
            .shadow(floating_shadow_scaled(self.last_scale_out.effective_scale))
            .overflow_hidden()
            .flex()
            .flex_col()
            .occlude()
            // Header
            .child(
                div()
                    .flex_none()
                    .px(u(14.))
                    .py(u(11.))
                    .border_b_1()
                    .border_color(c(tok::LINE))
                    .flex()
                    .items_start()
                    .justify_between()
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap(u(2.))
                            .child(
                                div()
                                    .text_size(u(14.))
                                    .font_weight(FontWeight::BOLD)
                                    .text_color(c(tok::INK))
                                    .child(self.t("我的方案 · 保存與匯入", "我的方案 · 保存与导入", "My Profiles · Save & Import", "내 프리셋 · 저장 및 가져오기", "マイプリセット · 保存と読込")),
                            )
                            .child(
                                div()
                                    .text_size(u(11.5))
                                    .text_color(c(tok::MUTED))
                                    .child(self.t("儲存個人調校，或匯入別人分享的設定檔", "保存个人调校，或导入别人分享的设置档", "Save personal tunings or import shared configs", "개인 설정을 저장하거나 공유 설정을 가져옵니다", "個人設定の保存や共有設定の読込")),
                            ),
                    )
                    .child(self.render_close_x("pf-close", cx)),
            )
            // Tabs
            .child(
                div()
                    .flex_none()
                    .px(u(14.))
                    .py(u(8.))
                    .bg(c(tok::SURFACE_SUBTLE))
                    .border_b_1()
                    .border_color(c(tok::LINE))
                    .flex()
                    .gap(u(6.))
                    .child(self.render_tab_btn(
                        "pf-tab-saved",
                        format!("{} {count}", self.t("已存方案", "已存方案", "Saved", "저장됨", "保存済み")),
                        tab == ProfileTab::Saved,
                        cx.listener(|this, _, _, cx| {
                            this.commit_active_edit_buffer();
                            this.profile_tab = ProfileTab::Saved;
                            this.armed_delete_id = None;
                            cx.notify();
                        }),
                    ))
                    .child(self.render_tab_btn(
                        "pf-tab-import",
                        self.t("匯入設定", "导入设置", "Import", "가져오기", "インポート").to_string(),
                        tab == ProfileTab::Import,
                        cx.listener(|this, _, _, cx| {
                            this.commit_active_edit_buffer();
                            this.profile_tab = ProfileTab::Import;
                            this.armed_delete_id = None;
                            cx.notify();
                        }),
                    )),
            )
            .child(body)
            .into_any_element()
    }

    fn render_saved_profile_row(
        &self,
        p: crate::profiles::SavedProfile,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let parsed = LeverConfig::parse(&p.cfg_text);
        let ch_n = parsed.active_channel_count();
        let r_n = parsed.active_rule_count();
        let base_diffs = parsed.plain_diffs_from(&self.balanced_baseline).len()
            + setting_change_count(&parsed, &self.balanced_baseline);
        let is_active = self.active_profile_id.as_deref() == Some(p.id.as_str());
        let is_edited = is_active
            && (self.config.modified_channel_count(&self.baseline_config) > 0
                || self.config.setting_diff_count(&self.baseline_config) > 0);
        let is_armed = self.armed_delete_id.as_deref() == Some(p.id.as_str());
        let ts = format_short_time(p.updated_unix);
        let mut meta = copy_app::profile_metadata(self.lang, ch_n, r_n, base_diffs);
        if parsed.scope == MatchScope::WatchedOnly {
            meta.push_str(&format!(
                " · {}",
                match_scope_short_badge(MatchScope::WatchedOnly, self.lang)
            ));
        }
        if !ts.is_empty() {
            meta.push_str(&format!(" · {ts}"));
        }
        let pid_apply = p.id.clone();
        let pid_upd = p.id.clone();
        let pid_cfg = p.id.clone();
        let pid_share = p.id.clone();
        let pid_del = p.id.clone();

        div()
            .flex_none()
            .rounded(u(8.))
            .bg(c(tok::SURFACE))
            .border_1()
            .border_color(c(if is_active { tok::PRIMARY } else { tok::LINE }))
            .overflow_hidden()
            .flex()
            .when(is_active, |d| d.child(div().w(u(3.)).flex_none().bg(c(tok::PRIMARY))))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .px(u(10.))
                    .py(u(8.))
                    .flex()
                    .flex_col()
                    .gap(u(4.))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(u(6.))
                            .child(
                                div()
                                    .text_size(u(13.))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(c(tok::INK))
                                    .child(p.name.clone()),
                            )
                            .when(is_active, |d| {
                                d.child(
                                    div()
                                        .px(u(6.))
                                        .py(u(1.))
                                        .rounded(u(999.))
                                        .bg(c(tok::PRIMARY_SOFT))
                                        .text_size(u(10.5))
                                        .font_weight(FontWeight::SEMIBOLD)
                                        .text_color(c(tok::PRIMARY))
                                        .child(self.t("使用中", "使用中", "Active", "사용 중", "使用中")),
                                )
                            })
                            .when(is_edited, |d| {
                                d.child(
                                    div()
                                        .px(u(6.))
                                        .py(u(1.))
                                        .rounded(u(999.))
                                        .bg(c(tok::BOOST_SOFT))
                                        .text_size(u(10.5))
                                        .font_weight(FontWeight::SEMIBOLD)
                                        .text_color(c(tok::BOOST_INK))
                                        .child(self.t("已修改", "已修改", "Edited", "수정됨", "編集済み")),
                                )
                            }),
                    )
                    .child(
                        div()
                            .text_size(u(11.))
                            .text_color(c(tok::MUTED))
                            .child(meta),
                    )
                    .when(!p.note.is_empty(), |d| {
                        d.child(
                            div()
                                .text_size(u(11.))
                                .text_color(c(tok::SUBTLE))
                                .child(p.note.clone()),
                        )
                    })
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(u(5.))
                            .pt(u(2.))
                            .child(self.render_mini_act(
                                format!("pf-apply-{}", p.id),
                                self.t("套用", "应用", "Apply", "적용", "適用"),
                                tok::PRIMARY_SOFT,
                                tok::PRIMARY_SOFT,
                                tok::PRIMARY,
                                cx.listener(move |this, _, _, cx| {
                                    this.action_apply_profile(&pid_apply, cx);
                                }),
                            ))
                            .when(is_edited, |d| {
                                d.child(self.render_mini_act(
                                    format!("pf-upd-{}", p.id),
                                    self.t("更新此方案", "更新此方案", "Update", "덮어쓰기", "更新"),
                                    tok::BOOST_SOFT,
                                    tok::BOOST_SOFT,
                                    tok::BOOST_INK,
                                    cx.listener(move |this, _, _, cx| {
                                        this.action_update_profile(&pid_upd, cx);
                                    }),
                                ))
                            })
                            .child(self.render_mini_act(
                                format!("pf-cfg-{}", p.id),
                                self.t("匯出 .cfg", "导出 .cfg", "Export .cfg", ".cfg 내보내기", ".cfg出力"),
                                tok::SURFACE,
                                tok::LINE,
                                tok::INK,
                                cx.listener(move |this, _, _, cx| {
                                    this.action_export_profile_cfg(&pid_cfg, cx);
                                }),
                            ))
                            .child(self.render_mini_act(
                                format!("pf-share-{}", p.id),
                                self.t("匯出分享檔", "导出分享档", "Export Share", "공유 내보내기", "共有出力"),
                                tok::SURFACE,
                                tok::LINE,
                                tok::INK,
                                cx.listener(move |this, _, _, cx| {
                                    this.action_export_profile_share(&pid_share, cx);
                                }),
                            ))
                            .child(
                                div().ml_auto().child(self.render_mini_act(
                                    format!("pf-del-{}", p.id),
                                    if is_armed {
                                        self.t("確定刪除？", "确定删除？", "Confirm?", "삭제 확인?", "本当に削除？")
                                    } else {
                                        self.t("刪除", "删除", "Delete", "삭제", "削除")
                                    },
                                    if is_armed { tok::ERR_SOFT } else { tok::SURFACE },
                                    if is_armed { tok::ERR } else { tok::LINE },
                                    if is_armed { tok::ERR } else { tok::MUTED },
                                    cx.listener(move |this, _, _, cx| {
                                        this.action_delete_profile(&pid_del, cx);
                                    }),
                                )),
                            ),
                    ),
            )
            .into_any_element()
    }

    fn render_mini_act(
        &self,
        id: String,
        label: &'static str,
        bg_col: u32,
        border_col: u32,
        fg_col: u32,
        handler: impl Fn(&gpui::ClickEvent, &mut gpui::Window, &mut gpui::App) + 'static,
    ) -> AnyElement {
        div()
            .id(SharedString::from(id))
            .h(u(24.))
            .px(u(8.))
            .rounded(u(5.))
            .bg(c(bg_col))
            .border_1()
            .border_color(c(border_col))
            .text_size(u(11.))
            .font_weight(FontWeight::MEDIUM)
            .text_color(c(fg_col))
            .flex()
            .items_center()
            .cursor(CursorStyle::PointingHand)
            .hover(|s| s.border_color(c(tok::PRIMARY)))
            .on_click(handler)
            .child(label)
            .into_any_element()
    }

    /// `? 解說字典` Popover (3 tabs, 16 plain entries).
    fn render_glossary_popover(&self, cx: &mut Context<Self>) -> AnyElement {
        let cur_tab = self.glossary_tab;
        let items: Vec<_> = GLOSSARY.iter().filter(|g| g.tab == cur_tab).collect();

        div()
            .id("dict-popover")
            .absolute()
            .top(u(50.))
            .right(u(456.))
            .w(u(444.))
            .max_h(u(580.))
            .bg(c(tok::SURFACE))
            .border_1()
            .border_color(c(tok::LINE))
            .rounded(u(12.))
            .shadow(floating_shadow_scaled(self.last_scale_out.effective_scale))
            .overflow_hidden()
            .flex()
            .flex_col()
            .occlude()
            // Head
            .child(
                div()
                    .flex_none()
                    .px(u(14.))
                    .py(u(11.))
                    .border_b_1()
                    .border_color(c(tok::LINE))
                    .flex()
                    .items_start()
                    .justify_between()
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap(u(2.))
                            .child(
                                div()
                                    .text_size(u(14.))
                                    .font_weight(FontWeight::BOLD)
                                    .text_color(c(tok::INK))
                                    .child(self.t("FM27 引擎白話解說字典", "FM27 引擎白话解说字典", "FM27 Plain Engine Glossary", "FM27 엔진 용어 사전", "FM27 エンジン用語辞典")),
                            )
                            .child(
                                div()
                                    .text_size(u(11.5))
                                    .text_color(c(tok::MUTED))
                                    .child(self.t("把引擎換算、判定擲骰與比賽場景一次翻成白話", "把引擎换算、判定掷骰与比赛场景一次翻成白话", "Plain explanations of scaling, RNG rolls, and match scenes", "엔진 환산, 주사위 판정, 경기 상황을 알기 쉽게 설명", "換算式・乱数判定・試合シーンを分かりやすく解説")),
                            ),
                    )
                    .child(self.render_close_x("dict-close", cx)),
            )
            // 3 category tabs
            .child(
                div()
                    .flex_none()
                    .px(u(14.))
                    .py(u(8.))
                    .bg(c(tok::SURFACE_SUBTLE))
                    .border_b_1()
                    .border_color(c(tok::LINE))
                    .flex()
                    .gap(u(6.))
                    .children(GlossaryTab::ALL.iter().map(|&t| {
                        self.render_tab_btn(
                            format!("dict-tab-{t:?}"),
                            t.label(self.lang).to_string(),
                            cur_tab == t,
                            cx.listener(move |this, _, _, cx| {
                                this.glossary_tab = t;
                                this.modal_scroll.set_offset(gpui::point(px(0.), px(0.)));
                                cx.notify();
                            }),
                        )
                    })),
            )
            // Entries
            .child(
                div()
                    .id("dict-scroll")
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .track_scroll(&self.modal_scroll)
                    .p(u(14.))
                    .flex()
                    .flex_col()
                    .gap(u(8.))
                    .children(items.into_iter().map(|g| {
                        div()
                            .flex_none()
                            .p(u(10.))
                            .rounded(u(8.))
                            .bg(c(tok::SURFACE_SUBTLE))
                            .border_1()
                            .border_color(c(tok::LINE))
                            .flex()
                            .flex_col()
                            .gap(u(3.))
                            .child(
                                div()
                                    .text_size(u(12.5))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(c(tok::INK))
                                    .child(g.title_for(self.lang)),
                            )
                            .child(
                                div()
                                    .text_size(u(11.5))
                                    .line_height(u(17.))
                                    .text_color(c(tok::MUTED))
                                    .child(g.dict_for(self.lang)),
                            )
                    })),
            )
            .child(
                div()
                    .flex_none()
                    .px(u(14.))
                    .py(u(8.))
                    .border_t_1()
                    .border_color(c(tok::LINE))
                    .bg(c(tok::SURFACE_SUBTLE))
                    .text_size(u(11.))
                    .text_color(c(tok::SUBTLE))
                    .child(self.t(
                        "提示：畫面上帶有底線的詞彙與比賽場景，將游標移過去即可直接看簡短解說。",
                        "提示：画面上带有下划线的词汇与比赛场景，将光标移过去即可直接看简短解说。",
                        "Tip: hover any underlined engine term or match scene for an instant tooltip.",
                        "팁: 밑줄이 있는 용어나 경기 상황에 마우스를 올리면 짧은 설명이 표시됩니다.",
                        "ヒント：下線付きの用語や試合シーンにカーソルを合わせると簡易解説が表示されます。",
                    )),
            )
            .into_any_element()
    }

    pub(crate) fn render_validation_warnings_box(&self, warnings: &[String], max_items: usize) -> AnyElement {
        let total = warnings.len();
        let shown: Vec<String> = warnings.iter().take(max_items).cloned().collect();
        let overflow = total.saturating_sub(max_items);
        div()
            .flex_none()
            .p(u(9.))
            .rounded(u(8.))
            .bg(c(tok::BOOST_SOFT))
            .border_1()
            .border_color(c(tok::BOOST))
            .flex()
            .flex_col()
            .gap(u(4.))
            .child(
                div()
                    .text_size(u(11.5))
                    .font_weight(FontWeight::BOLD)
                    .text_color(c(tok::BOOST_INK))
                    .child(match self.lang {
                        Lang::ZhTw => format!("設定相容性提示（{total} 項，不影響「套用至 FM27」）"),
                        Lang::ZhCn => format!("设置兼容性提示（{total} 项，不影响“应用至 FM27”）"),
                        Lang::En => format!("Compatibility Warnings ({total} — non-blocking)"),
                        Lang::Ko => format!("호환성 안내 ({total}건 · FM27에 적용 가능)"),
                        Lang::Ja => format!("互換性の注意（{total}件・FM27へ反映可能）"),
                    }),
            )
            .children(shown.into_iter().map(|w| {
                div()
                    .text_size(u(11.))
                    .line_height(u(15.5))
                    .text_color(c(tok::INK))
                    .child(format!("• {w}"))
            }))
            .when(overflow > 0, |d| {
                d.child(
                    div()
                        .text_size(u(11.))
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(c(tok::BOOST_INK))
                        .child(match self.lang {
                            Lang::ZhTw => format!("…另有 {overflow} 項提示"),
                            Lang::ZhCn => format!("…另有 {overflow} 项提示"),
                            Lang::En => format!("…and {overflow} more"),
                            Lang::Ko => format!("…외 {overflow}건"),
                            Lang::Ja => format!("…他 {overflow} 件"),
                        }),
                )
            })
            .into_any_element()
    }

    pub(crate) fn render_validation_notices_box(&self, notices: &[String], max_items: usize) -> AnyElement {
        let total = notices.len();
        let shown: Vec<String> = notices.iter().take(max_items).cloned().collect();
        let overflow = total.saturating_sub(max_items);
        div()
            .flex_none()
            .p(u(9.))
            .rounded(u(8.))
            .bg(c(tok::NERF_SOFT))
            .border_1()
            .border_color(c(tok::NERF))
            .flex()
            .flex_col()
            .gap(u(4.))
            .child(
                div()
                    .text_size(u(11.5))
                    .font_weight(FontWeight::BOLD)
                    .text_color(c(tok::NERF_INK))
                    .child(match self.lang {
                        Lang::ZhTw => format!("FM 27.2.0 引擎說明（{total} 項）"),
                        Lang::ZhCn => format!("FM 27.2.0 引擎说明（{total} 项）"),
                        Lang::En => format!("FM 27.2.0 Engine Notes ({total})"),
                        Lang::Ko => format!("FM 27.2.0 엔진 참고 사항 ({total}건)"),
                        Lang::Ja => format!("FM 27.2.0 エンジン補足（{total}件）"),
                    }),
            )
            .children(shown.into_iter().map(|n| {
                div()
                    .text_size(u(11.))
                    .line_height(u(15.5))
                    .text_color(c(tok::INK))
                    .child(format!("• {n}"))
            }))
            .when(overflow > 0, |d| {
                d.child(
                    div()
                        .text_size(u(11.))
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(c(tok::NERF_INK))
                        .child(match self.lang {
                            Lang::ZhTw => format!("…另有 {overflow} 項說明"),
                            Lang::ZhCn => format!("…另有 {overflow} 项说明"),
                            Lang::En => format!("…and {overflow} more"),
                            Lang::Ko => format!("…외 {overflow}건"),
                            Lang::Ja => format!("…他 {overflow} 件"),
                        }),
                )
            })
            .into_any_element()
    }

    fn render_conflict_warning_card(
        &self,
        conflicts: &[ConflictingPlugin],
        plugins_dir: Option<std::path::PathBuf>,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let count = conflicts.len();
        let has_rf = conflicts.iter().any(|c| c.kind == ConflictKind::RealFootball);
        let title = match (self.lang, has_rf) {
            (Lang::ZhTw, true) => format!("偵測到衝突的比賽引擎外掛（{count} 項）"),
            (Lang::ZhTw, false) => format!("偵測到其他 levers.cfg 外掛（{count} 項）"),
            (Lang::ZhCn, true) => format!("检测到冲突的比赛引擎插件（{count} 项）"),
            (Lang::ZhCn, false) => format!("检测到其他 levers.cfg 插件（{count} 项）"),
            (Lang::En, true) => format!("Conflicting Match-Engine Mod Detected ({count})"),
            (Lang::En, false) => format!("Another levers.cfg Mod Detected ({count})"),
            (Lang::Ko, true) => format!("충돌하는 경기 엔진 모드 감지 ({count}건)"),
            (Lang::Ko, false) => format!("다른 levers.cfg 모드 감지 ({count}건)"),
            (Lang::Ja, true) => format!("競合する試合エンジン Mod を検出（{count}件）"),
            (Lang::Ja, false) => format!("別の levers.cfg Mod を検出（{count}件）"),
        };
        let desc = self.t(
            "同時載入多個修改比賽引擎的外掛會造成重複計算，或觸發安全自動停用；請先移除或改名為 .disabled 再重開遊戲（本次仍可照常套用）。",
            "同时加载多个比赛引擎插件会导致重复生效或触发自动停用保护；请先删除冲突文件或改名为 .disabled 后再重启 FM27（不影响本次应用）。",
            "Running multiple match-engine mods together causes conflicts or triggers safe auto-disable. Remove or rename them to .disabled before launching FM27 (you can still apply settings now).",
            "경기 엔진 모드를 여러 개 함께 실행하면 충돌하거나 안전 보호로 자동 비활성화됩니다. FM27 실행 전에 제거하거나 .disabled로 이름을 바꾸세요(적용은 계속 가능).",
            "複数の試合エンジン改変 Mod を同時に読み込むと、競合や安全ガードによる自動停止の原因になります。FM27 起動前に削除するか拡張子を .disabled に変更してください（反映自体は続行できます）。",
        );
        div()
            .flex_none()
            .p(u(10.))
            .rounded(u(8.))
            .bg(c(tok::ERR_SOFT))
            .border_1()
            .border_color(c(tok::ERR))
            .flex()
            .flex_col()
            .gap(u(6.))
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap(u(8.))
                    .child(
                        div()
                            .text_size(u(12.))
                            .font_weight(FontWeight::BOLD)
                            .text_color(c(tok::ERR))
                            .child(title),
                    )
                    .when_some(plugins_dir, |row, dir| {
                        row.child(
                            div()
                                .id("dep-open-plugins")
                                .flex_none()
                                .h(u(24.))
                                .px(u(8.))
                                .rounded(u(6.))
                                .bg(c(tok::SURFACE))
                                .border_1()
                                .border_color(c(tok::ERR))
                                .hover(|s| s.bg(c(tok::ERR_SOFT)))
                                .text_size(u(11.))
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(c(tok::ERR))
                                .flex()
                                .items_center()
                                .cursor(CursorStyle::PointingHand)
                                .on_click(cx.listener(move |_this, _, _, _| {
                                    open_in_explorer(&dir);
                                }))
                                .child(self.t(
                                    "開啟 plugins 資料夾",
                                    "打开 plugins 文件夹",
                                    "Open Plugins Folder",
                                    "plugins 폴더 열기",
                                    "plugins フォルダを開く",
                                )),
                        )
                    }),
            )
            .child(
                div()
                    .text_size(u(11.))
                    .line_height(u(15.5))
                    .text_color(c(tok::INK))
                    .child(desc),
            )
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(u(3.))
                    .children(conflicts.iter().map(|item| {
                        let tag = match item.kind {
                            ConflictKind::RealFootball => self.t(
                                "RealFootball 引擎外掛",
                                "RealFootball 引擎插件",
                                "RealFootball hook",
                                "RealFootball 훅",
                                "RealFootball フック",
                            ),
                            ConflictKind::OtherLeversMod => self.t(
                                "其他 levers.cfg",
                                "其他 levers.cfg",
                                "Other levers.cfg",
                                "다른 levers.cfg",
                                "別 Mod の levers.cfg",
                            ),
                        };
                        div()
                            .flex()
                            .items_center()
                            .justify_between()
                            .gap(u(6.))
                            .px(u(7.))
                            .py(u(3.))
                            .rounded(u(5.))
                            .bg(c(tok::SURFACE))
                            .border_1()
                            .border_color(c(tok::LINE))
                            .child(
                                div()
                                    .font_family(FONT_MONO)
                                    .text_size(u(11.))
                                    .text_color(c(tok::INK))
                                    .child(item.rel_path.clone()),
                            )
                            .child(
                                div()
                                    .flex_none()
                                    .px(u(5.))
                                    .py(u(1.))
                                    .rounded(u(4.))
                                    .bg(c(tok::ERR_SOFT))
                                    .text_size(u(10.))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(c(tok::ERR))
                                    .child(tag),
                            )
                    })),
            )
            .into_any_element()
    }

    /// `修改摘要` Popover
    fn render_summary_popover(&self, cx: &mut Context<Self>) -> AnyElement {
        let diffs = self.config.plain_diffs_from(&self.baseline_config);
        let scope_changed = self.config.scope != self.baseline_config.scope;
        let star_label = star_diff_label(&self.baseline_config.star_flair, &self.config.star_flair, self.lang);
        let star_mode_kept = self.baseline_config.star_flair.mode == self.config.star_flair.mode;
        let val_rep = self.config.validate_lang(self.lang);
        let val_warnings = val_rep.warnings;
        let val_notices = val_rep.notices;
        let opt_preview = self.config.preview_option_c_optimization();
        let show_opt_aligned =
            should_show_option_c_aligned_chip(&self.config, opt_preview, !val_warnings.is_empty());
        let base_lbl = if let Some(ref nm) = self.active_profile_name {
            match self.lang {
                Lang::ZhTw => format!("方案「{nm}」"),
                Lang::ZhCn => format!("方案“{nm}”"),
                Lang::En => format!("Profile \"{nm}\""),
                Lang::Ko => format!("프리셋 \"{nm}\""),
                Lang::Ja => format!("プリセット「{nm}」"),
            }
        } else if let Some(preset) = self.baseline_preset {
            let p_lbl = preset_label(preset, self.lang);
            match self.lang {
                Lang::ZhTw | Lang::Ja => format!("「{p_lbl}」"),
                Lang::ZhCn => format!("“{p_lbl}”"),
                Lang::En | Lang::Ko => p_lbl.to_string(),
            }
        } else if self.has_deployed_or_exported {
            self.t(
                "已套用的 levers.cfg",
                "已应用的 levers.cfg",
                "Applied levers.cfg",
                "설치된 levers.cfg",
                "反映済み levers.cfg",
            )
            .to_string()
        } else {
            self.t(
                "匯入基準",
                "导入基准",
                "Imported baseline",
                "가져온 기준",
                "読込基準",
            )
            .to_string()
        };

        div()
            .id("sum-popover")
            .absolute()
            .top(u(50.))
            .right(u(456.))
            .w(u(360.))
            .max_h(u(460.))
            .bg(c(tok::SURFACE))
            .border_1()
            .border_color(c(tok::LINE))
            .rounded(u(12.))
            .shadow(floating_shadow_scaled(self.last_scale_out.effective_scale))
            .overflow_hidden()
            .flex()
            .flex_col()
            .occlude()
            .child(
                div()
                    .px(u(14.))
                    .py(u(10.))
                    .border_b_1()
                    .border_color(c(tok::LINE))
                    .flex()
                    .items_center()
                    .justify_between()
                    .child(
                        div()
                            .text_size(u(13.))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(c(tok::INK))
                            .child(match self.lang {
                                Lang::ZhTw => format!("相較{base_lbl}的修改"),
                                Lang::ZhCn => format!("相较{base_lbl}的修改"),
                                Lang::En => format!("Changes vs {base_lbl}"),
                                Lang::Ko => format!("{base_lbl} 대비 변경 사항"),
                                Lang::Ja => format!("{base_lbl} からの変更点"),
                            }),
                    )
                    .child(self.render_close_x("sum-close", cx)),
            )
            .child(
                div()
                    .id("sum-scroll")
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .track_scroll(&self.modal_scroll)
                    .p(u(10.))
                    .flex()
                    .flex_col()
                    .gap(u(3.))
                    .when(!opt_preview.is_empty(), |box_d| {
                        let has_fix = opt_preview.capped_to_100 > 0 || opt_preview.normalized_mixes > 0;
                        let (bg_col, bd_col, txt_col) = if has_fix {
                            (tok::BOOST_SOFT, tok::BOOST, tok::BOOST_INK)
                        } else {
                            (tok::PRIMARY_SOFT, tok::PRIMARY, tok::INK)
                        };
                        box_d.child(
                            div()
                                .flex_none()
                                .mb(u(5.))
                                .p(u(8.))
                                .rounded(u(8.))
                                .bg(c(bg_col))
                                .border_1()
                                .border_color(c(bd_col))
                                .flex()
                                .flex_col()
                                .gap(u(6.))
                                .child(
                                    div()
                                        .text_size(u(11.))
                                        .font_weight(FontWeight::SEMIBOLD)
                                        .text_color(c(txt_col))
                                        .child(option_c_preview_summary(opt_preview, self.lang)),
                                )
                                .child(
                                    div()
                                        .flex()
                                        .items_center()
                                        .child(
                                            div()
                                                .id("sum-apply-option-c")
                                                .h(u(26.))
                                                .px(u(10.))
                                                .rounded(u(6.))
                                                .bg(c(tok::PRIMARY))
                                                .hover(|s| s.bg(c(tok::PRIMARY_HOVER)))
                                                .text_size(u(11.))
                                                .font_weight(FontWeight::SEMIBOLD)
                                                .text_color(c(tok::PRIMARY_INK))
                                                .whitespace_nowrap()
                                                .flex()
                                                .items_center()
                                                .cursor(CursorStyle::PointingHand)
                                                .on_click(cx.listener(|this, _, _, cx| {
                                                    this.action_apply_option_c_recommended(cx);
                                                }))
                                                .child(option_c_apply_button_label(self.lang)),
                                        ),
                                ),
                        )
                    })
                    .when(show_opt_aligned, |box_d| {
                        box_d.child(
                            div()
                                .id("sum-option-c-aligned")
                                .flex_none()
                                .mb(u(5.))
                                .px(u(8.))
                                .py(u(5.))
                                .rounded(u(7.))
                                .bg(c(tok::SURFACE_SUBTLE))
                                .border_1()
                                .border_color(c(tok::LINE))
                                .flex()
                                .items_center()
                                .gap(u(5.))
                                .child(
                                    div()
                                        .text_size(u(11.))
                                        .font_weight(FontWeight::BOLD)
                                        .text_color(c(tok::PRIMARY))
                                        .child("✓"),
                                )
                                .child(
                                    div()
                                        .text_size(u(11.))
                                        .font_weight(FontWeight::MEDIUM)
                                        .text_color(c(tok::MUTED))
                                        .child(option_c_aligned_chip_label(self.lang)),
                                ),
                        )
                    })
                    .when(!val_warnings.is_empty(), |box_d| {
                        box_d.child(
                            div()
                                .pb(u(5.))
                                .child(self.render_validation_warnings_box(&val_warnings, 5)),
                        )
                    })
                    .when(!val_notices.is_empty(), |box_d| {
                        box_d.child(
                            div()
                                .pb(u(5.))
                                .child(self.render_validation_notices_box(&val_notices, 4)),
                        )
                    })
                    .when(scope_changed, |box_d| {
                        box_d.child(
                            div()
                                .flex_none()
                                .px(u(8.))
                                .py(u(6.))
                                .rounded(u(6.))
                                .bg(c(tok::PRIMARY_SOFT))
                                .flex()
                                .items_center()
                                .justify_between()
                                .gap(u(8.))
                                .child(
                                    div()
                                        .text_size(u(12.))
                                        .font_weight(FontWeight::MEDIUM)
                                        .text_color(c(tok::INK))
                                        .child(fm27_tuner_core::vocab::scope_label(self.lang)),
                                )
                                .child(
                                    div()
                                        .text_size(u(11.))
                                        .font_weight(FontWeight::SEMIBOLD)
                                        .text_color(c(tok::PRIMARY))
                                        .child(match_scope_pill_label(self.config.scope, self.lang)),
                                ),
                        )
                    })
                    .when_some(star_label.clone(), |box_d, label| {
                        box_d.child(
                            div()
                                .flex_none()
                                .px(u(8.))
                                .py(u(6.))
                                .rounded(u(6.))
                                .bg(c(tok::PRIMARY_SOFT))
                                .flex()
                                .items_center()
                                .justify_between()
                                .gap(u(8.))
                                .child(
                                    div()
                                        .text_size(u(12.))
                                        .font_weight(FontWeight::MEDIUM)
                                        .text_color(c(tok::INK))
                                        .child(label),
                                )
                                .when(star_mode_kept, |row| {
                                    row.child(
                                        div()
                                            .text_size(u(11.))
                                            .font_weight(FontWeight::SEMIBOLD)
                                            .text_color(c(tok::PRIMARY))
                                            .child(star_mode_chip(self.config.star_flair.mode, self.lang)),
                                    )
                                }),
                        )
                    })
                    .children(if diffs.is_empty() && !scope_changed && star_label.is_none() {
                        vec![
                            div()
                                .p(u(8.))
                                .text_size(u(12.))
                                .text_color(c(tok::MUTED))
                                .child(self.t(
                                    "尚未修改。拖動滑桿後，這裡會列出每一項變動。",
                                    "尚未修改。拖动滑杆后，这里会列出每一项变动。",
                                    "No changes yet. Drag sliders to inspect every modification here.",
                                    "변경 사항이 없습니다. 슬라이더를 조정하면 여기에 표시됩니다.",
                                    "まだ変更はありません。スライダーを動かすと一覧表示されます。",
                                ))
                                .into_any_element(),
                        ]
                    } else {
                        diffs
                            .into_iter()
                            .enumerate()
                            .map(|(i, d)| {
                                let aid = d.id;
                                let nm = attr_name(aid, self.lang);
                                let (line, is_warn) = format_plain_diff(&d, self.lang);
                                div()
                                    .id(SharedString::from(format!("sum-row-{i}-{aid}")))
                                    .flex_none()
                                    .px(u(8.))
                                    .py(u(6.))
                                    .rounded(u(6.))
                                    .cursor(CursorStyle::PointingHand)
                                    .hover(|s| s.bg(c(tok::FILL)))
                                    .flex()
                                    .items_center()
                                    .justify_between()
                                    .gap(u(8.))
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        this.select_attr(aid);
                                        this.modal = None;
                                        cx.notify();
                                    }))
                                    .child(
                                        div()
                                            .text_size(u(12.))
                                            .font_weight(FontWeight::MEDIUM)
                                            .text_color(c(tok::INK))
                                            .child(nm),
                                    )
                                    .child(
                                        div()
                                            .text_size(u(11.))
                                            .text_color(c(if is_warn { tok::BOOST_INK } else { tok::MUTED }))
                                            .child(line),
                                    )
                                    .into_any_element()
                            })
                            .collect()
                    }),
            )
            .into_any_element()
    }

    fn render_lang_popover(&self, cx: &mut Context<Self>) -> AnyElement {
        let is_auto = self.lang_pref == LangPref::Auto;
        div()
            .id("lang-popover")
            .absolute()
            .top(u(46.))
            .left(u(110.))
            .w(u(210.))
            .bg(c(tok::SURFACE))
            .border_1()
            .border_color(c(tok::LINE))
            .rounded(u(10.))
            .shadow(floating_shadow_scaled(self.last_scale_out.effective_scale))
            .p(u(5.))
            .flex()
            .flex_col()
            .gap(u(2.))
            .occlude()
            // Top item: System Default (Auto)
            .child(
                div()
                    .id("lang-opt-auto")
                    .px(u(10.))
                    .py(u(6.))
                    .rounded(u(6.))
                    .cursor(CursorStyle::PointingHand)
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap(u(8.))
                    .when(is_auto, |d| {
                        d.bg(c(tok::PRIMARY_SOFT))
                            .text_color(c(tok::PRIMARY))
                            .font_weight(FontWeight::SEMIBOLD)
                    })
                    .when(!is_auto, |d| {
                        d.text_color(c(tok::INK)).hover(|s| s.bg(c(tok::FILL)))
                    })
                    .text_size(u(12.5))
                    .on_click(cx.listener(|this, _, window, cx| {
                        this.action_set_lang_pref(LangPref::Auto, window, cx);
                    }))
                    .child(self.t(
                        "跟隨系統 (Auto)",
                        "跟随系统 (Auto)",
                        "System Default (Auto)",
                        "시스템 언어 (Auto)",
                        "システム設定 (Auto)",
                    ))
                    .when(is_auto, |d| d.child("✓")),
            )
            // Subtle 1px divider
            .child(div().h(px(1.)).w_full().my(u(2.)).bg(c(tok::LINE)))
            // 5 explicit language options
            .children(Lang::ALL.iter().map(|&l| {
                let is_fixed = self.lang_pref == LangPref::Fixed(l);
                let is_auto_resolved = is_auto && self.lang == l;
                div()
                    .id(SharedString::from(format!("lang-opt-{l:?}")))
                    .px(u(10.))
                    .py(u(6.))
                    .rounded(u(6.))
                    .cursor(CursorStyle::PointingHand)
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap(u(8.))
                    .when(is_fixed, |d| {
                        d.bg(c(tok::PRIMARY_SOFT))
                            .text_color(c(tok::PRIMARY))
                            .font_weight(FontWeight::SEMIBOLD)
                    })
                    .when(!is_fixed, |d| {
                        d.text_color(c(tok::INK)).hover(|s| s.bg(c(tok::FILL)))
                    })
                    .text_size(u(12.5))
                    .on_click(cx.listener(move |this, _, window, cx| {
                        this.action_set_lang_pref(LangPref::Fixed(l), window, cx);
                    }))
                    .child(l.native_name())
                    .when(is_fixed, |d| d.child("✓"))
                    .when(is_auto_resolved, |d| {
                        d.child(
                            div()
                                .w(u(6.))
                                .h(u(6.))
                                .rounded(u(999.))
                                .bg(c(tok::PRIMARY)),
                        )
                    })
            }))
            .into_any_element()
    }

    /// Upward-opening UI zoom & window-adaptive scale popover anchored above the bottom status bar.
    pub(crate) fn render_zoom_popover(&self, cx: &mut Context<Self>) -> AnyElement {
        let out = self.last_scale_out;
        let s = out.effective_scale;
        let manual_pct = (self.ui_zoom * 100.0).round() as i32;
        let eff_pct = (s * 100.0).round() as i32;
        let is_default = (self.ui_zoom - 1.0).abs() < 0.005;
        let at_min = self.ui_zoom <= MIN_UI_ZOOM + 0.001;
        let at_max = self.ui_zoom >= MAX_UI_ZOOM - 0.001;
        let breakdown = zoom_breakdown(
            self.lang,
            manual_pct,
            out.auto_factor,
            eff_pct,
            out.window_capped,
        );

        div()
            .id("zoom-popover")
            .absolute()
            .bottom(u(58.))
            .right(u(14.))
            .w(u(276.))
            .bg(c(tok::SURFACE))
            .border_1()
            .border_color(c(tok::LINE))
            .rounded(u(10.))
            .shadow(floating_shadow_scaled(s))
            .overflow_hidden()
            .flex()
            .flex_col()
            .occlude()
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            // Header: title + Reset button
            .child(
                div()
                    .px(u(12.))
                    .py(u(9.))
                    .border_b_1()
                    .border_color(c(tok::LINE))
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap(u(8.))
                    .child(
                        div()
                            .text_size(u(13.))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(c(tok::INK))
                            .child(zoom_popover_title(self.lang)),
                    )
                    .child(
                        div()
                            .id("zoom-reset-btn")
                            .h(u(24.))
                            .px(u(8.))
                            .rounded(u(5.))
                            .border_1()
                            .text_size(u(11.))
                            .font_weight(FontWeight::MEDIUM)
                            .flex()
                            .items_center()
                            .when(is_default, |d| {
                                d.bg(c(tok::SURFACE_SUBTLE))
                                    .border_color(c(tok::LINE))
                                    .text_color(c(tok::SUBTLE))
                            })
                            .when(!is_default, |d| {
                                d.bg(c(tok::SURFACE))
                                    .border_color(c(tok::LINE_STRONG))
                                    .text_color(c(tok::INK))
                                    .cursor(CursorStyle::PointingHand)
                                    .hover(|st| {
                                        st.border_color(c(tok::PRIMARY))
                                            .text_color(c(tok::PRIMARY))
                                    })
                                    .on_click(cx.listener(|this, _, window, cx| {
                                        this.action_zoom_reset(window, cx);
                                    }))
                            })
                            .child(zoom_reset_label(self.lang)),
                    ),
            )
            // Body: stepper + shortcut hint + auto-scale switch + breakdown footer
            .child(
                div()
                    .p(u(12.))
                    .flex()
                    .flex_col()
                    .gap(u(10.))
                    // Zoom stepper row + shortcut hint
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap(u(5.))
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .gap(u(8.))
                                    .child(
                                        div()
                                            .id("zoom-step-out")
                                            .w(u(32.))
                                            .h(u(28.))
                                            .rounded(u(6.))
                                            .border_1()
                                            .text_size(u(14.))
                                            .font_weight(FontWeight::SEMIBOLD)
                                            .flex()
                                            .items_center()
                                            .justify_center()
                                            .when(at_min, |d| {
                                                d.bg(c(tok::SURFACE_SUBTLE))
                                                    .border_color(c(tok::LINE))
                                                    .text_color(c(tok::GHOST))
                                            })
                                            .when(!at_min, |d| {
                                                d.bg(c(tok::SURFACE))
                                                    .border_color(c(tok::LINE_STRONG))
                                                    .text_color(c(tok::INK))
                                                    .cursor(CursorStyle::PointingHand)
                                                    .hover(|st| {
                                                        st.border_color(c(tok::PRIMARY))
                                                            .text_color(c(tok::PRIMARY))
                                                    })
                                                    .on_click(cx.listener(|this, _, window, cx| {
                                                        this.action_zoom_out(window, cx);
                                                    }))
                                            })
                                            .child("−"),
                                    )
                                    .child(
                                        div()
                                            .flex_1()
                                            .h(u(28.))
                                            .rounded(u(6.))
                                            .bg(c(tok::SURFACE_SUBTLE))
                                            .border_1()
                                            .border_color(c(tok::LINE))
                                            .flex()
                                            .items_center()
                                            .justify_center()
                                            .font_family(FONT_MONO)
                                            .text_size(u(13.5))
                                            .font_weight(FontWeight::BOLD)
                                            .text_color(c(tok::INK))
                                            .child(format!("{manual_pct}%")),
                                    )
                                    .child(
                                        div()
                                            .id("zoom-step-in")
                                            .w(u(32.))
                                            .h(u(28.))
                                            .rounded(u(6.))
                                            .border_1()
                                            .text_size(u(14.))
                                            .font_weight(FontWeight::SEMIBOLD)
                                            .flex()
                                            .items_center()
                                            .justify_center()
                                            .when(at_max, |d| {
                                                d.bg(c(tok::SURFACE_SUBTLE))
                                                    .border_color(c(tok::LINE))
                                                    .text_color(c(tok::GHOST))
                                            })
                                            .when(!at_max, |d| {
                                                d.bg(c(tok::SURFACE))
                                                    .border_color(c(tok::LINE_STRONG))
                                                    .text_color(c(tok::INK))
                                                    .cursor(CursorStyle::PointingHand)
                                                    .hover(|st| {
                                                        st.border_color(c(tok::PRIMARY))
                                                            .text_color(c(tok::PRIMARY))
                                                    })
                                                    .on_click(cx.listener(|this, _, window, cx| {
                                                        this.action_zoom_in(window, cx);
                                                    }))
                                            })
                                            .child("+"),
                                    ),
                            )
                            .child(
                                div()
                                    .text_center()
                                    .font_family(FONT_MONO)
                                    .text_size(u(10.5))
                                    .text_color(c(tok::SUBTLE))
                                    .child("Ctrl − / + / 0"),
                            ),
                    )
                    // 1px hairline divider
                    .child(div().h(px(1.)).w_full().bg(c(tok::LINE)))
                    // Auto-scale toggle row
                    .child(
                        div()
                            .id("zoom-auto-toggle")
                            .px(u(8.))
                            .py(u(6.))
                            .rounded(u(7.))
                            .flex()
                            .items_center()
                            .justify_between()
                            .gap(u(8.))
                            .cursor(CursorStyle::PointingHand)
                            .hover(|st| st.bg(c(tok::FILL)))
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.action_toggle_auto_scale(window, cx);
                            }))
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .text_size(u(12.))
                                    .font_weight(FontWeight::MEDIUM)
                                    .text_color(c(tok::INK))
                                    .child(zoom_auto_label(self.lang)),
                            )
                            .child(
                                div()
                                    .flex_none()
                                    .w(u(34.))
                                    .h(u(18.))
                                    .rounded(u(999.))
                                    .p(u(2.))
                                    .flex()
                                    .items_center()
                                    .when(self.auto_scale, |d| {
                                        d.bg(c(tok::PRIMARY)).justify_end()
                                    })
                                    .when(!self.auto_scale, |d| {
                                        d.bg(c(tok::TRACK)).justify_start()
                                    })
                                    .child(
                                        div()
                                            .w(u(14.))
                                            .h(u(14.))
                                            .rounded(u(999.))
                                            .bg(c(tok::SURFACE)),
                                    ),
                            ),
                    )
                    // Live breakdown footer
                    .child(
                        div()
                            .px(u(9.))
                            .py(u(7.))
                            .rounded(u(7.))
                            .border_1()
                            .text_size(u(11.))
                            .line_height(u(15.5))
                            .when(out.window_capped, |d| {
                                d.bg(c(tok::BOOST_SOFT))
                                    .border_color(c(tok::BOOST))
                                    .text_color(c(tok::BOOST_INK))
                                    .font_weight(FontWeight::MEDIUM)
                            })
                            .when(!out.window_capped, |d| {
                                d.bg(c(tok::SURFACE_SUBTLE))
                                    .border_color(c(tok::LINE))
                                    .text_color(c(tok::MUTED))
                            })
                            .child(breakdown),
                    ),
            )
            .into_any_element()
    }

    fn render_deploy_modal(
        &self,
        pending_scope: MatchScope,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let path_str = self
            .fm27_info
            .as_ref()
            .map(|i| i.path.display().to_string())
            .unwrap_or_else(|| self.t("尚未偵測到 FM27 安裝路徑", "尚未检测到 FM27 安装路径", "FM27 install folder not detected yet", "FM27 설치 폴더를 찾지 못했습니다", "FM27 インストール先が未検出です").to_string());
        let src_tag = self.fm27_info.as_ref().map(|i| match i.source {
            Fm27DetectSource::Steam => "Steam",
            Fm27DetectSource::Epic => "Epic Games",
            Fm27DetectSource::Xbox => "Xbox / Game Pass",
            Fm27DetectSource::DriveScan => self.t("本機磁碟", "本地磁盘", "Local Drive", "로컬 드라이브", "ローカルドライブ"),
            Fm27DetectSource::Manual => self.t("手動指定", "手动指定", "Manual", "수동 지정", "手動指定"),
        });

        let env_note = self.fm27_info.as_ref().map(|i| self.deploy_environment(i));
        let conflicts: Vec<ConflictingPlugin> = self
            .fm27_info
            .as_ref()
            .map(|i| i.conflicting_plugins.clone())
            .unwrap_or_default();
        let plugins_dir = self
            .fm27_info
            .as_ref()
            .map(|i| i.path.join("BepInEx").join("plugins"));
        let (deploy_warnings, warning_rows) = self.deploy_warnings();
        let deploy_notices = self.config.validate_lang(self.lang).notices;
        let watched_only = pending_scope == MatchScope::WatchedOnly;
        let next_scope = match pending_scope {
            MatchScope::All => MatchScope::WatchedOnly,
            MatchScope::WatchedOnly => MatchScope::All,
        };
        let unbundled_missing_dll = !has_bundled_plugin()
            && !self
                .fm27_info
                .as_ref()
                .map(|i| i.has_mod_installed)
                .unwrap_or(false);

        div()
            .absolute()
            .inset_0()
            .flex()
            .items_center()
            .justify_center()
            .child(
                div()
                    .id("deploy-modal")
                    .w(u(500.))
                    .max_h(u(680.))
                    .bg(c(tok::SURFACE))
                    .border_1()
                    .border_color(c(tok::LINE))
                    .rounded(u(12.))
                    .shadow(floating_shadow_scaled(self.last_scale_out.effective_scale))
                    .p(u(18.))
                    .flex()
                    .flex_col()
                    .gap(u(12.))
                    .occlude()
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .justify_between()
                            .child(
                                div()
                                    .text_size(u(16.))
                                    .font_weight(FontWeight::BOLD)
                                    .text_color(c(tok::INK))
                                    .child(deploy_text::text(DeployText::Title, self.lang)),
                            )
                            .child(self.render_close_x("dep-close", cx)),
                    )
                    .child(
                        div()
                            .id("dep-body")
                            .flex_1()
                            .min_h_0()
                            .overflow_y_scroll()
                            .flex()
                            .flex_col()
                            .gap(u(12.))
                            .child(
                                div()
                                    .flex_none()
                                    .p(u(10.))
                                    .rounded(u(8.))
                                    .bg(c(tok::SURFACE_SUBTLE))
                                    .border_1()
                                    .border_color(c(tok::LINE))
                                    .flex()
                                    .flex_col()
                                    .gap(u(4.))
                                    .child(
                                        div()
                                            .flex()
                                            .items_center()
                                            .justify_between()
                                            .child(
                                                div()
                                                    .text_size(u(11.5))
                                                    .font_weight(FontWeight::SEMIBOLD)
                                                    .text_color(c(tok::MUTED))
                                                    .child(self.t("目標遊戲資料夾", "目标游戏文件夹", "Target FM27 Folder", "대상 FM27 폴더", "対象 FM27 フォルダ")),
                                            )
                                            .when_some(src_tag, |d, tag| {
                                                d.child(
                                                    div()
                                                        .px(u(6.))
                                                        .py(u(1.))
                                                        .rounded(u(999.))
                                                        .bg(c(tok::PRIMARY_SOFT))
                                                        .text_size(u(10.5))
                                                        .font_weight(FontWeight::SEMIBOLD)
                                                        .text_color(c(tok::PRIMARY))
                                                        .child(tag),
                                                )
                                            }),
                                    )
                                    .child(
                                        div()
                                            .font_family(FONT_MONO)
                                            .text_size(u(11.5))
                                            .text_color(c(tok::INK))
                                            .child(path_str),
                                    )
                                    .when_some(env_note, |d, note| {
                                        d.child(
                                            div()
                                                .text_size(u(11.))
                                                .text_color(c(tok::MUTED))
                                                .child(note),
                                        )
                                    }),
                            )
                            .child(
                                div()
                                    .id("dep-scope-toggle")
                                    .flex_none()
                                    .p(u(10.))
                                    .rounded(u(8.))
                                    .bg(c(if watched_only {
                                        tok::PRIMARY_SOFT
                                    } else {
                                        tok::SURFACE_SUBTLE
                                    }))
                                    .border_1()
                                    .border_color(c(if watched_only {
                                        tok::PRIMARY
                                    } else {
                                        tok::LINE
                                    }))
                                    .cursor(CursorStyle::PointingHand)
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        this.modal = Some(OpenModal::DeployConfirm(next_scope));
                                        cx.notify();
                                    }))
                                    .flex()
                                    .flex_col()
                                    .gap(u(4.))
                                    .child(
                                        div()
                                            .flex()
                                            .items_center()
                                            .justify_between()
                                            .gap(u(8.))
                                            .child(
                                                div()
                                                    .flex()
                                                    .items_center()
                                                    .gap(u(6.))
                                                    .child(
                                                        div()
                                                            .text_size(u(12.))
                                                            .font_weight(FontWeight::SEMIBOLD)
                                                            .text_color(c(tok::INK))
                                                            .child(deploy_text::fill(DeployText::ScopeTitle, self.lang, &[])),
                                                    )
                                                    .child(
                                                        div()
                                                            .px(u(6.))
                                                            .py(u(1.))
                                                            .rounded(u(999.))
                                                            .bg(c(if watched_only {
                                                                tok::SURFACE
                                                            } else {
                                                                tok::FILL
                                                            }))
                                                            .text_size(u(10.5))
                                                            .font_weight(FontWeight::SEMIBOLD)
                                                            .text_color(c(if watched_only {
                                                                tok::PRIMARY
                                                            } else {
                                                                tok::MUTED
                                                            }))
                                                            .child(match_scope_pill_label(
                                                                pending_scope,
                                                                self.lang,
                                                            )),
                                                    ),
                                            )
                                            .child(
                                                div()
                                                    .flex_none()
                                                    .w(u(34.))
                                                    .h(u(18.))
                                                    .rounded(u(999.))
                                                    .p(u(2.))
                                                    .flex()
                                                    .items_center()
                                                    .when(watched_only, |d| {
                                                        d.bg(c(tok::PRIMARY)).justify_end()
                                                    })
                                                    .when(!watched_only, |d| {
                                                        d.bg(c(tok::TRACK)).justify_start()
                                                    })
                                                    .child(
                                                        div()
                                                            .w(u(14.))
                                                            .h(u(14.))
                                                            .rounded(u(999.))
                                                            .bg(c(tok::SURFACE)),
                                                    ),
                                            ),
                                    )
                                    .child(scope_notes(pending_scope, self.lang)),
                            )
                            .children(self.render_deploy_always())
                            .when(unbundled_missing_dll, |d| {
                                d.child(
                                    div()
                                        .flex_none()
                                        .px(u(10.))
                                        .py(u(7.))
                                        .rounded(u(7.))
                                        .bg(c(tok::CODE_BG))
                                        .border_1()
                                        .border_color(c(tok::LINE))
                                        .text_size(u(11.))
                                        .line_height(u(16.))
                                        .text_color(c(tok::MUTED))
                                        .child(self.t(
                                            "提示：目前為純原始碼開發建置（未內嵌引擎外掛 DLL），本次套用僅寫入 levers.cfg；發布版請以 scripts/build-release.ps1（--features bundle-plugin）建置。",
                                            "提示：当前为纯源码开发构建（未内嵌引擎插件 DLL），本次应用仅写入 levers.cfg；发布版请以 scripts/build-release.ps1（--features bundle-plugin）构建。",
                                            "Note: source-only dev build (Match Plugin DLLs not embedded) — Apply to FM27 writes levers.cfg only. Build with scripts/build-release.ps1 (--features bundle-plugin) for a full standalone build.",
                                            "참고: 소스 개발 빌드(매치 플러그인 DLL 미포함)이므로 levers.cfg만 적용됩니다. 전체 버전은 scripts/build-release.ps1(--features bundle-plugin)로 빌드하세요.",
                                            "注記：ソース開発ビルド（試合プラグイン DLL 未同梱）のため levers.cfg のみ配置します。完全版は scripts/build-release.ps1（--features bundle-plugin）でビルドしてください。",
                                        )),
                                )
                            })
                            .children(self.render_deploy_files(cx))
                            .when(!deploy_warnings.is_empty(), |d| {
                                d.child(self.render_validation_warnings_box(&deploy_warnings, warning_rows))
                            })
                            .when(!deploy_notices.is_empty(), |d| {
                                d.child(self.render_validation_notices_box(&deploy_notices, 3))
                            })
                            .when(!conflicts.is_empty(), |d| {
                                d.child(self.render_conflict_warning_card(
                                    &conflicts,
                                    plugins_dir.clone(),
                                    cx,
                                ))
                            })
                            .when(conflicts.is_empty(), |d| {
                                d.child(
                                    div()
                                        .flex_none()
                                        .px(u(10.))
                                        .py(u(7.))
                                        .rounded(u(7.))
                                        .bg(c(tok::SURFACE_SUBTLE))
                                        .border_1()
                                        .border_color(c(tok::LINE))
                                        .text_size(u(11.))
                                        .line_height(u(16.))
                                        .text_color(c(tok::MUTED))
                                        .child(self.t(
                                            "提醒：若先前曾安裝過其他修改比賽引擎的模組，請先從 BepInEx/plugins/ 移除，以免發生衝突或重複套用。",
                                            "提示：如果之前安装过其他修改比赛引擎的 Mod，请先从 BepInEx/plugins/ 删除，以免发生冲突或重复生效。",
                                            "Note: If you previously installed any other match-engine-modifying mod, remove it from BepInEx/plugins/ first to avoid conflicts.",
                                            "안내: 이전에 다른 경기 엔진 수정 모드를 설치한 적이 있다면 충돌을 피하기 위해 BepInEx/plugins/에서 먼저 제거하세요.",
                                            "注意：他の試合エンジン改変 Mod を導入している場合は、競合を防ぐため先に BepInEx/plugins/ から削除してください。",
                                        )),
                                )
                            })
                    )
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .justify_between()
                            .gap(u(8.))
                            .child(
                                div()
                                    .id("dep-browse")
                                    .h(u(34.))
                                    .px(u(12.))
                                    .rounded(u(7.))
                                    .border_1()
                                    .border_color(c(tok::LINE_STRONG))
                                    .bg(c(tok::SURFACE))
                                    .hover(|s| s.border_color(c(tok::PRIMARY)).text_color(c(tok::PRIMARY)))
                                    .text_size(u(12.))
                                    .flex()
                                    .items_center()
                                    .cursor(CursorStyle::PointingHand)
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.action_browse_fm27_folder(cx);
                                    }))
                                    .child(self.t("變更資料夾…", "更改文件夹…", "Change Folder…", "폴더 변경…", "フォルダ変更…")),
                            )
                            .child(
                                div()
                                    .flex()
                                    .gap(u(8.))
                                    .child(
                                        div()
                                            .id("dep-cancel")
                                            .h(u(34.))
                                            .px(u(14.))
                                            .rounded(u(7.))
                                            .border_1()
                                            .border_color(c(tok::LINE_STRONG))
                                            .text_size(u(12.))
                                            .flex()
                                            .items_center()
                                            .cursor(CursorStyle::PointingHand)
                                            .on_click(cx.listener(|this, _, _, cx| {
                                                this.modal = None;
                                                cx.notify();
                                            }))
                                            .child(self.t("取消", "取消", "Cancel", "취소", "キャンセル")),
                                    )
                                    .child(
                                        div()
                                            .id("dep-confirm")
                                            .h(u(34.))
                                            .px(u(16.))
                                            .rounded(u(7.))
                                            .bg(c(tok::PRIMARY))
                                            .hover(|s| s.bg(c(tok::PRIMARY_HOVER)))
                                            .text_color(c(tok::PRIMARY_INK))
                                            .text_size(u(12.5))
                                            .font_weight(FontWeight::SEMIBOLD)
                                            .flex()
                                            .items_center()
                                            .cursor(CursorStyle::PointingHand)
                                            .on_click(cx.listener(move |this, _, _, cx| {
                                                this.action_execute_deploy(pending_scope, cx);
                                            }))
                                            .child(crate::i18n::apply_now_label(self.lang)),
                                    ),
                            ),
                    ),
            )
            .into_any_element()
    }

    fn render_add_mix_modal(&self, cx: &mut Context<Self>) -> AnyElement {
        let q = self
            .active_input_text(EditTarget::AddMixSearch, &self.add_mix_query)
            .trim()
            .to_lowercase();
        let existing: Vec<i32> = self
            .config
            .channel(self.selected_id)
            .mixes
            .iter()
            .map(|m| m.src)
            .collect();
        let candidates: Vec<i32> = (15..=68)
            .filter(|&id| id != self.selected_id && !existing.contains(&id) && attr_matches_query(id, &q))
            .collect();

        div()
            .absolute()
            .inset_0()
            .flex()
            .items_center()
            .justify_center()
            .child(
                div()
                    .id("add-mix-modal")
                    .w(u(360.))
                    .max_h(u(460.))
                    .bg(c(tok::SURFACE))
                    .border_1()
                    .border_color(c(tok::LINE))
                    .rounded(u(12.))
                    .shadow(floating_shadow_scaled(self.last_scale_out.effective_scale))
                    .p(u(14.))
                    .flex()
                    .flex_col()
                    .gap(u(8.))
                    .occlude()
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .justify_between()
                            .child(
                                div()
                                    .text_size(u(14.))
                                    .font_weight(FontWeight::BOLD)
                                    .text_color(c(tok::INK))
                                    .child(format!(
                                        "{} · {}",
                                        self.t("新增關聯來源", "新增关联来源", "Add Linked Source", "연계 속성 추가", "連動元を追加"),
                                        attr_name(self.selected_id, self.lang)
                                    )),
                            )
                            .child(self.render_close_x("mix-close", cx)),
                    )
                    .child(self.render_text_field(
                        "add-mix-q",
                        EditTarget::AddMixSearch,
                        &self.add_mix_query,
                        self.t("搜尋屬性名稱或編號…", "搜索属性名称或编号…", "Search attribute…", "능력치 검색…", "能力名を検索…"),
                        30.0,
                        cx,
                    ))
                    .child(
                        div()
                            .id("add-mix-list")
                            .flex_1()
                            .min_h_0()
                            .max_h(u(320.))
                            .overflow_y_scroll()
                            .track_scroll(&self.modal_scroll)
                            .flex()
                            .flex_col()
                            .gap(u(2.))
                            .children(candidates.into_iter().map(|aid| {
                                div()
                                    .id(SharedString::from(format!("add-mix-opt-{aid}")))
                                    .flex_none()
                                    .px(u(8.))
                                    .py(u(6.))
                                    .rounded(u(6.))
                                    .cursor(CursorStyle::PointingHand)
                                    .hover(|s| s.bg(c(tok::PRIMARY_SOFT)).text_color(c(tok::PRIMARY)))
                                    .flex()
                                    .justify_between()
                                    .text_size(u(12.5))
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        this.action_add_mix_source(aid, cx);
                                    }))
                                    .child(attr_name(aid, self.lang))
                                    .child(
                                        div()
                                            .font_family(FONT_MONO)
                                            .text_size(u(11.))
                                            .text_color(c(tok::SUBTLE))
                                            .child(format!("#{aid}")),
                                    )
                            })),
                    ),
            )
            .into_any_element()
    }

    fn render_close_x(&self, id: &'static str, cx: &mut Context<Self>) -> AnyElement {
        div()
            .id(id)
            .w(u(26.))
            .h(u(26.))
            .rounded(u(6.))
            .border_1()
            .border_color(c(tok::LINE_STRONG))
            .bg(c(tok::SURFACE))
            .hover(|s| s.border_color(c(tok::PRIMARY)).text_color(c(tok::PRIMARY)))
            .text_size(u(12.))
            .text_color(c(tok::MUTED))
            .flex()
            .items_center()
            .justify_center()
            .cursor(CursorStyle::PointingHand)
            .on_click(cx.listener(|this, _, _, cx| {
                this.commit_active_edit_buffer();
                this.modal = None;
                this.armed_delete_id = None;
                cx.notify();
            }))
            .child("✕")
            .into_any_element()
    }

    pub(crate) fn render_tab_btn(
        &self,
        id: impl Into<SharedString>,
        label: String,
        active: bool,
        handler: impl Fn(&gpui::ClickEvent, &mut gpui::Window, &mut gpui::App) + 'static,
    ) -> AnyElement {
        div()
            .id(id.into())
            .flex_1()
            .h(u(28.))
            .rounded(u(6.))
            .border_1()
            .when(active, |d| {
                d.bg(c(tok::PRIMARY))
                    .border_color(c(tok::PRIMARY))
                    .text_color(c(tok::PRIMARY_INK))
                    .font_weight(FontWeight::SEMIBOLD)
            })
            .when(!active, |d| {
                d.bg(c(tok::SURFACE))
                    .border_color(c(tok::LINE))
                    .text_color(c(tok::MUTED))
                    .hover(|s| s.border_color(c(tok::PRIMARY)).text_color(c(tok::INK)))
            })
            .text_size(u(12.))
            .flex()
            .items_center()
            .justify_center()
            .cursor(CursorStyle::PointingHand)
            .on_click(handler)
            .child(label)
            .into_any_element()
    }

    pub(crate) fn render_text_field(
        &self,
        id: &'static str,
        target: EditTarget,
        stored: &str,
        placeholder: &'static str,
        height_px: f32,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let is_active = self.editing.as_ref().map(|e| e.target == target).unwrap_or(false);
        let display = self.active_input_text(target, stored);
        let empty = display.is_empty();
        let ime = is_active.then(|| self.render_ime_layer(cx));
        div()
            .id(id)
            .relative()
            .flex_1()
            .min_w_0()
            .h(u(height_px))
            .px(u(8.))
            .rounded(u(7.))
            .bg(c(tok::SURFACE))
            .border_1()
            .border_color(c(if is_active { tok::PRIMARY } else { tok::LINE_STRONG }))
            .flex()
            .items_center()
            .overflow_hidden()
            .cursor(CursorStyle::IBeam)
            .on_click(cx.listener(move |this, _, window, cx| {
                this.begin_edit(target, window, cx);
            }))
            .text_size(u(12.))
            .text_color(c(if empty { tok::SUBTLE } else { tok::INK }))
            .child(if empty {
                if is_active {
                    format!("| {placeholder}")
                } else {
                    placeholder.to_string()
                }
            } else if is_active {
                format!("{display}|")
            } else {
                display
            })
            .children(ime)
            .into_any_element()
    }

    fn render_multiline_field(
        &self,
        id: &'static str,
        target: EditTarget,
        display: &str,
        placeholder: &'static str,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let is_active = self.editing.as_ref().map(|e| e.target == target).unwrap_or(false);
        let empty = display.is_empty();
        let ime = is_active.then(|| self.render_ime_layer(cx));
        let preview_lines: Vec<String> = if empty {
            placeholder.lines().map(str::to_string).collect()
        } else {
            let mut ls: Vec<String> = display.lines().take(6).map(str::to_string).collect();
            if is_active {
                if let Some(last) = ls.last_mut() {
                    last.push('|');
                }
            }
            ls
        };
        div()
            .id(id)
            .relative()
            .w_full()
            .h(u(92.))
            .p(u(8.))
            .rounded(u(7.))
            .bg(c(tok::CODE_BG))
            .border_1()
            .border_color(c(if is_active { tok::PRIMARY } else { tok::LINE_STRONG }))
            .overflow_hidden()
            .cursor(CursorStyle::IBeam)
            .font_family(FONT_MONO)
            .text_size(u(11.))
            .line_height(u(15.5))
            .text_color(c(if empty { tok::SUBTLE } else { tok::INK }))
            .flex()
            .flex_col()
            .on_click(cx.listener(move |this, _, window, cx| {
                this.begin_edit(target, window, cx);
            }))
            .children(preview_lines)
            .children(ime)
            .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::BuiltinPreset;

    #[test]
    fn option_c_aligned_chip_hides_on_vanilla_off_star_only_and_warnings() {
        // 1. Mod Off (VanillaOff): 0 active attribute channels -> never show aligned chip
        let vanilla_off = LeverConfig::from_preset(BuiltinPreset::VanillaOff);
        assert_eq!(vanilla_off.active_channel_count(), 0);
        let off_preview = vanilla_off.preview_option_c_optimization();
        assert!(off_preview.is_empty());
        assert!(!should_show_option_c_aligned_chip(
            &vanilla_off,
            off_preview,
            !vanilla_off.validate_lang(Lang::En).warnings.is_empty(),
        ));

        // 2. 0-channel star-only config -> never show aligned chip
        let star_only = LeverConfig::parse_strict("star_flair_mode vanilla_cap\n").unwrap();
        assert_eq!(star_only.active_channel_count(), 0);
        let star_preview = star_only.preview_option_c_optimization();
        assert!(star_preview.is_empty());
        assert!(!should_show_option_c_aligned_chip(
            &star_only,
            star_preview,
            !star_only.validate_lang(Lang::En).warnings.is_empty(),
        ));

        // 3. Zero-mix warning config (0.000 sum) even after Option C pass -> active warning hides chip
        let mut zero_mix = LeverConfig::parse_strict("mix 41 41 0.0\n").unwrap();
        let _ = zero_mix.apply_option_c_recommended();
        assert!(zero_mix.active_channel_count() > 0);
        let zm_preview = zero_mix.preview_option_c_optimization();
        assert!(zm_preview.is_empty());
        let zm_warnings = zero_mix.validate_lang(Lang::En).warnings;
        assert!(!zm_warnings.is_empty(), "zero-mix 0.000 must emit validation warning");
        assert!(!should_show_option_c_aligned_chip(&zero_mix, zm_preview, true));

        // 4. Unoptimized active config (Balanced before Option C) -> banner shows, aligned chip hides
        let balanced = LeverConfig::balanced();
        let bal_preview = balanced.preview_option_c_optimization();
        assert!(!bal_preview.is_empty());
        assert!(!should_show_option_c_aligned_chip(&balanced, bal_preview, false));

        // 5. Aligned active config (Balanced after apply_option_c_recommended) -> aligned chip shows
        let mut aligned = LeverConfig::balanced();
        let _ = aligned.apply_option_c_recommended();
        assert!(aligned.active_channel_count() > 0);
        let aligned_preview = aligned.preview_option_c_optimization();
        assert!(aligned_preview.is_empty());
        assert!(aligned.validate_lang(Lang::En).warnings.is_empty());
        assert!(should_show_option_c_aligned_chip(&aligned, aligned_preview, false));
        // Even an aligned config hides the green chip if validation warnings are present
        assert!(!should_show_option_c_aligned_chip(&aligned, aligned_preview, true));
    }
}
