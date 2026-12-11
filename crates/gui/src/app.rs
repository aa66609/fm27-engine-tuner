use crate::curve_canvas::{EngineCurveData, render_engine_curve};
use crate::engine::{
    AttrFilter, GlossaryTab, attr_category_filter_matches, axis_max, curve_compact, engine_attr,
    engine_effective_raw, eval_engine, gap_slider_range, glossary_short_label, heat_log_max,
    is_speed_attr, trace_attr,
};
use crate::i18n::{
    Lang, attr_name, category_name, match_scope_pill_label, match_scope_short_badge,
    match_scope_toast, pick, preset_desc, preset_label, zoom_auto_toast, zoom_pill_tooltip,
    zoom_toast,
};
use crate::model::{
    BuiltinPreset, KNOWN_ATTRS, LeverConfig, MatchScope, MixEntry, RemapRule, attr_category,
    attr_matches_query, is_foot_attr, pivot_fm_for, pivot_raw_for, round3,
};
use crate::packager::{
    Fm27DetectSource, Fm27InstallInfo, ModSourceStatus, deploy_to_fm27_folder,
    discover_fm27_install, export_levers_to_path, inspect_fm27_dir, is_valid_fm27_dir,
    normalize_fm27_dir, package_mod_zip, target_dir_has_incompatible_hook,
};
use crate::profiles::{
    ImportError, MAX_PROFILE_NAME_CHARS, MAX_PROFILE_NOTE_CHARS, ParsedImport, SavedProfile,
    default_profiles_path, import_from_file_lang, load_profiles_detailed,
    parse_import_text_lang, sanitize_filename, save_profiles_to_path, serialize_share_json,
    truncate_chars, upsert_profile_lang,
};
use crate::settings::{
    AppSettings, LangPref, default_settings_path, save_settings_to_path, window_title_for_lang,
};
use crate::tokens::{FONT_MONO, c, ca, floating_shadow_scaled, fmt_minus_int, spx, tok, u};
use crate::ui_scale::{
    ScaleOutput, clamp_ui_zoom, compute_scale, step_zoom_down, step_zoom_up,
};
use gpui::{
    AnyElement, AnyView, Bounds, Context, CursorStyle, DispatchPhase, EntityInputHandler,
    FocusHandle, Focusable, FontWeight, IntoElement, KeyDownEvent, MouseButton, MouseDownEvent,
    MouseMoveEvent, MouseUpEvent, Pixels, Point, Render, ScrollDelta, ScrollHandle,
    ScrollWheelEvent, SharedString, UTF16Selection, Window, canvas, div, point, prelude::*, px,
};
use std::cell::Cell;
use std::fs;
use std::ops::Range;
use std::path::PathBuf;
use std::rc::Rc;
use std::time::Duration;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CompareMode {
    Feel,
    Engine,
    Curve,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ProfileTab {
    Saved,
    Import,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ActiveDrag {
    ProbeSlider,
    GapSlider,
    HelpShareSlider,
    MixWeight(usize),
    DossierScroll,
    RailScroll,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EditTarget {
    SearchAttr,
    ProfileName,
    ProfileNote,
    ImportPaste,
    ImportSaveName,
    AddMixSearch,
}

#[derive(Debug, Clone)]
pub struct EditState {
    pub target: EditTarget,
    pub buffer: String,
    pub marked_utf8: Option<Range<usize>>,
    pub selected_in_marked_utf16: Option<Range<usize>>,
}

#[derive(Debug, Clone)]
pub(crate) struct UndoSnapshot {
    pub config: LeverConfig,
    pub baseline_config: LeverConfig,
    pub active_preset: Option<BuiltinPreset>,
    pub baseline_preset: Option<BuiltinPreset>,
    pub active_profile_id: Option<String>,
    pub active_profile_name: Option<String>,
}

fn utf16_offset_to_utf8(s: &str, utf16_offset: usize) -> usize {
    let mut u16_acc = 0usize;
    for (byte_idx, ch) in s.char_indices() {
        if u16_acc >= utf16_offset {
            return byte_idx;
        }
        u16_acc += ch.len_utf16();
    }
    s.len()
}

fn utf8_offset_to_utf16(s: &str, utf8_offset: usize) -> usize {
    let clamped = utf8_offset.min(s.len());
    let mut end = clamped;
    while end > 0 && !s.is_char_boundary(end) {
        end -= 1;
    }
    s[..end].encode_utf16().count()
}

impl EditState {
    pub fn new(target: EditTarget, buffer: String) -> Self {
        Self {
            target,
            buffer,
            marked_utf8: None,
            selected_in_marked_utf16: None,
        }
    }

    pub fn marked_range_utf16(&self) -> Option<Range<usize>> {
        let r = self.marked_utf8.as_ref()?;
        let start = utf8_offset_to_utf16(&self.buffer, r.start);
        let end = utf8_offset_to_utf16(&self.buffer, r.end);
        Some(start..end)
    }

    pub fn selected_range_utf16(&self) -> Range<usize> {
        let total = self.buffer.encode_utf16().count();
        if let Some(ref sel) = self.selected_in_marked_utf16 {
            let s = sel.start.min(total);
            let e = sel.end.min(total).max(s);
            return s..e;
        }
        total..total
    }

    pub fn unmark(&mut self) {
        self.marked_utf8 = None;
        self.selected_in_marked_utf16 = None;
    }

    pub fn backspace(&mut self) {
        self.marked_utf8 = None;
        self.selected_in_marked_utf16 = None;
        self.buffer.pop();
    }

    pub fn replace_range(
        &mut self,
        range_utf16: Option<Range<usize>>,
        new_text: &str,
        mark: bool,
        new_selected_utf16: Option<Range<usize>>,
    ) {
        let (start, end) = if let Some(r16) = range_utf16 {
            let s = utf16_offset_to_utf8(&self.buffer, r16.start);
            let e = utf16_offset_to_utf8(&self.buffer, r16.end).max(s);
            (s, e)
        } else if let Some(ref m) = self.marked_utf8 {
            let mut s = m.start.min(self.buffer.len());
            while s > 0 && !self.buffer.is_char_boundary(s) {
                s -= 1;
            }
            let mut e = m.end.min(self.buffer.len()).max(s);
            while e > s && !self.buffer.is_char_boundary(e) {
                e -= 1;
            }
            (s, e)
        } else {
            (self.buffer.len(), self.buffer.len())
        };

        let max_len = match self.target {
            EditTarget::ProfileName | EditTarget::ImportSaveName => Some(MAX_PROFILE_NAME_CHARS),
            EditTarget::ProfileNote => Some(MAX_PROFILE_NOTE_CHARS),
            _ => None,
        };
        let keep_chars = self.buffer[..start].chars().count() + self.buffer[end..].chars().count();
        let avail = max_len.map(|limit| limit.saturating_sub(keep_chars));

        let mut inserted = String::new();
        let mut inserted_chars = 0usize;
        for ch in new_text.chars() {
            if ch == '\r' {
                continue;
            }
            if ch == '\n' && self.target != EditTarget::ImportPaste {
                continue;
            }
            if ch.is_control() && ch != '\n' && ch != '\t' {
                continue;
            }
            if let Some(lim) = avail {
                if inserted_chars >= lim {
                    break;
                }
            }
            inserted.push(ch);
            inserted_chars += 1;
        }

        self.buffer.replace_range(start..end, &inserted);
        if mark && !inserted.is_empty() {
            self.marked_utf8 = Some(start..start + inserted.len());
            let marked_start_u16 = utf8_offset_to_utf16(&self.buffer, start);
            let inserted_u16 = inserted.encode_utf16().count();
            self.selected_in_marked_utf16 = new_selected_utf16.map(|r| {
                let rs = marked_start_u16 + r.start.min(inserted_u16);
                let re = marked_start_u16 + r.end.min(inserted_u16).max(r.start.min(inserted_u16));
                rs..re
            });
        } else {
            self.marked_utf8 = None;
            self.selected_in_marked_utf16 = None;
        }
    }
}

fn resolve_config_identity(
    cfg: &LeverConfig,
    profiles: &[SavedProfile],
) -> (Option<BuiltinPreset>, Option<String>, Option<String>) {
    let presets = [
        BuiltinPreset::Balanced,
        BuiltinPreset::Gentle50,
        BuiltinPreset::VanillaPace,
        BuiltinPreset::VanillaOff,
    ];
    for preset in presets {
        if cfg.has_same_config(&LeverConfig::from_preset(preset)) {
            return (Some(preset), None, None);
        }
    }
    for p in profiles {
        if cfg.has_same_config(&LeverConfig::parse(&p.cfg_text)) {
            return (None, Some(p.id.clone()), Some(p.name.clone()));
        }
    }
    for preset in presets {
        if cfg.has_same_rules(&LeverConfig::from_preset(preset)) {
            return (Some(preset), None, None);
        }
    }
    (None, None, None)
}

fn resolve_undo_profile_baseline(
    mut snap: UndoSnapshot,
    live_profiles: &[SavedProfile],
    balanced: &LeverConfig,
) -> UndoSnapshot {
    if let Some(ref pid) = snap.active_profile_id {
        if let Some(live) = live_profiles.iter().find(|p| p.id == *pid) {
            snap.baseline_config = LeverConfig::parse(&live.cfg_text);
            snap.active_profile_name = Some(live.name.clone());
            snap.active_preset = None;
            snap.baseline_preset = None;
        } else {
            snap.active_profile_id = None;
            snap.active_profile_name = None;
            snap.active_preset = None;
            snap.baseline_preset = Some(BuiltinPreset::Balanced);
            snap.baseline_config = balanced.clone();
        }
    }
    snap
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OpenModal {
    Profiles,
    Glossary,
    Summary,
    LanguagePicker,
    DeployConfirm(MatchScope),
    AddMixSource,
    ZoomPopover,
}

struct ZoomPillTooltip {
    text: &'static str,
    font: &'static str,
    scale: f32,
}

impl Render for ZoomPillTooltip {
    fn render(&mut self, _window: &mut Window, _cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .px(u(8.))
            .py(u(5.))
            .rounded(u(6.))
            .bg(c(tok::TOAST_BG))
            .text_color(c(tok::TOAST_INK))
            .font_family(self.font)
            .text_size(u(11.5))
            .shadow(floating_shadow_scaled(self.scale))
            .child(self.text)
    }
}

#[allow(dead_code)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ToastKind {
    Success,
    Warning,
    Error,
}

#[derive(Debug, Clone)]
pub struct ToastState {
    pub kind: ToastKind,
    pub message: String,
    pub reveal_path: Option<PathBuf>,
}

pub struct TunerApp {
    pub(crate) focus_handle: FocusHandle,
    pub(crate) lang_pref: LangPref,
    pub(crate) lang: Lang,
    pub(crate) settings_path: PathBuf,
    pub(crate) mod_status: ModSourceStatus,
    pub(crate) config: LeverConfig,
    pub(crate) saved_config: LeverConfig,
    pub(crate) baseline_config: LeverConfig,
    pub(crate) balanced_baseline: LeverConfig,
    pub(crate) active_preset: Option<BuiltinPreset>,
    pub(crate) baseline_preset: Option<BuiltinPreset>,

    // Saved personal profiles & importer
    pub(crate) profiles_path: PathBuf,
    pub(crate) profiles: Vec<SavedProfile>,
    pub(crate) profiles_unbacked_error: bool,
    pub(crate) active_profile_id: Option<String>,
    pub(crate) active_profile_name: Option<String>,
    pub(crate) profile_tab: ProfileTab,
    pub(crate) profile_name_input: String,
    pub(crate) profile_note_input: String,
    pub(crate) armed_delete_id: Option<String>,
    pub(crate) import_paste_open: bool,
    pub(crate) import_paste_input: String,
    pub(crate) import_save_name: String,
    pub(crate) import_preview: Option<ParsedImport>,
    pub(crate) import_error: Option<ImportError>,

    // History
    pub(crate) undo_stack: Vec<UndoSnapshot>,
    pub(crate) redo_stack: Vec<UndoSnapshot>,
    pub(crate) has_deployed_or_exported: bool,

    // Selection & view states
    pub(crate) selected_id: i32,
    pub(crate) filter: AttrFilter,
    pub(crate) search_query: String,
    pub(crate) probe_fm: i32,
    pub(crate) compare_mode: CompareMode,
    pub(crate) glossary_tab: GlossaryTab,
    pub(crate) add_mix_query: String,
    pub(crate) fm27_info: Option<Fm27InstallInfo>,

    // Scroll handles
    pub(crate) rail_scroll: ScrollHandle,
    pub(crate) dossier_scroll: ScrollHandle,
    pub(crate) mix_scroll: ScrollHandle,
    pub(crate) modal_scroll: ScrollHandle,

    // Interactive state
    pub(crate) active_drag: Option<ActiveDrag>,
    pub(crate) drag_snapshot_pushed: bool,
    pub(crate) editing: Option<EditState>,
    pub(crate) modal: Option<OpenModal>,
    pub(crate) hover_tip: Option<&'static str>,
    pub(crate) cursor_pos: (f32, f32),
    pub(crate) window_size: (f32, f32),
    pub(crate) toast: Option<ToastState>,

    // UI zoom & window-adaptive scaling
    pub(crate) ui_zoom: f32,
    pub(crate) auto_scale: bool,
    pub(crate) last_rem_px: Option<f32>,
    pub(crate) last_scale_out: ScaleOutput,
    pub(crate) force_scale_immediate: bool,
    pub(crate) settings_save_gen: u64,
    scroll_zoom_accum: f32,

    // Slider & active text-input bounds
    pub(crate) probe_slider_bounds: Rc<Cell<Option<Bounds<Pixels>>>>,
    pub(crate) gap_slider_bounds: Rc<Cell<Option<Bounds<Pixels>>>>,
    pub(crate) help_slider_bounds: Rc<Cell<Option<Bounds<Pixels>>>>,
    pub(crate) mix_slider_bounds: Vec<Rc<Cell<Option<Bounds<Pixels>>>>>,
    pub(crate) active_edit_bounds: Rc<Cell<Option<Bounds<Pixels>>>>,
}

impl Focusable for TunerApp {
    fn focus_handle(&self, _cx: &gpui::App) -> FocusHandle {
        self.focus_handle.clone()
    }
}

impl TunerApp {
    pub fn new(
        settings: AppSettings,
        startup_lang: Lang,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let focus_handle = cx.focus_handle();
        window.focus(&focus_handle);

        let balanced_baseline = LeverConfig::balanced();
        let fm27_info = discover_fm27_install();
        let profiles_path = default_profiles_path();
        let prof_load = load_profiles_detailed(&profiles_path, startup_lang);
        let profiles = prof_load.profiles;
        let profiles_unbacked_error = prof_load.unbacked_read_error;
        let settings_path = default_settings_path();

        let mut startup_warn = prof_load.warning;
        let mut config = balanced_baseline.clone();
        let mut saved_config = config.clone();
        let mut baseline_config = config.clone();
        let mut active_preset = Some(BuiltinPreset::Balanced);
        let mut baseline_preset = Some(BuiltinPreset::Balanced);
        let mut active_profile_id = None;
        let mut active_profile_name = None;
        let mut has_deployed_or_exported = false;

        if let Some(cfg_path) = fm27_info.as_ref().and_then(|i| i.existing_levers.as_ref()) {
            match fs::read_to_string(cfg_path) {
                Ok(text) => match LeverConfig::parse_strict_lang(&text, startup_lang) {
                    Ok(disk_cfg) => {
                        if startup_warn.is_none() {
                            let rep = disk_cfg.validate_lang(startup_lang);
                            if !rep.warnings.is_empty() {
                                startup_warn = Some(Self::validation_warning_summary(
                                    startup_lang,
                                    &rep.warnings,
                                ));
                            }
                        }
                        let (preset, prof_id, prof_name) =
                            resolve_config_identity(&disk_cfg, &profiles);
                        config = disk_cfg.clone();
                        saved_config = disk_cfg.clone();
                        baseline_config = preset
                            .map(LeverConfig::from_preset)
                            .unwrap_or(disk_cfg);
                        active_preset = preset;
                        baseline_preset = preset;
                        active_profile_id = prof_id;
                        active_profile_name = prof_name;
                        has_deployed_or_exported = true;
                    }
                    Err(errs) => {
                        if startup_warn.is_none() {
                            let first = errs.first().cloned().unwrap_or_default();
                            startup_warn = Some(match startup_lang {
                                Lang::ZhTw => format!("現有部署的 levers.cfg 含有無效規則（{first}），暫以預設方案開啟"),
                                Lang::ZhCn => format!("现有部署的 levers.cfg 含有无效规则（{first}），暂以默认方案打开"),
                                Lang::En => format!("Deployed levers.cfg has invalid syntax ({first}); opened with Balanced defaults"),
                                Lang::Ko => format!("설치된 levers.cfg에 잘못된 규칙이 있어 ({first}) 기본 밸런스로 열었습니다"),
                                Lang::Ja => format!("既存の levers.cfg に無効な記述があるため（{first}）標準バランスで開きました"),
                            });
                        }
                    }
                },
                Err(e) => {
                    if startup_warn.is_none() {
                        startup_warn = Some(match startup_lang {
                            Lang::ZhTw => format!("無法讀取現有部署的 levers.cfg（{e}），暫以預設方案開啟"),
                            Lang::ZhCn => format!("无法读取现有部署的 levers.cfg（{e}），暂以默认方案打开"),
                            Lang::En => format!("Could not read deployed levers.cfg ({e}); opened with Balanced defaults"),
                            Lang::Ko => format!("설치된 levers.cfg를 읽지 못해 ({e}) 기본 밸런스로 열었습니다"),
                            Lang::Ja => format!("既存の levers.cfg を読み込めないため（{e}）標準バランスで開きました"),
                        });
                    }
                }
            }
        }

        let mod_status = ModSourceStatus::embedded(config.serialize().len());
        let initial_toast = startup_warn.map(|message| ToastState {
            kind: ToastKind::Warning,
            message,
            reveal_path: None,
        });

        let ui_zoom = clamp_ui_zoom(settings.ui_zoom);
        let auto_scale = settings.auto_scale;
        let vp = window.viewport_size();
        let init_vw: f32 = vp.width.into();
        let init_vh: f32 = vp.height.into();
        let init_w = if init_vw > 0.0 { init_vw } else { 1280.0 };
        let init_h = if init_vh > 0.0 { init_vh } else { 800.0 };
        let init_scale = compute_scale(init_w, init_h, ui_zoom, auto_scale, None, true);
        window.set_rem_size(px(init_scale.rem_px));

        Self {
            focus_handle,
            lang_pref: settings.lang_pref,
            lang: startup_lang,
            settings_path,
            mod_status,
            config,
            saved_config,
            baseline_config,
            balanced_baseline,
            active_preset,
            baseline_preset,
            profiles_path,
            profiles,
            profiles_unbacked_error,
            active_profile_id,
            active_profile_name,
            profile_tab: ProfileTab::Saved,
            profile_name_input: String::new(),
            profile_note_input: String::new(),
            armed_delete_id: None,
            import_paste_open: false,
            import_paste_input: String::new(),
            import_save_name: String::new(),
            import_preview: None,
            import_error: None,
            undo_stack: Vec::new(),
            redo_stack: Vec::new(),
            has_deployed_or_exported,
            selected_id: 38, // 技術 (#38) — mirrors approved v2-split default
            filter: AttrFilter::Core,
            search_query: String::new(),
            probe_fm: 18,
            compare_mode: CompareMode::Engine,
            glossary_tab: GlossaryTab::Conv,
            add_mix_query: String::new(),
            fm27_info,
            rail_scroll: ScrollHandle::new(),
            dossier_scroll: ScrollHandle::new(),
            mix_scroll: ScrollHandle::new(),
            modal_scroll: ScrollHandle::new(),
            active_drag: None,
            drag_snapshot_pushed: false,
            editing: None,
            modal: None,
            hover_tip: None,
            cursor_pos: (init_w * 0.5, init_h * 0.5),
            window_size: (init_w, init_h),
            toast: initial_toast,
            ui_zoom,
            auto_scale,
            last_rem_px: Some(init_scale.rem_px),
            last_scale_out: init_scale,
            force_scale_immediate: false,
            settings_save_gen: 0,
            scroll_zoom_accum: 0.0,
            probe_slider_bounds: Rc::new(Cell::new(None)),
            gap_slider_bounds: Rc::new(Cell::new(None)),
            help_slider_bounds: Rc::new(Cell::new(None)),
            mix_slider_bounds: Vec::new(),
            active_edit_bounds: Rc::new(Cell::new(None)),
        }
    }

    pub(crate) fn t(
        &self,
        zh_tw: &'static str,
        zh_cn: &'static str,
        en: &'static str,
        ko: &'static str,
        ja: &'static str,
    ) -> &'static str {
        pick(self.lang, zh_tw, zh_cn, en, ko, ja)
    }

    pub(crate) fn select_attr(&mut self, id: i32) {
        self.commit_active_edit_buffer();
        self.selected_id = id;
        self.hover_tip = None;
        // Reset unified right-column scroll to top when switching attributes (matches v2-split)
        self.dossier_scroll.set_offset(point(px(0.), px(0.)));
        if let Some(idx) = self.visible_attr_ids().iter().position(|&x| x == id) {
            self.rail_scroll.scroll_to_item(idx);
        }
    }

    fn visible_attr_ids(&self) -> Vec<i32> {
        let q = self
            .active_input_text(EditTarget::SearchAttr, &self.search_query)
            .trim()
            .to_lowercase();
        let mut ids: Vec<i32> = KNOWN_ATTRS
            .iter()
            .map(|a| a.id)
            .filter(|&id| {
                if !q.is_empty() {
                    attr_matches_query(id, &q)
                } else {
                    attr_category_filter_matches(attr_category(id), id, self.filter)
                }
            })
            .collect();
        if self.filter == AttrFilter::Core && q.is_empty() {
            ids.sort_by(|&a, &b| engine_attr(b).live.cmp(&engine_attr(a).live));
        } else {
            ids.sort_unstable();
        }
        ids
    }

    fn snapshot_undo(&self) -> UndoSnapshot {
        UndoSnapshot {
            config: self.config.clone(),
            baseline_config: self.baseline_config.clone(),
            active_preset: self.active_preset,
            baseline_preset: self.baseline_preset,
            active_profile_id: self.active_profile_id.clone(),
            active_profile_name: self.active_profile_name.clone(),
        }
    }

    fn restore_undo(&mut self, snap: UndoSnapshot) {
        let resolved =
            resolve_undo_profile_baseline(snap, &self.profiles, &self.balanced_baseline);
        self.config = resolved.config;
        self.baseline_config = resolved.baseline_config;
        self.active_preset = resolved.active_preset;
        self.baseline_preset = resolved.baseline_preset;
        self.active_profile_id = resolved.active_profile_id;
        self.active_profile_name = resolved.active_profile_name;
    }

    fn push_undo(&mut self) {
        let snap = self.snapshot_undo();
        self.undo_stack.push(snap);
        if self.undo_stack.len() > 80 {
            self.undo_stack.remove(0);
        }
        self.redo_stack.clear();
    }

    fn undo(&mut self, cx: &mut Context<Self>) {
        if let Some(prev) = self.undo_stack.pop() {
            let cur = self.snapshot_undo();
            self.redo_stack.push(cur);
            self.restore_undo(prev);
            self.set_toast(
                ToastKind::Success,
                self.t("已復原上一步修改", "已撤销上一步修改", "Undid last change", "이전 변경을 되돌렸습니다", "元に戻しました"),
                None,
            );
            cx.notify();
        }
    }

    fn redo(&mut self, cx: &mut Context<Self>) {
        if let Some(next) = self.redo_stack.pop() {
            let cur = self.snapshot_undo();
            self.undo_stack.push(cur);
            self.restore_undo(next);
            self.set_toast(
                ToastKind::Success,
                self.t("已重做修改", "已重做修改", "Redid change", "다시 적용했습니다", "やり直しました"),
                None,
            );
            cx.notify();
        }
    }

    pub(crate) fn set_toast(
        &mut self,
        kind: ToastKind,
        msg: impl Into<String>,
        reveal_path: Option<PathBuf>,
    ) {
        self.toast = Some(ToastState {
            kind,
            message: msg.into(),
            reveal_path,
        });
    }

    pub(crate) fn active_input_text(&self, target: EditTarget, stored: &str) -> String {
        match &self.editing {
            Some(ed) if ed.target == target => ed.buffer.clone(),
            _ => stored.to_string(),
        }
    }

    pub(crate) fn begin_edit(
        &mut self,
        target: EditTarget,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.commit_active_edit_buffer();
        let init = match target {
            EditTarget::SearchAttr => self.search_query.clone(),
            EditTarget::ProfileName => self.profile_name_input.clone(),
            EditTarget::ProfileNote => self.profile_note_input.clone(),
            EditTarget::ImportPaste => self.import_paste_input.clone(),
            EditTarget::ImportSaveName => self.import_save_name.clone(),
            EditTarget::AddMixSearch => self.add_mix_query.clone(),
        };
        self.editing = Some(EditState::new(target, init));
        window.focus(&self.focus_handle);
        cx.notify();
    }

    pub(crate) fn commit_active_edit_buffer(&mut self) {
        if let Some(ed) = self.editing.take() {
            self.sync_edit_buffer(ed.target, &ed.buffer);
            self.active_edit_bounds.set(None);
        }
    }

    fn sync_edit_buffer(&mut self, target: EditTarget, buf: &str) {
        match target {
            EditTarget::SearchAttr => self.search_query = buf.to_string(),
            EditTarget::ProfileName => {
                self.profile_name_input = truncate_chars(buf, MAX_PROFILE_NAME_CHARS)
            }
            EditTarget::ProfileNote => {
                self.profile_note_input = truncate_chars(buf, MAX_PROFILE_NOTE_CHARS)
            }
            EditTarget::ImportPaste => self.import_paste_input = buf.to_string(),
            EditTarget::ImportSaveName => {
                self.import_save_name = truncate_chars(buf, MAX_PROFILE_NAME_CHARS)
            }
            EditTarget::AddMixSearch => self.add_mix_query = buf.to_string(),
        }
    }

    fn replace_edit_range(
        &mut self,
        range_utf16: Option<Range<usize>>,
        new_text: &str,
        mark: bool,
        new_selected_utf16: Option<Range<usize>>,
        cx: &mut Context<Self>,
    ) {
        let Some(ref mut ed) = self.editing else {
            return;
        };
        let target = ed.target;
        ed.replace_range(range_utf16, new_text, mark, new_selected_utf16);
        let cloned = ed.buffer.clone();
        self.sync_edit_buffer(target, &cloned);
        cx.notify();
    }

    fn handle_key_down(&mut self, ev: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let key = ev.keystroke.key.as_str();
        let ctrl = ev.keystroke.modifiers.control || ev.keystroke.modifiers.platform;

        if key == "escape" {
            self.hover_tip = None;
            if self.editing.is_some() {
                self.commit_active_edit_buffer();
            } else if self.modal.is_some() {
                self.modal = None;
                self.armed_delete_id = None;
            }
            cx.notify();
            return;
        }

        if let Some(target) = self.editing.as_ref().map(|e| e.target) {
            if ctrl && key.eq_ignore_ascii_case("v") {
                if let Some(item) = cx.read_from_clipboard() {
                    if let Some(txt) = item.text() {
                        self.replace_edit_range(None, &txt, false, None, cx);
                    }
                }
                return;
            }
            if key == "backspace" {
                if let Some(ref mut ed) = self.editing {
                    ed.backspace();
                    let cloned = ed.buffer.clone();
                    self.sync_edit_buffer(target, &cloned);
                }
                cx.notify();
                return;
            }
            if key == "enter" {
                match target {
                    EditTarget::ImportPaste => {
                        self.replace_edit_range(None, "\n", false, None, cx);
                    }
                    EditTarget::ProfileName | EditTarget::ProfileNote => {
                        self.action_save_profile(cx);
                    }
                    _ => {
                        self.commit_active_edit_buffer();
                        cx.notify();
                    }
                }
                return;
            }
            // Printable characters flow cleanly via Windows WM_CHAR / IME -> EntityInputHandler
            return;
        }

        if ctrl {
            match key {
                "=" | "+" => {
                    self.action_zoom_in(window, cx);
                    return;
                }
                "-" | "_" => {
                    self.action_zoom_out(window, cx);
                    return;
                }
                "0" => {
                    self.action_zoom_reset(window, cx);
                    return;
                }
                _ => {}
            }
        }
        if ctrl && key.eq_ignore_ascii_case("z") {
            if ev.keystroke.modifiers.shift {
                self.redo(cx);
            } else {
                self.undo(cx);
            }
            return;
        }
        if ctrl && key.eq_ignore_ascii_case("y") {
            self.redo(cx);
        }
    }

    fn schedule_debounced_settings_save(&mut self, cx: &mut Context<Self>) {
        self.settings_save_gen = self.settings_save_gen.wrapping_add(1);
        let gen_id = self.settings_save_gen;
        cx.spawn(async move |this, cx| {
            cx.background_executor()
                .timer(Duration::from_millis(400))
                .await;
            let _ = this.update(cx, |app, _cx| {
                if app.settings_save_gen == gen_id {
                    let _ = save_settings_to_path(
                        &app.settings_path,
                        &AppSettings {
                            lang_pref: app.lang_pref,
                            ui_zoom: app.ui_zoom,
                            auto_scale: app.auto_scale,
                        },
                    );
                }
            });
        })
        .detach();
    }

    fn apply_zoom_change(&mut self, new_zoom: f32, window: &mut Window, cx: &mut Context<Self>) {
        self.ui_zoom = clamp_ui_zoom(new_zoom);
        self.force_scale_immediate = true;
        let vp = window.viewport_size();
        let vw: f32 = vp.width.into();
        let vh: f32 = vp.height.into();
        if vw > 0.0 && vh > 0.0 {
            self.window_size = (vw, vh);
        }
        let out = compute_scale(
            self.window_size.0,
            self.window_size.1,
            self.ui_zoom,
            self.auto_scale,
            self.last_rem_px,
            true,
        );
        window.set_rem_size(px(out.rem_px));
        self.last_rem_px = Some(out.rem_px);
        self.last_scale_out = out;
        let target_pct = (out.target_scale * 100.0).round() as i32;
        let eff_pct = (out.effective_scale * 100.0).round() as i32;
        let msg = zoom_toast(self.lang, target_pct, eff_pct, out.window_capped);
        self.set_toast(ToastKind::Success, msg, None);
        self.schedule_debounced_settings_save(cx);
        window.refresh();
        cx.notify();
    }

    pub(crate) fn action_zoom_in(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let next = step_zoom_up(self.ui_zoom);
        self.apply_zoom_change(next, window, cx);
    }

    pub(crate) fn action_zoom_out(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let next = step_zoom_down(self.ui_zoom);
        self.apply_zoom_change(next, window, cx);
    }

    pub(crate) fn action_zoom_reset(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.apply_zoom_change(1.0, window, cx);
    }

    pub(crate) fn action_toggle_auto_scale(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.auto_scale = !self.auto_scale;
        self.force_scale_immediate = true;
        let vp = window.viewport_size();
        let vw: f32 = vp.width.into();
        let vh: f32 = vp.height.into();
        if vw > 0.0 && vh > 0.0 {
            self.window_size = (vw, vh);
        }
        let out = compute_scale(
            self.window_size.0,
            self.window_size.1,
            self.ui_zoom,
            self.auto_scale,
            self.last_rem_px,
            true,
        );
        window.set_rem_size(px(out.rem_px));
        self.last_rem_px = Some(out.rem_px);
        self.last_scale_out = out;
        let msg = zoom_auto_toast(self.lang, self.auto_scale);
        self.set_toast(ToastKind::Success, msg, None);
        self.schedule_debounced_settings_save(cx);
        window.refresh();
        cx.notify();
    }

    pub(crate) fn action_set_lang_pref(
        &mut self,
        pref: LangPref,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let new_lang = pref.resolve();
        self.lang_pref = pref;
        self.lang = new_lang;
        self.modal = None;
        self.settings_save_gen = self.settings_save_gen.wrapping_add(1);
        window.set_window_title(window_title_for_lang(new_lang));
        if let Err(e) = save_settings_to_path(
            &self.settings_path,
            &AppSettings {
                lang_pref: pref,
                ui_zoom: self.ui_zoom,
                auto_scale: self.auto_scale,
            },
        ) {
            self.set_toast(ToastKind::Error, format!("{e}"), None);
        }
        cx.notify();
    }

    /* ---------- Preset, Profile & Import Actions ---------- */

    /// If `profiles.json` failed to load at startup without creating a backup (e.g. transient
    /// Windows file lock), reload from disk before permitting any overwrite so existing saved
    /// profiles are never clobbered.
    fn ensure_profiles_safe_to_write(&mut self) -> Result<(), String> {
        if !self.profiles_unbacked_error {
            return Ok(());
        }
        let reloaded = load_profiles_detailed(&self.profiles_path, self.lang);
        if reloaded.unbacked_read_error {
            return Err(reloaded.warning.unwrap_or_else(|| {
                self.t(
                    "profiles.json 目前仍無法讀取或備份，已中止寫入以保護既有方案",
                    "profiles.json 当前仍无法读取或备份，已中止写入以保护既有方案",
                    "profiles.json is still unreadable and cannot be backed up; save aborted to protect existing profiles",
                    "profiles.json을 읽거나 백업할 수 없어 기존 프리셋 보호를 위해 저장을 취소했습니다",
                    "profiles.json の読込・バックアップができないため既存データ保護のため保存を中止しました",
                )
                .to_string()
            }));
        }
        self.profiles = reloaded.profiles;
        self.profiles_unbacked_error = false;
        Ok(())
    }

    fn apply_preset(&mut self, preset: BuiltinPreset, cx: &mut Context<Self>) {
        self.commit_active_edit_buffer();
        self.push_undo();
        let preserved_scope = self.config.scope;
        let baseline = LeverConfig::from_preset(preset);
        let mut cfg = baseline.clone();
        cfg.scope = preserved_scope;
        self.config = cfg;
        self.baseline_config = baseline;
        self.active_preset = Some(preset);
        self.baseline_preset = Some(preset);
        self.active_profile_id = None;
        self.active_profile_name = None;
        let lbl = preset_label(preset, self.lang);
        let note = preset_desc(preset, self.lang);
        let msg = match self.lang {
            Lang::ZhTw => format!("已套用「{lbl}」：{note}"),
            Lang::ZhCn => format!("已应用「{lbl}」：{note}"),
            Lang::En => format!("Applied \"{lbl}\": {note}"),
            Lang::Ko => format!("\"{lbl}\" 적용됨: {note}"),
            Lang::Ja => format!("「{lbl}」を適用：{note}"),
        };
        self.set_toast(ToastKind::Success, msg, None);
        cx.notify();
    }

    pub(crate) fn action_toggle_match_scope(&mut self, cx: &mut Context<Self>) {
        self.commit_active_edit_buffer();
        self.push_undo();
        self.config.scope = match self.config.scope {
            MatchScope::All => MatchScope::WatchedOnly,
            MatchScope::WatchedOnly => MatchScope::All,
        };
        let msg = match_scope_toast(self.config.scope, self.lang).to_string();
        self.set_toast(ToastKind::Success, msg, None);
        cx.notify();
    }

    pub(crate) fn action_save_profile(&mut self, cx: &mut Context<Self>) {
        self.commit_active_edit_buffer();
        if let Err(msg) = self.ensure_profiles_safe_to_write() {
            self.set_toast(ToastKind::Error, msg, None);
            cx.notify();
            return;
        }
        let name = self.profile_name_input.clone();
        let note = self.profile_note_input.clone();
        let prev_profiles = self.profiles.clone();
        let (saved, updated) =
            upsert_profile_lang(&mut self.profiles, &name, &note, &self.config, self.lang);
        match save_profiles_to_path(&self.profiles_path, &self.profiles) {
            Ok(()) => {
                self.active_profile_id = Some(saved.id.clone());
                self.active_profile_name = Some(saved.name.clone());
                self.baseline_config = self.config.clone();
                self.active_preset = None;
                self.baseline_preset = None;
                self.profile_name_input.clear();
                self.profile_note_input.clear();
                let ch = self.config.active_channel_count();
                let ru = self.config.active_rule_count();
                let msg = match (self.lang, updated) {
                    (Lang::ZhTw, true) => format!("已覆寫方案「{}」：{ch} 個通道、{ru} 條規則", saved.name),
                    (Lang::ZhTw, false) => format!("已儲存方案「{}」：{ch} 個通道、{ru} 條規則", saved.name),
                    (Lang::ZhCn, true) => format!("已覆盖方案「{}」：{ch} 个通道、{ru} 条规则", saved.name),
                    (Lang::ZhCn, false) => format!("已保存方案「{}」：{ch} 个通道、{ru} 条规则", saved.name),
                    (Lang::En, true) => format!("Updated profile \"{}\": {ch} channels, {ru} rules", saved.name),
                    (Lang::En, false) => format!("Saved profile \"{}\": {ch} channels, {ru} rules", saved.name),
                    (Lang::Ko, true) => format!("프리셋 \"{}\" 덮어씀: {ch}개 채널, {ru}개 규칙", saved.name),
                    (Lang::Ko, false) => format!("프리셋 \"{}\" 저장됨: {ch}개 채널, {ru}개 규칙", saved.name),
                    (Lang::Ja, true) => format!("プリセット「{}」を上書き保存：{ch}ch・{ru}ルール", saved.name),
                    (Lang::Ja, false) => format!("プリセット「{}」を保存：{ch}ch・{ru}ルール", saved.name),
                };
                self.set_toast(ToastKind::Success, msg, None);
            }
            Err(e) => {
                self.profiles = prev_profiles;
                self.set_toast(ToastKind::Error, format!("{e}"), None);
            }
        }
        cx.notify();
    }

    fn active_pivot(&self, id: i32) -> (i32, f64) {
        let a = self.config.channel(id).remap.map(|r| r.a).unwrap_or(1.0);
        (pivot_fm_for(id, a), pivot_raw_for(id, a))
    }

    fn validation_warning_summary(lang: Lang, warnings: &[String]) -> String {
        let n = warnings.len();
        let first = warnings.first().map(|s| s.as_str()).unwrap_or("");
        if n <= 1 {
            first.to_string()
        } else {
            let extra = n - 1;
            match lang {
                Lang::ZhTw => format!("{first}（另有 {extra} 項警示，詳見修改摘要／部署視窗）"),
                Lang::ZhCn => format!("{first}（另有 {extra} 项警示，详见修改摘要／部署窗口）"),
                Lang::En => format!("{first} (+{extra} more; see Summary / Deploy)"),
                Lang::Ko => format!("{first} (외 {extra}건 — 변경 요약/배포 창 참고)"),
                Lang::Ja => format!("{first}（他 {extra} 件・変更要約／導入画面を参照）"),
            }
        }
    }

    pub(crate) fn action_apply_profile(&mut self, id: &str, cx: &mut Context<Self>) {
        self.commit_active_edit_buffer();
        let Some(p) = self.profiles.iter().find(|x| x.id == id).cloned() else {
            return;
        };
        let cfg = LeverConfig::parse(&p.cfg_text);
        self.push_undo();
        self.config = cfg.clone();
        self.baseline_config = cfg.clone();
        self.active_profile_id = Some(p.id.clone());
        self.active_profile_name = Some(p.name.clone());
        self.active_preset = None;
        self.baseline_preset = None;
        self.modal = None;
        self.armed_delete_id = None;
        let ch = cfg.active_channel_count();
        let ru = cfg.active_rule_count();
        let scope_lbl = match_scope_pill_label(self.config.scope, self.lang);
        let msg = match self.lang {
            Lang::ZhTw => format!("已套用方案「{}」：{ch} 個通道、{ru} 條規則 · {scope_lbl}", p.name),
            Lang::ZhCn => format!("已应用方案「{}」：{ch} 个通道、{ru} 条规则 · {scope_lbl}", p.name),
            Lang::En => format!("Applied profile \"{}\": {ch} channels, {ru} rules · {scope_lbl}", p.name),
            Lang::Ko => format!("프리셋 \"{}\" 적용됨: {ch}개 채널, {ru}개 규칙 · {scope_lbl}", p.name),
            Lang::Ja => format!("プリセット「{}」を適用：{ch}ch・{ru}ルール · {scope_lbl}", p.name),
        };
        let rep = self.config.validate_lang(self.lang);
        if rep.warnings.is_empty() {
            self.set_toast(ToastKind::Success, msg, None);
        } else {
            let warn_s = Self::validation_warning_summary(self.lang, &rep.warnings);
            self.set_toast(ToastKind::Warning, format!("{msg} · {warn_s}"), None);
        }
        cx.notify();
    }

    pub(crate) fn action_update_profile(&mut self, id: &str, cx: &mut Context<Self>) {
        if let Err(msg) = self.ensure_profiles_safe_to_write() {
            self.set_toast(ToastKind::Error, msg, None);
            cx.notify();
            return;
        }
        let prev_profiles = self.profiles.clone();
        let Some(p) = self.profiles.iter_mut().find(|x| x.id == id) else {
            return;
        };
        p.cfg_text = self.config.serialize();
        p.updated_unix = crate::profiles::now_unix();
        let pname = p.name.clone();
        match save_profiles_to_path(&self.profiles_path, &self.profiles) {
            Ok(()) => {
                self.baseline_config = self.config.clone();
                let msg = match self.lang {
                    Lang::ZhTw => format!("已將目前工作台更新到方案「{pname}」"),
                    Lang::ZhCn => format!("已将当前工作台更新到方案「{pname}」"),
                    Lang::En => format!("Updated profile \"{pname}\" with current workbench settings"),
                    Lang::Ko => format!("현재 작업대 설정을 \"{pname}\" 프리셋에 반영했습니다"),
                    Lang::Ja => format!("現在の設定をプリセット「{pname}」へ上書き更新しました"),
                };
                self.set_toast(ToastKind::Success, msg, None);
            }
            Err(e) => {
                self.profiles = prev_profiles;
                self.set_toast(ToastKind::Error, format!("{e}"), None);
            }
        }
        cx.notify();
    }

    pub(crate) fn action_delete_profile(&mut self, id: &str, cx: &mut Context<Self>) {
        if self.armed_delete_id.as_deref() != Some(id) {
            self.armed_delete_id = Some(id.to_string());
            cx.notify();
            return;
        }
        self.armed_delete_id = None;
        if let Err(msg) = self.ensure_profiles_safe_to_write() {
            self.set_toast(ToastKind::Error, msg, None);
            cx.notify();
            return;
        }
        let removed_name = self
            .profiles
            .iter()
            .find(|x| x.id == id)
            .map(|x| x.name.clone())
            .unwrap_or_default();
        let prev_profiles = self.profiles.clone();
        self.profiles.retain(|x| x.id != id);
        match save_profiles_to_path(&self.profiles_path, &self.profiles) {
            Ok(()) => {
                if self.active_profile_id.as_deref() == Some(id) {
                    self.active_profile_id = None;
                    self.active_profile_name = None;
                    self.baseline_config = LeverConfig::balanced();
                    self.active_preset = None;
                    self.baseline_preset = Some(BuiltinPreset::Balanced);
                }
                let msg = match self.lang {
                    Lang::ZhTw => format!("已刪除方案「{removed_name}」，工作台目前的數值保持不變"),
                    Lang::ZhCn => format!("已删除方案「{removed_name}」，工作台当前的数值保持不变"),
                    Lang::En => format!("Deleted profile \"{removed_name}\"; current workbench values remain unchanged"),
                    Lang::Ko => format!("프리셋 \"{removed_name}\" 삭제됨 (현재 작업대 설정 유지)"),
                    Lang::Ja => format!("プリセット「{removed_name}」を削除しました（現在の設定は維持されます）"),
                };
                self.set_toast(ToastKind::Success, msg, None);
            }
            Err(e) => {
                self.profiles = prev_profiles;
                self.set_toast(ToastKind::Error, format!("{e}"), None);
            }
        }
        cx.notify();
    }

    pub(crate) fn action_export_profile_cfg(&mut self, id: &str, cx: &mut Context<Self>) {
        let Some(p) = self.profiles.iter().find(|x| x.id == id).cloned() else {
            return;
        };
        let fname = format!("{}.cfg", sanitize_filename(&p.name));
        let Some(path) = rfd::FileDialog::new()
            .set_title(self.t(
                "匯出方案為 .cfg",
                "导出方案为 .cfg",
                "Export Profile as .cfg",
                "프리셋 .cfg 내보내기",
                "プリセットを .cfg で出力",
            ))
            .set_file_name(&fname)
            .add_filter("Config (*.cfg)", &["cfg"])
            .save_file()
        else {
            return;
        };
        if target_dir_has_incompatible_hook(&path, &p.cfg_text) {
            let msg = self.t(
                "尚未寫入設定檔：目標資料夾內的 fm27_engine_hook.dll 為不支援「僅觀看比賽」的舊版，請先關閉 FM27 並使用「部署至 FM27」更新插件 DLL",
                "尚未写入配置文件：目标文件夹内的 fm27_engine_hook.dll 为不支持「仅观看比赛」的旧版，请先关闭 FM27 并使用「部署至 FM27」更新插件 DLL",
                "Config file was not written: fm27_engine_hook.dll in the selected folder is an older version without Watched Only support. Close FM27 and run Deploy to FM27 first to update the plugin DLL.",
                "설정 파일을 쓰지 않았습니다: 선택한 폴더의 fm27_engine_hook.dll이 '관전 경기만'을 지원하지 않는 구버전입니다. 먼저 FM27을 종료하고 'FM27 배포'로 플러그인 DLL을 업데이트하세요.",
                "設定ファイルは書き込まれませんでした：選択フォルダ内の fm27_engine_hook.dll が「観戦試合のみ」未対応の旧版です。先に FM27 を終了し「FM27へ導入」で DLL を更新してください。",
            );
            self.set_toast(ToastKind::Error, msg, path.parent().map(PathBuf::from));
            cx.notify();
            return;
        }
        match export_levers_to_path(&path, &p.cfg_text) {
            Ok(out) => {
                let msg = match self.lang {
                    Lang::ZhTw => format!("已匯出 {fname}（放入 FM27 的 FM27EngineTuner 資料夾時請改名為 levers.cfg）"),
                    Lang::ZhCn => format!("已导出 {fname}（放入 FM27 的 FM27EngineTuner 文件夹时请改名为 levers.cfg）"),
                    Lang::En => format!("Exported {fname} (rename to levers.cfg when placing in FM27's FM27EngineTuner folder)"),
                    Lang::Ko => format!("{fname} 내보내기 완료 (FM27 FM27EngineTuner 폴더에 넣을 때 levers.cfg로 변경)"),
                    Lang::Ja => format!("{fname} を出力しました（FM27 導入時は levers.cfg にリネームしてください）"),
                };
                self.set_toast(ToastKind::Success, msg, Some(out));
            }
            Err(e) => self.set_toast(ToastKind::Error, format!("{e}"), None),
        }
        cx.notify();
    }

    pub(crate) fn action_export_profile_share(&mut self, id: &str, cx: &mut Context<Self>) {
        let Some(p) = self.profiles.iter().find(|x| x.id == id).cloned() else {
            return;
        };
        let fname = format!("{}.rfpreset.json", sanitize_filename(&p.name));
        let Some(path) = rfd::FileDialog::new()
            .set_title(self.t(
                "匯出調校分享檔 (.rfpreset.json)",
                "导出调校分享档 (.rfpreset.json)",
                "Export Share Preset (.rfpreset.json)",
                "공유 프리셋 내보내기 (.rfpreset.json)",
                "共有プリセット出力 (.rfpreset.json)",
            ))
            .set_file_name(&fname)
            .add_filter("RF Preset (*.rfpreset.json)", &["json"])
            .save_file()
        else {
            return;
        };
        let json = serialize_share_json(&p);
        match fs::write(&path, json.as_bytes()) {
            Ok(()) => {
                let msg = match self.lang {
                    Lang::ZhTw => format!("已匯出分享檔 {fname} · 對方在「匯入設定」選擇此檔案即可"),
                    Lang::ZhCn => format!("已导出分享档 {fname} · 对方在「导入设置」选择此文件即可"),
                    Lang::En => format!("Exported {fname} — share it for others to load via Import"),
                    Lang::Ko => format!("공유 파일 {fname} 내보내기 완료 (가져오기에서 바로 불러올 수 있음)"),
                    Lang::Ja => format!("共有ファイル {fname} を出力しました（インポートから読み込めます）"),
                };
                self.set_toast(ToastKind::Success, msg, Some(path));
            }
            Err(e) => self.set_toast(
                ToastKind::Error,
                match self.lang {
                    Lang::ZhTw => format!("寫入失敗：{e}"),
                    Lang::ZhCn => format!("写入失败：{e}"),
                    Lang::En => format!("Write failed: {e}"),
                    Lang::Ko => format!("저장 실패: {e}"),
                    Lang::Ja => format!("書き込み失敗：{e}"),
                },
                None,
            ),
        }
        cx.notify();
    }

    pub(crate) fn action_pick_import_file(&mut self, cx: &mut Context<Self>) {
        self.commit_active_edit_buffer();
        let Some(path) = rfd::FileDialog::new()
            .set_title(self.t(
                "選擇要匯入的設定檔（levers.cfg / Mod .zip / .rfpreset.json）",
                "选择要导入的设置档（levers.cfg / Mod .zip / .rfpreset.json）",
                "Choose config to import (levers.cfg / Mod .zip / .rfpreset.json)",
                "가져올 설정 파일 선택 (levers.cfg / .zip / .rfpreset.json)",
                "インポートする設定ファイルを選択 (levers.cfg / .zip / .rfpreset.json)",
            ))
            .add_filter(
                self.t(
                    "FM27 Engine Tuner 設定 (*.cfg, *.zip, *.json, *.txt)",
                    "FM27 Engine Tuner 设置 (*.cfg, *.zip, *.json, *.txt)",
                    "FM27 Engine Tuner Config (*.cfg, *.zip, *.json, *.txt)",
                    "FM27 Engine Tuner 설정 (*.cfg, *.zip, *.json, *.txt)",
                    "FM27 Engine Tuner 設定 (*.cfg, *.zip, *.json, *.txt)",
                ),
                &["cfg", "zip", "json", "rfpreset", "txt"],
            )
            .pick_file()
        else {
            return;
        };
        self.commit_active_edit_buffer();
        match import_from_file_lang(&path, self.lang) {
            Ok(prev) => {
                self.import_save_name = prev.suggested_name.clone();
                self.import_preview = Some(prev);
                self.import_error = None;
            }
            Err(err) => {
                self.import_preview = None;
                self.import_error = Some(err);
            }
        }
        cx.notify();
    }

    pub(crate) fn action_parse_pasted_import(&mut self, cx: &mut Context<Self>) {
        self.commit_active_edit_buffer();
        let paste_lbl = self.t(
            "貼上 · levers.cfg 文字",
            "粘贴 · levers.cfg 文字",
            "Paste · levers.cfg text",
            "붙여넣기 · levers.cfg 텍스트",
            "貼付 · levers.cfg テキスト",
        );
        let fallback_nm = self.t("匯入方案", "导入方案", "Imported Profile", "가져온 프리셋", "インポート設定");
        match parse_import_text_lang(
            &self.import_paste_input,
            paste_lbl,
            fallback_nm,
            paste_lbl,
            self.lang,
        ) {
            Ok(prev) => {
                self.import_save_name = prev.suggested_name.clone();
                self.import_preview = Some(prev);
                self.import_error = None;
            }
            Err(err) => {
                self.import_preview = None;
                self.import_error = Some(err);
            }
        }
        cx.notify();
    }

    pub(crate) fn action_commit_import(&mut self, save_to_library: bool, cx: &mut Context<Self>) {
        self.commit_active_edit_buffer();
        let Some(prev) = self.import_preview.take() else {
            return;
        };
        self.push_undo();
        self.config = prev.config.clone();
        self.baseline_config = prev.config.clone();
        self.active_preset = None;
        self.baseline_preset = resolve_config_identity(&prev.config, &[]).0;
        self.import_error = None;
        let val_warnings = self.config.validate_lang(self.lang).warnings;

        if save_to_library {
            let name = if self.import_save_name.trim().is_empty() {
                prev.suggested_name.clone()
            } else {
                self.import_save_name.clone()
            };
            if let Err(lock_msg) = self.ensure_profiles_safe_to_write() {
                self.active_profile_id = None;
                self.active_profile_name = Some(prev.suggested_name.clone());
                self.set_toast(ToastKind::Error, lock_msg, None);
                self.modal = None;
                cx.notify();
                return;
            }
            let prev_profiles = self.profiles.clone();
            let (saved, _) =
                upsert_profile_lang(&mut self.profiles, &name, &prev.note, &self.config, self.lang);
            match save_profiles_to_path(&self.profiles_path, &self.profiles) {
                Ok(()) => {
                    self.active_profile_id = Some(saved.id);
                    self.active_profile_name = Some(saved.name.clone());
                    self.baseline_preset = None;
                    let total = self.profiles.len();
                    let scope_lbl = match_scope_pill_label(self.config.scope, self.lang);
                    let msg = match self.lang {
                        Lang::ZhTw => format!("已套用並存入我的方案「{}」· {scope_lbl} · 目前共 {total} 個方案", saved.name),
                        Lang::ZhCn => format!("已应用并存入我的方案「{}」· {scope_lbl} · 当前共 {total} 个方案", saved.name),
                        Lang::En => format!("Applied & saved \"{}\" · {scope_lbl} ({total} saved total)", saved.name),
                        Lang::Ko => format!("\"{}\" 적용 및 저장됨 · {scope_lbl} (총 {total}개 프리셋)", saved.name),
                        Lang::Ja => format!("「{}」を適用して保存しました · {scope_lbl}（計{total}件）", saved.name),
                    };
                    if val_warnings.is_empty() {
                        self.set_toast(ToastKind::Success, msg, None);
                    } else {
                        let warn_s = Self::validation_warning_summary(self.lang, &val_warnings);
                        self.set_toast(ToastKind::Warning, format!("{msg} · {warn_s}"), None);
                    }
                }
                Err(e) => {
                    self.profiles = prev_profiles;
                    self.active_profile_id = None;
                    self.active_profile_name = Some(prev.suggested_name.clone());
                    let msg = match self.lang {
                        Lang::ZhTw => format!("設定已套用至工作台，但寫入方案庫失敗：{e}"),
                        Lang::ZhCn => format!("设置已应用至工作台，但写入方案库失败：{e}"),
                        Lang::En => format!("Applied to workbench, but failed to save profile: {e}"),
                        Lang::Ko => format!("작업대에 적용되었으나 프리셋 저장 실패: {e}"),
                        Lang::Ja => format!("設定は適用されましたが、プリセット保存に失敗しました：{e}"),
                    };
                    self.set_toast(ToastKind::Error, msg, None);
                }
            }
        } else {
            self.active_profile_id = None;
            self.active_profile_name = Some(prev.suggested_name.clone());
            let scope_lbl = match_scope_pill_label(self.config.scope, self.lang);
            let msg = match self.lang {
                Lang::ZhTw => format!("已套用匯入設定「{}」：{} 個通道、{} 條規則 · {scope_lbl}", prev.suggested_name, prev.channel_count, prev.rule_count),
                Lang::ZhCn => format!("已应用导入设置「{}」：{} 个通道、{} 条规则 · {scope_lbl}", prev.suggested_name, prev.channel_count, prev.rule_count),
                Lang::En => format!("Applied import \"{}\": {} channels, {} rules · {scope_lbl}", prev.suggested_name, prev.channel_count, prev.rule_count),
                Lang::Ko => format!("가져온 설정 \"{}\" 적용됨: {}개 채널, {}개 규칙 · {scope_lbl}", prev.suggested_name, prev.channel_count, prev.rule_count),
                Lang::Ja => format!("「{}」を適用しました：{}ch・{}ルール · {scope_lbl}", prev.suggested_name, prev.channel_count, prev.rule_count),
            };
            if val_warnings.is_empty() {
                self.set_toast(ToastKind::Success, msg, None);
            } else {
                let warn_s = Self::validation_warning_summary(self.lang, &val_warnings);
                self.set_toast(ToastKind::Warning, format!("{msg} · {warn_s}"), None);
            }
        }
        self.modal = None;
        cx.notify();
    }

    pub(crate) fn action_add_mix_source(&mut self, src_id: i32, cx: &mut Context<Self>) {
        self.push_undo();
        let cur_id = self.selected_id;
        let ch = self.config.ensure_channel(cur_id);
        if ch.mixes.is_empty() {
            ch.mixes.push(MixEntry {
                src: cur_id,
                weight: 0.85,
            });
            ch.mixes.push(MixEntry {
                src: src_id,
                weight: 0.15,
            });
        } else if !ch.mixes.iter().any(|m| m.src == src_id) {
            ch.mixes.push(MixEntry {
                src: src_id,
                weight: 0.10,
            });
            ch.normalize_mixes();
        }
        self.modal = None;
        self.add_mix_query.clear();
        self.editing = None;
        self.active_edit_bounds.set(None);
        self.active_preset = None;
        cx.notify();
    }

    pub(crate) fn action_remove_mix_source(&mut self, src_id: i32, cx: &mut Context<Self>) {
        let cur_id = self.selected_id;
        if src_id == cur_id {
            return;
        }
        self.push_undo();
        let ch = self.config.ensure_channel(cur_id);
        ch.mixes.retain(|m| m.src != src_id);
        if ch.mixes.len() == 1 && ch.mixes[0].src == cur_id {
            ch.mixes.clear();
        } else if !ch.mixes.is_empty() {
            let _ = ch.normalize_mixes();
        }
        if ch.is_empty() {
            self.config.channels.remove(&cur_id);
            self.config.order.retain(|&x| x != cur_id);
        }
        self.active_preset = None;
        cx.notify();
    }

    pub(crate) fn action_reset_channel(&mut self, cx: &mut Context<Self>) {
        self.commit_active_edit_buffer();
        let cur_id = self.selected_id;
        if !self.config.is_channel_modified_from(cur_id, &self.baseline_config) {
            return;
        }
        self.push_undo();
        let base_ch = self.baseline_config.channel(cur_id).clone();
        if base_ch.is_empty() {
            self.config.channels.remove(&cur_id);
            self.config.order.retain(|&x| x != cur_id);
        } else {
            if !self.config.order.contains(&cur_id) {
                self.config.order.push(cur_id);
            }
            self.config.channels.insert(cur_id, base_ch);
        }
        if self.active_profile_id.is_none()
            && self.config.modified_channel_count(&self.baseline_config) == 0
        {
            self.active_preset = self.baseline_preset;
        }
        let nm = attr_name(cur_id, self.lang);
        let msg = match self.lang {
            Lang::ZhTw => format!("已將「{nm}」還原為基準設定"),
            Lang::ZhCn => format!("已将「{nm}」还原为基准设置"),
            Lang::En => format!("Reset \"{nm}\" to baseline"),
            Lang::Ko => format!("\"{nm}\" 속성을 기준 설정으로 복원했습니다"),
            Lang::Ja => format!("「{nm}」を基準設定へ戻しました"),
        };
        self.set_toast(ToastKind::Success, msg, None);
        cx.notify();
    }

    /* ---------- Bottom Bar Export / Deploy / Zip Actions ---------- */

    fn action_export_cfg(&mut self, cx: &mut Context<Self>) {
        let rep = self.config.validate_lang(self.lang);
        if rep.has_errors() {
            self.set_toast(ToastKind::Error, rep.errors[0].clone(), None);
            cx.notify();
            return;
        }
        let Some(out_path) = rfd::FileDialog::new()
            .set_title(self.t("匯出 levers.cfg 設定檔", "导出 levers.cfg 配置文件", "Export levers.cfg", "levers.cfg 내보내기", "levers.cfg を出力"))
            .set_file_name("levers.cfg")
            .add_filter("Config (*.cfg)", &["cfg"])
            .save_file()
        else {
            return;
        };
        let text = self.config.serialize();
        if target_dir_has_incompatible_hook(&out_path, &text) {
            let msg = self.t(
                "尚未寫入 levers.cfg：目標資料夾內的 fm27_engine_hook.dll 為不支援「僅觀看比賽」的舊版，請先關閉 FM27 並使用「部署至 FM27」更新插件 DLL",
                "尚未写入 levers.cfg：目标文件夹内的 fm27_engine_hook.dll 为不支持「仅观看比赛」的旧版，请先关闭 FM27 并使用「部署至 FM27」更新插件 DLL",
                "levers.cfg was not written: fm27_engine_hook.dll in the selected folder is an older version without Watched Only support. Close FM27 and run Deploy to FM27 first to update the plugin DLL.",
                "levers.cfg를 쓰지 않았습니다: 선택한 폴더의 fm27_engine_hook.dll이 '관전 경기만'을 지원하지 않는 구버전입니다. 먼저 FM27을 종료하고 'FM27 배포'로 플러그인 DLL을 업데이트하세요.",
                "levers.cfg は書き込まれませんでした：選択フォルダ内の fm27_engine_hook.dll が「観戦試合のみ」未対応の旧版です。先に FM27 を終了し「FM27へ導入」で DLL を更新してください。",
            );
            self.set_toast(ToastKind::Error, msg, out_path.parent().map(PathBuf::from));
            cx.notify();
            return;
        }
        match export_levers_to_path(&out_path, &text) {
            Ok(p) => {
                let wrote_fm27_cfg = self
                    .fm27_info
                    .as_ref()
                    .map(|info| {
                        let expected = info
                            .path
                            .join("BepInEx")
                            .join("plugins")
                            .join(crate::packager::PLUGIN_DIR_NAME)
                            .join(crate::packager::FILE_LEVERS_CFG);
                        expected
                            .to_string_lossy()
                            .eq_ignore_ascii_case(&p.to_string_lossy())
                    })
                    .unwrap_or(true);
                if wrote_fm27_cfg {
                    self.saved_config = self.config.clone();
                    self.has_deployed_or_exported = true;
                }
                let ch = self.config.active_channel_count();
                let ru = self.config.active_rule_count();
                let msg = match self.lang {
                    Lang::ZhTw => format!("已匯出 levers.cfg：{ch} 個通道、{ru} 條規則"),
                    Lang::ZhCn => format!("已导出 levers.cfg：{ch} 个通道、{ru} 条规则"),
                    Lang::En => format!("Exported levers.cfg: {ch} channels, {ru} rules"),
                    Lang::Ko => format!("levers.cfg 내보내기 완료: {ch}개 채널, {ru}개 규칙"),
                    Lang::Ja => format!("levers.cfg を出力しました：{ch}ch・{ru}ルール"),
                };
                if rep.warnings.is_empty() {
                    self.set_toast(ToastKind::Success, msg, Some(p));
                } else {
                    let warn_s = Self::validation_warning_summary(self.lang, &rep.warnings);
                    self.set_toast(ToastKind::Warning, format!("{msg} · {warn_s}"), Some(p));
                }
            }
            Err(e) => self.set_toast(ToastKind::Error, format!("{e}"), None),
        }
        cx.notify();
    }

    fn sync_deployed_cfg_from_info(&mut self, info: &Fm27InstallInfo) {
        self.has_deployed_or_exported = false;
        if let Some(ref cfg_path) = info.existing_levers {
            if let Ok(text) = fs::read_to_string(cfg_path) {
                if let Ok(disk_cfg) = LeverConfig::parse_strict(&text) {
                    self.saved_config = disk_cfg;
                    self.has_deployed_or_exported = true;
                    return;
                }
            }
        }
        self.saved_config = self.config.clone();
    }

    pub(crate) fn action_browse_fm27_folder(&mut self, cx: &mut Context<Self>) {
        self.commit_active_edit_buffer();
        let Some(folder) = rfd::FileDialog::new()
            .set_title(self.t(
                "選擇 Football Manager 27 安裝資料夾",
                "选择 Football Manager 27 安装文件夹",
                "Select Football Manager 27 Install Folder",
                "Football Manager 27 설치 폴더 선택",
                "Football Manager 27 インストールフォルダを選択",
            ))
            .pick_folder()
        else {
            return;
        };
        let norm = normalize_fm27_dir(&folder);
        if !is_valid_fm27_dir(&norm) {
            let msg = self.t(
                "所選資料夾不是有效的 FM27 遊戲安裝目錄（找不到 fm.exe，且不可選擇 Pre-Game Editor 或文件資料夾）",
                "所选文件夹不是有效的 FM27 游戏安装目录（找不到 fm.exe，且不可选择 Pre-Game Editor 或文档文件夹）",
                "Selected folder is not a valid FM27 game installation (fm.exe not found; Pre-Game Editor and Documents folders are excluded)",
                "선택한 폴더는 유효한 FM27 설치 경로가 아닙니다 (fm.exe 없음, Pre-Game Editor 및 문서 폴더 제외)",
                "選択したフォルダは有効な FM27 インストール先ではありません（fm.exe が見つかりません。Editor やドキュメントフォルダは対象外）",
            );
            self.set_toast(ToastKind::Error, msg, None);
            cx.notify();
            return;
        }
        let info = inspect_fm27_dir(&norm, Fm27DetectSource::Manual);
        self.sync_deployed_cfg_from_info(&info);
        self.fm27_info = Some(info);
        cx.notify();
    }

    pub(crate) fn action_execute_deploy(&mut self, pending_scope: MatchScope, cx: &mut Context<Self>) {
        let mut deploy_cfg = self.config.clone();
        deploy_cfg.scope = pending_scope;
        let rep = deploy_cfg.validate_lang(self.lang);
        if rep.has_errors() {
            self.set_toast(ToastKind::Error, rep.errors[0].clone(), None);
            cx.notify();
            return;
        }
        let (game_dir, detect_src) = if let Some(ref info) = self.fm27_info {
            (info.path.clone(), info.source)
        } else {
            let Some(folder) = rfd::FileDialog::new()
                .set_title(self.t(
                    "選擇 Football Manager 27 安裝資料夾",
                    "选择 Football Manager 27 安装文件夹",
                    "Select Football Manager 27 Install Folder",
                    "Football Manager 27 설치 폴더 선택",
                    "Football Manager 27 インストールフォルダを選択",
                ))
                .pick_folder()
            else {
                return;
            };
            let norm = normalize_fm27_dir(&folder);
            if !is_valid_fm27_dir(&norm) {
                let msg = self.t(
                    "所選資料夾不是有效的 FM27 遊戲安裝目錄（找不到 fm.exe，且不可選擇 Pre-Game Editor 或文件資料夾）",
                    "所选文件夹不是有效的 FM27 游戏安装目录（找不到 fm.exe，且不可选择 Pre-Game Editor 或文档文件夹）",
                    "Selected folder is not a valid FM27 game installation (fm.exe not found; Pre-Game Editor and Documents folders are excluded)",
                    "선택한 폴더는 유효한 FM27 설치 경로가 아닙니다 (fm.exe 없음, Pre-Game Editor 및 문서 폴더 제외)",
                    "選択したフォルダは有効な FM27 インストール先ではありません（fm.exe が見つかりません。Editor やドキュメントフォルダは対象外）",
                );
                self.set_toast(ToastKind::Error, msg, None);
                cx.notify();
                return;
            }
            let info = inspect_fm27_dir(&norm, Fm27DetectSource::Manual);
            self.sync_deployed_cfg_from_info(&info);
            self.fm27_info = Some(info);
            (norm, Fm27DetectSource::Manual)
        };
        if !is_valid_fm27_dir(&game_dir) {
            let msg = self.t(
                "目標資料夾不是有效的 FM27 遊戲安裝目錄（找不到 fm.exe），請重新指定遊戲安裝路徑",
                "目标文件夹不是有效的 FM27 游戏安装目录（找不到 fm.exe），请重新指定游戏安装路径",
                "Target folder is not a valid FM27 installation (fm.exe not found). Please select the FM27 install directory.",
                "대상 폴더가 유효한 FM27 설치 경로가 아닙니다 (fm.exe 없음). 게임 설치 폴더를 다시 지정해 주세요.",
                "対象フォルダが有効な FM27 インストール先ではありません（fm.exe が見つかりません）。フォルダを再指定してください。",
            );
            self.set_toast(ToastKind::Error, msg, None);
            cx.notify();
            return;
        }
        let text = deploy_cfg.serialize();
        match deploy_to_fm27_folder(&self.mod_status.origin, &text, &game_dir) {
            Ok(outcome) => {
                self.fm27_info = Some(inspect_fm27_dir(&game_dir, detect_src));
                if outcome.hook_lacks_scope_support {
                    let msg = if outcome.skipped_locked_dlls {
                        self.t(
                            "尚未寫入 levers.cfg：舊版 fm27_engine_hook.dll（不支援「僅觀看比賽」）正被執行中的 FM27 鎖定或為唯讀而未覆寫，請先關閉 FM27（或解除唯讀）後再次點擊「確認部署」以更新 DLL",
                            "尚未写入 levers.cfg：旧版 fm27_engine_hook.dll（不支持「仅观看比赛」）正被运行中的 FM27 锁定或为只读而未覆写，请先关闭 FM27（或解除只读）后再次点击「确认部署」以更新 DLL",
                            "levers.cfg was not written: the existing older fm27_engine_hook.dll (without Watched Only support) is locked by a running FM27 process or read-only. Close FM27 (or clear read-only) and click Deploy Now again to update the DLL.",
                            "levers.cfg를 쓰지 않았습니다: '관전 경기만'을 지원하지 않는 구버전 fm27_engine_hook.dll이 실행 중인 FM27에 잠겨 있거나 읽기 전용입니다. FM27을 종료(또는 읽기 전용 해제)한 뒤 '배포 실행'을 다시 클릭하세요.",
                            "levers.cfg は書き込まれませんでした：「観戦試合のみ」未対応の旧版 fm27_engine_hook.dll が起動中の FM27 によりロック中または読み取り専用です。FM27 を終了（または読み取り専用解除）後、再度「導入を実行」を押してください。",
                        )
                    } else {
                        self.t(
                            "尚未寫入 levers.cfg：遊戲資料夾內的 fm27_engine_hook.dll 為不支援「僅觀看比賽」的舊版，且目前開發建置未內嵌新版 DLL（請以 scripts/build-release.ps1 建置完整版後再部署）",
                            "尚未写入 levers.cfg：游戏文件夹内的 fm27_engine_hook.dll 为不支持「仅观看比赛」的旧版，且当前开发构建未内嵌新版 DLL（请以 scripts/build-release.ps1 构建完整版后再部署）",
                            "levers.cfg was not written: the existing fm27_engine_hook.dll in the game folder is an older build without Watched Only support, and this dev build does not bundle DLLs (build with scripts/build-release.ps1).",
                            "levers.cfg를 쓰지 않았습니다: 게임 폴더의 fm27_engine_hook.dll이 '관전 경기만'을 지원하지 않는 구버전이며 이 개발 빌드에는 DLL이 포함되어 있지 않습니다 (scripts/build-release.ps1로 빌드하세요).",
                            "levers.cfg は書き込まれませんでした：ゲームフォルダ内の fm27_engine_hook.dll が「観戦試合のみ」未対応の旧版であり、この開発ビルドには DLL が同梱されていません（scripts/build-release.ps1 でビルドしてください）。",
                        )
                    };
                    self.set_toast(ToastKind::Error, msg, Some(outcome.plugin_dir));
                    cx.notify();
                    return;
                }
                self.modal = None;
                if pending_scope != self.config.scope {
                    self.push_undo();
                    self.config.scope = pending_scope;
                }
                self.saved_config = self.config.clone();
                self.has_deployed_or_exported = true;
                if outcome.skipped_locked_dlls {
                    let msg = self.t(
                        "已更新 levers.cfg（比賽間熱重載生效），但舊版插件 DLL 正被執行中的 FM27 鎖定或為唯讀而未覆寫；請關閉 FM27 後再次部署以更新 DLL",
                        "已更新 levers.cfg（比赛间热重载生效），但旧版插件 DLL 正被运行中的 FM27 锁定或为只读而未覆写；请关闭 FM27 后再次部署以更新 DLL",
                        "Updated levers.cfg (hot-reload active), but existing plugin DLL(s) are locked by a running FM27 process or read-only. Close FM27 and deploy again to update the DLLs.",
                        "levers.cfg는 업데이트되었습니다(핫 리로드 반영). 다만 기존 플러그인 DLL이 실행 중인 FM27에 잠겨 있거나 읽기 전용이라 덮어쓰지 못했습니다. FM27 종료 후 다시 배포하세요.",
                        "levers.cfg は更新されました（ホットリロード有効）が、既存のプラグイン DLL が起動中の FM27 によりロック中または読み取り専用のため未更新です。FM27 終了後に再導入してください。",
                    );
                    self.set_toast(ToastKind::Warning, msg, Some(outcome.plugin_dir));
                } else if !outcome.plugin_installed {
                    let msg = self.t(
                        "已寫入 levers.cfg 至 FM27EngineTuner/，但此原始碼開發版未內嵌插件 DLL（請以 --features bundle-plugin 建置完整版）",
                        "已写入 levers.cfg 至 FM27EngineTuner/，但此源码开发版未内嵌插件 DLL（请以 --features bundle-plugin 构建完整版）",
                        "Wrote levers.cfg to FM27EngineTuner/, but plugin DLLs are not embedded in this dev build (build with --features bundle-plugin)",
                        "FM27EngineTuner/에 levers.cfg를 저장했지만 개발 빌드에는 플러그인 DLL이 미포함됨 (--features bundle-plugin으로 빌드 필요)",
                        "FM27EngineTuner/ へ levers.cfg を書込みましたが開発版のため DLL 未同梱です（--features bundle-plugin でビルドしてください）",
                    );
                    self.set_toast(ToastKind::Warning, msg, Some(outcome.plugin_dir));
                } else if !outcome.has_bepinex_core {
                    let msg = self.t(
                        "已部署至 BepInEx/plugins/FM27EngineTuner/，但尚未於遊戲目錄偵測到 BepInEx 6 (IL2CPP)；請先安裝 BepInEx 6 才能在遊戲內載入插件",
                        "已部署至 BepInEx/plugins/FM27EngineTuner/，但尚未在游戏目录检测到 BepInEx 6 (IL2CPP)；请先安装 BepInEx 6 才能在游戏内加载插件",
                        "Deployed to BepInEx/plugins/FM27EngineTuner/, but BepInEx 6 (IL2CPP) was not detected in the game root. Install BepInEx 6 IL2CPP so FM27 loads the plugin.",
                        "BepInEx/plugins/FM27EngineTuner/에 배포되었으나 게임 폴더에서 BepInEx 6 (IL2CPP)가 감지되지 않았습니다. 게임 내 적용을 위해 BepInEx 6를 설치하세요.",
                        "BepInEx/plugins/FM27EngineTuner/ へ配置しましたが、ゲームフォルダに BepInEx 6 (IL2CPP) が未検出です。読み込みには BepInEx 6 の導入が必要です。",
                    );
                    self.set_toast(ToastKind::Warning, msg, Some(outcome.plugin_dir));
                } else {
                    let msg = self.t(
                        "已部署至 BepInEx/plugins/FM27EngineTuner/ · 比賽間自動熱重載生效，首次安裝請重開 FM27",
                        "已部署至 BepInEx/plugins/FM27EngineTuner/ · 比赛间自动热重载生效，首次安装请重开 FM27",
                        "Deployed to BepInEx/plugins/FM27EngineTuner/ — hot-reloads between matches (restart FM27 on first install)",
                        "BepInEx/plugins/FM27EngineTuner/ 배포 완료 — 경기 간 자동 핫 리로드 (최초 설치 시 FM27 재시작)",
                        "BepInEx/plugins/FM27EngineTuner/ へ導入済・試合間に自動ホットリロード（初回のみ FM27 再起動）",
                    );
                    if rep.warnings.is_empty() {
                        self.set_toast(ToastKind::Success, msg, Some(outcome.plugin_dir));
                    } else {
                        let warn_s = Self::validation_warning_summary(self.lang, &rep.warnings);
                        self.set_toast(
                            ToastKind::Warning,
                            format!("{msg} · {warn_s}"),
                            Some(outcome.plugin_dir),
                        );
                    }
                }
            }
            Err(e) => self.set_toast(ToastKind::Error, format!("{e}"), None),
        }
        cx.notify();
    }

    fn action_export_zip(&mut self, cx: &mut Context<Self>) {
        let rep = self.config.validate_lang(self.lang);
        if rep.has_errors() {
            self.set_toast(ToastKind::Error, rep.errors[0].clone(), None);
            cx.notify();
            return;
        }
        if !self.mod_status.has_plugin_dlls() {
            let msg = self.t(
                "此原始碼開發建置未內嵌插件 DLL，無法打包完整 Mod .zip（請先以 scripts/build-release.ps1 建置，或改用「匯出 levers.cfg」）",
                "此源码开发构建未内嵌插件 DLL，无法打包完整 Mod .zip（请先以 scripts/build-release.ps1 构建，或改用「导出 levers.cfg」）",
                "Plugin DLLs are not bundled in this source-only build. Run scripts/build-release.ps1 (or --features bundle-plugin) to package a full Mod .zip, or use Export levers.cfg.",
                "이 개발 빌드에는 플러그인 DLL이 포함되어 있지 않아 Mod .zip을 생성할 수 없습니다 (scripts/build-release.ps1로 빌드하거나 levers.cfg 내보내기 사용).",
                "この開発ビルドにはプラグイン DLL が同梱されていないため Mod .zip を作成できません（scripts/build-release.ps1 でビルドするか levers.cfg 出力を使用）。",
            );
            self.set_toast(ToastKind::Warning, msg, None);
            cx.notify();
            return;
        }
        let preset_slug = self
            .active_profile_name
            .as_deref()
            .map(sanitize_filename)
            .or_else(|| {
                self.active_preset.map(|p| match p {
                    BuiltinPreset::Balanced => "balanced".to_string(),
                    BuiltinPreset::Gentle50 => "gentle50".to_string(),
                    BuiltinPreset::VanillaPace => "vanilla-pace".to_string(),
                    BuiltinPreset::VanillaOff => "vanilla-off".to_string(),
                })
            })
            .unwrap_or_else(|| "custom".to_string());
        let default_name = format!(
            "FM27EngineTuner-v{}-{preset_slug}.zip",
            env!("CARGO_PKG_VERSION")
        );
        let Some(out_path) = rfd::FileDialog::new()
            .set_title(self.t("輸出可安裝 Mod (.zip)", "导出可安装 Mod (.zip)", "Export Mod (.zip)", "Mod (.zip) 내보내기", "Mod (.zip) を出力"))
            .set_file_name(&default_name)
            .add_filter("Mod ZIP (*.zip)", &["zip"])
            .save_file()
        else {
            return;
        };
        let text = self.config.serialize();
        match package_mod_zip(&self.mod_status.origin, &text, &out_path) {
            Ok(summary) => {
                if self.fm27_info.is_none() {
                    self.saved_config = self.config.clone();
                    self.has_deployed_or_exported = true;
                }
                let kb = (summary.total_bytes + 512) / 1024;
                let n = summary.entry_count;
                let msg = match self.lang {
                    Lang::ZhTw => format!("已建立 Mod 壓縮包（{n} 個檔案、{kb} KB），可直接分享或解壓縮至 FM27"),
                    Lang::ZhCn => format!("已创建 Mod 压缩包（{n} 个文件、{kb} KB），可直接分享或解压至 FM27"),
                    Lang::En => format!("Built Mod ZIP ({n} files, {kb} KB) — ready to share or extract into FM27"),
                    Lang::Ko => format!("Mod ZIP 생성 완료 ({n}개 파일, {kb} KB) — 공유하거나 FM27에 압축 해제하세요"),
                    Lang::Ja => format!("Mod ZIP を作成しました（{n}ファイル・{kb} KB）。共有または FM27 へ展開可能"),
                };
                if rep.warnings.is_empty() {
                    self.set_toast(ToastKind::Success, msg, Some(summary.output_path));
                } else {
                    let warn_s = Self::validation_warning_summary(self.lang, &rep.warnings);
                    self.set_toast(
                        ToastKind::Warning,
                        format!("{msg} · {warn_s}"),
                        Some(summary.output_path),
                    );
                }
            }
            Err(e) => self.set_toast(ToastKind::Error, format!("{e}"), None),
        }
        cx.notify();
    }

    /* ---------- Slider Drag Mechanics ---------- */

    fn apply_drag(&mut self, drag: ActiveDrag, pos: Point<Pixels>) {
        let px_x: f32 = pos.x.into();
        let ratio_in = |bounds: &Rc<Cell<Option<Bounds<Pixels>>>>| -> Option<f64> {
            let b = bounds.get()?;
            let ox: f32 = b.origin.x.into();
            let w: f32 = b.size.width.into();
            if w <= 2.0 {
                return None;
            }
            Some(((px_x - ox) / w).clamp(0.0, 1.0) as f64)
        };

        match drag {
            ActiveDrag::ProbeSlider => {
                if let Some(t) = ratio_in(&self.probe_slider_bounds) {
                    self.probe_fm = (1.0 + t * 19.0).round() as i32;
                }
            }
            ActiveDrag::GapSlider => {
                if let Some(t) = ratio_in(&self.gap_slider_bounds) {
                    if !self.drag_snapshot_pushed {
                        self.push_undo();
                        self.drag_snapshot_pushed = true;
                    }
                    let (lo, hi) = gap_slider_range(self.selected_id);
                    let val = ((lo + t * (hi - lo)) * 100.0).round() / 100.0;
                    let safe_lo = engine_attr(self.selected_id).tier.safe_lo();
                    self.config
                        .set_gap_a(self.selected_id, val, safe_lo, &self.balanced_baseline);
                    self.active_preset = None;
                }
            }
            ActiveDrag::HelpShareSlider => {
                if let Some(t) = ratio_in(&self.help_slider_bounds) {
                    if !self.drag_snapshot_pushed {
                        self.push_undo();
                        self.drag_snapshot_pushed = true;
                    }
                    let share = (t * 0.80 * 200.0).round() / 200.0;
                    self.config.set_help_share(self.selected_id, share);
                    self.active_preset = None;
                }
            }
            ActiveDrag::MixWeight(idx) => {
                if let Some(cell) = self.mix_slider_bounds.get(idx) {
                    if let Some(t) = ratio_in(cell) {
                        if !self.drag_snapshot_pushed {
                            self.push_undo();
                            self.drag_snapshot_pushed = true;
                        }
                        let w = round3(t.clamp(0.0, 1.0));
                        let ch = self.config.ensure_channel(self.selected_id);
                        if let Some(m) = ch.mixes.get_mut(idx) {
                            m.weight = w;
                        }
                        self.active_preset = None;
                    }
                }
            }
            ActiveDrag::DossierScroll | ActiveDrag::RailScroll => {
                let s = self.last_scale_out.effective_scale;
                let pad = 4.0 * s;
                let min_vp = 24.0 * s;
                let min_thumb = 32.0 * s;
                let handle = match drag {
                    ActiveDrag::DossierScroll => &self.dossier_scroll,
                    _ => &self.rail_scroll,
                };
                let b = handle.bounds();
                let max_h: f32 = handle.max_offset().height.into();
                let vp_h: f32 = b.size.height.into();
                if max_h > 1.0 && vp_h > min_vp {
                    let track_top: f32 = f32::from(b.origin.y) + pad;
                    let track_h = (vp_h - 2.0 * pad).max(min_vp);
                    let thumb_h = ((vp_h / (vp_h + max_h)) * track_h).clamp(min_thumb, track_h);
                    let usable = (track_h - thumb_h).max(1.0);
                    let py: f32 = pos.y.into();
                    let frac = ((py - track_top - thumb_h * 0.5) / usable).clamp(0.0, 1.0);
                    handle.set_offset(point(px(0.), px(-frac * max_h)));
                    if matches!(drag, ActiveDrag::DossierScroll) {
                        self.hover_tip = None;
                    }
                }
            }
        }
    }

    pub(crate) fn render_vscrollbar(
        &self,
        id: &'static str,
        handle: &ScrollHandle,
        drag: ActiveDrag,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let s = self.last_scale_out.effective_scale;
        let pad = 4.0 * s;
        let min_vp = 24.0 * s;
        let min_thumb = 32.0 * s;
        let b = handle.bounds();
        let max_h: f32 = handle.max_offset().height.into();
        let vp_h: f32 = b.size.height.into();
        if max_h <= 1.0 || vp_h <= min_vp {
            return None;
        }
        let track_h = (vp_h - 2.0 * pad).max(min_vp);
        let thumb_h = ((vp_h / (vp_h + max_h)) * track_h).clamp(min_thumb, track_h);
        let off_y: f32 = handle.offset().y.into();
        let frac = (-off_y / max_h).clamp(0.0, 1.0);
        let thumb_top = frac * (track_h - thumb_h);
        let active = self.active_drag == Some(drag);

        Some(
            div()
                .id(id)
                .absolute()
                .top(u(4.))
                .bottom(u(4.))
                .right(u(2.))
                .w(u(10.))
                .cursor(CursorStyle::PointingHand)
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(move |this, ev: &MouseDownEvent, _, cx| {
                        this.active_drag = Some(drag);
                        this.apply_drag(drag, ev.position);
                        cx.notify();
                    }),
                )
                .child(
                    div()
                        .absolute()
                        .left(u(2.))
                        .top(px(thumb_top))
                        .w(u(6.))
                        .h(px(thumb_h))
                        .rounded(u(999.))
                        .bg(if active {
                            c(tok::PRIMARY)
                        } else {
                            ca(0x16221C38)
                        })
                        .hover(|s| s.bg(ca(0x176B4688))),
                )
                .into_any_element(),
        )
    }

    fn handle_root_mouse_move(
        &mut self,
        ev: &MouseMoveEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let mx: f32 = ev.position.x.into();
        let my: f32 = ev.position.y.into();
        self.cursor_pos = (mx, my);
        let vp = window.viewport_size();
        self.window_size = (vp.width.into(), vp.height.into());
        if let Some(drag) = self.active_drag {
            self.apply_drag(drag, ev.position);
            cx.notify();
        }
    }

    fn handle_root_mouse_up(
        &mut self,
        _ev: &MouseUpEvent,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.active_drag.is_some() {
            self.active_drag = None;
            self.drag_snapshot_pushed = false;
            cx.notify();
        }
    }

    fn handle_root_scroll_wheel(
        &mut self,
        ev: &ScrollWheelEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !(ev.modifiers.control || ev.modifiers.platform) {
            return;
        }
        // Consume Ctrl+ScrollWheel in capture phase so scrollable panes never scroll while zooming.
        cx.stop_propagation();
        match advance_scroll_zoom_accum(
            &mut self.scroll_zoom_accum,
            ev.delta,
            self.last_scale_out.effective_scale,
        ) {
            ScrollZoomStep::In => self.action_zoom_in(window, cx),
            ScrollZoomStep::Out => self.action_zoom_out(window, cx),
            ScrollZoomStep::None => {}
        }
    }

    fn render_slider(
        &self,
        id: impl Into<SharedString>,
        drag: ActiveDrag,
        frac: f32,
        bounds_cell: Rc<Cell<Option<Bounds<Pixels>>>>,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let clamped = frac.clamp(0.0, 1.0);
        let b_capture = bounds_cell.clone();
        div()
            .id(id.into())
            .w_full()
            .h(u(20.))
            .relative()
            .flex()
            .items_center()
            .cursor(CursorStyle::PointingHand)
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |this, ev: &MouseDownEvent, _, cx| {
                    this.commit_active_edit_buffer();
                    this.active_drag = Some(drag);
                    this.drag_snapshot_pushed = false;
                    this.apply_drag(drag, ev.position);
                    cx.notify();
                }),
            )
            // Track
            .child(
                div()
                    .w_full()
                    .h(u(5.))
                    .rounded(u(999.))
                    .bg(c(tok::TRACK))
                    .overflow_hidden()
                    .child(
                        div()
                            .h_full()
                            .w(gpui::relative(clamped))
                            .bg(c(tok::PRIMARY)),
                    ),
            )
            // Thumb
            .child(
                div()
                    .absolute()
                    .left(gpui::relative(clamped))
                    .ml(u(-7.))
                    .w(u(14.))
                    .h(u(14.))
                    .rounded(u(999.))
                    .bg(c(tok::SURFACE))
                    .border_2()
                    .border_color(c(tok::PRIMARY)),
            )
            // Invisible bounds tracker
            .child(
                div().absolute().inset_0().child(
                    canvas(
                        move |bounds, _, _| {
                            b_capture.set(Some(bounds));
                        },
                        |_, _, _, _| {},
                    )
                    .size_full(),
                ),
            )
            .into_any_element()
    }

    /* ---------- Column 1: Left Rail (236px) ---------- */

    fn render_left_rail(&self, cx: &mut Context<Self>) -> AnyElement {
        let ids = self.visible_attr_ids();
        let q_empty = self
            .active_input_text(EditTarget::SearchAttr, &self.search_query)
            .trim()
            .is_empty();
        let list_title = if !q_empty {
            self.t("搜尋結果", "搜索结果", "Search Results", "검색 결과", "検索結果")
        } else {
            self.filter.list_title(self.lang)
        };
        let list_count = if self.filter == AttrFilter::Core && q_empty {
            match self.lang {
                Lang::ZhTw => format!("{} 項 · 依判定量", ids.len()),
                Lang::ZhCn => format!("{} 项 · 依判定量", ids.len()),
                Lang::En => format!("{} · by reads", ids.len()),
                Lang::Ko => format!("{}개 · 판정량순", ids.len()),
                Lang::Ja => format!("{}件 · 判定数順", ids.len()),
            }
        } else {
            match self.lang {
                Lang::ZhTw => format!("{} 項", ids.len()),
                Lang::ZhCn => format!("{} 项", ids.len()),
                Lang::En => format!("{} items", ids.len()),
                Lang::Ko => format!("{}개", ids.len()),
                Lang::Ja => format!("{}件", ids.len()),
            }
        };
        let heat_max = heat_log_max();

        div()
            .w(u(236.))
            .flex_none()
            .h_full()
            .bg(c(tok::RAIL))
            .border_r_1()
            .border_color(c(tok::LINE))
            .flex()
            .flex_col()
            .min_h_0()
            .overflow_hidden()
            // Brand + compact language selector
            .child(
                div()
                    .flex_none()
                    .px(u(12.))
                    .pt(u(12.))
                    .pb(u(6.))
                    .flex()
                    .flex_col()
                    .gap(u(2.))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .justify_between()
                            .gap(u(6.))
                            .child(
                                div()
                                    .text_size(u(14.))
                                    .font_weight(FontWeight::BOLD)
                                    .text_color(c(tok::INK))
                                    .whitespace_nowrap()
                                    .child(self.t("FM27 引擎調校台", "FM27 引擎调校台", "FM27 Engine Tuner", "FM27 엔진 튜너", "FM27 エンジン調整")),
                            )
                            .child(
                                div()
                                    .id("lang-btn")
                                    .px(u(6.))
                                    .py(u(1.))
                                    .rounded(u(5.))
                                    .bg(c(tok::SURFACE))
                                    .border_1()
                                    .border_color(c(tok::LINE_STRONG))
                                    .hover(|s| s.border_color(c(tok::PRIMARY)).text_color(c(tok::PRIMARY)))
                                    .text_size(u(10.5))
                                    .font_weight(FontWeight::MEDIUM)
                                    .text_color(c(tok::MUTED))
                                    .cursor(CursorStyle::PointingHand)
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.commit_active_edit_buffer();
                                        this.modal = if this.modal == Some(OpenModal::LanguagePicker) {
                                            None
                                        } else {
                                            Some(OpenModal::LanguagePicker)
                                        };
                                        cx.notify();
                                    }))
                                    .child(format!("{} ▾", self.lang.short_code())),
                            ),
                    )
                    .child(
                        div()
                            .text_size(u(11.))
                            .text_color(c(tok::MUTED))
                            .child(self.t(
                                "三欄引擎儀表板 · 54 個可調屬性",
                                "三栏引擎仪表板 · 54 个可调属性",
                                "3-Pane Engine Desk · 54 Attributes",
                                "3단 엔진 대시보드 · 54개 능력치",
                                "3カラム詳細ボード · 全54能力",
                            )),
                    ),
            )
            // 7 Filter pills
            .child(
                div()
                    .flex_none()
                    .px(u(12.))
                    .py(u(4.))
                    .flex()
                    .flex_wrap()
                    .gap(u(4.))
                    .children(AttrFilter::ALL.iter().map(|&f| {
                        let on = self.filter == f && q_empty;
                        div()
                            .id(SharedString::from(format!("pill-{f:?}")))
                            .px(u(8.))
                            .py(u(2.))
                            .rounded(u(999.))
                            .border_1()
                            .text_size(u(11.))
                            .cursor(CursorStyle::PointingHand)
                            .when(on, |d| {
                                d.bg(c(tok::PRIMARY))
                                    .border_color(c(tok::PRIMARY))
                                    .text_color(c(tok::PRIMARY_INK))
                                    .font_weight(FontWeight::SEMIBOLD)
                            })
                            .when(!on, |d| {
                                d.bg(c(tok::SURFACE))
                                    .border_color(c(tok::LINE))
                                    .text_color(c(tok::MUTED))
                                    .hover(|s| s.border_color(c(tok::PRIMARY)).text_color(c(tok::INK)))
                            })
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.filter = f;
                                this.search_query.clear();
                                if this.editing.as_ref().map(|e| e.target) == Some(EditTarget::SearchAttr) {
                                    this.editing = None;
                                }
                                cx.notify();
                            }))
                            .child(f.label(self.lang))
                    })),
            )
            // Search input
            .child(
                div()
                    .flex_none()
                    .px(u(12.))
                    .py(u(5.))
                    .child(self.render_text_field(
                        "attr-search-in",
                        EditTarget::SearchAttr,
                        &self.search_query,
                        self.t("搜尋屬性，例如：視野", "搜索属性，例如：视野", "Search attribute, e.g. Vision", "능력치 검색 (예: 시야)", "能力を検索（例：視野）"),
                        28.0,
                        cx,
                    )),
            )
            // List count bar
            .child(
                div()
                    .flex_none()
                    .px(u(12.))
                    .py(u(3.))
                    .flex()
                    .justify_between()
                    .items_baseline()
                    .text_size(u(11.))
                    .child(
                        div()
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(c(tok::INK))
                            .child(list_title),
                    )
                    .child(div().text_color(c(tok::MUTED)).child(list_count)),
            )
            // Scrollable attribute rows + subtle interactive vertical scrollbar
            .child(
                div()
                    .relative()
                    .flex_1()
                    .min_h_0()
                    .w_full()
                    .flex()
                    .flex_col()
                    .child(
                        div()
                            .id("attr-list-scroll")
                            .flex_1()
                            .min_h_0()
                            .overflow_y_scroll()
                            .track_scroll(&self.rail_scroll)
                            .pl(u(8.))
                            .pr(u(13.))
                            .pb(u(8.))
                            .flex()
                            .flex_col()
                            .gap(u(2.))
                            .children(if ids.is_empty() {
                                vec![
                                    div()
                                        .p(u(8.))
                                        .text_size(u(11.5))
                                        .text_color(c(tok::MUTED))
                                        .child(self.t("找不到符合的屬性，換個關鍵字試試。", "找不到符合的属性，换个关键字试试。", "No matching attributes.", "일치하는 능력치가 없습니다.", "一致する能力がありません。"))
                                        .into_any_element(),
                                ]
                            } else {
                                ids.into_iter()
                                    .map(|id| self.render_attr_row(id, heat_max, cx))
                                    .collect()
                            }),
                    )
                    .children(self.render_vscrollbar(
                        "rail-vbar",
                        &self.rail_scroll,
                        ActiveDrag::RailScroll,
                        cx,
                    )),
            )
            // Rail footer legend
            .child(
                div()
                    .flex_none()
                    .px(u(10.))
                    .py(u(6.))
                    .border_t_1()
                    .border_color(c(tok::LINE))
                    .flex()
                    .items_center()
                    .justify_between()
                    .text_size(u(10.5))
                    .text_color(c(tok::MUTED))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(u(3.))
                            .child(div().w(u(7.)).h(u(3.)).rounded(u(2.)).bg(c(tok::PRIMARY)))
                            .child(self.render_tip_term(
                                "rail-det",
                                "穩定發揮",
                                glossary_short_label("穩定發揮", self.lang),
                                false,
                                cx,
                            )),
                    )
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(u(3.))
                            .child(div().w(u(7.)).h(u(3.)).rounded(u(2.)).bg(c(tok::ROLL)))
                            .child(self.render_tip_term(
                                "rail-roll",
                                "臨場擲骰",
                                glossary_short_label("臨場擲骰", self.lang),
                                false,
                                cx,
                            )),
                    )
                    .child(self.t("長＝判定量", "长＝判定量", "W = reads", "길이=판정량", "幅＝判定数")),
            )
            .into_any_element()
    }

    fn render_attr_row(&self, id: i32, heat_max: f64, cx: &mut Context<Self>) -> AnyElement {
        let sel = id == self.selected_id;
        let info = engine_attr(id);
        let name = attr_name(id, self.lang);
        let modified = self.config.is_channel_modified_from(id, &self.baseline_config);
        let (badge_txt, badge_col) = self.mult_badge(id);

        let w_frac = (((1.0 + info.live as f64).ln() / heat_max).clamp(0.03, 1.0)) as f32;
        let roll_ratio = if info.live > 0 {
            info.roll as f32 / info.live as f32
        } else {
            0.0
        };
        let det_w = (w_frac * (1.0 - roll_ratio)).max(0.0);
        let roll_w = (w_frac * roll_ratio).max(0.0);

        div()
            .id(SharedString::from(format!("attr-row-{id}")))
            .flex_none()
            .px(u(8.))
            .py(u(5.))
            .rounded(u(7.))
            .border_1()
            .cursor(CursorStyle::PointingHand)
            .when(sel, |d| {
                d.bg(c(tok::SURFACE))
                    .border_color(c(tok::PRIMARY))
            })
            .when(!sel, |d| {
                d.border_color(gpui::transparent_black())
                    .hover(|s| s.bg(c(tok::FILL)))
            })
            .on_click(cx.listener(move |this, _, _, cx| {
                this.select_attr(id);
                cx.notify();
            }))
            .flex()
            .flex_col()
            .gap(u(3.))
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap(u(4.))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(u(5.))
                            .min_w_0()
                            .child(
                                div()
                                    .w(u(5.))
                                    .h(u(5.))
                                    .rounded(u(999.))
                                    .flex_none()
                                    .bg(c(if info.core { tok::PRIMARY } else { tok::GHOST })),
                            )
                            .child(
                                div()
                                    .text_size(u(12.5))
                                    .font_weight(if sel { FontWeight::SEMIBOLD } else { FontWeight::MEDIUM })
                                    .text_color(c(tok::INK))
                                    .child(name),
                            )
                            .when(modified, |d| {
                                d.child(
                                    div()
                                        .w(u(6.))
                                        .h(u(6.))
                                        .rounded(u(999.))
                                        .bg(c(tok::BOOST)),
                                )
                            }),
                    )
                    .child(
                        div()
                            .font_family(FONT_MONO)
                            .text_size(u(11.5))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(c(badge_col))
                            .child(badge_txt),
                    ),
            )
            // 2-tone heat bar
            .child(
                div()
                    .w_full()
                    .h(u(3.))
                    .rounded(u(999.))
                    .bg(c(tok::TRACK))
                    .overflow_hidden()
                    .flex()
                    .child(div().h_full().w(gpui::relative(det_w)).bg(c(tok::PRIMARY)))
                    .child(div().h_full().w(gpui::relative(roll_w)).bg(c(tok::ROLL))),
            )
            .into_any_element()
    }

    fn mult_badge(&self, id: i32) -> (String, u32) {
        let ch = self.config.channel(id);
        let a = ch.remap.map(|r| r.a).unwrap_or(1.0);
        let has_non_default_remap = ch
            .remap
            .map(|r| !r.is_approx_eq(&RemapRule::default()))
            .unwrap_or(false);
        let has_scaled_mix = !ch.mixes.is_empty() && (ch.mix_weight_sum() - 1.0).abs() > 0.005;
        let help = self.config.help_share(id);
        if (a - 1.0).abs() > 0.005 {
            let col = if a > 1.0 { tok::BOOST_INK } else { tok::NERF_INK };
            (format!("×{a:.2}"), col)
        } else if has_non_default_remap {
            (
                self.t("微調", "微调", "Custom", "조정", "調整").to_string(),
                tok::PRIMARY,
            )
        } else if help > 0.005 || has_scaled_mix {
            (
                self.t("融合", "融合", "Mix", "연계", "連動").to_string(),
                tok::PRIMARY,
            )
        } else {
            (
                self.t("原版", "原版", "Base", "원판", "原版").to_string(),
                tok::SUBTLE,
            )
        }
    }

    /* ---------- Column 2: Center Workbench (flex-1) ---------- */

    fn render_workbench(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let id = self.selected_id;
        let info = engine_attr(id);
        let name = attr_name(id, self.lang);
        let cat = category_name(attr_category(id), self.lang);
        let (mult_txt, mult_col) = self.mult_badge(id);
        let ch_rule = self.config.channel(id);
        let a = ch_rule.remap.map(|r| r.a).unwrap_or(1.0);
        let has_non_default_remap = ch_rule
            .remap
            .map(|r| !r.is_approx_eq(&RemapRule::default()))
            .unwrap_or(false);
        let has_scaled_mix =
            !ch_rule.mixes.is_empty() && (ch_rule.mix_weight_sum() - 1.0).abs() > 0.005;
        let help = self.config.help_share(id);
        let feeds = self.config.feeds_channels(id);
        let ch_modified = self.config.is_channel_modified_from(id, &self.baseline_config);
        let mult_sub = if a > 1.005 {
            self.t("強弱差距放大", "强弱差距放大", "Gap Amplified", "격차 확대", "実力差拡大")
        } else if a < 0.995 {
            self.t("優勢收斂", "优势收敛", "Gap Tightened", "격차 완화", "優位抑制")
        } else if has_non_default_remap {
            self.t("進階位移/範圍", "高级位移/范围", "Offset / Bounds", "오프셋/범위 조정", "オフセット/範囲調整")
        } else if help > 0.005 || has_scaled_mix {
            self.t("只融合，不放大", "只融合，不放大", "Blended Only", "연계만 적용", "連動のみ")
        } else if !feeds.is_empty() {
            self.t("本身原版 · 支援融合", "本身原版 · 支持融合", "Vanilla · Feeds Others", "원판 · 타 항목 연계", "原版・他能力へ連動")
        } else {
            self.t("與原版相同", "与原版相同", "Vanilla FM27", "순정 원판", "バニラ同等")
        };

        let scope_diff = usize::from(self.config.scope != self.baseline_config.scope);
        let diff_n = self.config.modified_channel_count(&self.baseline_config) + scope_diff;
        let prof_n = self.profiles.len();
        let has_active_prof = self.active_profile_id.is_some();
        let watched_only = self.config.scope == MatchScope::WatchedOnly;

        div()
            .flex_1()
            .min_w_0()
            .h_full()
            .bg(c(tok::SURFACE))
            .px(u(16.))
            .py(u(10.))
            .flex()
            .flex_col()
            .gap(u(10.))
            .min_h_0()
            .overflow_hidden()
            // Topbar: 4 preset pills + 我的方案 / ? 解說字典 / 修改摘要
            .child(
                div()
                    .flex_none()
                    .flex()
                    .flex_wrap()
                    .items_center()
                    .justify_between()
                    .gap_x(u(6.))
                    .gap_y(u(6.))
                    .min_h(u(28.))
                    .child(
                        div()
                            .p(u(2.))
                            .rounded(u(8.))
                            .bg(c(tok::FILL))
                            .flex()
                            .flex_wrap()
                            .items_center()
                            .gap(u(2.))
                            .children(
                                [
                                    BuiltinPreset::Balanced,
                                    BuiltinPreset::Gentle50,
                                    BuiltinPreset::VanillaPace,
                                    BuiltinPreset::VanillaOff,
                                ]
                                .into_iter()
                                .map(|p| {
                                    let on = self.active_preset == Some(p)
                                        && self.active_profile_id.is_none();
                                    div()
                                        .id(SharedString::from(format!("pre-{p:?}")))
                                        .px(u(8.))
                                        .py(u(4.))
                                        .rounded(u(6.))
                                        .text_size(u(11.5))
                                        .whitespace_nowrap()
                                        .cursor(CursorStyle::PointingHand)
                                        .when(on, |d| {
                                            d.bg(c(tok::SURFACE))
                                                .text_color(c(tok::PRIMARY))
                                                .font_weight(FontWeight::SEMIBOLD)
                                        })
                                        .when(!on, |d| {
                                            d.text_color(c(tok::MUTED))
                                                .hover(|s| s.text_color(c(tok::INK)))
                                        })
                                        .on_click(cx.listener(move |this, _, _, cx| {
                                            this.apply_preset(p, cx);
                                        }))
                                        .child(preset_label(p, self.lang))
                                }),
                            ),
                    )
                    .child(
                        div()
                            .flex()
                            .flex_wrap()
                            .items_center()
                            .gap(u(5.))
                            .child(
                                div()
                                    .id("tb-match-scope")
                                    .min_h(u(28.))
                                    .py(u(3.))
                                    .px(u(8.))
                                    .rounded(u(7.))
                                    .bg(c(if watched_only {
                                        tok::PRIMARY_SOFT
                                    } else {
                                        tok::SURFACE
                                    }))
                                    .border_1()
                                    .border_color(c(if watched_only {
                                        tok::PRIMARY
                                    } else {
                                        tok::LINE_STRONG
                                    }))
                                    .hover(|s| s.border_color(c(tok::PRIMARY)))
                                    .text_size(u(11.5))
                                    .font_weight(if watched_only {
                                        FontWeight::SEMIBOLD
                                    } else {
                                        FontWeight::MEDIUM
                                    })
                                    .text_color(c(if watched_only {
                                        tok::PRIMARY
                                    } else {
                                        tok::MUTED
                                    }))
                                    .whitespace_nowrap()
                                    .flex()
                                    .items_center()
                                    .gap(u(5.))
                                    .cursor(CursorStyle::PointingHand)
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.action_toggle_match_scope(cx);
                                    }))
                                    .child(
                                        div()
                                            .flex_none()
                                            .w(u(6.))
                                            .h(u(6.))
                                            .rounded(u(999.))
                                            .bg(c(if watched_only {
                                                tok::PRIMARY
                                            } else {
                                                tok::LINE_STRONG
                                            })),
                                    )
                                    .child(match_scope_pill_label(self.config.scope, self.lang)),
                            )
                            .child(
                                div()
                                    .id("tb-profiles")
                                    .min_h(u(28.))
                                    .py(u(3.))
                                    .px(u(8.))
                                    .rounded(u(7.))
                                    .bg(c(if self.modal == Some(OpenModal::Profiles) {
                                        tok::PRIMARY_SOFT
                                    } else {
                                        tok::SURFACE
                                    }))
                                    .border_1()
                                    .border_color(c(if has_active_prof
                                        || self.modal == Some(OpenModal::Profiles)
                                    {
                                        tok::PRIMARY
                                    } else {
                                        tok::LINE_STRONG
                                    }))
                                    .hover(|s| s.border_color(c(tok::PRIMARY)))
                                    .text_size(u(11.5))
                                    .font_weight(FontWeight::MEDIUM)
                                    .text_color(c(tok::INK))
                                    .whitespace_nowrap()
                                    .flex()
                                    .items_center()
                                    .gap(u(4.))
                                    .cursor(CursorStyle::PointingHand)
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.commit_active_edit_buffer();
                                        if this.modal == Some(OpenModal::Profiles) {
                                            this.modal = None;
                                        } else {
                                            this.profile_tab = ProfileTab::Saved;
                                            this.modal = Some(OpenModal::Profiles);
                                        }
                                        this.armed_delete_id = None;
                                        cx.notify();
                                    }))
                                    .child(self.t("我的方案", "我的方案", "Profiles", "내 프리셋", "プリセット"))
                                    .child(
                                        div()
                                            .font_family(FONT_MONO)
                                            .font_weight(FontWeight::SEMIBOLD)
                                            .text_color(c(tok::PRIMARY))
                                            .child(prof_n.to_string()),
                                    ),
                            )
                            .child(
                                div()
                                    .id("tb-glossary")
                                    .min_h(u(28.))
                                    .py(u(3.))
                                    .px(u(8.))
                                    .rounded(u(7.))
                                    .bg(c(if self.modal == Some(OpenModal::Glossary) {
                                        tok::PRIMARY_SOFT
                                    } else {
                                        tok::SURFACE
                                    }))
                                    .border_1()
                                    .border_color(c(if self.modal == Some(OpenModal::Glossary) {
                                        tok::PRIMARY
                                    } else {
                                        tok::LINE_STRONG
                                    }))
                                    .hover(|s| s.border_color(c(tok::PRIMARY)))
                                    .text_size(u(11.5))
                                    .font_weight(FontWeight::MEDIUM)
                                    .text_color(c(tok::INK))
                                    .whitespace_nowrap()
                                    .flex()
                                    .items_center()
                                    .gap(u(4.))
                                    .cursor(CursorStyle::PointingHand)
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.commit_active_edit_buffer();
                                        this.modal = if this.modal == Some(OpenModal::Glossary) {
                                            None
                                        } else {
                                            Some(OpenModal::Glossary)
                                        };
                                        this.modal_scroll.set_offset(point(px(0.), px(0.)));
                                        cx.notify();
                                    }))
                                    .child(
                                        div()
                                            .flex_none()
                                            .w(u(15.))
                                            .h(u(15.))
                                            .rounded(u(999.))
                                            .bg(c(tok::PRIMARY_SOFT))
                                            .text_color(c(tok::PRIMARY))
                                            .text_size(u(10.5))
                                            .font_weight(FontWeight::BOLD)
                                            .flex()
                                            .items_center()
                                            .justify_center()
                                            .child("?"),
                                    )
                                    .child(self.t("解說字典", "解说字典", "Glossary", "용어 사전", "用語辞典")),
                            )
                            .child(
                                div()
                                    .id("tb-summary")
                                    .min_h(u(28.))
                                    .py(u(3.))
                                    .px(u(8.))
                                    .rounded(u(7.))
                                    .bg(c(if self.modal == Some(OpenModal::Summary) {
                                        tok::PRIMARY_SOFT
                                    } else {
                                        tok::SURFACE
                                    }))
                                    .border_1()
                                    .border_color(c(if self.modal == Some(OpenModal::Summary) {
                                        tok::PRIMARY
                                    } else {
                                        tok::LINE_STRONG
                                    }))
                                    .hover(|s| s.border_color(c(tok::PRIMARY)))
                                    .text_size(u(11.5))
                                    .font_weight(FontWeight::MEDIUM)
                                    .text_color(c(tok::INK))
                                    .whitespace_nowrap()
                                    .flex()
                                    .items_center()
                                    .gap(u(4.))
                                    .cursor(CursorStyle::PointingHand)
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.commit_active_edit_buffer();
                                        this.modal = if this.modal == Some(OpenModal::Summary) {
                                            None
                                        } else {
                                            Some(OpenModal::Summary)
                                        };
                                        cx.notify();
                                    }))
                                    .child(self.t("修改摘要", "修改摘要", "Diffs", "변경 요약", "変更一覧"))
                                    .child(
                                        div()
                                            .font_family(FONT_MONO)
                                            .font_weight(FontWeight::SEMIBOLD)
                                            .text_color(c(if diff_n > 0 {
                                                tok::BOOST_INK
                                            } else {
                                                tok::SUBTLE
                                            }))
                                            .child(diff_n.to_string()),
                                    ),
                            ),
                    ),
            )
            // Attribute Title Header
            .child(
                div()
                    .flex_none()
                    .flex()
                    .items_end()
                    .justify_between()
                    .gap(u(10.))
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap(u(2.))
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .gap(u(7.))
                                    .child(
                                        div()
                                            .text_size(u(21.))
                                            .font_weight(FontWeight::BOLD)
                                            .text_color(c(tok::INK))
                                            .child(name),
                                    )
                                    .child(
                                        div()
                                            .px(u(8.))
                                            .py(u(2.))
                                            .rounded(u(999.))
                                            .bg(c(tok::FILL))
                                            .text_size(u(11.))
                                            .font_weight(FontWeight::SEMIBOLD)
                                            .text_color(c(tok::MUTED))
                                            .child(cat),
                                    )
                                    .when(info.core, |d| {
                                        d.child(
                                            div()
                                                .px(u(8.))
                                                .py(u(2.))
                                                .rounded(u(999.))
                                                .bg(c(tok::PRIMARY_SOFT))
                                                .text_size(u(11.))
                                                .font_weight(FontWeight::SEMIBOLD)
                                                .text_color(c(tok::PRIMARY))
                                                .child(self.t("核心項", "核心项", "Core", "핵심", "コア")),
                                        )
                                    }),
                            )
                            .child(
                                div()
                                    .text_size(u(12.5))
                                    .text_color(c(tok::MUTED))
                                    .child(info.role(self.lang)),
                            ),
                    )
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(u(10.))
                            .when(ch_modified, |d| {
                                d.child(
                                    div()
                                        .id("btn-reset-ch")
                                        .px(u(8.))
                                        .py(u(3.))
                                        .rounded(u(6.))
                                        .border_1()
                                        .border_color(c(tok::LINE_STRONG))
                                        .bg(c(tok::SURFACE))
                                        .hover(|s| {
                                            s.border_color(c(tok::PRIMARY))
                                                .text_color(c(tok::PRIMARY))
                                        })
                                        .text_size(u(11.))
                                        .font_weight(FontWeight::MEDIUM)
                                        .text_color(c(tok::MUTED))
                                        .cursor(CursorStyle::PointingHand)
                                        .on_click(cx.listener(|this, _, _, cx| {
                                            this.action_reset_channel(cx);
                                        }))
                                        .child(self.t(
                                            "還原此項",
                                            "还原此项",
                                            "Reset Attr",
                                            "이 항목 복원",
                                            "この項目を戻す",
                                        )),
                                )
                            })
                            .child(
                                div()
                                    .flex()
                                    .flex_col()
                                    .items_end()
                                    .child(
                                        div()
                                            .font_family(FONT_MONO)
                                            .text_size(u(17.))
                                            .font_weight(FontWeight::BOLD)
                                            .text_color(c(mult_col))
                                            .child(mult_txt),
                                    )
                                    .child(
                                        div()
                                            .text_size(u(11.))
                                            .text_color(c(tok::MUTED))
                                            .child(mult_sub),
                                    ),
                            ),
                    ),
            )
            // Card A: 原版 VS 改後 · 換算過程 (4-step pipeline + 試算球員分數 slider)
            .child(self.render_pipeline_card(cx))
            // Card B: 四檔球員對照 (體感 / 引擎真實值 / 曲線)
            .child(self.render_comparator_section(cx))
            // Bottom 2-column controls: Gap Slider + Mix Control
            .child(self.render_controls_row(cx))
            .into_any_element()
    }

    fn render_pipeline_card(&self, cx: &mut Context<Self>) -> AnyElement {
        let id = self.selected_id;
        let info = engine_attr(id);
        let t = trace_attr(&self.config, id, self.probe_fm);
        let name = attr_name(id, self.lang);
        let ch_rule = self.config.channel(id);
        let remap = ch_rule.remap;
        let has_slope_remap = remap.map(|r| (r.a - 1.0).abs() > 0.0005).unwrap_or(false);
        let has_non_default_remap = remap
            .map(|r| !r.is_approx_eq(&RemapRule::default()))
            .unwrap_or(false);
        let has_scaled_mix =
            !ch_rule.mixes.is_empty() && (ch_rule.mix_weight_sum() - 1.0).abs() > 0.005;
        let remap_sub = if has_slope_remap {
            let a_v = remap.unwrap().a;
            match self.lang {
                Lang::ZhTw | Lang::ZhCn => format!("差距 ×{a_v:.2}"),
                Lang::En => format!("Gap ×{a_v:.2}"),
                Lang::Ko => format!("배율 ×{a_v:.2}"),
                Lang::Ja => format!("倍率 ×{a_v:.2}"),
            }
        } else if has_non_default_remap {
            self.t("位移/範圍已調", "位移/范围已调", "Offset / bounds", "오프셋/범위", "オフセット/範囲")
                .to_string()
        } else if self.config.help_share(id) > 0.005 || has_scaled_mix {
            self.t("僅套用融合", "仅套用融合", "Mix only", "연계만 적용", "連動のみ").to_string()
        } else {
            self.t("原值不變", "原值不变", "Unchanged", "원값 유지", "変更なし").to_string()
        };
        let pre_sub = info.precomp_compact(self.lang);
        let cur_sub = curve_compact(info.curve, self.lang);
        let probe_frac = (self.probe_fm - 1) as f32 / 19.0;

        let d = t.m_out - t.v_out;
        let who = if self.probe_fm >= 16 {
            self.t("頂級", "顶级", "elite ", "최상위 ", "トップ級の")
        } else if self.probe_fm <= 9 {
            self.t("弱項", "弱项", "weak ", "낮은 ", "苦手な")
        } else {
            self.t("中段", "中段", "mid-tier ", "중위 ", "標準的な")
        };
        let mut cap = match self.lang {
            Lang::ZhTw => {
                let d_txt = if d == 0 { "（兩者相同）。".to_string() } else if d > 0 { format!("（+{d}）。") } else { format!("（−{}）。", d.abs()) };
                format!("{} 分的{who}{name}，原版進引擎拿到 {}，改後變成 {}{d_txt}", self.probe_fm, t.v_out, t.m_out)
            }
            Lang::ZhCn => {
                let d_txt = if d == 0 { "（两者相同）。".to_string() } else if d > 0 { format!("（+{d}）。") } else { format!("（−{}）。", d.abs()) };
                format!("{} 分的{who}{name}，原版进引擎拿到 {}，改后变成 {}{d_txt}", self.probe_fm, t.v_out, t.m_out)
            }
            Lang::En => {
                let d_txt = if d == 0 { " (unchanged).".to_string() } else if d > 0 { format!(" (+{d}).") } else { format!(" (−{}).", d.abs()) };
                format!("Rating {} ({who}{name}) enters the engine at {} in vanilla and {} with mod{d_txt}", self.probe_fm, t.v_out, t.m_out)
            }
            Lang::Ko => {
                let d_txt = if d == 0 { " (동일).".to_string() } else if d > 0 { format!(" (+{d}).") } else { format!(" (−{}).", d.abs()) };
                format!("{}점 {who}{name}은 원판에서 {}, 모드에서 {}로 적용됩니다{d_txt}", self.probe_fm, t.v_out, t.m_out)
            }
            Lang::Ja => {
                let d_txt = if d == 0 { "（同一）。".to_string() } else if d > 0 { format!("（+{d}）。") } else { format!("（−{}）。", d.abs()) };
                format!("{}点の{who}{name}は原版で{}、変更後は{}になります{d_txt}", self.probe_fm, t.v_out, t.m_out)
            }
        };
        let (pivot_fm, pivot_raw) = self.active_pivot(id);
        let pivot_raw_i = pivot_raw.round() as i32;
        if self.probe_fm == pivot_fm && t.mod_val == pivot_raw_i {
            if pivot_fm == 20 {
                cap.push_str(self.t(
                    " 20 分錨點，世界級球星固定在上限，向下拉開差距。",
                    " 20 分锚点，世界级球星固定在上限，向下拉开差距。",
                    " 20-Point Anchor: world-class ratings stay pinned at the cap while lower ratings separate downward.",
                    " 20점 기준점: 최상위 능력치는 상한에 고정되고 하위 구간과의 격차가 벌어집니다.",
                    " 20点アンカーのため最高値は上限に固定され、下位との差が広がります。",
                ));
            } else {
                cap.push_str(self.t(
                    " 12 分錨點，一般球員永遠不動。",
                    " 12 分锚点，普通球员永远不动。",
                    " 12-Point Anchor: average players stay unchanged.",
                    " 12점 기준점: 평균 선수는 변하지 않습니다.",
                    " 12点アンカーのため標準選手は固定です。",
                ));
            }
        }
        if t.mod_val < 0 {
            let mv = fmt_minus_int(t.mod_val);
            cap.push_str(&match self.lang {
                Lang::ZhTw => format!(" 改後值 {mv} 進入模組負值區抵銷原版保底。"),
                Lang::ZhCn => format!(" 改后值 {mv} 进入模组负值区抵消原版保底。"),
                Lang::En => format!(" Modded raw {mv} enters the Mod Negative Zone to offset vanilla's floor."),
                Lang::Ko => format!(" 모드 원값 {mv}가 모드 음수 구간에 들어가 원판 하한 보정을 상쇄합니다."),
                Lang::Ja => format!(" 変更値 {mv} がMod負値領域に入り原版の底上げを相殺します。"),
            });
        }
        if t.engine_capped {
            let mv = fmt_minus_int(t.mod_val);
            cap.push_str(&match self.lang {
                Lang::ZhTw => format!(" 模組輸出 {mv} 超過 100，FM 27.2.0 比賽引擎會先截斷至 100 再換算（超出部分僅在疲勞／非慣用位置扣分時緩衝）。"),
                Lang::ZhCn => format!(" 模组输出 {mv} 超过 100，FM 27.2.0 比赛引擎会先截断至 100 再换算（超出部分仅在疲劳／非惯用位置扣分时缓冲）。"),
                Lang::En => format!(" Modded raw {mv} exceeds 100: FM 27.2.0 caps non-foot values at 100 before curves (excess only buffers fatigue or out-of-position penalties)."),
                Lang::Ko => format!(" 모드 원값 {mv}가 100을 초과해 FM 27.2.0 매치 엔진이 환산 전 100으로 제한합니다 (초과분은 피로/비주포지션 페널티 완충에만 작용)."),
                Lang::Ja => format!(" 変更値 {mv} は100超過のため、FM 27.2.0 の試合エンジンが換算前に100へ制限します（超過分は疲労や適正外ペナルティの緩衝のみ）。"),
            });
        }
        if let Some(is_hi) = t.clamped
            && self.probe_fm != pivot_fm
        {
            let mv = fmt_minus_int(t.mod_val);
            cap.push_str(&match (self.lang, is_hi) {
                (Lang::ZhTw, true) => format!(" 已觸及上限 {mv}。"),
                (Lang::ZhTw, false) => format!(" 已觸及下限 {mv}。"),
                (Lang::ZhCn, true) => format!(" 已触及上限 {mv}。"),
                (Lang::ZhCn, false) => format!(" 已触及下限 {mv}。"),
                (Lang::En, true) => format!(" Clamped at upper limit {mv}."),
                (Lang::En, false) => format!(" Clamped at lower limit {mv}."),
                (Lang::Ko, true) => format!(" 상한 {mv}에 도달했습니다."),
                (Lang::Ko, false) => format!(" 하한 {mv}에 도달했습니다."),
                (Lang::Ja, true) => format!(" 上限 {mv} に達しました。"),
                (Lang::Ja, false) => format!(" 下限 {mv} に達しました。"),
            });
        }

        div()
            .flex_none()
            .rounded(u(10.))
            .bg(c(tok::SURFACE_SUBTLE))
            .border_1()
            .border_color(c(tok::LINE))
            .px(u(12.))
            .py(u(9.))
            .flex()
            .flex_col()
            .gap(u(6.))
            // Card header + probe slider
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap(u(10.))
                    .child(
                        div()
                            .text_size(u(13.))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(c(tok::INK))
                            .child(self.t("原版 VS 改後 · 換算過程", "原版 VS 改后 · 换算过程", "Vanilla vs Mod · Scaling Pipeline", "원판 VS 모드 · 환산 과정", "原版 VS 変更後 · 換算フロー")),
                    )
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(u(8.))
                            .child(
                                div()
                                    .text_size(u(11.5))
                                    .text_color(c(tok::MUTED))
                                    .child(self.t("試算球員分數", "试算球员分数", "Test Rating", "테스트 능력치", "試算スコア")),
                            )
                            .child(div().w(u(132.)).child(self.render_slider(
                                "probe-slider",
                                ActiveDrag::ProbeSlider,
                                probe_frac,
                                self.probe_slider_bounds.clone(),
                                cx,
                            )))
                            .child(
                                div()
                                    .w(u(36.))
                                    .text_right()
                                    .font_family(FONT_MONO)
                                    .text_size(u(12.))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(c(tok::INK))
                                    .child(match self.lang {
                                        Lang::ZhTw | Lang::ZhCn => format!("{} 分", self.probe_fm),
                                        Lang::En => format!("{}/20", self.probe_fm),
                                        Lang::Ko => format!("{}점", self.probe_fm),
                                        Lang::Ja => format!("{}点", self.probe_fm),
                                    }),
                            ),
                    ),
            )
            // Column headers
            .child(
                div()
                    .flex()
                    .items_end()
                    .gap(u(10.))
                    .child(div().w(u(36.)).flex_none())
                    .child(self.render_pipe_col_h(
                        self.t("球員顯示分", "球员显示分", "FM Rating", "표시 능력치", "表示スコア"),
                        self.t("分數×5 原始值", "分数×5 原始值", "Rating ×5 raw", "점수×5 원값", "スコア×5原値"),
                        None,
                        cx,
                    ))
                    .child(self.render_pipe_col_h(
                        self.t("模組調整後", "模组调整后", "Modded Raw", "모드 조정", "Mod調整後"),
                        &remap_sub,
                        None,
                        cx,
                    ))
                    .child(self.render_pipe_col_h(
                        self.t("第一關預壓", "第一关预压", "Stage 1", "1단계 압축", "第1段階"),
                        pre_sub,
                        Some(if info.gated() { "第一關預壓縮" } else { "豁免不壓縮" }),
                        cx,
                    ))
                    .child(self.render_pipe_col_h(
                        self.t("引擎實得", "引擎实得", "Engine Output", "엔진 실효치", "エンジン値"),
                        cur_sub,
                        Some("第二關曲線"),
                        cx,
                    )),
            )
            // Row 1: Modded
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(u(10.))
                    .child(
                        div()
                            .w(u(36.))
                            .flex_none()
                            .text_size(u(11.5))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(c(tok::PRIMARY))
                            .child(self.t("改後", "改后", "Mod", "모드", "変更")),
                    )
                    .child(self.render_pipe_cell(
                        match self.lang {
                            Lang::ZhTw | Lang::ZhCn => format!("{} 分 · {}", t.fm, t.raw),
                            Lang::En => format!("{} · raw {}", t.fm, t.raw),
                            Lang::Ko => format!("{}점 · {}", t.fm, t.raw),
                            Lang::Ja => format!("{}点 · {}", t.fm, t.raw),
                        },
                        false,
                        false,
                        false,
                    ))
                    .child(self.render_pipe_cell(
                        if t.engine_capped {
                            format!("{} → 100", fmt_minus_int(t.mod_val))
                        } else {
                            fmt_minus_int(t.mod_val)
                        },
                        false,
                        false,
                        false,
                    ))
                    .child(self.render_pipe_cell(
                        if info.gated() {
                            fmt_minus_int(t.m_pre)
                        } else {
                            self.t("原值直通", "原值直通", "Pass-through", "원값 직통", "そのまま").to_string()
                        },
                        false,
                        !info.gated(),
                        false,
                    ))
                    .child(self.render_pipe_cell(t.m_out.to_string(), false, false, true)),
            )
            // Row 2: Vanilla
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(u(10.))
                    .child(
                        div()
                            .w(u(36.))
                            .flex_none()
                            .text_size(u(11.5))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(c(tok::MUTED))
                            .child(self.t("原版", "原版", "Base", "원판", "原版")),
                    )
                    .child(self.render_pipe_cell(
                        match self.lang {
                            Lang::ZhTw | Lang::ZhCn => format!("{} 分 · {}", t.fm, t.raw),
                            Lang::En => format!("{} · raw {}", t.fm, t.raw),
                            Lang::Ko => format!("{}점 · {}", t.fm, t.raw),
                            Lang::Ja => format!("{}点 · {}", t.fm, t.raw),
                        },
                        true,
                        false,
                        false,
                    ))
                    .child(self.render_pipe_cell(t.raw.to_string(), true, false, false))
                    .child(self.render_pipe_cell(
                        if info.gated() {
                            t.v_pre.to_string()
                        } else {
                            self.t("原值直通", "原值直通", "Pass-through", "원값 직통", "そのまま").to_string()
                        },
                        true,
                        !info.gated(),
                        false,
                    ))
                    .child(self.render_pipe_cell(t.v_out.to_string(), true, false, true)),
            )
            // Takeaway caption
            .child(self.render_rich_line("pipe-cap", &cap, tok::MUTED, 11.5, cx))
            .into_any_element()
    }

    fn render_pipe_col_h(
        &self,
        title: &'static str,
        sub: &str,
        tip_key: Option<&'static str>,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        div()
            .flex_1()
            .min_w_0()
            .flex()
            .flex_col()
            .gap(u(1.))
            .child(
                div()
                    .text_size(u(11.5))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(c(tok::INK))
                    .child(if let Some(k) = tip_key {
                        self.render_tip_term(format!("pipe-h-{k}"), k, title, true, cx)
                    } else {
                        div().child(title).into_any_element()
                    }),
            )
            .child(
                div()
                    .font_family(FONT_MONO)
                    .text_size(u(10.5))
                    .text_color(c(tok::MUTED))
                    .child(sub.to_string()),
            )
            .into_any_element()
    }

    fn render_pipe_cell(
        &self,
        val: String,
        vanilla: bool,
        muted_na: bool,
        is_out: bool,
    ) -> AnyElement {
        let (bg_col, border_col, fg_col, sz, fw) = if is_out && !vanilla {
            (tok::PRIMARY, tok::PRIMARY, tok::PRIMARY_INK, 15.0, FontWeight::BOLD)
        } else if is_out && vanilla {
            (tok::FILL, tok::LINE, tok::INK, 13.5, FontWeight::SEMIBOLD)
        } else if vanilla {
            (tok::SURFACE_SUBTLE, tok::LINE, tok::GHOST_INK, 12.5, FontWeight::MEDIUM)
        } else {
            (tok::SURFACE, tok::LINE, tok::INK, 13.0, FontWeight::SEMIBOLD)
        };
        div()
            .flex_1()
            .min_w_0()
            .h(u(28.))
            .rounded(u(6.))
            .bg(c(bg_col))
            .border_1()
            .border_color(c(border_col))
            .flex()
            .items_center()
            .justify_center()
            .when(!muted_na, |d| d.font_family(FONT_MONO))
            .text_size(u(if muted_na { 11.0 } else { sz }))
            .font_weight(if muted_na { FontWeight::NORMAL } else { fw })
            .text_color(c(if muted_na { tok::SUBTLE } else { fg_col }))
            .child(val)
            .into_any_element()
    }

    fn render_comparator_section(&self, cx: &mut Context<Self>) -> AnyElement {
        let id = self.selected_id;
        let mode = self.compare_mode;
        let (pivot_fm, pivot_raw) = self.active_pivot(id);
        let pivot_raw_i = pivot_raw.round() as i32;

        let body = if mode == CompareMode::Curve {
            let mut v_pts = [0i32; 20];
            let mut m_pts = [0i32; 20];
            for fm in 1..=20 {
                let tr = trace_attr(&self.config, id, fm);
                v_pts[(fm - 1) as usize] = tr.v_out;
                m_pts[(fm - 1) as usize] = tr.m_out;
            }
            let data = EngineCurveData {
                vanilla_pts: v_pts,
                mod_pts: m_pts,
                axis_max: axis_max(id),
                probe_fm: self.probe_fm,
                anchor_fm: pivot_fm,
                lang: self.lang,
            };
            div()
                .w_full()
                .h(u(154.))
                .rounded(u(7.))
                .border_1()
                .border_color(c(tok::LINE))
                .overflow_hidden()
                .child(render_engine_curve(data))
                .into_any_element()
        } else {
            let engine_mode = mode == CompareMode::Engine;
            let foot = is_foot_attr(id);
            let max_val = if engine_mode {
                axis_max(id) as f64
            } else if foot {
                26.0
            } else {
                20.0
            };
            let anchor_val = if engine_mode {
                eval_engine(id, pivot_raw_i) as f64
            } else {
                pivot_fm as f64
            };
            let anchor_frac = (anchor_val / max_val).clamp(0.0, 1.0) as f32;
            let anchor_near_right = anchor_frac > 0.82;
            let mv = max_val as i32;
            let tiers: [(i32, &str); 4] = [
                (8, self.t("弱項球員", "弱项球员", "Weak", "약점 선수", "苦手選手")),
                (12, self.t("一般球員", "普通球员", "Average", "평균 선수", "標準選手")),
                (18, self.t("頂級球星", "顶级球星", "Elite", "최정상급", "トップ選手")),
                (20, self.t("世界級", "世界级", "World Class", "월드클래스", "世界クラス")),
            ];

            div()
                .w_full()
                .h(u(154.))
                .flex()
                .flex_col()
                // Axis row
                .child(
                    div()
                        .h(u(18.))
                        .flex()
                        .items_center()
                        .child(div().w(u(110.)).flex_none())
                        .child(
                            div()
                                .flex_1()
                                .relative()
                                .h_full()
                                .text_size(u(10.5))
                                .text_color(c(tok::MUTED))
                                .child(div().absolute().left_0().child("0"))
                                .when(!anchor_near_right, |ax| {
                                    ax.child(
                                        div()
                                            .absolute()
                                            .left(gpui::relative(anchor_frac))
                                            .ml(u(-26.))
                                            .font_weight(FontWeight::SEMIBOLD)
                                            .text_color(c(tok::PRIMARY))
                                            .child(if engine_mode {
                                                let av = anchor_val as i32;
                                                match self.lang {
                                                    Lang::ZhTw => format!("{pivot_fm} 分錨點 {av}"),
                                                    Lang::ZhCn => format!("{pivot_fm} 分锚点 {av}"),
                                                    Lang::En => format!("Anchor {pivot_fm} → {av}"),
                                                    Lang::Ko => format!("{pivot_fm}점 기준 {av}"),
                                                    Lang::Ja => format!("{pivot_fm}点基準 {av}"),
                                                }
                                            } else {
                                                match self.lang {
                                                    Lang::ZhTw => format!("{pivot_fm} 分錨點"),
                                                    Lang::ZhCn => format!("{pivot_fm} 分锚点"),
                                                    Lang::En => format!("Anchor {pivot_fm}"),
                                                    Lang::Ko => format!("{pivot_fm}점 기준점"),
                                                    Lang::Ja => format!("{pivot_fm}点基準"),
                                                }
                                            }),
                                    )
                                    .child(
                                        div()
                                            .absolute()
                                            .right_0()
                                            .child(match self.lang {
                                                Lang::ZhTw | Lang::ZhCn => format!("上限 {mv}"),
                                                Lang::En => format!("Max {mv}"),
                                                Lang::Ko => format!("최대 {mv}"),
                                                Lang::Ja => format!("上限 {mv}"),
                                            }),
                                    )
                                })
                                .when(anchor_near_right, |ax| {
                                    ax.child(
                                        div()
                                            .absolute()
                                            .right_0()
                                            .font_weight(FontWeight::SEMIBOLD)
                                            .text_color(c(tok::PRIMARY))
                                            .child(match self.lang {
                                                Lang::ZhTw => format!("{pivot_fm} 分錨點 · 上限 {mv}"),
                                                Lang::ZhCn => format!("{pivot_fm} 分锚点 · 上限 {mv}"),
                                                Lang::En => format!("Anchor {pivot_fm} · Max {mv}"),
                                                Lang::Ko => format!("{pivot_fm}점 기준 · 최대 {mv}"),
                                                Lang::Ja => format!("{pivot_fm}点基準 · 上限 {mv}"),
                                            }),
                                    )
                                }),
                        )
                        .child(div().w(u(148.)).flex_none()),
                )
                // 4 tier rows
                .children(tiers.into_iter().enumerate().map(|(idx, (fm, lbl))| {
                    let (v_num, m_num, is_capped) = if engine_mode {
                        let tr = trace_attr(&self.config, id, fm);
                        (tr.v_out as f64, tr.m_out as f64, tr.engine_capped)
                    } else {
                        (
                            fm as f64,
                            self.config.eval_feel_fm(id, fm as f64),
                            self.config.is_engine_capped_fm(id, fm as f64),
                        )
                    };
                    let d = m_num - v_num;
                    let v_frac = (v_num / max_val).clamp(0.0, 1.0) as f32;
                    let m_frac = (m_num / max_val).clamp(0.0, 1.0) as f32;
                    let bar_col = if d > 0.05 {
                        tok::BOOST
                    } else if d < -0.05 {
                        tok::NERF
                    } else {
                        tok::PRIMARY
                    };
                    let d_col = if is_capped || d > 0.05 {
                        tok::BOOST_INK
                    } else if d < -0.05 {
                        tok::NERF_INK
                    } else {
                        tok::SUBTLE
                    };
                    let main_val = if engine_mode {
                        format!("{}", m_num.round() as i32)
                    } else {
                        format!("{m_num:.1}")
                    };
                    let base_val = if engine_mode {
                        let vn = v_num.round() as i32;
                        match self.lang {
                            Lang::ZhTw | Lang::ZhCn => format!("原版 {vn}"),
                            Lang::En => format!("Base {vn}"),
                            Lang::Ko => format!("원판 {vn}"),
                            Lang::Ja => format!("原版 {vn}"),
                        }
                    } else {
                        match self.lang {
                            Lang::ZhTw | Lang::ZhCn => format!("原版 {fm}"),
                            Lang::En => format!("Base {fm}"),
                            Lang::Ko => format!("원판 {fm}"),
                            Lang::Ja => format!("原版 {fm}"),
                        }
                    };
                    let delta_s = if is_capped {
                        if engine_mode {
                            self.t("27.2 截斷", "27.2 截断", "capped", "상한 제한", "上限制限")
                                .to_string()
                        } else {
                            self.t("→20 截斷", "→20 截断", "→20 cap", "→20 제한", "→20 上限")
                                .to_string()
                        }
                    } else if d.abs() < 0.05 {
                        if fm == pivot_fm {
                            self.t("錨點不動", "锚点不动", "Pinned", "기준 고정", "固定").to_string()
                        } else {
                            String::new()
                        }
                    } else if engine_mode {
                        if d > 0.0 {
                            format!("+{}", d.round() as i32)
                        } else {
                            format!("−{}", d.abs().round() as i32)
                        }
                    } else if d > 0.0 {
                        format!("+{d:.1}")
                    } else {
                        format!("−{:.1}", d.abs())
                    };

                    div()
                        .flex_1()
                        .flex()
                        .items_center()
                        .when(idx > 0, |row| row.border_t_1().border_color(c(tok::LINE)))
                        .child(
                            div()
                                .w(u(110.))
                                .flex_none()
                                .flex()
                                .items_baseline()
                                .gap(u(4.))
                                .child(
                                    div()
                                        .text_size(u(12.))
                                        .font_weight(FontWeight::SEMIBOLD)
                                        .text_color(c(if fm == pivot_fm { tok::PRIMARY } else { tok::INK }))
                                        .child(lbl),
                                )
                                .child(
                                    div()
                                        .text_size(u(11.))
                                        .text_color(c(tok::MUTED))
                                        .child(match self.lang {
                                            Lang::ZhTw | Lang::ZhCn => format!("{fm} 分"),
                                            Lang::En => format!("{fm}"),
                                            Lang::Ko => format!("{fm}점"),
                                            Lang::Ja => format!("{fm}点"),
                                        }),
                                ),
                        )
                        .child(
                            div()
                                .flex_1()
                                .relative()
                                .h_full()
                                .flex()
                                .flex_col()
                                .justify_center()
                                .gap(u(3.))
                                // Anchor guide
                                .child(
                                    div()
                                        .absolute()
                                        .top_0()
                                        .bottom_0()
                                        .left(gpui::relative(anchor_frac.min(0.998)))
                                        .w(px(1.))
                                        .bg(ca(0x176B4644)),
                                )
                                .child(
                                    div()
                                        .h(u(5.))
                                        .w(gpui::relative(v_frac))
                                        .rounded_r(u(3.))
                                        .bg(c(tok::GHOST)),
                                )
                                .child(
                                    div()
                                        .h(u(10.))
                                        .w(gpui::relative(m_frac))
                                        .rounded_r(u(3.))
                                        .bg(c(bar_col)),
                                ),
                        )
                        .child(
                            div()
                                .w(u(148.))
                                .flex_none()
                                .pl(u(10.))
                                .flex()
                                .items_baseline()
                                .gap(u(4.))
                                .child(
                                    div()
                                        .font_family(FONT_MONO)
                                        .text_size(u(12.5))
                                        .font_weight(FontWeight::SEMIBOLD)
                                        .text_color(c(tok::INK))
                                        .child(main_val),
                                )
                                .child(
                                    div()
                                        .text_size(u(11.))
                                        .text_color(c(tok::MUTED))
                                        .child(base_val),
                                )
                                .when(!delta_s.is_empty(), |box_d| {
                                    box_d.child(
                                        div()
                                            .font_family(FONT_MONO)
                                            .text_size(u(11.))
                                            .font_weight(FontWeight::SEMIBOLD)
                                            .text_color(c(d_col))
                                            .child(delta_s),
                                    )
                                }),
                        )
                }))
                .into_any_element()
        };

        div()
            .flex_none()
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
                            .text_size(u(13.))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(c(tok::INK))
                            .child(self.t("四檔球員對照", "四档球员对照", "4-Tier Player Comparison", "4단계 선수 비교", "4段階選手比較")),
                    )
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(u(6.))
                            .text_size(u(11.))
                            .text_color(c(tok::MUTED))
                            .child(div().w(u(12.)).h(u(4.)).rounded(u(2.)).bg(c(tok::GHOST)))
                            .child(self.t("原版 FM27", "原版 FM27", "Vanilla FM27", "원판 FM27", "原版 FM27"))
                            .child(div().ml(u(4.)).w(u(12.)).h(u(8.)).rounded(u(2.)).bg(c(tok::PRIMARY)))
                            .child(self.t("目前設定", "当前设置", "Current", "현재 설정", "現在設定")),
                    )
                    .child(
                        div()
                            .p(u(2.))
                            .rounded(u(7.))
                            .bg(c(tok::FILL))
                            .flex()
                            .gap(u(2.))
                            .children(
                                [
                                    (CompareMode::Feel, self.t("體感", "体感", "Feel", "체감", "体感")),
                                    (CompareMode::Engine, self.t("引擎真實值", "引擎真实值", "Engine Real", "엔진 실효치", "エンジン値")),
                                    (CompareMode::Curve, self.t("曲線", "曲线", "Curve", "곡선", "曲線")),
                                ]
                                .into_iter()
                                .map(|(m, lbl)| {
                                    let on = mode == m;
                                    div()
                                        .id(SharedString::from(format!("cmp-m-{m:?}")))
                                        .px(u(8.))
                                        .py(u(3.))
                                        .rounded(u(5.))
                                        .text_size(u(11.))
                                        .cursor(CursorStyle::PointingHand)
                                        .when(on, |d| {
                                            d.bg(c(tok::SURFACE))
                                                .text_color(c(tok::PRIMARY))
                                                .font_weight(FontWeight::SEMIBOLD)
                                        })
                                        .when(!on, |d| d.text_color(c(tok::MUTED)))
                                        .on_click(cx.listener(move |this, _, _, cx| {
                                            this.compare_mode = m;
                                            cx.notify();
                                        }))
                                        .child(lbl)
                                }),
                            ),
                    ),
            )
            .child(body)
            .into_any_element()
    }

    fn render_controls_row(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let id = self.selected_id;
        let a = self.config.channel(id).remap.map(|r| r.a).unwrap_or(1.0);
        let (g_lo, g_hi) = gap_slider_range(id);
        let g_frac = ((a - g_lo) / (g_hi - g_lo)).clamp(0.0, 1.0) as f32;
        let balanced_a = self
            .balanced_baseline
            .channel(id)
            .remap
            .map(|r| r.a)
            .unwrap_or(1.0);
        let gap_col = if a > 1.001 {
            tok::BOOST_INK
        } else if a < 0.999 {
            tok::NERF_INK
        } else {
            tok::INK
        };
        let ch_rule = self.config.channel(id);
        let has_non_default_remap = ch_rule
            .remap
            .map(|r| !r.is_approx_eq(&RemapRule::default()))
            .unwrap_or(false);
        let (pivot_fm, pivot_raw) = self.active_pivot(id);
        let pivot_raw_i = pivot_raw.round() as i32;
        let anchor_raw = self.config.eval_channel_curve(id, pivot_raw);
        let anchor_fm = anchor_raw as f64 / 5.0;
        let anchor_tip_lbl = if pivot_fm == 20 {
            self.t("20 分錨點", "20 分锚点", "20-Point Anchor", "20점 기준점", "20点アンカー")
        } else {
            self.t("12 分錨點", "12 分锚点", "12-Point Anchor", "12점 기준점", "12点アンカー")
        };
        let ch_capped_top = self.config.is_engine_capped_fm(id, 20.0)
            || self.config.is_engine_capped_fm(id, 18.0);
        let gap_plain = if (a - 1.0).abs() < 0.002 {
            if has_non_default_remap {
                self.t(
                    "斜率維持 1.0×，但已調整位移或上下限。",
                    "斜率维持 1.0×，但已调整位移或上下限。",
                    "Slope 1.0× with custom offset/bounds. ",
                    "배율 1.0× (오프셋/상하한 조정됨). ",
                    "倍率 1.0×（オフセット／上限・下限を調整）。",
                )
                .to_string()
            } else {
                self.t("與原版 FM27 相同。", "与原版 FM27 相同。", "Matches vanilla FM27. ", "원판 FM27과 동일. ", "原版 FM27 と同等。").to_string()
            }
        } else if a > 1.0 {
            match self.lang {
                Lang::ZhTw => format!("差距放大為原版 {a:.2} 倍。"),
                Lang::ZhCn => format!("差距放大为原版 {a:.2} 倍。"),
                Lang::En => format!("Gap scaled to {a:.2}× vanilla. "),
                Lang::Ko => format!("격차가 원판의 {a:.2}배. "),
                Lang::Ja => format!("差を原版の{a:.2}倍に拡大。"),
            }
        } else {
            let pct = a * 100.0;
            match self.lang {
                Lang::ZhTw => format!("領先優勢僅保留原版 {pct:.0}%。"),
                Lang::ZhCn => format!("领先优势仅保留原版 {pct:.0}%。"),
                Lang::En => format!("Edge trimmed to {pct:.0}% of vanilla. "),
                Lang::Ko => format!("우위가 원판의 {pct:.0}%로 축소. "),
                Lang::Ja => format!("優位を原版の{pct:.0}%に抑制。"),
            }
        };
        let t18 = trace_attr(&self.config, id, 18);
        let t8 = trace_attr(&self.config, id, 8);
        let f18 = engine_effective_raw(id, self.config.eval_channel_curve(id, 90.0)) as f64 / 5.0;
        let f8 = engine_effective_raw(id, self.config.eval_channel_curve(id, 40.0)) as f64 / 5.0;
        let extreme_val = if is_speed_attr(id) { g_lo } else { g_hi };

        // Ensure mix slider bounds vector matches current channel's mix count
        let mixes = self.config.channel(id).mixes;
        while self.mix_slider_bounds.len() < mixes.len() {
            self.mix_slider_bounds.push(Rc::new(Cell::new(None)));
        }

        // Left: Gap slider column
        let left_ctl = div()
            .flex_1()
            .min_w_0()
            .flex()
            .flex_col()
            .gap(u(5.))
            .child(
                div()
                    .flex()
                    .items_baseline()
                    .justify_between()
                    .child(
                        div()
                            .text_size(u(13.))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(c(tok::INK))
                            .child(self.t("強弱差距放大倍率", "强弱差距放大倍率", "Gap Multiplier", "격차 배율", "実力差倍率")),
                    )
                    .child(
                        div()
                            .font_family(FONT_MONO)
                            .text_size(u(15.))
                            .font_weight(FontWeight::BOLD)
                            .text_color(c(gap_col))
                            .child(format!("×{a:.2}")),
                    ),
            )
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .items_baseline()
                    .gap_x(u(2.))
                    .text_size(u(11.5))
                    .text_color(c(tok::MUTED))
                    .child(
                        div()
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(c(tok::INK))
                            .child(gap_plain),
                    )
                    .child(self.render_tip_term(
                        "ctl-anchor",
                        "12 分錨點",
                        anchor_tip_lbl,
                        false,
                        cx,
                    ))
                    .child(if anchor_raw == pivot_raw_i {
                        if pivot_fm == 20 {
                            self.t(
                                "的頂級球星固定在上限。",
                                "的顶级球星固定在上限。",
                                " stays pinned at top.",
                                " 최상위 선수는 상한 고정.",
                                "のトップ選手は上限固定。",
                            )
                            .to_string()
                        } else {
                            self.t(
                                "的一般球員永遠不動。",
                                "的普通球员永远不动。",
                                " stays fixed.",
                                " 평균 선수는 고정.",
                                "の標準選手は固定。",
                            )
                            .to_string()
                        }
                    } else if pivot_fm == 20 {
                        match self.lang {
                            Lang::ZhTw => format!("的頂級球星目前移至 {anchor_fm:.1} 分。"),
                            Lang::ZhCn => format!("的顶级球星当前移至 {anchor_fm:.1} 分。"),
                            Lang::En => format!(" currently shifts to {anchor_fm:.1}."),
                            Lang::Ko => format!(" 최상위 선수가 현재 {anchor_fm:.1}로 이동."),
                            Lang::Ja => format!("のトップ選手は現在 {anchor_fm:.1} へ移動。"),
                        }
                    } else {
                        match self.lang {
                            Lang::ZhTw => format!("的一般球員目前移至 {anchor_fm:.1} 分。"),
                            Lang::ZhCn => format!("的普通球员当前移至 {anchor_fm:.1} 分。"),
                            Lang::En => format!(" currently shifts to {anchor_fm:.1}."),
                            Lang::Ko => format!(" 평균 선수가 현재 {anchor_fm:.1}로 이동."),
                            Lang::Ja => format!("の標準選手は現在 {anchor_fm:.1} へ移動。"),
                        }
                    }),
            )
            .child(self.render_slider(
                "gap-slider",
                ActiveDrag::GapSlider,
                g_frac,
                self.gap_slider_bounds.clone(),
                cx,
            ))
            // Quick snap buttons
            .child(
                div()
                    .flex()
                    .justify_between()
                    .text_size(u(11.))
                    .text_color(c(tok::MUTED))
                    .child(self.render_snap_btn(
                        "snap-van",
                        self.t("原版 (1.0×)", "原版 (1.0×)", "Vanilla (1.0×)", "원판 (1.0×)", "原版 (1.0×)"),
                        1.0,
                        cx,
                    ))
                    .when((balanced_a - 1.0).abs() > 0.005, |d| {
                        d.child(self.render_snap_btn(
                            "snap-balanced",
                            self.t("均衡預設", "均衡默认", "Balanced", "권장값", "推奨値"),
                            balanced_a,
                            cx,
                        ))
                    })
                    .child(self.render_snap_btn(
                        "snap-ext",
                        self.t("極致", "极致", "Max", "최대", "最大"),
                        extreme_val,
                        cx,
                    )),
            )
            .child(
                div()
                    .mt(u(2.))
                    .p(u(8.))
                    .rounded(u(7.))
                    .bg(c(tok::RAIL))
                    .text_size(u(11.5))
                    .line_height(u(16.5))
                    .text_color(c(tok::MUTED))
                    .child(match self.lang {
                        Lang::ZhTw => format!("18 分與 8 分球員在引擎裡差 {} 點（原版 {}）；體感差 {:.1} 分（原版 10.0）。", t18.m_out - t8.m_out, t18.v_out - t8.v_out, f18 - f8),
                        Lang::ZhCn => format!("18 分与 8 分球员在引擎里差 {} 点（原版 {}）；体感差 {:.1} 分（原版 10.0）。", t18.m_out - t8.m_out, t18.v_out - t8.v_out, f18 - f8),
                        Lang::En => format!("18 vs 8 engine gap: {} pts (base {}); feel gap: {:.1} (base 10.0).", t18.m_out - t8.m_out, t18.v_out - t8.v_out, f18 - f8),
                        Lang::Ko => format!("18점 대 8점 엔진 차: {}점 (원판 {}), 체감 차: {:.1}점 (원판 10.0).", t18.m_out - t8.m_out, t18.v_out - t8.v_out, f18 - f8),
                        Lang::Ja => format!("18点と8点のエンジン差：{}（原版{}）／体感差：{:.1}（原版10.0）。", t18.m_out - t8.m_out, t18.v_out - t8.v_out, f18 - f8),
                    }),
            )
            .when(ch_capped_top, |box_d| {
                box_d.child(
                    div()
                        .px(u(8.))
                        .py(u(6.))
                        .rounded(u(7.))
                        .bg(c(tok::BOOST_SOFT))
                        .border_1()
                        .border_color(c(tok::BOOST))
                        .text_size(u(11.))
                        .line_height(u(15.5))
                        .text_color(c(tok::BOOST_INK))
                        .child(self.t(
                            "FM 27.2.0 比賽引擎會將健康狀態下超過 100（20.0）的非雙腳屬性截斷至 100；超出部分僅在疲勞或非慣用位置扣分時緩衝。",
                            "FM 27.2.0 比赛引擎会将健康状态下超过 100（20.0）的非双脚属性截断至 100；超出部分仅在疲劳或非惯用位置扣分时缓冲。",
                            "FM 27.2.0 caps fresh non-foot outputs above 100 (20.0) down to 100 before match curves; excess only buffers fatigue or out-of-position penalties.",
                            "FM 27.2.0 매치 엔진은 정상 상태에서 양발 외 능력치 100 (20.0) 초과분을 100으로 제한합니다 (초과분은 피로/비주포지션 페널티 완충에만 작용).",
                            "FM 27.2.0 の試合エンジンは両足以外で100（20.0）超の出力を換算前に100へ制限します（超過分は疲労・適正外ペナルティの緩衝のみ）。",
                        )),
                )
            });

        // Right: Mix control column
        let right_ctl = if mixes.is_empty() {
            let feeds = self.config.feeds_channels(id);
            let no_feeds = feeds.is_empty();
            let name = attr_name(id, self.lang);
            div()
                .flex_1()
                .min_w_0()
                .flex()
                .flex_col()
                .gap(u(5.))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .justify_between()
                        .child(
                            div()
                                .text_size(u(13.))
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(c(tok::INK))
                                .child(self.t("關聯屬性互相幫助", "关联属性互相帮助", "Linked Attributes", "연계 속성 융합", "連動能力ブレンド")),
                        )
                        .child(
                            div()
                                .id("btn-enable-mix")
                                .text_size(u(11.))
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(c(tok::PRIMARY))
                                .cursor(CursorStyle::PointingHand)
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.commit_active_edit_buffer();
                                    this.add_mix_query.clear();
                                    this.modal = Some(OpenModal::AddMixSource);
                                    cx.notify();
                                }))
                                .child(self.t("+ 新增來源", "+ 新增来源", "+ Add Source", "+ 소스 추가", "+ 連動元を追加")),
                        ),
                )
                .child(
                    div()
                        .text_size(u(11.5))
                        .text_color(c(tok::MUTED))
                        .child(match self.lang {
                            Lang::ZhTw => format!("{name}目前只看本身數值，沒有其他屬性匯入。"),
                            Lang::ZhCn => format!("{name}当前只看本身数值，没有其他属性汇入。"),
                            Lang::En => format!("{name} uses only its own rating with no incoming attribute mix."),
                            Lang::Ko => format!("{name}은 다른 속성 연계 없이 본래 값만 사용합니다."),
                            Lang::Ja => format!("{name}は他能力の連動なしで自身の値のみを使用します。"),
                        }),
                )
                .when(!no_feeds, |d| {
                    d.child(
                        div()
                            .text_size(u(11.5))
                            .text_color(c(tok::MUTED))
                            .child(self.t(
                                "不過它會幫助這些屬性（點擊即可跳轉調整）：",
                                "不过它会帮助这些属性（点击即可跳转调整）：",
                                "However, it feeds into these attributes (click to jump):",
                                "대신 아래 속성에 도움을 줍니다 (클릭해 이동):",
                                "一方で以下の能力へ寄与します（クリックで移動）：",
                            )),
                    )
                    .child(
                        div()
                            .flex()
                            .flex_wrap()
                            .gap(u(4.))
                            .children(feeds.into_iter().map(|(dst, w)| {
                                div()
                                    .id(SharedString::from(format!("feed-jump-{dst}")))
                                    .px(u(8.))
                                    .py(u(2.))
                                    .rounded(u(999.))
                                    .bg(c(tok::SURFACE))
                                    .border_1()
                                    .border_color(c(tok::LINE_STRONG))
                                    .hover(|s| s.border_color(c(tok::PRIMARY)).text_color(c(tok::PRIMARY)))
                                    .text_size(u(11.))
                                    .text_color(c(tok::INK))
                                    .cursor(CursorStyle::PointingHand)
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        this.select_attr(dst);
                                        cx.notify();
                                    }))
                                    .child(format!("{} {:.1}%", attr_name(dst, self.lang), w * 100.0))
                            })),
                    )
                })
                .when(no_feeds, |d| {
                    d.child(
                        div()
                            .p(u(8.))
                            .rounded(u(7.))
                            .bg(c(tok::RAIL))
                            .text_size(u(11.5))
                            .text_color(c(tok::MUTED))
                            .child(self.t(
                                "此屬性目前不參與任何融合；可直接調整左側差距倍率，或點右上「+ 新增來源」建立自訂融合。",
                                "此属性当前不参与任何融合；可直接调整左侧差距倍率，或点右上「+ 新增来源」建立自订融合。",
                                "Not part of any mix yet; adjust the Gap slider on the left or click \"+ Add Source\" to blend attributes.",
                                "아직 연계가 설정되지 않았습니다. 왼쪽 배율을 조정하거나 \"+ 소스 추가\"로 연계를 만드세요.",
                                "現在ブレンドには未参加です。左の倍率を調整するか右上の「+ 連動元を追加」で連動を作成できます。",
                            )),
                    )
                })
        } else {
            let sum = self.config.channel(id).mix_weight_sum();
            let help = self.config.help_share(id);
            let help_pct = if sum > 1e-6 { help / sum * 100.0 } else { 0.0 };
            let help_frac = (help / 0.80).clamp(0.0, 1.0) as f32;
            let off_sum = (sum - 1.0).abs() > 0.002;
            let unblended_12 =
                engine_effective_raw(id, self.config.eval_channel_curve(id, 60.0)) as f64 / 5.0;
            let ex_raw = self.config.help_example_12_18(id);
            let ex_val = if !is_foot_attr(id) {
                ex_raw.min(20.0)
            } else {
                ex_raw
            };

            div()
                .flex_1()
                .min_w_0()
                .flex()
                .flex_col()
                .gap(u(4.))
                .min_h_0()
                .child(
                    div()
                        .flex()
                        .items_baseline()
                        .justify_between()
                        .child(
                            div()
                                .text_size(u(13.))
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(c(tok::INK))
                                .child(self.t("關聯屬性互相幫助", "关联属性互相帮助", "Linked Attributes", "연계 속성 융합", "連動能力ブレンド")),
                        )
                        .child(
                            div()
                                .font_family(FONT_MONO)
                                .text_size(u(12.))
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(c(tok::PRIMARY))
                                .child(match self.lang {
                                    Lang::ZhTw => format!("關聯占 {help_pct:.1}%"),
                                    Lang::ZhCn => format!("关联占 {help_pct:.1}%"),
                                    Lang::En => format!("Linked {help_pct:.1}%"),
                                    Lang::Ko => format!("연계 {help_pct:.1}%"),
                                    Lang::Ja => format!("連動 {help_pct:.1}%"),
                                }),
                        ),
                )
                .child(self.render_slider(
                    "help-slider",
                    ActiveDrag::HelpShareSlider,
                    help_frac,
                    self.help_slider_bounds.clone(),
                    cx,
                ))
                .child(
                    div()
                        .id("mix-list-scroll")
                        .flex_1()
                        .min_h_0()
                        .overflow_y_scroll()
                        .track_scroll(&self.mix_scroll)
                        .flex()
                        .flex_col()
                        .gap(u(2.))
                        .children(mixes.iter().enumerate().map(|(idx, m)| {
                            let is_self = m.src == id;
                            let lbl = if is_self {
                                let nm = attr_name(m.src, self.lang);
                                match self.lang {
                                    Lang::ZhTw | Lang::ZhCn => format!("{nm}（本身）"),
                                    Lang::En => format!("{nm} (self)"),
                                    Lang::Ko => format!("{nm} (본인)"),
                                    Lang::Ja => format!("{nm}（自身）"),
                                }
                            } else {
                                attr_name(m.src, self.lang)
                            };
                            let bcell = self.mix_slider_bounds[idx].clone();
                            let src_id = m.src;
                            div()
                                .flex()
                                .items_center()
                                .gap(u(6.))
                                .h(u(22.))
                                .child(
                                    div()
                                        .w(u(90.))
                                        .flex_none()
                                        .text_size(u(11.))
                                        .when(is_self, |d| d.font_weight(FontWeight::SEMIBOLD))
                                        .text_color(c(tok::INK))
                                        .child(lbl),
                                )
                                .child(div().flex_1().child(self.render_slider(
                                    format!("mix-sl-{idx}"),
                                    ActiveDrag::MixWeight(idx),
                                    m.weight as f32,
                                    bcell,
                                    cx,
                                )))
                                .child(
                                    div()
                                        .w(u(40.))
                                        .flex_none()
                                        .text_right()
                                        .font_family(FONT_MONO)
                                        .text_size(u(11.))
                                        .text_color(c(tok::INK))
                                        .child(format!("{:.1}%", m.weight * 100.0)),
                                )
                                .child(if !is_self {
                                    div()
                                        .id(SharedString::from(format!("mix-rm-{src_id}")))
                                        .w(u(16.))
                                        .h(u(16.))
                                        .flex_none()
                                        .rounded(u(4.))
                                        .flex()
                                        .items_center()
                                        .justify_center()
                                        .text_size(u(11.))
                                        .text_color(c(tok::SUBTLE))
                                        .hover(|s| s.bg(c(tok::FILL)).text_color(c(tok::BOOST_INK)))
                                        .cursor(CursorStyle::PointingHand)
                                        .on_click(cx.listener(move |this, _, _, cx| {
                                            this.action_remove_mix_source(src_id, cx);
                                        }))
                                        .child("×")
                                        .into_any_element()
                                } else {
                                    div().w(u(16.)).flex_none().into_any_element()
                                })
                        })),
                )
                .child(
                    div()
                        .flex_none()
                        .flex()
                        .items_center()
                        .justify_between()
                        .gap(u(6.))
                        .text_size(u(11.))
                        .child(
                            div()
                                .text_color(c(if off_sum { tok::BOOST_INK } else { tok::MUTED }))
                                .when(off_sum, |d| d.font_weight(FontWeight::SEMIBOLD))
                                .child(if off_sum {
                                    let spct = sum * 100.0;
                                    match (self.lang, sum > 1.0) {
                                        (Lang::ZhTw, true) => format!("合計 {spct:.1}%，手感會虛高"),
                                        (Lang::ZhTw, false) => format!("合計 {spct:.1}%，手感會偏低"),
                                        (Lang::ZhCn, true) => format!("合计 {spct:.1}%，手感会虚高"),
                                        (Lang::ZhCn, false) => format!("合计 {spct:.1}%，手感会偏低"),
                                        (Lang::En, true) => format!("Sum {spct:.1}% (inflated)"),
                                        (Lang::En, false) => format!("Sum {spct:.1}% (reduced)"),
                                        (Lang::Ko, true) => format!("합계 {spct:.1}% (과대 평가)"),
                                        (Lang::Ko, false) => format!("합계 {spct:.1}% (과소 평가)"),
                                        (Lang::Ja, true) => format!("合計 {spct:.1}%（高め）"),
                                        (Lang::Ja, false) => format!("合計 {spct:.1}%（低め）"),
                                    }
                                } else {
                                    match self.lang {
                                        Lang::ZhTw => format!("合計 100.0% · 本身 12（不融合 {unblended_12:.1}）＋關聯 18 → {ex_val:.1}"),
                                        Lang::ZhCn => format!("合计 100.0% · 本身 12（不融合 {unblended_12:.1}）＋关联 18 → {ex_val:.1}"),
                                        Lang::En => format!("Sum 100.0% · Self 12 ({unblended_12:.1} unblended) + Linked 18 → {ex_val:.1}"),
                                        Lang::Ko => format!("합계 100.0% · 본인 12 (비연계 {unblended_12:.1}) + 연계 18 → {ex_val:.1}"),
                                        Lang::Ja => format!("合計 100.0% · 自身12（非連動 {unblended_12:.1}）＋連動18 → {ex_val:.1}"),
                                    }
                                }),
                        )
                        .child(
                            div()
                                .flex()
                                .gap(u(8.))
                                .when(off_sum, |d| {
                                    d.child(
                                        div()
                                            .id("btn-norm-mix")
                                            .font_weight(FontWeight::SEMIBOLD)
                                            .text_color(c(tok::PRIMARY))
                                            .cursor(CursorStyle::PointingHand)
                                            .on_click(cx.listener(|this, _, _, cx| {
                                                if this.config.channel(this.selected_id).mix_weight_sum() <= 1e-6 {
                                                    this.set_toast(
                                                        ToastKind::Warning,
                                                        this.t(
                                                            "目前所有比重皆為 0%，無法等比例平衡（請先拉高任一來源或點右側 × 移除）",
                                                            "当前所有占比均为 0%，无法等比例平衡（请先调高任一来源或点右侧 × 移除）",
                                                            "All mix weights are 0% and cannot be normalized proportionally (raise any weight or remove sources first)",
                                                            "모든 연계 비중이 0%라 정규화할 수 없습니다 (임의의 가중치를 높이거나 ×로 제거하세요)",
                                                            "すべての配合比率が 0% のため正規化できません（いずれかの値を上げるか × で削除してください）",
                                                        ),
                                                        None,
                                                    );
                                                } else {
                                                    this.push_undo();
                                                    let _ = this
                                                        .config
                                                        .ensure_channel(this.selected_id)
                                                        .normalize_mixes();
                                                    this.set_toast(
                                                        ToastKind::Success,
                                                        this.t(
                                                            "已將所有比重等比例平衡為合計 100%",
                                                            "已将所有比重等比例平衡为合计 100%",
                                                            "Normalized all mix weights proportionally to 100%",
                                                            "모든 연계 가중치를 합계 100%로 정규화했습니다",
                                                            "すべての連動比率を合計100%へ正規化しました",
                                                        ),
                                                        None,
                                                    );
                                                }
                                                cx.notify();
                                            }))
                                            .child(self.t("平衡 100%", "平衡 100%", "Normalize", "100% 맞춤", "100%正規化")),
                                    )
                                })
                                .child(
                                    div()
                                        .id("btn-add-mix")
                                        .font_weight(FontWeight::SEMIBOLD)
                                        .text_color(c(tok::PRIMARY))
                                        .cursor(CursorStyle::PointingHand)
                                        .on_click(cx.listener(|this, _, _, cx| {
                                            this.commit_active_edit_buffer();
                                            this.add_mix_query.clear();
                                            this.modal = Some(OpenModal::AddMixSource);
                                            cx.notify();
                                        }))
                                        .child(self.t("+ 新增", "+ 新增", "+ Add", "+ 추가", "+ 追加")),
                                ),
                        ),
                )
        };

        div()
            .flex_1()
            .min_h_0()
            .pt(u(8.))
            .border_t_1()
            .border_color(c(tok::LINE))
            .flex()
            .gap(u(16.))
            .child(left_ctl)
            .child(right_ctl)
            .into_any_element()
    }

    fn render_snap_btn(
        &self,
        id: &'static str,
        label: &'static str,
        target_a: f64,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        div()
            .id(id)
            .cursor(CursorStyle::PointingHand)
            .hover(|s| s.text_color(c(tok::PRIMARY)))
            .on_click(cx.listener(move |this, _, _, cx| {
                this.push_undo();
                let safe_lo = engine_attr(this.selected_id).tier.safe_lo();
                this.config
                    .set_gap_a(this.selected_id, target_a, safe_lo, &this.balanced_baseline);
                this.active_preset = None;
                cx.notify();
            }))
            .child(label)
            .into_any_element()
    }

    /* ---------- Bottom Action Bar (52px) ---------- */

    fn render_bottom_bar(&self, cx: &mut Context<Self>) -> AnyElement {
        let dirty = !self.config.has_same_config(&self.saved_config);
        let ch_n = self.config.active_channel_count();
        let r_n = self.config.active_rule_count();
        let scope_changed = self.config.scope != self.baseline_config.scope;
        let prof_edited = self.active_profile_id.is_some()
            && (self.config.modified_channel_count(&self.baseline_config) > 0 || scope_changed);

        let badge_txt = match &self.fm27_info {
            Some(info) => {
                let src = match info.source {
                    Fm27DetectSource::Steam => "Steam",
                    Fm27DetectSource::Epic => "Epic",
                    Fm27DetectSource::Xbox => "Xbox",
                    Fm27DetectSource::DriveScan => self.t("本機", "本机", "Local", "로컬", "ローカル"),
                    Fm27DetectSource::Manual => self.t("已指定", "已指定", "Custom", "수동", "手動"),
                };
                match self.lang {
                    Lang::ZhTw => format!("已自動偵測 FM27 ({src})"),
                    Lang::ZhCn => format!("已自动检测 FM27 ({src})"),
                    Lang::En => format!("FM27 Detected ({src})"),
                    Lang::Ko => format!("FM27 자동 감지 ({src})"),
                    Lang::Ja => format!("FM27 検出済 ({src})"),
                }
            }
            None => self.t(
                "點此指定 FM27 路徑",
                "点此指定 FM27 路径",
                "Click to locate FM27",
                "FM27 경로 지정",
                "FM27 フォルダを指定",
            ).to_string(),
        };

        let status_prefix = if let Some(ref nm) = self.active_profile_name {
            match (self.lang, prof_edited) {
                (Lang::ZhTw, true) => format!("方案「{nm}」（已修改）"),
                (Lang::ZhTw, false) => format!("方案「{nm}」"),
                (Lang::ZhCn, true) => format!("方案「{nm}」（已修改）"),
                (Lang::ZhCn, false) => format!("方案「{nm}」"),
                (Lang::En, true) => format!("Profile \"{nm}\" (edited)"),
                (Lang::En, false) => format!("Profile \"{nm}\""),
                (Lang::Ko, true) => format!("프리셋 \"{nm}\" (수정됨)"),
                (Lang::Ko, false) => format!("프리셋 \"{nm}\""),
                (Lang::Ja, true) => format!("プリセット「{nm}」（編集済）"),
                (Lang::Ja, false) => format!("プリセット「{nm}」"),
            }
        } else if ch_n == 0 && dirty {
            self.t(
                "已選原版關閉（尚未部署至 FM27）",
                "已选原版关闭（尚未部署至 FM27）",
                "Mod off selected (pending deploy)",
                "모드 끄기 선택됨 (FM27 미배포)",
                "Mod オフ選択中（FM27 未反映）",
            ).to_string()
        } else if dirty {
            self.t("有變更尚未匯出", "有变更尚未导出", "Unsaved changes", "내보내지 않은 변경 있음", "未出力の変更あり").to_string()
        } else if !self.has_deployed_or_exported {
            self.t("尚未部署至 FM27", "尚未部署至 FM27", "Ready to deploy", "FM27 배포 대기 중", "FM27 未導入").to_string()
        } else if ch_n == 0 {
            self.t(
                "模組停用（levers.cfg 為空）",
                "模组停用（levers.cfg 为空）",
                "Mod off (empty levers.cfg)",
                "모드 비활성화 (levers.cfg 비어 있음)",
                "Mod無効（空の levers.cfg）",
            ).to_string()
        } else {
            self.t("levers.cfg 已是最新", "levers.cfg 已是最新", "levers.cfg up to date", "levers.cfg 최신 상태", "levers.cfg 最新").to_string()
        };
        let counts = match self.lang {
            Lang::ZhTw => format!("{ch_n} 個通道、{r_n} 條規則"),
            Lang::ZhCn => format!("{ch_n} 个通道、{r_n} 条规则"),
            Lang::En => format!("{ch_n} channels, {r_n} rules"),
            Lang::Ko => format!("{ch_n}개 채널 · {r_n}개 규칙"),
            Lang::Ja => format!("{ch_n}ch・{r_n}ルール"),
        };
        let mut status_line = format!("{status_prefix} · {counts}");
        if ch_n > 0 && self.config.scope == MatchScope::WatchedOnly {
            status_line.push_str(&format!(
                " · {}",
                match_scope_short_badge(MatchScope::WatchedOnly, self.lang)
            ));
        }
        if self.active_profile_name.is_some() && dirty {
            let unexp = self.t("尚未匯出", "尚未导出", "not exported", "미내보냄", "未出力");
            status_line.push_str(&format!(" · {unexp}"));
        }

        div()
            .flex_none()
            .h(u(52.))
            .w_full()
            .px(u(14.))
            .bg(c(tok::SURFACE))
            .border_t_1()
            .border_color(c(tok::LINE))
            .flex()
            .items_center()
            .justify_between()
            .gap(u(12.))
            // Left: FM27 badge + status
            .child(
                div()
                    .flex_1()
                    .flex()
                    .items_center()
                    .gap(u(10.))
                    .min_w_0()
                    .overflow_hidden()
                    .child(
                        div()
                            .id("fm27-detect-badge")
                            .flex_none()
                            .px(u(10.))
                            .py(u(4.))
                            .rounded(u(999.))
                            .bg(c(if self.fm27_info.is_some() {
                                tok::PRIMARY_SOFT
                            } else {
                                tok::BOOST_SOFT
                            }))
                            .text_color(c(if self.fm27_info.is_some() {
                                tok::PRIMARY
                            } else {
                                tok::BOOST_INK
                            }))
                            .text_size(u(12.))
                            .font_weight(FontWeight::SEMIBOLD)
                            .whitespace_nowrap()
                            .flex()
                            .items_center()
                            .gap(u(6.))
                            .cursor(CursorStyle::PointingHand)
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.commit_active_edit_buffer();
                                this.modal = Some(OpenModal::DeployConfirm(this.config.scope));
                                cx.notify();
                            }))
                            .child(
                                div()
                                    .w(u(7.))
                                    .h(u(7.))
                                    .rounded(u(999.))
                                    .bg(c(if self.fm27_info.is_some() {
                                        tok::PRIMARY
                                    } else {
                                        tok::BOOST
                                    })),
                            )
                            .child(badge_txt),
                    )
                    .child(
                        div()
                            .min_w_0()
                            .overflow_hidden()
                            .whitespace_nowrap()
                            .text_size(u(12.))
                            .text_color(c(if dirty { tok::BOOST_INK } else { tok::MUTED }))
                            .child(status_line),
                    ),
            )
            // Right: 匯入設定 | 匯出 levers.cfg | 部署至 FM27 | 輸出 Mod (.zip) | Aa 100%
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(u(7.))
                    .flex_none()
                    .child(self.render_bot_sec(
                        "bot-import",
                        self.t("匯入設定", "导入设置", "Import", "가져오기", "インポート"),
                        cx.listener(|this, _, _, cx| {
                            this.commit_active_edit_buffer();
                            this.profile_tab = ProfileTab::Import;
                            this.modal = Some(OpenModal::Profiles);
                            this.armed_delete_id = None;
                            cx.notify();
                        }),
                    ))
                    .child(self.render_bot_sec(
                        "bot-save-cfg",
                        self.t("匯出 levers.cfg", "导出 levers.cfg", "Export levers.cfg", "levers.cfg 내보내기", "levers.cfg出力"),
                        cx.listener(|this, _, _, cx| {
                            this.commit_active_edit_buffer();
                            this.action_export_cfg(cx);
                        }),
                    ))
                    .child(self.render_bot_sec(
                        "bot-deploy",
                        self.t("部署至 FM27", "部署至 FM27", "Deploy to FM27", "FM27 배포", "FM27へ導入"),
                        cx.listener(|this, _, _, cx| {
                            this.commit_active_edit_buffer();
                            this.modal = Some(OpenModal::DeployConfirm(this.config.scope));
                            cx.notify();
                        }),
                    ))
                    .child(
                        div()
                            .id("bot-zip")
                            .h(u(34.))
                            .px(u(16.))
                            .rounded(u(7.))
                            .bg(c(tok::PRIMARY))
                            .hover(|s| s.bg(c(tok::PRIMARY_HOVER)))
                            .text_color(c(tok::PRIMARY_INK))
                            .text_size(u(12.5))
                            .font_weight(FontWeight::SEMIBOLD)
                            .whitespace_nowrap()
                            .flex()
                            .items_center()
                            .cursor(CursorStyle::PointingHand)
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.action_export_zip(cx);
                            }))
                            .child(self.t("輸出 Mod (.zip)", "导出 Mod (.zip)", "Export Mod (.zip)", "Mod (.zip) 내보내기", "Mod (.zip) 出力")),
                    )
                    .child(div().w(px(1.)).h(u(20.)).bg(c(tok::LINE)))
                    .child({
                        let eff_pct = (self.last_scale_out.effective_scale * 100.0).round() as i32;
                        let capped = self.last_scale_out.window_capped;
                        let zoom_open = self.modal == Some(OpenModal::ZoomPopover);
                        let tip_txt = zoom_pill_tooltip(self.lang);
                        let tip_font = self.lang.font();
                        let tip_scale = self.last_scale_out.effective_scale;
                        div()
                            .id("bot-zoom")
                            .h(u(34.))
                            .px(u(10.))
                            .rounded(u(7.))
                            .bg(c(if zoom_open {
                                tok::PRIMARY_SOFT
                            } else {
                                tok::SURFACE
                            }))
                            .border_1()
                            .border_color(c(if zoom_open {
                                tok::PRIMARY
                            } else if capped {
                                tok::BOOST
                            } else {
                                tok::LINE_STRONG
                            }))
                            .hover(|s| s.border_color(c(tok::PRIMARY)))
                            .text_size(u(12.))
                            .whitespace_nowrap()
                            .flex()
                            .items_center()
                            .gap(u(4.))
                            .cursor(CursorStyle::PointingHand)
                            .tooltip(move |_window, cx| {
                                AnyView::from(cx.new(|_| ZoomPillTooltip {
                                    text: tip_txt,
                                    font: tip_font,
                                    scale: tip_scale,
                                }))
                            })
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.commit_active_edit_buffer();
                                this.modal = if this.modal == Some(OpenModal::ZoomPopover) {
                                    None
                                } else {
                                    Some(OpenModal::ZoomPopover)
                                };
                                cx.notify();
                            }))
                            .child(
                                div()
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(c(if zoom_open {
                                        tok::PRIMARY
                                    } else {
                                        tok::MUTED
                                    }))
                                    .child("Aa"),
                            )
                            .child(
                                div()
                                    .font_family(FONT_MONO)
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(c(if zoom_open {
                                        tok::PRIMARY
                                    } else if capped {
                                        tok::BOOST_INK
                                    } else {
                                        tok::INK
                                    }))
                                    .child(format!("{eff_pct}%")),
                            )
                            .when(capped, |d| {
                                d.child(
                                    div()
                                        .w(u(5.))
                                        .h(u(5.))
                                        .rounded(u(999.))
                                        .bg(c(tok::BOOST)),
                                )
                            })
                    }),
            )
            .into_any_element()
    }

    fn render_bot_sec(
        &self,
        id: &'static str,
        label: &'static str,
        handler: impl Fn(&gpui::ClickEvent, &mut Window, &mut gpui::App) + 'static,
    ) -> AnyElement {
        div()
            .id(id)
            .h(u(34.))
            .px(u(13.))
            .rounded(u(7.))
            .bg(c(tok::SURFACE))
            .border_1()
            .border_color(c(tok::LINE_STRONG))
            .hover(|s| s.border_color(c(tok::PRIMARY)).text_color(c(tok::PRIMARY)))
            .text_size(u(12.5))
            .font_weight(FontWeight::MEDIUM)
            .text_color(c(tok::INK))
            .whitespace_nowrap()
            .flex()
            .items_center()
            .cursor(CursorStyle::PointingHand)
            .on_click(handler)
            .child(label)
            .into_any_element()
    }
}

/* ---------- Windows IME / Text Input Handler ---------- */

impl EntityInputHandler for TunerApp {
    fn text_for_range(
        &mut self,
        range_utf16: Range<usize>,
        actual_range: &mut Option<Range<usize>>,
        _window: &mut Window,
        _cx: &mut Context<Self>,
    ) -> Option<String> {
        let s = self
            .editing
            .as_ref()
            .map(|e| e.buffer.as_str())
            .unwrap_or("");
        let start = utf16_offset_to_utf8(s, range_utf16.start);
        let end = utf16_offset_to_utf8(s, range_utf16.end).max(start);
        let actual_start = utf8_offset_to_utf16(s, start);
        let actual_end = utf8_offset_to_utf16(s, end);
        *actual_range = Some(actual_start..actual_end);
        Some(s[start..end].to_string())
    }

    fn selected_text_range(
        &mut self,
        _ignore_disabled_input: bool,
        _window: &mut Window,
        _cx: &mut Context<Self>,
    ) -> Option<UTF16Selection> {
        let range = self
            .editing
            .as_ref()
            .map(EditState::selected_range_utf16)
            .unwrap_or(0..0);
        Some(UTF16Selection {
            range,
            reversed: false,
        })
    }

    fn marked_text_range(&self, _window: &mut Window, _cx: &mut Context<Self>) -> Option<Range<usize>> {
        self.editing.as_ref().and_then(EditState::marked_range_utf16)
    }

    fn unmark_text(&mut self, _window: &mut Window, cx: &mut Context<Self>) {
        if let Some(ref mut ed) = self.editing {
            ed.unmark();
            cx.notify();
        }
    }

    fn replace_text_in_range(
        &mut self,
        range_utf16: Option<Range<usize>>,
        new_text: &str,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.replace_edit_range(range_utf16, new_text, false, None, cx);
    }

    fn replace_and_mark_text_in_range(
        &mut self,
        range_utf16: Option<Range<usize>>,
        new_text: &str,
        new_selected_range_utf16: Option<Range<usize>>,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.replace_edit_range(range_utf16, new_text, true, new_selected_range_utf16, cx);
    }

    fn bounds_for_range(
        &mut self,
        _range_utf16: Range<usize>,
        bounds: Bounds<Pixels>,
        _window: &mut Window,
        _cx: &mut Context<Self>,
    ) -> Option<Bounds<Pixels>> {
        let mut target = self.active_edit_bounds.get().unwrap_or(bounds);
        target.origin.x += spx(8., self.last_scale_out.effective_scale);
        Some(target)
    }

    fn character_index_for_point(
        &mut self,
        _point: Point<Pixels>,
        _window: &mut Window,
        _cx: &mut Context<Self>,
    ) -> Option<usize> {
        None
    }
}

/* ---------- Ctrl+ScrollWheel Deadzone Accumulator ---------- */

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ScrollZoomStep {
    None,
    In,
    Out,
}

fn advance_scroll_zoom_accum(accum: &mut f32, delta: ScrollDelta, scale: f32) -> ScrollZoomStep {
    let threshold = 40.0 * scale.max(0.5);
    let dy = match delta {
        ScrollDelta::Lines(p) => p.y * threshold,
        ScrollDelta::Pixels(p) => f32::from(p.y),
    };
    if !dy.is_finite() || dy == 0.0 {
        return ScrollZoomStep::None;
    }
    if (*accum > 0.0 && dy < 0.0) || (*accum < 0.0 && dy > 0.0) {
        *accum = 0.0;
    }
    *accum += dy;
    if *accum >= threshold {
        *accum = 0.0;
        ScrollZoomStep::In
    } else if *accum <= -threshold {
        *accum = 0.0;
        ScrollZoomStep::Out
    } else {
        ScrollZoomStep::None
    }
}

/* ---------- Root Render (3 Columns + Bottom Bar + Overlays) ---------- */

impl Render for TunerApp {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let vp = window.viewport_size();
        let vw: f32 = vp.width.into();
        let vh: f32 = vp.height.into();
        if vw > 0.0 && vh > 0.0 {
            self.window_size = (vw, vh);
        }
        let out = compute_scale(
            self.window_size.0,
            self.window_size.1,
            self.ui_zoom,
            self.auto_scale,
            self.last_rem_px,
            self.force_scale_immediate,
        );
        self.force_scale_immediate = false;
        window.set_rem_size(px(out.rem_px));
        self.last_rem_px = Some(out.rem_px);
        self.last_scale_out = out;

        let scroll_capture_app = cx.weak_entity();
        let ui_font = self.lang.font();

        div()
            .id("fm27-engine-tuner-root")
            .track_focus(&self.focus_handle)
            .size_full()
            .relative()
            .bg(c(tok::BG))
            .text_color(c(tok::INK))
            .font_family(ui_font)
            .flex()
            .flex_col()
            .on_key_down(cx.listener(Self::handle_key_down))
            .on_mouse_move(cx.listener(Self::handle_root_mouse_move))
            .on_mouse_up(MouseButton::Left, cx.listener(Self::handle_root_mouse_up))
            // Capture-phase Ctrl+ScrollWheel interceptor: runs before Bubble-phase
            // `overflow_y_scroll()` panes so Ctrl+Wheel zooms without scrolling panels.
            .child(
                canvas(
                    |_, _, _| (),
                    move |_, _, window, _cx| {
                        window.on_mouse_event(move |ev: &ScrollWheelEvent, phase, window, cx| {
                            if phase == DispatchPhase::Capture
                                && (ev.modifiers.control || ev.modifiers.platform)
                            {
                                let _ = scroll_capture_app.update(cx, |this, cx| {
                                    this.handle_root_scroll_wheel(ev, window, cx);
                                });
                            }
                        });
                    },
                )
                .absolute()
                .size_0(),
            )
            // Upper 3-column workspace (Col 1 Rail | Col 2 Workbench | Col 3 Unified-Scroll Dossier)
            .child(
                div()
                    .flex_1()
                    .min_h_0()
                    .w_full()
                    .flex()
                    .overflow_hidden()
                    .child(self.render_left_rail(cx))
                    .child(self.render_workbench(cx))
                    .child(self.render_dossier(cx)),
            )
            // Full-width Bottom Bar (52px)
            .child(self.render_bottom_bar(cx))
            // Floating Popovers, Tooltips & Toast
            .children(self.render_overlays(cx))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ime_composition_replaces_marked_range_for_cjk_and_handles_cancel_and_surrogates() {
        // 1. Japanese composition sequence (WM_IME_COMPOSITION GCS_COMPSTR + GCS_CURSORPOS -> GCS_RESULTSTR)
        let mut ja = EditState::new(EditTarget::ProfileName, String::new());
        ja.replace_range(None, "に", true, Some(1..1));
        assert_eq!(ja.buffer, "に");
        assert_eq!(ja.marked_range_utf16(), Some(0..1));
        assert_eq!(ja.selected_range_utf16(), 1..1);
        ja.replace_range(None, "にほ", true, Some(1..1));
        assert_eq!(ja.buffer, "にほ");
        assert_eq!(ja.marked_range_utf16(), Some(0..2));
        assert_eq!(ja.selected_range_utf16(), 1..1);
        ja.replace_range(None, "日本", false, None);
        assert_eq!(ja.buffer, "日本");
        assert_eq!(ja.marked_range_utf16(), None);
        assert_eq!(ja.selected_range_utf16(), 2..2);

        // 2. Korean Hangul syllable composition with existing prefix + intra-marked cursor tracking
        let mut ko = EditState::new(EditTarget::SearchAttr, "FM ".to_string());
        ko.replace_range(None, "ㅅ", true, Some(1..1));
        assert_eq!(ko.selected_range_utf16(), 4..4);
        ko.replace_range(None, "시", true, Some(1..1));
        ko.replace_range(None, "시ㅇ", true, Some(2..2));
        assert_eq!(ko.selected_range_utf16(), 5..5);
        ko.replace_range(None, "시야", false, None);
        assert_eq!(ko.buffer, "FM 시야");
        assert_eq!(ko.marked_range_utf16(), None);
        assert_eq!(ko.selected_range_utf16(), 5..5);

        // 3. Composition cancel (empty commit text) removes pre-edit while keeping prefix
        let mut zh = EditState::new(EditTarget::ProfileName, "高控".to_string());
        zh.replace_range(None, "ㄑㄧㄡˊ", true, Some(2..2));
        assert_eq!(zh.buffer, "高控ㄑㄧㄡˊ");
        assert_eq!(zh.selected_range_utf16(), 4..4);
        zh.replace_range(None, "", false, None);
        assert_eq!(zh.buffer, "高控");
        assert_eq!(zh.marked_range_utf16(), None);
        assert_eq!(zh.selected_range_utf16(), 2..2);

        // 4. Explicit UTF-16 range replacement across non-BMP emoji (2 UTF-16 code units)
        let mut em = EditState::new(EditTarget::SearchAttr, "a⚽😀b".to_string());
        // UTF-16 offsets: 'a'=0..1, '⚽'=1..2, '😀'=2..4, 'b'=4..5
        em.replace_range(Some(2..4), "X", false, None);
        assert_eq!(em.buffer, "a⚽Xb");
    }

    #[test]
    fn resolve_config_identity_and_undo_profile_baseline_tracking() {
        // 1. Preset identity ignores `# header_note` (empty imported levers.cfg == VanillaOff)
        let empty_disk = LeverConfig::parse_strict("").unwrap();
        let (p_empty, pid_e, pname_e) = resolve_config_identity(&empty_disk, &[]);
        assert_eq!(p_empty, Some(BuiltinPreset::VanillaOff));
        assert!(pid_e.is_none() && pname_e.is_none());

        let g50 = LeverConfig::from_preset(BuiltinPreset::Gentle50);
        let (preset, pid, pname) = resolve_config_identity(&g50, &[]);
        assert_eq!(preset, Some(BuiltinPreset::Gentle50));
        assert!(pid.is_none() && pname.is_none());

        let mut v1 = LeverConfig::balanced();
        v1.set_gap_a(22, 2.75, -30, &LeverConfig::balanced());
        let saved_v1 = SavedProfile {
            id: "p-1".to_string(),
            name: "CustomPass".to_string(),
            note: String::new(),
            updated_unix: 1,
            cfg_text: v1.serialize(),
        };
        let (preset2, pid2, pname2) = resolve_config_identity(&v1, &[saved_v1.clone()]);
        assert!(preset2.is_none());
        assert_eq!(pid2.as_deref(), Some("p-1"));
        assert_eq!(pname2.as_deref(), Some("CustomPass"));

        // 2. Undo after profile Update resolves live updated baseline from library
        let mut v2 = v1.clone();
        v2.set_gap_a(22, 3.0, -30, &LeverConfig::balanced());
        let saved_v2 = SavedProfile {
            cfg_text: v2.serialize(),
            ..saved_v1.clone()
        };
        let snap = UndoSnapshot {
            config: v1.clone(),
            baseline_config: v1.clone(),
            active_preset: None,
            baseline_preset: None,
            active_profile_id: Some("p-1".to_string()),
            active_profile_name: Some("CustomPass".to_string()),
        };
        let resolved_upd = resolve_undo_profile_baseline(snap.clone(), &[saved_v2], &LeverConfig::balanced());
        assert_eq!(resolved_upd.active_profile_id.as_deref(), Some("p-1"));
        assert!(
            resolved_upd.config.modified_channel_count(&resolved_upd.baseline_config) > 0,
            "undo after profile update must keep diff against updated saved profile"
        );

        // 3. Undo after profile Delete clears dangling active_profile_id cleanly
        let resolved_del = resolve_undo_profile_baseline(snap, &[], &LeverConfig::balanced());
        assert!(resolved_del.active_profile_id.is_none());
        assert!(resolved_del.active_profile_name.is_none());
        assert_eq!(resolved_del.baseline_preset, Some(BuiltinPreset::Balanced));

        // 4. Replacing import preview after committing stale ImportSaveName edit yields new name
        let mut editing = Some(EditState::new(EditTarget::ImportSaveName, "AlphaEdited".to_string()));
        let mut import_save_name = "Alpha".to_string();
        assert_eq!(import_save_name, "Alpha");
        if let Some(ed) = editing.take() {
            import_save_name = truncate_chars(&ed.buffer, MAX_PROFILE_NAME_CHARS);
        }
        assert_eq!(import_save_name, "AlphaEdited");
        import_save_name = "New".to_string();
        assert!(editing.is_none());
        let displayed = match &editing {
            Some(ed) if ed.target == EditTarget::ImportSaveName => ed.buffer.as_str(),
            _ => import_save_name.as_str(),
        };
        assert_eq!(displayed, "New");
    }

    #[test]
    fn resolve_config_identity_handles_match_scope_presets_profiles_and_dirty_state() {
        // 1. Balanced + WatchedOnly without a matching profile still highlights Balanced preset
        let mut bal_watched = LeverConfig::balanced();
        bal_watched.scope = MatchScope::WatchedOnly;
        let (p1, pid1, _) = resolve_config_identity(&bal_watched, &[]);
        assert_eq!(p1, Some(BuiltinPreset::Balanced));
        assert!(pid1.is_none());

        // 2. Dirty detection distinguishes scope changes even when rules are identical
        let bal_all = LeverConfig::balanced();
        assert!(bal_watched.has_same_rules(&bal_all));
        assert!(!bal_watched.has_same_config(&bal_all));

        // 3. Saved profile with Balanced + WatchedOnly matches exactly when present
        let saved_bal_watched = SavedProfile {
            id: "p-bw".to_string(),
            name: "WatchedBal".to_string(),
            note: String::new(),
            updated_unix: 1,
            cfg_text: bal_watched.serialize(),
        };
        let (p2, pid2, pname2) = resolve_config_identity(&bal_watched, &[saved_bal_watched.clone()]);
        assert!(p2.is_none());
        assert_eq!(pid2.as_deref(), Some("p-bw"));
        assert_eq!(pname2.as_deref(), Some("WatchedBal"));

        // 4. Balanced + All still resolves to BuiltinPreset::Balanced even with WatchedBal saved
        let (p3, pid3, _) = resolve_config_identity(&bal_all, &[saved_bal_watched]);
        assert_eq!(p3, Some(BuiltinPreset::Balanced));
        assert!(pid3.is_none());

        // 5. Custom config with All does NOT falsely match a WatchedOnly profile with same rules
        let mut custom_all = LeverConfig::balanced();
        custom_all.set_gap_a(22, 2.75, -30, &LeverConfig::balanced());
        let mut custom_watched = custom_all.clone();
        custom_watched.scope = MatchScope::WatchedOnly;
        let saved_cw = SavedProfile {
            id: "p-cw".to_string(),
            name: "CustomWatched".to_string(),
            note: String::new(),
            updated_unix: 2,
            cfg_text: custom_watched.serialize(),
        };
        let (p4, pid4, _) = resolve_config_identity(&custom_all, &[saved_cw.clone()]);
        assert!(p4.is_none() && pid4.is_none());
        let (p5, pid5, _) = resolve_config_identity(&custom_watched, &[saved_cw]);
        assert!(p5.is_none() && pid5.as_deref() == Some("p-cw"));
    }

    #[test]
    fn scroll_zoom_accumulator_respects_deadzone_scale_and_direction_flip() {
        let mut accum = 0.0_f32;
        // At scale=1.0, threshold = 40px: small pixel ticks accumulate before firing once
        assert_eq!(
            advance_scroll_zoom_accum(&mut accum, ScrollDelta::Pixels(point(px(0.), px(15.))), 1.0),
            ScrollZoomStep::None
        );
        assert_eq!(
            advance_scroll_zoom_accum(&mut accum, ScrollDelta::Pixels(point(px(0.), px(15.))), 1.0),
            ScrollZoomStep::None
        );
        assert_eq!(
            advance_scroll_zoom_accum(&mut accum, ScrollDelta::Pixels(point(px(0.), px(15.))), 1.0),
            ScrollZoomStep::In
        );
        assert_eq!(accum, 0.0);

        // Direction flip resets stale positive accumulator cleanly
        assert_eq!(
            advance_scroll_zoom_accum(&mut accum, ScrollDelta::Pixels(point(px(0.), px(30.))), 1.0),
            ScrollZoomStep::None
        );
        assert_eq!(
            advance_scroll_zoom_accum(&mut accum, ScrollDelta::Pixels(point(px(0.), px(-20.))), 1.0),
            ScrollZoomStep::None
        );
        assert_eq!(
            advance_scroll_zoom_accum(&mut accum, ScrollDelta::Pixels(point(px(0.), px(-20.))), 1.0),
            ScrollZoomStep::Out
        );

        // Threshold scales with active UI scale (1.5 -> 60px)
        assert_eq!(
            advance_scroll_zoom_accum(&mut accum, ScrollDelta::Pixels(point(px(0.), px(45.))), 1.5),
            ScrollZoomStep::None
        );
        assert_eq!(
            advance_scroll_zoom_accum(&mut accum, ScrollDelta::Pixels(point(px(0.), px(20.))), 1.5),
            ScrollZoomStep::In
        );

        // Standard discrete wheel detent (3.0 lines) fires immediately once; fractional touchpad lines accumulate
        assert_eq!(
            advance_scroll_zoom_accum(&mut accum, ScrollDelta::Lines(point(0.0, 3.0)), 1.0),
            ScrollZoomStep::In
        );
        assert_eq!(
            advance_scroll_zoom_accum(&mut accum, ScrollDelta::Lines(point(0.0, -0.4)), 1.0),
            ScrollZoomStep::None
        );
        assert_eq!(
            advance_scroll_zoom_accum(&mut accum, ScrollDelta::Lines(point(0.0, -0.4)), 1.0),
            ScrollZoomStep::None
        );
        assert_eq!(
            advance_scroll_zoom_accum(&mut accum, ScrollDelta::Lines(point(0.0, -0.4)), 1.0),
            ScrollZoomStep::Out
        );
    }
}
