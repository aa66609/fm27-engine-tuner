use crate::{copy_app, export_gate, star_desk::{CellRef, StepKind}, star_text, ws::Workspaces};
use crate::curve_canvas::{EngineCurveData, render_engine_curve};
use crate::deploy_text::{self, DeployText};
use crate::engine::{
    AttrFilter, GlossaryTab, MatchStatePreview, attr_category_filter_matches, axis_max,
    curve_compact, engine_attr, feel_effective_raw, format_pipeline_raw_cell,
    gap_slider_range, glossary_short_label, heat_log_max, is_outfield_oop_exempt, is_speed_attr,
    oop_multiplier, temp_mod_for_attr, trace_attr_in_state,
};
use crate::hero_bundle::{HookHeroSupport, ZipHeroes};
use crate::hero_desk::HeroDesk;
use crate::hero_text::{self, HeroText};
use crate::i18n::{
    AttrBadgeTone, HookRefusal, Lang, attr_cap_badges, attr_controls_guard_note, attr_name,
    category_name, flair_match_state_pill, headroom_127_toggle_toast, incompatible_hook_message,
    match_scope_pill_label, match_scope_toast, option_c_applied_toast, option_c_apply_button_label,
    option_c_import_toast, option_c_preview_summary, option_c_profile_applied_toast, pick,
    pipe_cap_caption, preset_desc,
    preset_label, zoom_auto_toast, zoom_pill_tooltip, zoom_toast,
};
use crate::model::{
    BuiltinPreset, Cap127Tier, ENGINE_MAX_RAW, KNOWN_ATTRS, LeverConfig, MatchScope, MixEntry,
    OptionCOptimizeReport, RemapRule, attr_category, attr_matches_query, cap127_tier, is_foot_attr,
    round3, supports_headroom_127,
};
use crate::packager::{
    Fm27DetectSource, Fm27InstallInfo, ModSourceStatus, deploy_to_fm27_folder_with_sianim,
    discover_fm27_install, display_plugin_rel_dir, export_share_json, inspect_fm27_dir, is_valid_fm27_dir,
    normalize_fm27_dir, package_mod_zip_with_sianim, target_dir_missing_hook_features,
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
use crate::status_text::{StatusInputs, fm27_badge_text, status_line};
use crate::tokens::{FONT_MONO, ThemeMode, c, ca, floating_shadow_scaled, fmt_minus_int, set_active_theme, spx, tok, u};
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
use std::ops::Range;
use std::path::{Path, PathBuf};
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
    WorkbenchScroll,
    StarHold(CellRef, StepKind),
    HeroHold(crate::ui_hero_tune_ctl::HeroStep),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EditTarget {
    SearchAttr,
    ProfileName,
    ProfileNote,
    ImportPaste,
    ImportSaveName,
    AddMixSearch,
    StarCell(CellRef),
    HeroUid,
    HeroAddNote,
    HeroNote(u32),
    AnimSearch,
    SandboxSeed,
}

impl EditTarget {
    pub(crate) fn is_hero(self) -> bool {
        matches!(self, Self::HeroUid | Self::HeroAddNote | Self::HeroNote(_))
    }

    pub(crate) fn can_begin<F: Clone>(self, desk: &HeroDesk<F>) -> bool {
        desk.modal().is_none() && (!self.is_hero() || desk.busy().is_none())
    }

    pub(crate) fn sync_hero<F: Clone>(self, desk: &mut HeroDesk<F>, text: &str) {
        if desk.input_locked() {
            return;
        }
        match self {
            Self::HeroUid => text.clone_into(&mut desk.roster.uid_input),
            Self::HeroAddNote => text.clone_into(&mut desk.roster.note_input),
            Self::HeroNote(uid) if desk.note_is_redundant(uid, text) => {
                desk.roster.row_note.take_if(|(id, _)| *id == uid);
            }
            Self::HeroNote(uid) => desk.roster.row_note = Some((uid, text.to_owned())),
            _ => unreachable!(),
        }
    }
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
            EditTarget::HeroAddNote | EditTarget::HeroNote(_) => Some(fm27_tuner_core::MAX_HERO_NOTE_CHARS),
            EditTarget::ProfileName | EditTarget::ImportSaveName => Some(MAX_PROFILE_NAME_CHARS),
            EditTarget::ProfileNote => Some(MAX_PROFILE_NOTE_CHARS),
            EditTarget::SandboxSeed => Some(12),
            _ => None,
        };
        let keep_chars = self.buffer[..start].chars().count() + self.buffer[end..].chars().count();
        let avail = max_len.map(|limit| limit.saturating_sub(keep_chars));

        let mut inserted = String::new();
        let mut inserted_chars = 0usize;
        for ch in new_text.chars() {
            if self.target == EditTarget::HeroUid && (ch.is_control() || matches!(ch, '\u{2028}' | '\u{2029}')) {
                inserted.push(char::REPLACEMENT_CHARACTER);
                continue;
            }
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

/// `true` when the config leaves the game fully vanilla: no attribute rule and Star Flair off.
fn mod_is_off(cfg: &LeverConfig) -> bool {
    cfg.is_empty()
}

fn resolve_config_identity(
    cfg: &LeverConfig,
    profiles: &[SavedProfile],
) -> (Option<BuiltinPreset>, Option<String>, Option<String>) {
    let presets = [
        BuiltinPreset::Realism,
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
        if preset == BuiltinPreset::VanillaOff && !mod_is_off(cfg) {
            continue;
        }
        if cfg.has_same_attribute_rules(&LeverConfig::from_preset(preset)) {
            return (Some(preset), None, None);
        }
    }
    (None, None, None)
}

fn adopt_disk_cfg_on_initial_attach(
    state: &mut UndoSnapshot,
    balanced_baseline: &LeverConfig,
    profiles: &[SavedProfile],
    first_attach: bool,
    history_clean: bool,
    disk_cfg: &LeverConfig,
) -> bool {
    if !first_attach
        || !history_clean
        || state.active_preset != Some(BuiltinPreset::Realism)
        || state.active_profile_id.is_some()
        || state.config != *balanced_baseline
    {
        return false;
    }
    let (preset, prof_id, prof_name) = resolve_config_identity(disk_cfg, profiles);
    state.config = disk_cfg.clone();
    state.baseline_config = preset
        .map(LeverConfig::from_preset)
        .unwrap_or_else(|| disk_cfg.clone());
    state.active_preset = preset;
    state.baseline_preset = preset;
    state.active_profile_id = prof_id;
    state.active_profile_name = prof_name;
    true
}

fn sync_deploy_modal_scope(
    modal: &mut Option<OpenModal>,
    prev_scope: MatchScope,
    current_scope: MatchScope,
) {
    if let Some(OpenModal::DeployConfirm(pending_scope)) = modal
        && *pending_scope == prev_scope
    {
        *pending_scope = current_scope;
    }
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
            snap.baseline_preset = Some(BuiltinPreset::Realism);
            snap.baseline_config = balanced.clone();
        }
    }
    snap
}

fn push_undo_snapshot(
    undo_stack: &mut Vec<UndoSnapshot>,
    redo_stack: &mut Vec<UndoSnapshot>,
    snap: UndoSnapshot,
) {
    undo_stack.push(snap);
    if undo_stack.len() > 80 {
        undo_stack.remove(0);
    }
    redo_stack.clear();
}

/// Applies FM 27.2.0 Option C recommended setup onto `state`, pushing an undo snapshot only when
/// at least one channel changes.
fn apply_option_c_with_undo(
    state: &mut UndoSnapshot,
    undo_stack: &mut Vec<UndoSnapshot>,
    redo_stack: &mut Vec<UndoSnapshot>,
) -> OptionCOptimizeReport {
    let mut next = state.config.clone();
    let report = next.apply_option_c_recommended();
    if report.is_empty() {
        return report;
    }
    push_undo_snapshot(undo_stack, redo_stack, state.clone());
    state.config = next;
    state.active_preset = None;
    report
}

/// Commits an externally imported `levers.cfg` into `state` with automatic FM 27.2.0 Option C
/// optimization and a 2-step undo trail whenever optimization applies:
/// - Undo #1 (`before_import`) restores the pre-import state.
/// - Undo #2 (`raw_imported`, pushed only when `!preview.is_empty()`) restores the exact untouched
///   raw imported file (preserving all mixes and original bounds) on the first `Ctrl+Z`.
fn commit_external_import_with_undo(
    state: &mut UndoSnapshot,
    undo_stack: &mut Vec<UndoSnapshot>,
    redo_stack: &mut Vec<UndoSnapshot>,
    imported_cfg: &LeverConfig,
    suggested_name: &str,
) -> OptionCOptimizeReport {
    push_undo_snapshot(undo_stack, redo_stack, state.clone());

    state.config = imported_cfg.clone();
    state.baseline_config = imported_cfg.clone();
    state.active_preset = None;
    state.baseline_preset = resolve_config_identity(imported_cfg, &[]).0;
    state.active_profile_id = None;
    state.active_profile_name = Some(suggested_name.to_string());

    if imported_cfg.preview_option_c_optimization().is_empty() {
        return OptionCOptimizeReport::default();
    }

    push_undo_snapshot(undo_stack, redo_stack, state.clone());
    state.config.apply_option_c_recommended()
}

/// Links the active workbench state (and, when auto-optimization pushed an intermediate
/// `raw_imported` undo entry, that top undo snapshot too) to a newly saved profile after
/// `Apply & Save` succeeds. Leaves `before_import` and save-error rollback untouched.
fn link_saved_profile_after_external_import(
    state: &mut UndoSnapshot,
    undo_stack: &mut [UndoSnapshot],
    opt_report: OptionCOptimizeReport,
    saved: &SavedProfile,
) {
    state.active_profile_id = Some(saved.id.clone());
    state.active_profile_name = Some(saved.name.clone());
    state.baseline_config = state.config.clone();
    state.baseline_preset = None;
    if !opt_report.is_empty()
        && let Some(raw_snap) = undo_stack.last_mut()
    {
        raw_snap.active_profile_id = Some(saved.id.clone());
        raw_snap.active_profile_name = Some(saved.name.clone());
        raw_snap.baseline_preset = None;
    }
}

/// Applies a saved profile into `state`, automatically running FM 27.2.0 Option C optimization
/// whenever the saved profile carries validation warnings or non-unit mix sums that Option C can
/// optimize (legacy/unoptimized profiles), while leaving clean user-customized profiles untouched
/// (preserving intentional `100` vs `127` choices).
///
/// Undo contract:
/// - Undo #1 (`before_apply`) is always pushed and restores the pre-apply workbench state.
/// - Undo #2 (`raw_saved_profile`, pushed only when auto-optimization runs) keeps
///   `active_profile_id`/`active_profile_name` and `baseline_config = raw_cfg`, so `Ctrl+Z` #1
///   restores the exact saved profile on disk with 0 diffs, and `Ctrl+Z` #2 restores pre-apply.
/// - `state.baseline_config` stays `raw_cfg` (what's on disk in `profiles.json`), so `Diffs`
///   accurately marks the profile as `Edited` and lets the user click `Update` to persist it.
fn apply_saved_profile_with_undo(
    state: &mut UndoSnapshot,
    undo_stack: &mut Vec<UndoSnapshot>,
    redo_stack: &mut Vec<UndoSnapshot>,
    profile_id: &str,
    profile_name: &str,
    raw_cfg: &LeverConfig,
    lang: Lang,
) -> OptionCOptimizeReport {
    push_undo_snapshot(undo_stack, redo_stack, state.clone());

    state.config = raw_cfg.clone();
    state.baseline_config = raw_cfg.clone();
    state.active_profile_id = Some(profile_id.to_string());
    state.active_profile_name = Some(profile_name.to_string());
    state.active_preset = None;
    state.baseline_preset = None;

    let needs_auto_opt = !raw_cfg.validate_lang(lang).warnings.is_empty()
        || !raw_cfg.non_unit_mix_channels().is_empty();
    if !needs_auto_opt {
        return OptionCOptimizeReport::default();
    }

    let opt_preview = raw_cfg.preview_option_c_optimization();
    if opt_preview.is_empty()
        || (opt_preview.capped_to_100 == 0 && opt_preview.normalized_mixes == 0)
    {
        return OptionCOptimizeReport::default();
    }

    push_undo_snapshot(undo_stack, redo_stack, state.clone());
    state.config.apply_option_c_recommended()
}

const COMPARATOR_ANCHOR_NEAR_RIGHT_FRAC: f32 = 0.65;

fn comparator_anchor_header_merged(
    anchor_frac: f32,
    engine_mode: bool,
    pivot_fm: i32,
    anchor_val: i32,
    max_val: i32,
    lang: Lang,
) -> Option<String> {
    if anchor_frac <= COMPARATOR_ANCHOR_NEAR_RIGHT_FRAC {
        return None;
    }
    Some(if engine_mode {
        match lang {
            Lang::ZhTw => format!("{pivot_fm} 分錨點 {anchor_val} · 上限 {max_val}"),
            Lang::ZhCn => format!("{pivot_fm} 分锚点 {anchor_val} · 上限 {max_val}"),
            Lang::En => format!("Anchor {pivot_fm} → {anchor_val} · Max {max_val}"),
            Lang::Ko => format!("{pivot_fm}점 기준 {anchor_val} · 최대 {max_val}"),
            Lang::Ja => format!("{pivot_fm}点基準 {anchor_val} · 上限 {max_val}"),
        }
    } else {
        match lang {
            Lang::ZhTw => format!("{pivot_fm} 分錨點 · 上限 {max_val}"),
            Lang::ZhCn => format!("{pivot_fm} 分锚点 · 上限 {max_val}"),
            Lang::En => format!("Anchor {pivot_fm} · Max {max_val}"),
            Lang::Ko => format!("{pivot_fm}점 기준 · 최대 {max_val}"),
            Lang::Ja => format!("{pivot_fm}点基準 · 上限 {max_val}"),
        }
    })
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OpenModal {
    Profiles,
    Glossary,
    Summary,
    LanguagePicker,
    DeployConfirm(MatchScope),
    SianimPrompt,
    AddMixSource,
    ZoomPopover,
    HeroDiscard(Option<u32>),
}

impl OpenModal {
    pub(crate) fn is_dimmed(self) -> bool {
        matches!(self, Self::DeployConfirm(_) | Self::SianimPrompt | Self::AddMixSource | Self::HeroDiscard(_))
    }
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

pub use crate::toast::ToastKind;
use crate::toast::ToastSlot;

pub struct TunerApp {
    pub(crate) ws: Workspaces,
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

    pub(crate) undo_stack: Vec<UndoSnapshot>,
    pub(crate) redo_stack: Vec<UndoSnapshot>,
    pub(crate) has_deployed_or_exported: bool,

    pub(crate) selected_id: i32,
    pub(crate) filter: AttrFilter,
    pub(crate) search_query: String,
    pub(crate) probe_fm: i32,
    pub(crate) match_state: MatchStatePreview,
    pub(crate) compare_mode: CompareMode,
    pub(crate) glossary_tab: GlossaryTab,
    pub(crate) add_mix_query: String,
    pub(crate) fm27_info: Option<Fm27InstallInfo>,

    pub(crate) rail_scroll: ScrollHandle,
    pub(crate) dossier_scroll: ScrollHandle,
    pub(crate) workbench_scroll: ScrollHandle,
    pub(crate) modal_scroll: ScrollHandle,

    pub(crate) active_drag: Option<ActiveDrag>,
    pub(crate) drag_snapshot_pushed: bool,
    pub(crate) editing: Option<EditState>,
    pub(crate) modal: Option<OpenModal>,
    pub(crate) sianim_prompt: crate::ui_sianim_prompt::SianimPromptState,
    pub(crate) hover_tip: Option<&'static str>,
    pub(crate) cursor_pos: (f32, f32),
    pub(crate) window_size: (f32, f32),
    pub(crate) toast: ToastSlot,
    pub(crate) hero_toast_gen: u64,

    pub(crate) ui_zoom: f32,
    pub(crate) auto_scale: bool,
    pub(crate) theme: ThemeMode,
    pub(crate) last_workbench_ws: crate::ws::Workspace,
    pub(crate) last_rem_px: Option<f32>,
    pub(crate) last_scale_out: ScaleOutput,
    pub(crate) force_scale_immediate: bool,
    pub(crate) settings_save_gen: u64,
    scroll_zoom_accum: f32,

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

fn submit_drafts(app: &mut TunerApp, scope: Option<MatchScope>) -> (LeverConfig, export_gate::GateReport) {
    let (cfg, report) = export_gate::prepare_output(&app.config, &mut app.ws.star, scope, app.lang);
    if app.config.star_flair != cfg.star_flair {
        app.push_undo();
        app.config.star_flair = cfg.star_flair.clone();
    }
    (cfg, report)
}

const GAME_EXE_LABEL: &str = if cfg!(target_os = "macos") { "fm.app" } else { "fm.exe" };

pub(crate) fn installed_levers_path(game_dir: &Path) -> PathBuf {
    crate::packager::bepinex_root(game_dir)
        .join("plugins")
        .join(crate::packager::PLUGIN_DIR_NAME)
        .join(crate::packager::FILE_LEVERS_CFG)
}

pub(crate) fn append_warning(slot: &mut Option<String>, next: String) {
    match slot {
        Some(existing) => {
            existing.push('\n');
            existing.push_str(&next);
        }
        None => *slot = Some(next),
    }
}

pub(crate) fn export_selected_cfg(
    path: &Path,
    cfg: &str,
    lang: Lang,
    at: HookRefusal,
) -> Result<PathBuf, (String, Option<PathBuf>)> {
    export_gate::check_export_target(path, export_gate::ExportKind::Config, lang)
        .map_err(|e| (e.to_string(), None))?;
    let missing = target_dir_missing_hook_features(path, cfg);
    if !missing.is_empty() {
        return Err((incompatible_hook_message(lang, at, &missing), path.parent().map(PathBuf::from)));
    }
    crate::packager::export_levers_to_path_lang(path, cfg, lang).map_err(|e| (e.to_string(), None))
}

fn checked_output(app: &mut TunerApp, scope: Option<MatchScope>, cx: &mut Context<TunerApp>) -> Option<(LeverConfig, export_gate::GateReport)> {
    let (cfg, report) = submit_drafts(app, scope);
    cx.notify();
    if report.has_errors() {
        app.set_toast(ToastKind::Error, report.errors[0].clone(), None, cx);
        cx.notify();
        return None;
    }
    Some((cfg, report))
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

        let balanced_baseline = LeverConfig::realism();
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
        let mut active_preset = Some(BuiltinPreset::Realism);
        let mut baseline_preset = Some(BuiltinPreset::Realism);
        let mut active_profile_id = None;
        let mut active_profile_name = None;
        let mut has_deployed_or_exported = false;

        if let Some(info) = fm27_info.as_ref() {
            let cfg_path = installed_levers_path(&info.path);
            match crate::levers_file::read_existing_levers(&cfg_path, startup_lang) {
                Ok(crate::levers_file::ExistingLevers::Missing) => {}
                Ok(crate::levers_file::ExistingLevers::Valid { config: disk_cfg, .. }) => {
                    let rep = disk_cfg.validate_lang(startup_lang);
                    if !rep.warnings.is_empty() {
                        append_warning(
                            &mut startup_warn,
                            Self::validation_warning_summary(startup_lang, &rep.warnings),
                        );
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
                Err(err) => {
                    append_warning(&mut startup_warn, err.startup_warning(startup_lang));
                }
            }
        }

        let mod_status = ModSourceStatus::embedded(config.serialize().len());

        let ui_zoom = clamp_ui_zoom(settings.ui_zoom);
        let auto_scale = settings.auto_scale;
        let vp = window.viewport_size();
        let init_vw: f32 = vp.width.into();
        let init_vh: f32 = vp.height.into();
        let init_w = if init_vw > 0.0 { init_vw } else { 1280.0 };
        let init_h = if init_vh > 0.0 { init_vh } else { 800.0 };
        let init_scale = compute_scale(init_w, init_h, ui_zoom, auto_scale, None, true);
        window.set_rem_size(px(init_scale.rem_px));

        let sianim_patch = crate::settings::load_sandbox_patch_from_path(&crate::settings::default_sandbox_path());
        let mut app = Self {
            ws: Workspaces {
                hero: HeroDesk::for_game_dir(fm27_info.as_ref().map(|info| info.path.as_path())),
                sianim_patch,
                ..Workspaces::default()
            },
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
            selected_id: 38,
            filter: AttrFilter::Core,
            search_query: String::new(),
            probe_fm: 18,
            match_state: MatchStatePreview::fresh(),
            compare_mode: CompareMode::Engine,
            glossary_tab: GlossaryTab::Conv,
            add_mix_query: String::new(),
            fm27_info,
            rail_scroll: ScrollHandle::new(),
            dossier_scroll: ScrollHandle::new(),
            workbench_scroll: ScrollHandle::new(),
            modal_scroll: ScrollHandle::new(),
            active_drag: None,
            drag_snapshot_pushed: false,
            editing: None,
            modal: None,
            sianim_prompt: crate::ui_sianim_prompt::SianimPromptState::new(settings.sianim_prompt_dismissed),
            hover_tip: None,
            cursor_pos: (init_w * 0.5, init_h * 0.5),
            window_size: (init_w, init_h),
            toast: ToastSlot::default(),
            hero_toast_gen: 0,
            ui_zoom,
            auto_scale,
            theme: settings.theme,
            last_workbench_ws: crate::ws::Workspace::Attr,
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
        };
        if let Some(message) = startup_warn {
            app.set_toast(ToastKind::Warning, message, None, cx);
        }
        app.ws.sandbox.localize_for_lang(startup_lang);
        app.reload_heroes(cx);
        app.start_anim_catalog_load(cx);
        app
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
        self.dossier_scroll.set_offset(point(px(0.), px(0.)));
        self.workbench_scroll.set_offset(point(px(0.), px(0.)));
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

    fn apply_snapshot_fields(&mut self, snap: UndoSnapshot) {
        self.config = snap.config;
        self.baseline_config = snap.baseline_config;
        self.active_preset = snap.active_preset;
        self.baseline_preset = snap.baseline_preset;
        self.active_profile_id = snap.active_profile_id;
        self.active_profile_name = snap.active_profile_name;
        self.mark_workbench_dirty();
    }

    fn restore_undo(&mut self, snap: UndoSnapshot) {
        let resolved =
            resolve_undo_profile_baseline(snap, &self.profiles, &self.balanced_baseline);
        self.apply_snapshot_fields(resolved);
        self.ws.star.clear_drafts();
        self.cancel_star_hold();
    }

    pub(crate) fn cancel_star_hold(&mut self) {
        self.ws.hold_gen = self.ws.hold_gen.wrapping_add(1);
        if matches!(self.active_drag, Some(ActiveDrag::StarHold(..) | ActiveDrag::HeroHold(..))) {
            self.active_drag = None;
        }
    }

    pub(crate) fn push_undo(&mut self) {
        let snap = self.snapshot_undo();
        push_undo_snapshot(&mut self.undo_stack, &mut self.redo_stack, snap);
        self.mark_workbench_dirty();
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
                cx,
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
                cx,
            );
            cx.notify();
        }
    }

    pub(crate) fn set_toast(
        &mut self,
        kind: ToastKind,
        msg: impl Into<String>,
        reveal_path: Option<PathBuf>,
        cx: &mut Context<Self>,
    ) {
        let (gen_id, dur) = self.toast.set(kind, msg.into(), reveal_path);
        if let Some(dur) = dur {
            self.schedule_toast_expire(gen_id, dur, cx);
        }
    }

    pub(crate) fn dismiss_toast(&mut self) {
        self.toast.dismiss();
    }

    pub(crate) fn dismiss_stale_toast(&mut self) {
        self.toast.dismiss_non_error();
    }

    fn schedule_toast_expire(&self, gen_id: u64, dur: Duration, cx: &mut Context<Self>) {
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(dur).await;
            let _ = this.update(cx, |app, cx| {
                if app.toast.expire(gen_id) {
                    cx.notify();
                }
            });
        })
        .detach();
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
        if !target.can_begin(&self.ws.hero) {
            return;
        }
        self.commit_active_edit_buffer();
        let init = match target {
            EditTarget::SearchAttr => self.search_query.clone(),
            EditTarget::ProfileName => self.profile_name_input.clone(),
            EditTarget::ProfileNote => self.profile_note_input.clone(),
            EditTarget::ImportPaste => self.import_paste_input.clone(),
            EditTarget::ImportSaveName => self.import_save_name.clone(),
            EditTarget::AddMixSearch => self.add_mix_query.clone(),
            EditTarget::StarCell(cell) => self.star_edit_seed(cell),
            EditTarget::HeroUid => self.ws.hero.roster.uid_input.clone(),
            EditTarget::HeroAddNote => self.ws.hero.roster.note_input.clone(),
            EditTarget::HeroNote(uid) => self.ws.hero.note_seed(uid),
            EditTarget::AnimSearch => self.ws.anim.search_query.clone(),
            EditTarget::SandboxSeed => self.ws.sandbox.seed_input_text(),
        };
        self.editing = Some(EditState::new(target, init));
        window.focus(&self.focus_handle);
        cx.notify();
    }

    pub(crate) fn commit_active_edit_buffer(&mut self) {
        if let Some(ed) = self.editing.take() {
            self.commit_edit_buffer(ed);
        }
    }

    pub(crate) fn commit_edit_buffer(&mut self, ed: EditState) {
        self.sync_edit_buffer(ed.target, &ed.buffer);
        self.active_edit_bounds.set(None);
        match ed.target {
            EditTarget::StarCell(cell) => self.commit_star_cell(cell),
            EditTarget::SandboxSeed => {
                if crate::ws::finalize_sandbox_seed_edit(&mut self.ws.sandbox, &ed.buffer) {
                    self.mark_workbench_dirty();
                }
            }
            _ => {}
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
            EditTarget::StarCell(cell) => self.sync_star_draft(cell, buf),
            EditTarget::HeroUid | EditTarget::HeroAddNote | EditTarget::HeroNote(_) => {
                target.sync_hero(&mut self.ws.hero, buf)
            }
            EditTarget::AnimSearch => self.ws.anim.search_query = buf.to_string(),
            EditTarget::SandboxSeed => self.sync_sandbox_seed_input(buf),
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
        if target == EditTarget::AnimSearch { self.sync_anim_search(&cloned, cx); }
        cx.notify();
    }

    fn handle_key_down(&mut self, ev: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let key = ev.keystroke.key.as_str();
        let mods = ev.keystroke.modifiers;
        let ctrl = mods.control || mods.platform;
        if self.handle_hero_modal_keys(ev, cx) {
            return;
        }
        if ctrl && !mods.alt && self.modal.is_none()
            && let Some(target) = crate::ws::Workspace::from_ctrl_digit(key)
        {
            self.switch_workspace_from_shortcut(target, window);
            cx.notify();
            return;
        }
        if self.handle_star_keys(ev, window, cx) || self.handle_hero_dialog_keys(ev, cx) || self.handle_hero_keys(ev, window, cx) {
            return;
        }

        if key == "escape" {
            self.hover_tip = None;
            if self.editing.is_some() {
                self.commit_active_edit_buffer();
            } else if self.modal.is_some() {
                self.close_active_modal(cx);
            } else if self.handle_free_stage_key(ev, window, cx) {
                return;
            } else {
                self.dismiss_toast();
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
                    if target == EditTarget::AnimSearch { self.sync_anim_search(&cloned, cx); }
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
                    EditTarget::SandboxSeed => self.commit_sandbox_seed_input(cx),
                    _ => {
                        self.commit_active_edit_buffer();
                        cx.notify();
                    }
                }
                return;
            }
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
        if self.modal.is_some_and(OpenModal::holds_settings) {
            return;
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
            return;
        }
        if self.modal.is_none() {
            if !ctrl && !mods.alt && !ev.is_held && key.eq_ignore_ascii_case("d") {
                self.action_toggle_theme(cx);
                return;
            }
            self.handle_free_stage_key(ev, window, cx);
        }
    }

    pub(crate) fn schedule_debounced_settings_save(&mut self, cx: &mut Context<Self>) {
        self.settings_save_gen = self.settings_save_gen.wrapping_add(1);
        let gen_id = self.settings_save_gen;
        cx.spawn(async move |this, cx| {
            cx.background_executor()
                .timer(Duration::from_millis(400))
                .await;
            let _ = this.update(cx, |app, _cx| {
                if app.settings_save_gen == gen_id {
                    let _ = save_settings_to_path(&app.settings_path, &app.current_app_settings());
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
        if !self.modal.is_some_and(OpenModal::is_dimmed) && self.ws.hero.modal().is_none() {
            let msg = zoom_toast(self.lang, target_pct, eff_pct, out.window_capped);
            self.set_toast(ToastKind::Success, msg, None, cx);
        }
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
        if !self.modal.is_some_and(OpenModal::is_dimmed) && self.ws.hero.modal().is_none() {
            let msg = zoom_auto_toast(self.lang, self.auto_scale);
            self.set_toast(ToastKind::Success, msg, None, cx);
        }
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
        let previous = self.lang;
        self.lang = new_lang;
        if let Some(read) = self.ws.hero.language_changed(previous, new_lang) {
            self.read_heroes(read, cx);
        }
        if previous != new_lang {
            self.ws.sandbox.localize_for_lang(new_lang);
            if self.ws.sandbox.run.initialized { self.sandbox_refresh_all(cx); }
        }
        self.modal = None;
        self.settings_save_gen = self.settings_save_gen.wrapping_add(1);
        window.set_window_title(window_title_for_lang(new_lang));
        if let Err(e) = save_settings_to_path(&self.settings_path, &self.current_app_settings()) {
            self.set_toast(ToastKind::Error, format!("{e}"), None, cx);
        }
        cx.notify();
    }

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
        self.config = self.config.with_preset_rules(preset);
        self.baseline_config = LeverConfig::from_preset(preset);
        self.active_preset = Some(preset);
        self.baseline_preset = Some(preset);
        self.active_profile_id = None;
        self.active_profile_name = None;
        let lbl = preset_label(preset, self.lang);
        let mut msg = copy_app::preset_applied_toast(self.lang, lbl, preset_desc(preset, self.lang));
        if self.config.star_flair.is_enabled() {
            msg.push_str(&star_text::star_flair_stays_on_note(self.config.star_flair.mode, self.lang));
        }
        self.set_toast(ToastKind::Success, msg, None, cx);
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
        self.set_toast(ToastKind::Success, msg, None, cx);
        cx.notify();
    }

    pub(crate) fn action_save_profile(&mut self, cx: &mut Context<Self>) {
        self.commit_active_edit_buffer();
        let Some(_) = checked_output(self, None, cx) else { return };
        if let Err(msg) = self.ensure_profiles_safe_to_write() {
            self.set_toast(ToastKind::Error, msg, None, cx);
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
                let msg = copy_app::profile_saved_toast(self.lang, &saved.name, updated, ch, ru);
                self.set_toast(ToastKind::Success, msg, None, cx);
            }
            Err(e) => {
                self.profiles = prev_profiles;
                self.set_toast(ToastKind::Error, format!("{e}"), None, cx);
            }
        }
        cx.notify();
    }

    pub(crate) fn active_pivot(&self, id: i32) -> (i32, f64) {
        self.config.channel_pivot(id)
    }

    pub(crate) fn action_apply_option_c_recommended(&mut self, cx: &mut Context<Self>) {
        self.commit_active_edit_buffer();
        let mut cur = self.snapshot_undo();
        let report = apply_option_c_with_undo(&mut cur, &mut self.undo_stack, &mut self.redo_stack);
        if report.is_empty() {
            return;
        }
        self.apply_snapshot_fields(cur);
        let msg = option_c_applied_toast(report, self.lang);
        self.set_toast(ToastKind::Success, msg, None, cx);
        cx.notify();
    }

    fn headroom_toggle_should_noop(cur_hi: i32, enable: bool) -> bool {
        (enable && cur_hi == 127) || (!enable && cur_hi <= ENGINE_MAX_RAW)
    }

    pub(crate) fn action_toggle_headroom_127(&mut self, id: i32, enable: bool, cx: &mut Context<Self>) {
        self.commit_active_edit_buffer();
        if !supports_headroom_127(id) {
            return;
        }
        let cur_hi = self
            .config
            .channel(id)
            .remap
            .map(|r| r.hi)
            .unwrap_or(ENGINE_MAX_RAW);
        if Self::headroom_toggle_should_noop(cur_hi, enable) {
            return;
        }
        self.push_undo();
        if self.config.set_headroom_127(id, enable) {
            self.active_preset = None;
            let fm20_raw = self.config.eval_channel_curve(id, 100.0);
            let msg = headroom_127_toggle_toast(id, enable, fm20_raw, self.lang);
            self.set_toast(ToastKind::Success, msg, None, cx);
            cx.notify();
        }
    }

    fn validation_warning_summary(lang: Lang, warnings: &[String]) -> String {
        let n = warnings.len();
        let first = warnings.first().map(|s| s.as_str()).unwrap_or("");
        if n <= 1 {
            first.to_string()
        } else {
            let extra = n - 1;
            match lang {
                Lang::ZhTw => format!("{first}（另有 {extra} 項警示，詳見修改摘要／「套用至 FM27」視窗）"),
                Lang::ZhCn => format!("{first}（另有 {extra} 项提示，详见修改摘要／“应用至 FM27”窗口）"),
                Lang::En => format!("{first} (+{extra} more; see Diffs / Apply to FM27)"),
                Lang::Ko => format!("{first} (외 {extra}건 — 변경 요약/FM27에 적용 창 참고)"),
                Lang::Ja => format!("{first}（他 {extra} 件・変更一覧／「FM27へ反映」画面を参照）"),
            }
        }
    }

    pub(crate) fn action_apply_profile(&mut self, id: &str, cx: &mut Context<Self>) {
        self.commit_active_edit_buffer();
        let Some(p) = self.profiles.iter().find(|x| x.id == id).cloned() else {
            return;
        };
        let raw_cfg = LeverConfig::parse(&p.cfg_text);
        let mut cur = self.snapshot_undo();
        let opt_report = apply_saved_profile_with_undo(
            &mut cur,
            &mut self.undo_stack,
            &mut self.redo_stack,
            &p.id,
            &p.name,
            &raw_cfg,
            self.lang,
        );
        self.apply_snapshot_fields(cur);
        self.ws.star.clear_drafts();
        self.modal = None;
        self.armed_delete_id = None;
        let msg = if !opt_report.is_empty() {
            option_c_profile_applied_toast(self.lang, &p.name, opt_report)
        } else {
            let ch = self.config.active_channel_count();
            let ru = self.config.active_rule_count();
            let scope_lbl = match_scope_pill_label(self.config.scope, self.lang);
            copy_app::profile_applied_toast(self.lang, &p.name, ch, ru, scope_lbl)
        };
        let rep = self.config.validate_lang(self.lang);
        if rep.warnings.is_empty() {
            self.set_toast(ToastKind::Success, msg, None, cx);
        } else {
            let warn_s = Self::validation_warning_summary(self.lang, &rep.warnings);
            self.set_toast(ToastKind::Warning, format!("{msg} · {warn_s}"), None, cx);
        }
        cx.notify();
    }

    pub(crate) fn action_update_profile(&mut self, id: &str, cx: &mut Context<Self>) {
        let Some(_) = checked_output(self, None, cx) else { return };
        if let Err(msg) = self.ensure_profiles_safe_to_write() {
            self.set_toast(ToastKind::Error, msg, None, cx);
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
                    Lang::ZhCn => format!("已将当前工作台更新到方案“{pname}”"),
                    Lang::En => format!("Updated profile \"{pname}\" with current workbench settings"),
                    Lang::Ko => format!("현재 작업대 설정을 \"{pname}\" 프리셋에 반영했습니다"),
                    Lang::Ja => format!("現在の設定をプリセット「{pname}」へ上書き更新しました"),
                };
                self.set_toast(ToastKind::Success, msg, None, cx);
            }
            Err(e) => {
                self.profiles = prev_profiles;
                self.set_toast(ToastKind::Error, format!("{e}"), None, cx);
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
            self.set_toast(ToastKind::Error, msg, None, cx);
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
                    self.baseline_config = LeverConfig::realism();
                    self.active_preset = None;
                    self.baseline_preset = Some(BuiltinPreset::Realism);
                }
                let msg = match self.lang {
                    Lang::ZhTw => format!("已刪除方案「{removed_name}」，工作台目前的數值保持不變"),
                    Lang::ZhCn => format!("已删除方案“{removed_name}”，工作台当前的数值保持不变"),
                    Lang::En => format!("Deleted profile \"{removed_name}\"; current workbench values remain unchanged"),
                    Lang::Ko => format!("프리셋 \"{removed_name}\" 삭제됨 (현재 작업대 설정 유지)"),
                    Lang::Ja => format!("プリセット「{removed_name}」を削除しました（現在の設定は維持されます）"),
                };
                self.set_toast(ToastKind::Success, msg, None, cx);
            }
            Err(e) => {
                self.profiles = prev_profiles;
                self.set_toast(ToastKind::Error, format!("{e}"), None, cx);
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
        match export_selected_cfg(&path, &p.cfg_text, self.lang, HookRefusal::ExportProfileCfg) {
            Ok(out) => {
                let msg = match self.lang {
                    Lang::ZhTw => format!("已匯出 {fname}（放入 FM27 的 FM27EngineTuner 資料夾時請改名為 levers.cfg）"),
                    Lang::ZhCn => format!("已导出 {fname}（放入 FM27 的 FM27EngineTuner 文件夹时请改名为 levers.cfg）"),
                    Lang::En => format!("Exported {fname} (rename to levers.cfg when placing in FM27's FM27EngineTuner folder)"),
                    Lang::Ko => format!("{fname} 내보내기 완료 (FM27 FM27EngineTuner 폴더에 넣을 때 levers.cfg로 변경)"),
                    Lang::Ja => format!("{fname} を出力しました（FM27 へ反映する時は levers.cfg にリネームしてください）"),
                };
                self.set_toast(ToastKind::Success, msg, Some(out), cx);
            }
            Err((msg, dir)) => self.set_toast(ToastKind::Error, msg, dir, cx),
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
        match export_share_json(&path, &json, self.lang) {
            Ok(()) => {
                let msg = match self.lang {
                    Lang::ZhTw => format!("已匯出分享檔 {fname} · 對方在「匯入設定」選擇此檔案即可"),
                    Lang::ZhCn => format!("已导出分享档 {fname} · 对方在“导入设置”选择此文件即可"),
                    Lang::En => format!("Exported {fname} — share it for others to load via Import"),
                    Lang::Ko => format!("공유 파일 {fname} 내보내기 완료 (가져오기에서 바로 불러올 수 있음)"),
                    Lang::Ja => format!("共有ファイル {fname} を出力しました（インポートから読み込めます）"),
                };
                self.set_toast(ToastKind::Success, msg, Some(path), cx);
            }
            Err(e) => self.set_toast(ToastKind::Error, e.to_string(), None, cx),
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
        let mut cur = self.snapshot_undo();
        let opt_report = commit_external_import_with_undo(
            &mut cur,
            &mut self.undo_stack,
            &mut self.redo_stack,
            &prev.config,
            &prev.suggested_name,
        );
        self.apply_snapshot_fields(cur);
        self.ws.star.clear_drafts();
        self.import_error = None;
        let val_warnings = self.config.validate_lang(self.lang).warnings;

        if save_to_library {
            let name = if self.import_save_name.trim().is_empty() {
                prev.suggested_name.clone()
            } else {
                self.import_save_name.clone()
            };
            if let Err(lock_msg) = self.ensure_profiles_safe_to_write() {
                self.set_toast(ToastKind::Error, lock_msg, None, cx);
                self.modal = None;
                cx.notify();
                return;
            }
            let prev_profiles = self.profiles.clone();
            let (saved, _) =
                upsert_profile_lang(&mut self.profiles, &name, &prev.note, &self.config, self.lang);
            match save_profiles_to_path(&self.profiles_path, &self.profiles) {
                Ok(()) => {
                    let mut post_save = self.snapshot_undo();
                    link_saved_profile_after_external_import(
                        &mut post_save,
                        &mut self.undo_stack,
                        opt_report,
                        &saved,
                    );
                    self.apply_snapshot_fields(post_save);
                    let total = self.profiles.len();
                    let scope_lbl = match_scope_pill_label(self.config.scope, self.lang);
                    let msg = if !opt_report.is_empty() {
                        option_c_import_toast(
                            self.lang,
                            &saved.name,
                            prev.channel_count,
                            prev.rule_count,
                            opt_report,
                            Some(total),
                        )
                    } else {
                        match self.lang {
                            Lang::ZhTw => format!("已套用並存入我的方案「{}」· {scope_lbl} · 目前共 {total} 個方案", saved.name),
                            Lang::ZhCn => format!("已应用并存入我的方案“{}”· {scope_lbl} · 当前共 {total} 个方案", saved.name),
                            Lang::En => format!("Applied & saved \"{}\" · {scope_lbl} ({total} saved total)", saved.name),
                            Lang::Ko => format!("\"{}\" 적용 및 저장됨 · {scope_lbl} (총 {total}개 프리셋)", saved.name),
                            Lang::Ja => format!("「{}」を適用して保存しました · {scope_lbl}（計{total}件）", saved.name),
                        }
                    };
                    if val_warnings.is_empty() {
                        self.set_toast(ToastKind::Success, msg, None, cx);
                    } else {
                        let warn_s = Self::validation_warning_summary(self.lang, &val_warnings);
                        self.set_toast(ToastKind::Warning, format!("{msg} · {warn_s}"), None, cx);
                    }
                }
                Err(e) => {
                    self.profiles = prev_profiles;
                    let msg = match self.lang {
                        Lang::ZhTw => format!("設定已套用至工作台，但寫入方案庫失敗：{e}"),
                        Lang::ZhCn => format!("设置已应用至工作台，但写入方案库失败：{e}"),
                        Lang::En => format!("Applied to workbench, but failed to save profile: {e}"),
                        Lang::Ko => format!("작업대에 적용되었으나 프리셋 저장 실패: {e}"),
                        Lang::Ja => format!("設定は適用されましたが、プリセット保存に失敗しました：{e}"),
                    };
                    self.set_toast(ToastKind::Error, msg, None, cx);
                }
            }
        } else {
            let scope_lbl = match_scope_pill_label(self.config.scope, self.lang);
            let msg = if !opt_report.is_empty() {
                option_c_import_toast(
                    self.lang,
                    &prev.suggested_name,
                    prev.channel_count,
                    prev.rule_count,
                    opt_report,
                    None,
                )
            } else {
                match self.lang {
                    Lang::ZhTw => format!("已套用匯入設定「{}」：{} 個通道、{} 條規則 · {scope_lbl}", prev.suggested_name, prev.channel_count, prev.rule_count),
                    Lang::ZhCn => format!("已应用导入设置“{}”：{} 个通道、{} 条规则 · {scope_lbl}", prev.suggested_name, prev.channel_count, prev.rule_count),
                    Lang::En => format!("Applied import \"{}\": {} · {scope_lbl}", prev.suggested_name, crate::copy_app::en_channels_rules(prev.channel_count, prev.rule_count)),
                    Lang::Ko => format!("가져온 설정 \"{}\" 적용됨: {}개 채널, {}개 규칙 · {scope_lbl}", prev.suggested_name, prev.channel_count, prev.rule_count),
                    Lang::Ja => format!("「{}」を適用しました：{}ch・{}ルール · {scope_lbl}", prev.suggested_name, prev.channel_count, prev.rule_count),
                }
            };
            if val_warnings.is_empty() {
                self.set_toast(ToastKind::Success, msg, None, cx);
            } else {
                let warn_s = Self::validation_warning_summary(self.lang, &val_warnings);
                self.set_toast(ToastKind::Warning, format!("{msg} · {warn_s}"), None, cx);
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
            Lang::ZhCn => format!("已将“{nm}”还原为基准设置"),
            Lang::En => format!("Reset \"{nm}\" to baseline"),
            Lang::Ko => format!("\"{nm}\" 속성을 기준 설정으로 복원했습니다"),
            Lang::Ja => format!("「{nm}」を基準設定へ戻しました"),
        };
        self.set_toast(ToastKind::Success, msg, None, cx);
        cx.notify();
    }

    fn action_export_cfg(&mut self, cx: &mut Context<Self>) {
        let Some((_, rep)) = checked_output(self, None, cx) else { return };
        let Some(out_path) = rfd::FileDialog::new()
            .set_title(self.t("匯出 levers.cfg 設定檔", "导出 levers.cfg 配置文件", "Export levers.cfg", "levers.cfg 내보내기", "levers.cfg を出力"))
            .set_file_name("levers.cfg")
            .add_filter("Config (*.cfg)", &["cfg"])
            .save_file()
        else {
            return;
        };
        let text = self.config.serialize();
        match export_selected_cfg(&out_path, &text, self.lang, HookRefusal::ExportLevers) {
            Ok(p) => {
                let wrote_fm27_cfg = self
                    .fm27_info
                    .as_ref()
                    .map(|info| {
                        installed_levers_path(&info.path)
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
                    Lang::En => format!("Exported levers.cfg: {}", crate::copy_app::en_channels_rules(ch, ru)),
                    Lang::Ko => format!("levers.cfg 내보내기 완료: {ch}개 채널, {ru}개 규칙"),
                    Lang::Ja => format!("levers.cfg を出力しました：{ch}ch・{ru}ルール"),
                };
                if rep.warnings.is_empty() {
                    self.set_toast(ToastKind::Success, msg, Some(p), cx);
                } else {
                    let warn_s = Self::validation_warning_summary(self.lang, &rep.warnings);
                    self.set_toast(ToastKind::Warning, format!("{msg}\n{warn_s}"), Some(p), cx);
                }
            }
            Err((msg, dir)) => self.set_toast(ToastKind::Error, msg, dir, cx),
        }
        cx.notify();
    }

    fn open_deploy_confirm(&mut self, cx: &mut Context<Self>) {
        self.commit_active_edit_buffer();
        submit_drafts(self, None);
        self.dismiss_stale_toast();
        if let Some(ref info) = self.fm27_info {
            self.fm27_info = Some(inspect_fm27_dir(&info.path, info.source));
        }
        if let Some(job) = self.ws.hero.sync_and_reload() {
            self.read_heroes(job, cx);
        }
        self.ws.hero.refresh_deploy(self.lang);
        self.prepare_deploy_sianim(cx);
        self.modal = Some(OpenModal::DeployConfirm(self.config.scope));
        cx.notify();
    }

    fn sync_deployed_cfg(&mut self, game_dir: &Path, warn_on_err: bool, cx: &mut Context<Self>) {
        self.has_deployed_or_exported = false;
        let cfg_path = installed_levers_path(game_dir);
        match crate::levers_file::read_existing_levers(&cfg_path, self.lang) {
            Ok(crate::levers_file::ExistingLevers::Valid { config: disk_cfg, .. }) => {
                let first_attach = self.fm27_info.is_none();
                let history_clean = self.undo_stack.is_empty()
                    && self.redo_stack.is_empty()
                    && self.ws.star.draft_errors(&self.config.star_flair).is_empty();
                let mut cur = self.snapshot_undo();
                if adopt_disk_cfg_on_initial_attach(
                    &mut cur,
                    &self.balanced_baseline,
                    &self.profiles,
                    first_attach,
                    history_clean,
                    &disk_cfg,
                ) {
                    self.apply_snapshot_fields(cur);
                    self.ws.star.clear_drafts();
                }
                self.saved_config = disk_cfg;
                self.has_deployed_or_exported = true;
            }
            Ok(crate::levers_file::ExistingLevers::Missing) => {
                self.saved_config = self.config.clone();
            }
            Err(err) => {
                self.saved_config = self.config.clone();
                if warn_on_err {
                    self.set_toast(
                        ToastKind::Warning,
                        err.folder_switch_warning(self.lang),
                        Some(err.path().to_path_buf()),
                        cx,
                    );
                }
            }
        }
    }

    pub(crate) fn action_browse_fm27_folder(&mut self, cx: &mut Context<Self>) {
        self.commit_active_edit_buffer();
        submit_drafts(self, None);
        self.pick_fm27_folder(cx);
    }

    fn pick_fm27_folder(&mut self, cx: &mut Context<Self>) {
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
        self.set_manual_folder(normalize_fm27_dir(&folder), false, cx);
    }

    pub(crate) fn confirm_hero_folder(&mut self, discard: bool, cx: &mut Context<Self>) {
        if let Some(folder) = self.ws.hero.take_folder() && discard {
            self.set_manual_folder(folder, true, cx);
        }
        if let Some(read) = self.ws.hero.pending_language_read() {
            self.read_heroes(read, cx);
        }
        cx.notify();
    }

    fn set_manual_folder(&mut self, norm: PathBuf, confirmed: bool, cx: &mut Context<Self>) {
        if !is_valid_fm27_dir(&norm) {
            let msg = self.t(
                "所選資料夾不是有效的 FM27 遊戲安裝目錄（找不到 fm.exe，且不可選擇 Pre-Game Editor 或文件資料夾）",
                "所选文件夹不是有效的 FM27 游戏安装目录（找不到 fm.exe，且不可选择 Pre-Game Editor 或文档文件夹）",
                "Selected folder is not a valid FM27 game installation (fm.exe not found; Pre-Game Editor and Documents folders are excluded)",
                "선택한 폴더는 유효한 FM27 설치 경로가 아닙니다 (fm.exe 없음, Pre-Game Editor 및 문서 폴더 제외)",
                "選択したフォルダは有効な FM27 インストール先ではありません（fm.exe が見つかりません。Editor やドキュメントフォルダは対象外）",
            ).replace("fm.exe", GAME_EXE_LABEL);
            self.set_toast(ToastKind::Error, msg, None, cx);
            cx.notify();
            return;
        }
        if !self.ws.hero.change_folder(&norm, confirmed) {
            self.finish_edit_for_hero_modal();
            if self.ws.hero.input_locked() {
                self.set_toast(ToastKind::Warning, hero_text::text(HeroText::FolderBusy, self.lang), None, cx);
            }
            cx.notify();
            return;
        }
        let info = inspect_fm27_dir(&norm, Fm27DetectSource::Manual);
        let prev_scope = self.config.scope;
        self.sync_deployed_cfg(&info.path, true, cx);
        sync_deploy_modal_scope(&mut self.modal, prev_scope, self.config.scope);
        self.fm27_info = Some(info);
        self.reload_heroes(cx);
        self.ws.anim.deploy.opt_in = false;
        self.ws.anim.deploy.disarm_revert();
        self.start_anim_catalog_load(cx);
        self.mark_workbench_dirty();
        cx.notify();
    }

    fn checked_deploy_folder(&mut self, cx: &mut Context<Self>) -> Option<(PathBuf, Fm27DetectSource)> {
        if self.fm27_info.is_none() {
            self.pick_fm27_folder(cx);
        }
        let info = self.fm27_info.as_ref()?;
        if !is_valid_fm27_dir(&info.path) {
            let msg = self.t(
                "目標資料夾不是有效的 FM27 遊戲安裝目錄（找不到 fm.exe），請重新指定遊戲安裝路徑",
                "目标文件夹不是有效的 FM27 游戏安装目录（找不到 fm.exe），请重新指定游戏安装路径",
                "Target folder is not a valid FM27 installation (fm.exe not found). Please select the FM27 install directory.",
                "대상 폴더가 유효한 FM27 설치 경로가 아닙니다 (fm.exe 없음). 게임 설치 폴더를 다시 지정해 주세요.",
                "対象フォルダが有効な FM27 インストール先ではありません（fm.exe が見つかりません）。フォルダを再指定してください。",
            ).replace("fm.exe", GAME_EXE_LABEL);
            self.set_toast(ToastKind::Error, msg, None, cx);
            cx.notify();
            return None;
        }
        Some((info.path.clone(), info.source))
    }

    fn preflight_deploy_patch(&mut self, game_dir: &Path, cx: &mut Context<Self>) -> bool {
        let disk = fm27_sandbox::patch::inspect_sianim_disk_status(game_dir);
        let backup = fm27_sandbox::patch::inspect_backup_status(game_dir);
        if crate::ws::is_sianim_preflight_ready(&disk, &backup) {
            return true;
        }
        let pre = crate::deploy_commit::commit_opt_in_sianim(Some(crate::deploy_commit::SianimOptIn {
            fm27_game_dir: game_dir, patch_cfg: &self.ws.sianim_patch, lang: self.lang,
        }));
        if let Err(e) = pre {
            self.refresh_sianim_disk_status(cx);
            self.set_toast(ToastKind::Error, format!("{e:#}"), None, cx);
            cx.notify();
            return false;
        }
        true
    }

    pub(crate) fn action_execute_deploy(&mut self, pending_scope: MatchScope, cx: &mut Context<Self>) {
        if self.ws.anim.deploy.revert_busy { return; }
        let Some((deploy_cfg, rep)) = checked_output(self, Some(pending_scope), cx) else { return };
        if self.fm27_info.is_none() {
            let prev_scope = self.config.scope;
            self.pick_fm27_folder(cx);
            if self.fm27_info.is_some() {
                if let Some(job) = self.ws.hero.sync_and_reload() {
                    self.read_heroes(job, cx);
                }
                self.ws.hero.refresh_deploy(self.lang);
                self.prepare_deploy_sianim(cx);
                let next_scope = if pending_scope == prev_scope {
                    self.config.scope
                } else {
                    pending_scope
                };
                self.modal = Some(OpenModal::DeployConfirm(next_scope));
                cx.notify();
            }
            return;
        }
        let Some((game_dir, detect_src)) = self.checked_deploy_folder(cx) else { return };
        let text = deploy_cfg.serialize();
        let opt_in_sianim = (self.ws.anim.deploy_opt_in() && self.ws.sianim_patch.has_any_changes())
            .then(|| self.ws.sianim_patch.clone());
        if opt_in_sianim.is_some() && !self.preflight_deploy_patch(&game_dir, cx) { return; }
        let result = deploy_to_fm27_folder_with_sianim(&self.mod_status.origin, &text, &game_dir, None, self.lang);
        if let Some(read) = self.ws.hero.after_deploy(self.lang) { self.read_heroes(read, cx); }
        match result {
            Ok(mut outcome) => {
                self.fm27_info = Some(inspect_fm27_dir(&game_dir, detect_src));
                if !outcome.hook_missing_features.is_empty() {
                    let at = match outcome.dll_disposition {
                        crate::deploy_commit::DllDisposition::SkippedLocked => HookRefusal::DeployLocked,
                        crate::deploy_commit::DllDisposition::Unbundled => HookRefusal::DeployUnbundled,
                        crate::deploy_commit::DllDisposition::Updated | crate::deploy_commit::DllDisposition::Unchanged => HookRefusal::DeployOldSource,
                    };
                    let msg = incompatible_hook_message(self.lang, at, &outcome.hook_missing_features);
                    self.set_toast(ToastKind::Error, msg, Some(outcome.plugin_dir), cx);
                    cx.notify();
                    return;
                }
                if pending_scope != self.config.scope {
                    self.push_undo();
                    self.config.scope = pending_scope;
                }
                self.saved_config = self.config.clone();
                self.has_deployed_or_exported = true;
                self.modal = None;
                self.ws.anim.deploy.opt_in = false;
                let sianim_err = opt_in_sianim.as_ref().and_then(|patch_cfg| {
                    match crate::deploy_commit::commit_opt_in_sianim(Some(crate::deploy_commit::SianimOptIn {
                        fm27_game_dir: &game_dir, patch_cfg, lang: self.lang,
                    })) {
                        Ok(applied) => { outcome.sianim_applied = applied; None }
                        Err(err) => Some(format!("{err:#}")),
                    }
                });
                let sianim_suffix = outcome.sianim_applied.as_ref().map(|r| {
                    crate::anim_text::apply_sianim_toast_note(self.lang, r.patched_clips.len(), r.modified_schemas.len(), r.backup_created)
                });
                let with_sianim = |base: String| match sianim_suffix.as_deref() { Some(note) => format!("{base}\n{note}"), None => base };
                if outcome.skipped_locked_dlls {
                    let msg = self.t(
                        "已更新 levers.cfg（比賽間熱重載生效），但舊版引擎外掛 DLL 正被執行中的 FM27 鎖定或為唯讀而未覆寫；請關閉 FM27 後再次「套用至 FM27」以更新 DLL",
                        "已更新 levers.cfg（比赛间热重载生效），但旧版引擎插件 DLL 正被运行中的 FM27 锁定或为只读而未覆写；请关闭 FM27 后再次“应用至 FM27”以更新 DLL",
                        "Updated levers.cfg (hot-reload active), but the existing Match Plugin DLL(s) are locked by a running FM27 process or read-only. Close FM27 and run Apply to FM27 again to update the DLLs.",
                        "levers.cfg는 업데이트되었습니다(핫 리로드 반영). 다만 기존 매치 플러그인 DLL이 실행 중인 FM27에 잠겨 있거나 읽기 전용이라 덮어쓰지 못했습니다. FM27 종료 후 다시 'FM27에 적용'을 실행하세요.",
                        "levers.cfg は更新されました（ホットリロード有効）が、既存の試合プラグイン DLL が起動中の FM27 によりロック中または読み取り専用のため未更新です。FM27 終了後に再度「FM27へ反映」を実行してください。",
                    );
                    self.set_toast(ToastKind::Warning, with_sianim(msg.to_owned()), Some(outcome.plugin_dir), cx);
                } else if !outcome.plugin_installed {
                    let msg = self.t(
                        "已寫入 levers.cfg 至 FM27EngineTuner/，但此原始碼開發版未內嵌引擎外掛 DLL（請以 --features bundle-plugin 建置完整版）",
                        "已写入 levers.cfg 至 FM27EngineTuner/，但此源码开发版未内嵌引擎插件 DLL（请以 --features bundle-plugin 构建完整版）",
                        "Wrote levers.cfg to FM27EngineTuner/, but Match Plugin DLLs are not embedded in this dev build (build with --features bundle-plugin)",
                        "FM27EngineTuner/에 levers.cfg를 저장했지만 개발 빌드에는 매치 플러그인 DLL이 미포함됨 (--features bundle-plugin으로 빌드 필요)",
                        "FM27EngineTuner/ へ levers.cfg を書込みましたが開発版のため DLL 未同梱です（--features bundle-plugin でビルドしてください）",
                    );
                    self.set_toast(ToastKind::Warning, with_sianim(msg.to_owned()), Some(outcome.plugin_dir), cx);
                } else if !outcome.has_bepinex_core {
                    let msg = self.t(
                        "已套用至 {plugin_dir}，但尚未於遊戲目錄偵測到 BepInEx 6 (IL2CPP)；請先安裝 BepInEx 6 才能在遊戲內載入引擎外掛",
                        "已应用至 {plugin_dir}，但尚未在游戏目录检测到 BepInEx 6 (IL2CPP)；请先安装 BepInEx 6 才能在游戏内加载引擎插件",
                        "Applied to {plugin_dir}, but BepInEx 6 (IL2CPP) was not detected in the game root. Install BepInEx 6 IL2CPP so FM27 loads the Match Plugin.",
                        "{plugin_dir}에 적용되었으나 게임 폴더에서 BepInEx 6 (IL2CPP)가 감지되지 않았습니다. 게임 내 적용을 위해 BepInEx 6를 설치하세요.",
                        "{plugin_dir} へ配置しましたが、ゲームフォルダに BepInEx 6 (IL2CPP) が未検出です。読み込みには BepInEx 6 の導入が必要です。",
                    ).replace("{plugin_dir}", display_plugin_rel_dir(&outcome.plugin_dir));
                    self.set_toast(ToastKind::Warning, with_sianim(msg), Some(outcome.plugin_dir), cx);
                } else {
                    let msg = self.t(
                        "已套用至 {plugin_dir} · 比賽間自動熱重載生效，首次安裝請重開 FM27",
                        "已应用至 {plugin_dir} · 比赛间自动热重载生效，首次安装请重开 FM27",
                        "Applied to {plugin_dir} — hot-reloads between matches (restart FM27 on first install)",
                        "{plugin_dir} 적용 완료 — 경기 간 자동 핫 리로드 (최초 설치 시 FM27 재시작)",
                        "{plugin_dir} へ反映済・試合間に自動ホットリロード（初回のみ FM27 再起動）",
                    ).replace("{plugin_dir}", display_plugin_rel_dir(&outcome.plugin_dir));
                    if rep.warnings.is_empty() {
                        self.set_toast(ToastKind::Success, with_sianim(msg), Some(outcome.plugin_dir), cx);
                    } else {
                        let warn_s = Self::validation_warning_summary(self.lang, &rep.warnings);
                        self.set_toast(ToastKind::Warning, with_sianim(format!("{msg}\n{warn_s}")), Some(outcome.plugin_dir), cx);
                    }
                }
                if let Some(err_detail) = sianim_err {
                    let partial = crate::ws::partial_sianim_deploy_warning(self.lang, &err_detail);
                    if let Some((gen_id, dur)) = self.toast.upgrade_to_warning_append(&partial) {
                        self.schedule_toast_expire(gen_id, dur, cx);
                    }
                }
                if self.ws.hero.deploy.as_ref().is_some_and(|s| s.hook == HookHeroSupport::Missing)
                    && let Some((gen_id, dur)) = self.toast.upgrade_to_warning_append(
                        &deploy_text::fill(DeployText::HookMissing, self.lang, &[]),
                    )
                {
                    self.schedule_toast_expire(gen_id, dur, cx);
                }
                if outcome.sianim_applied.is_some() {
                    self.reload_anim_catalog(false, cx);
                } else {
                    self.refresh_sianim_disk_status(cx);
                }
            }
            Err(e) => {
                self.fm27_info = Some(inspect_fm27_dir(&game_dir, detect_src));
                self.sync_deployed_cfg(&game_dir, false, cx);
                self.refresh_sianim_disk_status(cx);
                self.set_toast(ToastKind::Error, format!("{e:#}"), None, cx);
            }
        }
        cx.notify();
    }

    fn action_export_zip(&mut self, cx: &mut Context<Self>) {
        let Some((_, rep)) = checked_output(self, None, cx) else { return };
        if !self.mod_status.has_plugin_dlls() {
            let msg = self.t(
                "此原始碼開發建置未內嵌引擎外掛 DLL，無法打包完整 Mod .zip（請先以 scripts/build-release.ps1 建置，或改用「匯出 levers.cfg」）",
                "此源码开发构建未内嵌引擎插件 DLL，无法打包完整 Mod .zip（请先以 scripts/build-release.ps1 构建，或改用“导出 levers.cfg”）",
                "Match Plugin DLLs are not bundled in this source-only build. Run scripts/build-release.ps1 (or --features bundle-plugin) to package a full Mod .zip, or use Export levers.cfg.",
                "이 개발 빌드에는 매치 플러그인 DLL이 포함되어 있지 않아 Mod .zip을 생성할 수 없습니다 (scripts/build-release.ps1로 빌드하거나 levers.cfg 내보내기 사용).",
                "この開発ビルドには試合プラグイン DLL が同梱されていないため Mod .zip を作成できません（scripts/build-release.ps1 でビルドするか levers.cfg 出力を使用）。",
            ).replace("scripts/build-release.ps1", crate::packager::RELEASE_SCRIPT);
            self.set_toast(ToastKind::Warning, msg, None, cx);
            cx.notify();
            return;
        }
        let preset_slug = self
            .active_profile_name
            .as_deref()
            .map(sanitize_filename)
            .or_else(|| {
                self.active_preset.map(|p| match p {
                    BuiltinPreset::Realism => "realism".to_string(),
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
        if let Some(job) = self.ws.hero.sync_and_reload() {
            self.read_heroes(job, cx);
        }
        let edits = self.ws.hero.edit_status();
        let sianim_patch = self.ws.sianim_patch.has_any_changes().then_some(&self.ws.sianim_patch);
        match package_mod_zip_with_sianim(
            &self.mod_status.origin, &text, &out_path, self.ws.hero.path(), sianim_patch, self.lang,
        ) {
            Ok((summary, heroes)) => {
                if self.fm27_info.is_none() {
                    self.saved_config = self.config.clone();
                    self.has_deployed_or_exported = true;
                }
                let kb = (summary.total_bytes + 512) / 1024;
                let n = summary.entry_count;
                let warn = (!rep.warnings.is_empty())
                    .then(|| Self::validation_warning_summary(self.lang, &rep.warnings));
                let warning = warn.is_some()
                    || matches!(heroes, ZipHeroes::SkipInvalid | ZipHeroes::SkipReadFailed);
                let msg = heroes.completion(self.lang, n, kb, edits, warn);
                let kind = if warning { ToastKind::Warning } else { ToastKind::Success };
                self.set_toast(kind, msg, Some(summary.output_path), cx);
            }
            Err(e) => {
                self.set_toast(ToastKind::Error, format!("{e:#}"), None, cx);
            }
        }
        cx.notify();
    }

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
                    self.config.set_gap_a(self.selected_id, val, safe_lo, &self.balanced_baseline);
                    self.active_preset = None;
                    self.mark_workbench_dirty();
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
                    self.mark_workbench_dirty();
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
                        self.mark_workbench_dirty();
                    }
                }
            }
            ActiveDrag::DossierScroll | ActiveDrag::RailScroll | ActiveDrag::WorkbenchScroll => {
                let s = self.last_scale_out.effective_scale;
                let pad = 4.0 * s;
                let min_vp = 24.0 * s;
                let min_thumb = 32.0 * s;
                let handle = match drag {
                    ActiveDrag::DossierScroll => &self.dossier_scroll,
                    ActiveDrag::WorkbenchScroll => &self.workbench_scroll,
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
            ActiveDrag::StarHold(..) | ActiveDrag::HeroHold(..) => {}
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
                            ca(tok::SCROLL_THUMB_A)
                        })
                        .hover(|s| s.bg(ca(tok::SCROLL_THUMB_HOVER_A))),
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
        if matches!(self.active_drag, Some(ActiveDrag::StarHold(..) | ActiveDrag::HeroHold(..))) && ev.pressed_button != Some(MouseButton::Left) {
            self.cancel_star_hold();
        }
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
        if self.active_drag.is_some() || self.ws.anim.play.scrubbing || self.ws.sandbox.playback.scrubbing {
            self.ws.anim.play.scrubbing = false;
            self.ws.sandbox.playback.scrubbing = false;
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

    pub(crate) fn render_left_rail(&self, cx: &mut Context<Self>) -> AnyElement {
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
                Lang::En => format!("{} {}", ids.len(), if ids.len() == 1 { "item" } else { "items" }),
                Lang::Ko => format!("{}개", ids.len()),
                Lang::Ja => format!("{}件", ids.len()),
            }
        };
        let heat_max = heat_log_max();

        crate::ui_ws_switch::rail_frame()
            .child(crate::ui_ws_switch::rail_context_head(
                self.t("屬性曲線", "属性曲线", "Attribute Curves", "능력치 곡선", "能力値カーブ"),
                self.t("三欄引擎儀表板 · 54 個可調屬性", "三栏引擎仪表板 · 54 个可调属性", "3-Pane Engine Desk · 54 Attributes", "3단 엔진 대시보드 · 54개 능력치", "3カラム詳細ボード · 全54能力"),
            ))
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

    fn badge_colors(tone: AttrBadgeTone) -> (u32, u32, u32) {
        match tone {
            AttrBadgeTone::Danger => (tok::ERR_SOFT, tok::ERR, tok::ERR),
            AttrBadgeTone::FreshGreen => (tok::PRIMARY_SOFT, tok::PRIMARY, tok::PRIMARY),
            AttrBadgeTone::HeadroomBlue => (tok::NERF_SOFT, tok::LINE, tok::NERF_INK),
            AttrBadgeTone::HeadroomBlueActive => (tok::NERF_SOFT, tok::NERF, tok::NERF_INK),
            AttrBadgeTone::FlatTopAmber => (tok::BOOST_SOFT, tok::BOOST, tok::BOOST_INK),
            AttrBadgeTone::AvoidIsoAmber => (tok::BOOST_SOFT, tok::LINE, tok::BOOST_INK),
        }
    }

    fn render_attr_row(&self, id: i32, heat_max: f64, cx: &mut Context<Self>) -> AnyElement {
        let sel = id == self.selected_id;
        let info = engine_attr(id);
        let name = attr_name(id, self.lang);
        let modified = self.config.is_channel_modified_from(id, &self.baseline_config);
        let (badge_txt, badge_col) = self.mult_badge(id);
        let show_mix_pill = rail_show_mix_pill(&self.config, id);
        let rail_tag = attr_cap_badges(id, self.config.channel(id).remap, self.lang)
            .into_iter()
            .find_map(|b| b.compact_rail.map(|lbl| (b.tone, lbl)));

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
                            .flex_1()
                            .min_w_0()
                            .overflow_hidden()
                            .flex()
                            .items_center()
                            .gap(u(5.))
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
                                    .min_w_0()
                                    .truncate()
                                    .text_size(u(12.5))
                                    .font_weight(if sel { FontWeight::SEMIBOLD } else { FontWeight::MEDIUM })
                                    .text_color(c(tok::INK))
                                    .child(name),
                            )
                            .when(modified, |d| {
                                d.child(
                                    div()
                                        .flex_none()
                                        .w(u(6.))
                                        .h(u(6.))
                                        .rounded(u(999.))
                                        .bg(c(tok::BOOST)),
                                )
                            }),
                    )
                    .child(
                        div()
                            .flex_none()
                            .flex()
                            .items_center()
                            .gap(u(4.))
                            .when_some(rail_tag, |row, (tone, lbl)| {
                                let (bg, border, fg) = Self::badge_colors(tone);
                                row.child(
                                    div()
                                        .px(u(4.))
                                        .rounded(u(4.))
                                        .bg(c(bg))
                                        .border_1()
                                        .border_color(c(border))
                                        .font_family(FONT_MONO)
                                        .text_size(u(9.5))
                                        .font_weight(FontWeight::BOLD)
                                        .text_color(c(fg))
                                        .whitespace_nowrap()
                                        .child(lbl),
                                )
                            })
                            .when(show_mix_pill, |row| {
                                row.child(
                                    div()
                                        .px(u(4.))
                                        .rounded(u(4.))
                                        .bg(c(tok::PRIMARY_SOFT))
                                        .border_1()
                                        .border_color(ca(tok::PIVOT_LINE_A))
                                        .text_size(u(9.5))
                                        .font_weight(FontWeight::BOLD)
                                        .text_color(c(tok::PRIMARY))
                                        .whitespace_nowrap()
                                        .child(rail_mix_pill_label(self.lang)),
                                )
                            })
                            .child(
                                div()
                                    .font_family(FONT_MONO)
                                    .text_size(u(11.5))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(c(badge_col))
                                    .whitespace_nowrap()
                                    .child(badge_txt),
                            ),
                    ),
            )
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
        channel_mult_badge(&self.config, id, self.lang)
    }

    pub(crate) fn render_workbench(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let id = self.selected_id;
        let info = engine_attr(id);
        let name = attr_name(id, self.lang);
        let cat = category_name(attr_category(id), self.lang);
        let (mult_txt, mult_col) = self.mult_badge(id);
        let ch_rule = self.config.channel(id);
        let ch_modified = self.config.is_channel_modified_from(id, &self.baseline_config);
        let header_badges = attr_cap_badges(id, ch_rule.remap, self.lang);
        let opt_preview = self.config.preview_option_c_optimization();
        let mult_sub = workbench_mult_sub(&self.config, id, self.lang);

        let watched_only = self.config.scope == MatchScope::WatchedOnly;

        div()
            .flex_1()
            .min_w_0()
            .h_full()
            .bg(c(tok::SURFACE))
            .flex()
            .flex_col()
            .min_h_0()
            .overflow_hidden()
            .child(
                div()
                    .flex_none()
                    .px(u(16.))
                    .pt(u(10.))
                    .pb(u(6.))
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
                                    BuiltinPreset::Realism,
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
                            .child(self.render_profiles_pill(cx))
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
                            .child(self.render_summary_pill(cx)),
                    ),
            )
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
                            .id("wb-body-scroll")
                            .flex_1()
                            .min_h_0()
                            .overflow_y_scroll()
                            .track_scroll(&self.workbench_scroll)
                            .px(u(16.))
                            .pt(u(4.))
                            .pb(u(12.))
                            .flex()
                            .flex_col()
                            .gap(u(10.))
                            .child(
                                div()
                                    .flex_none()
                                    .flex()
                                    .items_end()
                                    .justify_between()
                                    .gap(u(10.))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .flex()
                            .flex_col()
                            .gap(u(2.))
                            .child(
                                div()
                                    .flex()
                                    .flex_wrap()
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
                                    })
                                    .children(header_badges.into_iter().map(|b| {
                                        let (bg, border, fg) = Self::badge_colors(b.tone);
                                        div()
                                            .px(u(7.))
                                            .py(u(2.))
                                            .rounded(u(999.))
                                            .bg(c(bg))
                                            .border_1()
                                            .border_color(c(border))
                                            .text_size(u(10.5))
                                            .font_weight(FontWeight::SEMIBOLD)
                                            .text_color(c(fg))
                                            .whitespace_nowrap()
                                            .child(b.label)
                                    })),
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
                            .flex_none()
                            .flex()
                            .items_center()
                            .gap(u(10.))
                            .when(ch_modified, |d| {
                                d.child(
                                    div()
                                        .id("btn-reset-ch")
                                        .flex_none()
                                        .whitespace_nowrap()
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
                                            .whitespace_nowrap()
                                            .child(mult_txt),
                                    )
                                    .child(
                                        div()
                                            .text_size(u(11.))
                                            .text_color(c(tok::MUTED))
                                            .whitespace_nowrap()
                                            .child(mult_sub),
                                    ),
                            ),
                    ),
            )
            .when(!opt_preview.is_empty(), |body| {
                let has_fix = opt_preview.capped_to_100 > 0 || opt_preview.normalized_mixes > 0;
                let (bg_col, bd_col, txt_col) = if has_fix {
                    (tok::BOOST_SOFT, tok::BOOST, tok::BOOST_INK)
                } else {
                    (tok::PRIMARY_SOFT, tok::PRIMARY, tok::INK)
                };
                body.child(
                    div()
                        .flex_none()
                        .px(u(10.))
                        .py(u(7.))
                        .rounded(u(8.))
                        .bg(c(bg_col))
                        .border_1()
                        .border_color(c(bd_col))
                        .flex()
                        .flex_wrap()
                        .items_center()
                        .justify_between()
                        .gap(u(8.))
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .text_size(u(11.5))
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(c(txt_col))
                                .child(option_c_preview_summary(opt_preview, self.lang)),
                        )
                        .child(
                            div()
                                .id("wb-apply-option-c")
                                .flex_none()
                                .h(u(26.))
                                .px(u(10.))
                                .rounded(u(6.))
                                .bg(c(tok::PRIMARY))
                                .hover(|s| s.bg(c(tok::PRIMARY_HOVER)))
                                .text_size(u(11.5))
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
                )
            })
            .child(self.render_pipeline_card(cx))
            .child(self.render_comparator_section(cx))
            .child(self.render_controls_row(cx)),
                    )
                    .children(self.render_vscrollbar(
                        "wb-vbar",
                        &self.workbench_scroll,
                        ActiveDrag::WorkbenchScroll,
                        cx,
                    )),
            )
            .into_any_element()
    }

    fn render_pipeline_card(&self, cx: &mut Context<Self>) -> AnyElement {
        let id = self.selected_id;
        let info = engine_attr(id);
        let state = self.match_state;
        let t = trace_attr_in_state(&self.config, id, self.probe_fm, state);
        let m_tmod = temp_mod_for_attr(id, t.mod_val, state);
        let name = attr_name(id, self.lang);
        let ch_rule = self.config.channel(id);
        let remap = ch_rule.remap;
        let has_slope_remap = remap.map(|r| (r.a - 1.0).abs() > 0.0005).unwrap_or(false);
        let has_non_default_remap = remap
            .map(|r| !r.is_approx_eq(&RemapRule::default()))
            .unwrap_or(false);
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
        } else if channel_has_active_mix(&self.config, id) {
            self.t("僅套用融合", "仅套用融合", "Mix only", "연계만 적용", "連動のみ").to_string()
        } else {
            self.t("原值不變", "原值不变", "Unchanged", "원값 유지", "変更なし").to_string()
        };
        let pre_sub = if id == 41 {
            self.t("自由度 10 (÷2+25)", "自由度 10 (÷2+25)", "÷2 + 25 (CF 10)", "자유도10 (÷2+25)", "創造性10 (÷2+25)")
        } else {
            info.precomp_compact(self.lang)
        };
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
        let (pivot_fm, _) = self.active_pivot(id);
        if self.probe_fm == pivot_fm && (t.mod_val - self.probe_fm * 5).abs() <= 1 {
            if pivot_fm == 20 {
                cap.push_str(self.t(
                    " 20 分錨點，世界級球星固定在上限，向下拉開差距。",
                    " 20 分锚点，世界级球星固定在上限，向下拉开差距。",
                    " 20-Point Anchor: world-class ratings stay pinned at the cap while lower ratings separate downward.",
                    " 20점 기준점: 최상위 능력치는 상한에 고정되고 하위 구간과의 격차가 벌어집니다.",
                    " 20点アンカーのため最高値は上限に固定され、下位との差が広がります。",
                ));
            } else {
                cap.push_str(&match self.lang {
                    Lang::ZhTw => format!(" {pivot_fm} 分錨點，此區段球員維持原位。"),
                    Lang::ZhCn => format!(" {pivot_fm} 分锚点，该区间的球员保持原值。"),
                    Lang::En => format!(" {pivot_fm}-Point Anchor: ratings near {pivot_fm} stay anchored."),
                    Lang::Ko => format!(" {pivot_fm}점 기준점: 이 구간의 능력치는 그대로 유지됩니다."),
                    Lang::Ja => format!(" {pivot_fm}点アンカーのため、この付近の能力値は変わりません。"),
                });
            }
        }
        if t.mod_val < 0 {
            let mv = fmt_minus_int(t.mod_val);
            cap.push_str(&match self.lang {
                Lang::ZhTw => format!(" 改後值 {mv} 進入模組負值區抵銷原版保底。"),
                Lang::ZhCn => format!(" 改后值 {mv} 进入 Mod 负值区抵消原版保底。"),
                Lang::En => format!(" Modded raw {mv} enters the Mod Negative Zone to offset vanilla's floor."),
                Lang::Ko => format!(" 모드 원값 {mv}가 모드 음수 구간에 들어가 원판 하한 보정을 상쇄합니다."),
                Lang::Ja => format!(" 変更値 {mv} がMod負値領域に入り原版の底上げを相殺します。"),
            });
        }
        let shield_hi = remap.map(|r| r.hi).unwrap_or(127).max(t.mod_val);
        if t.engine_capped || (id == 41 && t.mod_val > ENGINE_MAX_RAW) {
            cap.push_str(&pipe_cap_caption(id, t.mod_val, shield_hi, self.lang));
        } else if !state.is_fresh() && t.mod_val > ENGINE_MAX_RAW && cap127_tier(id) == Cap127Tier::HeadroomRecommended {
            let mv = fmt_minus_int(t.mod_val);
            let adj = fmt_minus_int(t.mod_val + m_tmod);
            cap.push_str(&match self.lang {
                Lang::ZhTw => format!(" {shield_hi} 護盾吸收了場上扣分（{mv} → {adj}），保住了頂級球星的表現水準。"),
                Lang::ZhCn => format!(" {shield_hi} 护盾抵消了场上扣分（{mv} → {adj}），保住了高分水准。"),
                Lang::En => format!(" {shield_hi} Shield absorbed the match penalty ({mv} → {adj}), preserving high-end output."),
                Lang::Ko => format!(" {shield_hi} 완충 구간이 경기 페널티를 흡수했습니다({mv} → {adj})."),
                Lang::Ja => format!(" {shield_hi} 緩衝枠が試合中の減点を吸収しました（{mv} → {adj}）。"),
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
            .child({
                let oop_m = oop_multiplier(id);
                let state_hint: Option<(u32, u32, SharedString)> = if id == 41 {
                    let fm20_raw = self.config.eval_channel_curve(41, 100.0);
                    let (boosted, lbl) = flair_match_state_pill(fm20_raw, self.lang);
                    let (bg, fg) = if boosted {
                        (tok::PRIMARY_SOFT, tok::PRIMARY)
                    } else {
                        (tok::FILL, tok::MUTED)
                    };
                    Some((bg, fg, lbl.into()))
                } else if oop_m == 3 {
                    Some((
                        tok::NERF_SOFT,
                        tok::NERF_INK,
                        self.t("客串 −3×", "客串 −3×", "−3× OOP", "비주포 −3×", "適性外 −3×")
                            .into(),
                    ))
                } else if oop_m == 2 {
                    Some((
                        tok::NERF_SOFT,
                        tok::NERF_INK,
                        self.t("客串 −2×", "客串 −2×", "−2× OOP", "비주포 −2×", "適性外 −2×")
                            .into(),
                    ))
                } else if is_outfield_oop_exempt(id) {
                    Some((
                        tok::FILL,
                        tok::MUTED,
                        self.t(
                            "外場免客串扣分（門將 −1×）",
                            "外场免客串扣分（门将 −1×）",
                            "Outfield OOP-Exempt",
                            "필드 비주포 면제",
                            "フィールド適性外免除",
                        )
                        .into(),
                    ))
                } else if id == 30 {
                    Some((
                        tok::FILL,
                        tok::MUTED,
                        self.t("上限前 +20", "截断前 +20", "Pre-cap +20", "상한 전 +20", "上限前 +20")
                            .into(),
                    ))
                } else {
                    None
                };
                div()
                    .h(u(24.))
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap(u(6.))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(u(6.))
                            .child(
                                div()
                                    .text_size(u(11.))
                                    .font_weight(FontWeight::MEDIUM)
                                    .text_color(c(tok::MUTED))
                                    .whitespace_nowrap()
                                    .child(self.t("場上狀態", "场上状态", "Match State", "경기 상태", "試合状態")),
                            )
                            .child(
                                div()
                                    .p(u(1.5))
                                    .rounded(u(6.))
                                    .bg(c(tok::FILL))
                                    .flex()
                                    .items_center()
                                    .gap(u(2.))
                                    .children(
                                        [
                                            (
                                                "ms-fresh",
                                                0u8,
                                                state.is_fresh(),
                                                self.t("滿血 100%", "满血 100%", "Fresh 100%", "체력 100%", "万全 100%"),
                                            ),
                                            (
                                                "ms-t50",
                                                1u8,
                                                state == MatchStatePreview::tired_50(),
                                                self.t("50% 體力", "50% 体力", "50% Cond", "체력 50%", "体力 50%"),
                                            ),
                                            (
                                                "ms-t50-oop",
                                                2u8,
                                                !matches!(state.oop, crate::engine::OopLevel::Natural),
                                                match state.oop {
                                                    crate::engine::OopLevel::Competent => self.t(
                                                        "50%+勝任客串",
                                                        "50%+胜任客串",
                                                        "50% + Comp",
                                                        "50%+비주포(가능)",
                                                        "50%+適性並",
                                                    ),
                                                    crate::engine::OopLevel::Accomplished => self.t(
                                                        "50%+熟練客串",
                                                        "50%+熟练客串",
                                                        "50% + Accomp",
                                                        "50%+비주포(능숙)",
                                                        "50%+適性熟練",
                                                    ),
                                                    _ => self.t(
                                                        "50%+客串",
                                                        "50%+客串",
                                                        "50% + OOP",
                                                        "50%+비주포",
                                                        "50%+適性外",
                                                    ),
                                                },
                                            ),
                                        ]
                                        .into_iter()
                                        .map(|(btn_id, kind, on, lbl)| {
                                            div()
                                                .id(btn_id)
                                                .px(u(7.))
                                                .py(u(2.))
                                                .rounded(u(4.5))
                                                .text_size(u(10.5))
                                                .whitespace_nowrap()
                                                .cursor(CursorStyle::PointingHand)
                                                .when(on, |d| {
                                                    d.bg(c(tok::SURFACE))
                                                        .text_color(c(if kind == 0 {
                                                            tok::PRIMARY
                                                        } else {
                                                            tok::BOOST_INK
                                                        }))
                                                        .font_weight(FontWeight::SEMIBOLD)
                                                })
                                                .when(!on, |d| {
                                                    d.text_color(c(tok::MUTED))
                                                        .hover(|s| s.text_color(c(tok::INK)))
                                                })
                                                .on_click(cx.listener(move |this, _, _, cx| {
                                                    this.match_state = match kind {
                                                        0 => MatchStatePreview::fresh(),
                                                        1 => MatchStatePreview::tired_50(),
                                                        _ => this.match_state.toggle_or_cycle_oop(),
                                                    };
                                                    cx.notify();
                                                }))
                                                .child(lbl)
                                        }),
                                    ),
                            ),
                    )
                    .when_some(state_hint, |row, (bg, fg, lbl)| {
                        row.child(
                            div()
                                .px(u(6.))
                                .py(u(1.5))
                                .rounded(u(999.))
                                .bg(c(bg))
                                .text_size(u(10.))
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(c(fg))
                                .whitespace_nowrap()
                                .child(lbl),
                        )
                    })
            })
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
                        self.t("模組調整後", "Mod 调整后", "Modded Raw", "모드 조정", "Mod調整後"),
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
                        format_pipeline_raw_cell(id, t.mod_val, state),
                        false,
                        false,
                        false,
                    ))
                    .child(self.render_pipe_cell(
                        if info.gated() || id == 41 {
                            fmt_minus_int(t.m_pre)
                        } else {
                            self.t("原值直通", "原值直通", "Pass-through", "원값 직통", "そのまま").to_string()
                        },
                        false,
                        !(info.gated() || id == 41),
                        false,
                    ))
                    .child(self.render_pipe_cell(t.m_out.to_string(), false, false, true)),
            )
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
                    .child(self.render_pipe_cell(
                        format_pipeline_raw_cell(id, t.raw, state),
                        true,
                        false,
                        false,
                    ))
                    .child(self.render_pipe_cell(
                        if info.gated() || id == 41 {
                            t.v_pre.to_string()
                        } else {
                            self.t("原值直通", "原值直通", "Pass-through", "원값 직통", "そのまま").to_string()
                        },
                        true,
                        !(info.gated() || id == 41),
                        false,
                    ))
                    .child(self.render_pipe_cell(t.v_out.to_string(), true, false, true)),
            )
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
        let (pivot_fm, _) = self.active_pivot(id);

        let body = if mode == CompareMode::Curve {
            let mut v_pts = [0i32; 20];
            let mut m_pts = [0i32; 20];
            for fm in 1..=20 {
                let tr = trace_attr_in_state(&self.config, id, fm, self.match_state);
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
                state_badge: self.match_state.badge_label(self.lang),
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
            } else if foot || id == 41 {
                26.0
            } else {
                20.0
            };
            let anchor_val = if engine_mode {
                trace_attr_in_state(&self.config, id, pivot_fm, self.match_state).v_out as f64
            } else {
                pivot_fm as f64
            };
            let anchor_frac = (anchor_val / max_val).clamp(0.0, 1.0) as f32;
            let av = anchor_val as i32;
            let mv = max_val as i32;
            let merged_anchor_hdr = comparator_anchor_header_merged(
                anchor_frac,
                engine_mode,
                pivot_fm,
                av,
                mv,
                self.lang,
            );
            let anchor_near_right = merged_anchor_hdr.is_some();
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
                                            .whitespace_nowrap()
                                            .font_weight(FontWeight::SEMIBOLD)
                                            .text_color(c(tok::PRIMARY))
                                            .child(if engine_mode {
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
                                            .whitespace_nowrap()
                                            .child(match self.lang {
                                                Lang::ZhTw | Lang::ZhCn => format!("上限 {mv}"),
                                                Lang::En => format!("Max {mv}"),
                                                Lang::Ko => format!("최대 {mv}"),
                                                Lang::Ja => format!("上限 {mv}"),
                                            }),
                                    )
                                })
                                .when_some(merged_anchor_hdr, |ax, hdr| {
                                    ax.child(
                                        div()
                                            .absolute()
                                            .right_0()
                                            .whitespace_nowrap()
                                            .font_weight(FontWeight::SEMIBOLD)
                                            .text_color(c(tok::PRIMARY))
                                            .child(hdr),
                                    )
                                }),
                        )
                        .child(div().w(u(148.)).flex_none()),
                )
                .children(tiers.into_iter().enumerate().map(|(idx, (fm, lbl))| {
                    let (v_num, m_num, is_capped) = if engine_mode {
                        let tr = trace_attr_in_state(&self.config, id, fm, self.match_state);
                        (tr.v_out as f64, tr.m_out as f64, tr.engine_capped)
                    } else {
                        (
                            fm as f64,
                            self.config.eval_feel_fm(id, fm as f64),
                            id != 41 && self.config.is_engine_capped_fm(id, fm as f64),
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
                                .child(
                                    div()
                                        .absolute()
                                        .top_0()
                                        .bottom_0()
                                        .left(gpui::relative(anchor_frac.min(0.998)))
                                        .w(px(1.))
                                        .bg(ca(tok::PIVOT_LINE_A)),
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
        let anchor_raw = self.config.eval_channel_curve(id, pivot_raw);
        let anchor_fm = anchor_raw as f64 / 5.0;
        let anchor_tip_lbl = match self.lang {
            Lang::ZhTw => format!("{pivot_fm} 分錨點"),
            Lang::ZhCn => format!("{pivot_fm} 分锚点"),
            Lang::En => format!("{pivot_fm}-Point Anchor"),
            Lang::Ko => format!("{pivot_fm}점 기준점"),
            Lang::Ja => format!("{pivot_fm}点アンカー"),
        };
        let ch_capped_top = id != 41
            && (self.config.is_engine_capped_fm(id, 20.0)
                || self.config.is_engine_capped_fm(id, 18.0));
        let headroom_supported = supports_headroom_127(id);
        let cur_hi = ch_rule.remap.map(|r| r.hi).unwrap_or(ENGINE_MAX_RAW);
        let cap_100_active = cur_hi <= ENGINE_MAX_RAW;
        let cap_127_active = cur_hi > ENGINE_MAX_RAW;
        let fm20_raw = self.config.eval_channel_curve(id, 100.0);
        let guard_note =
            attr_controls_guard_note(id, ch_rule.remap, fm20_raw, ch_capped_top, self.lang);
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
        let t18 = trace_attr_in_state(&self.config, id, 18, self.match_state);
        let t8 = trace_attr_in_state(&self.config, id, 8, self.match_state);
        let f18 = feel_effective_raw(id, self.config.eval_channel_curve(id, 90.0)) as f64 / 5.0;
        let f8 = feel_effective_raw(id, self.config.eval_channel_curve(id, 40.0)) as f64 / 5.0;
        let extreme_val = if is_speed_attr(id) { g_lo } else { g_hi };

        let mixes = self.config.channel(id).mixes;
        while self.mix_slider_bounds.len() < mixes.len() {
            self.mix_slider_bounds.push(Rc::new(Cell::new(None)));
        }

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
                    .child(if (anchor_raw as f64 - pivot_raw).abs() <= 0.6 {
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
                            self.t("寫實預設", "写实预设", "Realism", "리얼리즘", "リアル"),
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
            .when(headroom_supported, |box_d| {
                let cap127_lbl = if (101..127).contains(&cur_hi) {
                    let label = if id == 41 {
                        self.t("上限", "上限", "Cap", "상한", "上限")
                    } else {
                        self.t("護盾", "护盾", "Shield", "완충", "緩衝")
                    };
                    format!("{label} {cur_hi} → 127")
                } else if id == 41 {
                    self.t(
                        "上限 127 · 滿血突破",
                        "上限 127 · 满血突破",
                        "Cap 127 · Fresh Boost",
                        "상한 127 · 돌파",
                        "上限 127 · 万全突破",
                    ).to_string()
                } else {
                    self.t(
                        "上限 127 · 護盾",
                        "上限 127 · 护盾",
                        "Cap 127 · Shield",
                        "상한 127 · 완충",
                        "上限 127 · 緩衝枠",
                    ).to_string()
                };
                let cap127_ink = if id == 41 { tok::PRIMARY } else { tok::NERF_INK };
                box_d.child(
                    div()
                        .mt(u(2.))
                        .p(u(2.))
                        .rounded(u(7.))
                        .bg(c(tok::FILL))
                        .flex()
                        .items_center()
                        .gap(u(2.))
                        .child(
                            div()
                                .id("cap-toggle-100")
                                .flex_1()
                                .h(u(24.))
                                .px(u(6.))
                                .rounded(u(5.))
                                .flex()
                                .items_center()
                                .justify_center()
                                .text_size(u(11.))
                                .whitespace_nowrap()
                                .cursor(CursorStyle::PointingHand)
                                .when(cap_100_active, |d| {
                                    d.bg(c(tok::SURFACE))
                                        .text_color(c(tok::PRIMARY))
                                        .font_weight(FontWeight::SEMIBOLD)
                                })
                                .when(!cap_100_active, |d| {
                                    d.text_color(c(tok::MUTED))
                                        .hover(|s| s.text_color(c(tok::INK)))
                                })
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    this.action_toggle_headroom_127(id, false, cx);
                                }))
                                .child(self.t(
                                    "上限 100 · 標準",
                                    "上限 100 · 标准",
                                    "Cap 100 · Standard",
                                    "상한 100 · 표준",
                                    "上限 100 · 標準",
                                )),
                        )
                        .child(
                            div()
                                .id("cap-toggle-127")
                                .flex_1()
                                .h(u(24.))
                                .px(u(6.))
                                .rounded(u(5.))
                                .flex()
                                .items_center()
                                .justify_center()
                                .text_size(u(11.))
                                .whitespace_nowrap()
                                .cursor(CursorStyle::PointingHand)
                                .when(cap_127_active, |d| {
                                    d.bg(c(tok::SURFACE))
                                        .when((101..127).contains(&cur_hi), |d| {
                                            d.border_1().border_color(c(cap127_ink))
                                        })
                                        .text_color(c(cap127_ink))
                                        .font_weight(FontWeight::SEMIBOLD)
                                })
                                .when(!cap_127_active, |d| {
                                    d.text_color(c(tok::MUTED))
                                        .hover(|s| s.text_color(c(tok::INK)))
                                })
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    this.action_toggle_headroom_127(id, true, cx);
                                }))
                                .child(cap127_lbl),
                        ),
                )
            })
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
            .when_some(guard_note, |box_d, (tone, msg)| {
                let (bg, border, fg) = Self::badge_colors(tone);
                box_d.child(
                    div()
                        .px(u(8.))
                        .py(u(6.))
                        .rounded(u(7.))
                        .bg(c(bg))
                        .border_1()
                        .border_color(c(border))
                        .text_size(u(11.))
                        .line_height(u(15.5))
                        .text_color(c(fg))
                        .child(msg),
                )
            });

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
                                    this.dismiss_stale_toast();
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
                                "此属性当前不参与任何融合；可直接调整左侧差距倍率，或点右上“+ 新增来源”建立自定义融合。",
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
            let off_sum = mix_sum_is_off_unit(sum);
            let unblended_12 =
                feel_effective_raw(id, self.config.eval_channel_curve(id, 60.0)) as f64 / 5.0;
            let ex_raw = self.config.help_example_12_18(id);
            let ex_val = if !is_foot_attr(id) && id != 41 {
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
                                    let spct_str = format_off_sum_pct(sum);
                                    match (self.lang, sum > 1.0) {
                                        (Lang::ZhTw, true) => format!("合計 {spct_str}%，手感會虛高"),
                                        (Lang::ZhTw, false) => format!("合計 {spct_str}%，手感會偏低"),
                                        (Lang::ZhCn, true) => format!("合计 {spct_str}%，手感会虚高"),
                                        (Lang::ZhCn, false) => format!("合计 {spct_str}%，手感会偏低"),
                                        (Lang::En, true) => format!("Sum {spct_str}% (inflated)"),
                                        (Lang::En, false) => format!("Sum {spct_str}% (reduced)"),
                                        (Lang::Ko, true) => format!("합계 {spct_str}% (과대 평가)"),
                                        (Lang::Ko, false) => format!("합계 {spct_str}% (과소 평가)"),
                                        (Lang::Ja, true) => format!("合計 {spct_str}%（高め）"),
                                        (Lang::Ja, false) => format!("合計 {spct_str}%（低め）"),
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
                                                        cx,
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
                                                        cx,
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
                                            this.dismiss_stale_toast();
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
            .flex_none()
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

    fn render_bottom_bar(&self, cx: &mut Context<Self>) -> AnyElement {
        let dirty = !self.config.has_same_config(&self.saved_config);
        let ch_n = self.config.active_channel_count();
        let r_n = self.config.active_rule_count();
        let mod_off = mod_is_off(&self.config);
        let prof_edited = self.active_profile_id.is_some()
            && (self.config.modified_channel_count(&self.baseline_config) > 0
                || self.config.setting_diff_count(&self.baseline_config) > 0);

        let badge_txt = fm27_badge_text(self.fm27_info.as_ref().map(|i| i.source), self.lang);
        let status_line = status_line(&StatusInputs {
            star: &self.config.star_flair,
            lang: self.lang,
            profile_name: self.active_profile_name.as_deref(),
            profile_edited: prof_edited,
            mod_off,
            dirty,
            has_deployed_or_exported: self.has_deployed_or_exported,
            channels: ch_n,
            rules: r_n,
            scope: self.config.scope,
        });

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
                            .on_click(cx.listener(|this, _, _, cx| this.open_deploy_confirm(cx)))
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
                            this.dismiss_stale_toast();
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
                        fm27_tuner_core::vocab::deploy_action(self.lang),
                        cx.listener(|this, _, _, cx| this.open_deploy_confirm(cx)),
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
        set_active_theme(self.theme);

        let scroll_capture_app = cx.weak_entity();
        let ui_font = self.lang.font();

        let free_stage = matches!(self.ws.active, crate::ws::Workspace::Sandbox | crate::ws::Workspace::AnimLib);
        let root = div()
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
            .on_mouse_up_out(MouseButton::Left, cx.listener(Self::handle_root_mouse_up))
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
            );
        if free_stage {
            let body = match self.ws.active {
                crate::ws::Workspace::Sandbox => self.render_sandbox_free_workspace(window, cx),
                _ => self.render_anim_free_workspace(window, cx),
            };
            root.child(body).children(self.render_overlays(cx))
        } else {
            root
                .child(self.render_top_nav_bar(cx))
                .child(
                    div()
                        .flex_1()
                        .min_h_0()
                        .w_full()
                        .flex()
                        .overflow_hidden()
                        .children(self.render_workspace_columns(window, cx)),
                )
                .child(self.render_bottom_bar(cx))
                .children(self.render_overlays(cx))
        }
    }
}

fn mix_sum_is_off_unit(sum: f64) -> bool {
    (sum - 1.0).abs() > 1e-4
}

pub(crate) fn rail_mix_pill_label(lang: Lang) -> &'static str {
    pick(lang, "融合", "融合", "Mix", "연계", "連動")
}

pub(crate) fn channel_has_active_mix(cfg: &LeverConfig, id: i32) -> bool {
    let ch = cfg.channel(id);
    cfg.help_share(id) > 0.005
        || (!ch.mixes.is_empty() && mix_sum_is_off_unit(ch.mix_weight_sum()))
}

pub(crate) fn rail_show_mix_pill(cfg: &LeverConfig, id: i32) -> bool {
    if !channel_has_active_mix(cfg, id) {
        return false;
    }
    let ch = cfg.channel(id);
    let a = ch.remap.map(|r| r.a).unwrap_or(1.0);
    let has_non_default_remap = ch
        .remap
        .map(|r| !r.is_approx_eq(&RemapRule::default()))
        .unwrap_or(false);
    (a - 1.0).abs() > 0.005 || has_non_default_remap
}

pub(crate) fn channel_mult_badge(cfg: &LeverConfig, id: i32, lang: Lang) -> (String, u32) {
    let ch = cfg.channel(id);
    let a = ch.remap.map(|r| r.a).unwrap_or(1.0);
    let has_non_default_remap = ch
        .remap
        .map(|r| !r.is_approx_eq(&RemapRule::default()))
        .unwrap_or(false);
    if (a - 1.0).abs() > 0.005 {
        let col = if a > 1.0 { tok::BOOST_INK } else { tok::NERF_INK };
        (format!("×{a:.2}"), col)
    } else if has_non_default_remap {
        (
            pick(lang, "微調", "微调", "Custom", "조정", "調整").to_string(),
            tok::PRIMARY,
        )
    } else if channel_has_active_mix(cfg, id) {
        (rail_mix_pill_label(lang).to_string(), tok::PRIMARY)
    } else {
        (
            pick(lang, "原版", "原版", "Base", "원판", "原版").to_string(),
            tok::SUBTLE,
        )
    }
}

pub(crate) fn workbench_mult_sub(cfg: &LeverConfig, id: i32, lang: Lang) -> &'static str {
    let ch = cfg.channel(id);
    let a = ch.remap.map(|r| r.a).unwrap_or(1.0);
    let has_non_default_remap = ch
        .remap
        .map(|r| !r.is_approx_eq(&RemapRule::default()))
        .unwrap_or(false);
    let has_mix = channel_has_active_mix(cfg, id);
    if a > 1.005 {
        if has_mix {
            pick(
                lang,
                "強弱差距放大 · 含融合",
                "强弱差距放大 · 含融合",
                "Gap Amplified · Mix",
                "격차 확대 · 연계",
                "実力差拡大・連動あり",
            )
        } else {
            pick(lang, "強弱差距放大", "强弱差距放大", "Gap Amplified", "격차 확대", "実力差拡大")
        }
    } else if a < 0.995 {
        if has_mix {
            pick(
                lang,
                "優勢收斂 · 含融合",
                "优势收敛 · 含融合",
                "Gap Tightened · Mix",
                "격차 완화 · 연계",
                "優位抑制・連動あり",
            )
        } else {
            pick(lang, "優勢收斂", "优势收敛", "Gap Tightened", "격차 완화", "優位抑制")
        }
    } else if has_non_default_remap {
        if has_mix {
            pick(
                lang,
                "進階位移/範圍 · 含融合",
                "高级位移/范围 · 含融合",
                "Offset / Bounds · Mix",
                "오프셋/범위 · 연계",
                "オフセット/範囲・連動",
            )
        } else {
            pick(
                lang,
                "進階位移/範圍",
                "高级位移/范围",
                "Offset / Bounds",
                "오프셋/범위 조정",
                "オフセット/範囲調整",
            )
        }
    } else if has_mix {
        pick(lang, "只融合，不放大", "只融合，不放大", "Blended Only", "연계만 적용", "連動のみ")
    } else if !cfg.feeds_channels(id).is_empty() {
        pick(
            lang,
            "本身原版 · 支援融合",
            "本身原版 · 支持融合",
            "Vanilla · Feeds Others",
            "원판 · 타 항목 연계",
            "原版・他能力へ連動",
        )
    } else {
        pick(lang, "與原版相同", "与原版相同", "Vanilla FM27", "순정 원판", "バニラ同等")
    }
}

fn format_off_sum_pct(sum: f64) -> String {
    let spct = sum * 100.0;
    if (spct - 100.0).abs() < 0.05 {
        format!("{spct:.2}")
    } else {
        format!("{spct:.1}")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sandbox_seed_paste_clamps_to_12_chars() {
        let mut ed = EditState::new(EditTarget::SandboxSeed, String::new());
        ed.replace_range(None, "000000000000F", false, None);
        assert_eq!(ed.buffer, "000000000000");
        assert_eq!(ed.buffer.len(), 12);
    }

    #[test]
    fn hero_uid_paste_never_joins_numbers_or_trims_controls() {
        use crate::hero_roster::UidCheck;
        let desk = HeroDesk::default();
        for s in ["12\n34", "12\r34", "12\r\n34", "1\0２", "\t42", "42\n", "42\u{2028}", "\u{2029}42"] {
            let mut ed = EditState::new(EditTarget::HeroUid, String::new());
            ed.replace_range(None, s, false, None);
            assert_eq!(desk.uid_check(&ed.buffer), UidCheck::NotNumber, "{s:?}");
        }
        for s in ["42", " ４２ "] {
            let mut ed = EditState::new(EditTarget::HeroUid, String::new());
            ed.replace_range(None, s, false, None);
            assert_eq!(desk.uid_check(&ed.buffer), UidCheck::Ok(42));
        }
        for (target, expected) in [(EditTarget::HeroAddNote, "12\t34"), (EditTarget::ImportPaste, "12\n\t34")] {
            let mut ed = EditState::new(target, String::new());
            ed.replace_range(None, "12\r\n\t\x0034", false, None);
            assert_eq!(ed.buffer, expected);
        }
    }

    #[test]
    fn hero_note_edits_count_characters_for_new_and_existing_players() {
        for target in [EditTarget::HeroAddNote, EditTarget::HeroNote(7)] {
            let mut ed = EditState::new(target, "字".repeat(79));
            ed.replace_range(None, "😀x", false, None);
            assert_eq!(ed.buffer, format!("{}😀", "字".repeat(79)));
        }
    }

    #[test]
    fn ime_composition_replaces_marked_range_for_cjk_and_handles_cancel_and_surrogates() {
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

        let mut zh = EditState::new(EditTarget::ProfileName, "高控".to_string());
        zh.replace_range(None, "ㄑㄧㄡˊ", true, Some(2..2));
        assert_eq!(zh.buffer, "高控ㄑㄧㄡˊ");
        assert_eq!(zh.selected_range_utf16(), 4..4);
        zh.replace_range(None, "", false, None);
        assert_eq!(zh.buffer, "高控");
        assert_eq!(zh.marked_range_utf16(), None);
        assert_eq!(zh.selected_range_utf16(), 2..2);

        let mut em = EditState::new(EditTarget::SearchAttr, "a⚽😀b".to_string());
        em.replace_range(Some(2..4), "X", false, None);
        assert_eq!(em.buffer, "a⚽Xb");
    }

    fn initial_realism_snapshot(base: &LeverConfig) -> UndoSnapshot {
        UndoSnapshot {
            config: base.clone(),
            baseline_config: base.clone(),
            active_preset: Some(BuiltinPreset::Realism),
            baseline_preset: Some(BuiltinPreset::Realism),
            active_profile_id: None,
            active_profile_name: None,
        }
    }

    #[test]
    fn initial_clean_attach_adopts_custom_disk_rules_and_scope() {
        let base = LeverConfig::realism();
        let mut state = initial_realism_snapshot(&base);
        let disk = LeverConfig::parse_strict("scope watched_only\nremap 38 1.5 -50 -27 100\n").unwrap();
        assert!(adopt_disk_cfg_on_initial_attach(&mut state, &base, &[], true, true, &disk));
        assert_eq!(state.config.scope, MatchScope::WatchedOnly);
        assert_eq!(state.config, disk);
        assert_eq!(state.baseline_config, disk);
        assert_eq!(state.active_preset, None);
        assert_eq!(state.baseline_preset, None);
        assert!(state.active_profile_id.is_none() && state.active_profile_name.is_none());
    }

    #[test]
    fn deploy_modal_scope_follows_initial_attach_unless_manually_changed() {
        let base = LeverConfig::realism();
        for (pending, disk_scope, expected) in [
            (MatchScope::All, MatchScope::WatchedOnly, MatchScope::WatchedOnly),
            (MatchScope::WatchedOnly, MatchScope::All, MatchScope::WatchedOnly),
            (MatchScope::All, MatchScope::All, MatchScope::All),
        ] {
            let mut state = initial_realism_snapshot(&base);
            let mut modal = Some(OpenModal::DeployConfirm(pending));
            let prev_scope = state.config.scope;
            assert_eq!(prev_scope, MatchScope::All);
            let mut disk = base.clone();
            disk.scope = disk_scope;
            assert!(adopt_disk_cfg_on_initial_attach(&mut state, &base, &[], true, true, &disk));
            sync_deploy_modal_scope(&mut modal, prev_scope, state.config.scope);
            assert_eq!(modal, Some(OpenModal::DeployConfirm(expected)));
        }
    }

    #[test]
    fn deploy_modal_scope_leaves_other_modals_and_none_unchanged() {
        for original in [None, Some(OpenModal::Profiles), Some(OpenModal::HeroDiscard(Some(42)))] {
            let mut modal = original;
            sync_deploy_modal_scope(&mut modal, MatchScope::All, MatchScope::WatchedOnly);
            assert_eq!(modal, original);
        }
    }

    #[test]
    fn folder_switch_or_prior_edits_keep_workbench_config() {
        let base = LeverConfig::realism();
        let disk = LeverConfig::from_preset(BuiltinPreset::VanillaOff);
        for (first_attach, history_clean, edited) in [
            (false, true, false),
            (true, false, false),
            (true, true, true),
        ] {
            let mut state = initial_realism_snapshot(&base);
            if edited {
                state.config.set_gap_a(38, 1.6, -27, &base);
            }
            let before = state.config.clone();
            assert!(!adopt_disk_cfg_on_initial_attach(
                &mut state, &base, &[], first_attach, history_clean, &disk,
            ));
            assert_eq!(state.config, before);
            assert_eq!(state.baseline_config, base);
            assert_eq!(state.active_preset, Some(BuiltinPreset::Realism));
        }
    }

    #[test]
    fn resolve_config_identity_and_undo_profile_baseline_tracking() {
        let empty_disk = LeverConfig::parse_strict("").unwrap();
        let (p_empty, pid_e, pname_e) = resolve_config_identity(&empty_disk, &[]);
        assert_eq!(p_empty, Some(BuiltinPreset::VanillaOff));
        assert!(pid_e.is_none() && pname_e.is_none());

        let vp = LeverConfig::from_preset(BuiltinPreset::VanillaPace);
        let (preset, pid, pname) = resolve_config_identity(&vp, &[]);
        assert_eq!(preset, Some(BuiltinPreset::VanillaPace));
        assert!(pid.is_none() && pname.is_none());

        let mut v1 = LeverConfig::realism();
        v1.set_gap_a(22, 2.75, -30, &LeverConfig::realism());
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

        let mut v2 = v1.clone();
        v2.set_gap_a(22, 3.0, -30, &LeverConfig::realism());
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
        let resolved_upd = resolve_undo_profile_baseline(snap.clone(), &[saved_v2], &LeverConfig::realism());
        assert_eq!(resolved_upd.active_profile_id.as_deref(), Some("p-1"));
        assert!(
            resolved_upd.config.modified_channel_count(&resolved_upd.baseline_config) > 0,
            "undo after profile update must keep diff against updated saved profile"
        );

        let resolved_del = resolve_undo_profile_baseline(snap, &[], &LeverConfig::realism());
        assert!(resolved_del.active_profile_id.is_none());
        assert!(resolved_del.active_profile_name.is_none());
        assert_eq!(resolved_del.baseline_preset, Some(BuiltinPreset::Realism));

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
    fn star_only_config_is_not_mod_off_and_keeps_its_preset_identity() {
        let star_only = LeverConfig::parse_strict("star_flair_mode vanilla_cap\n").unwrap();
        assert!(!mod_is_off(&star_only), "Star Flair alone is an active mod");
        assert!(mod_is_off(&LeverConfig::from_preset(BuiltinPreset::VanillaOff)));
        let tier_only =
            LeverConfig::parse_strict("star_flair_tier 2 150 7000 and 80 79 86 62 PMtt\n").unwrap();
        assert!(mod_is_off(&tier_only));
        assert!(!mod_is_off(&LeverConfig::realism()));

        let mut bal_star = LeverConfig::realism();
        bal_star.star_flair.mode = crate::model::StarFlairMode::BeyondCap;
        assert_eq!(resolve_config_identity(&bal_star, &[]).0, Some(BuiltinPreset::Realism));
        assert_eq!(resolve_config_identity(&star_only, &[]).0, None);
        let scope_only = LeverConfig::parse_strict("scope watched_only\n").unwrap();
        assert_eq!(resolve_config_identity(&scope_only, &[]).0, Some(BuiltinPreset::VanillaOff));
        let saved = SavedProfile {
            id: "p-star".to_string(),
            name: "BalStar".to_string(),
            note: String::new(),
            cfg_text: bal_star.serialize(),
            updated_unix: 0,
        };
        let (p, pid, _) = resolve_config_identity(&bal_star, &[saved]);
        assert_eq!((p, pid.as_deref()), (None, Some("p-star")));
    }

    #[test]
    fn resolve_config_identity_handles_match_scope_presets_profiles_and_dirty_state() {
        let mut bal_watched = LeverConfig::realism();
        bal_watched.scope = MatchScope::WatchedOnly;
        let (p1, pid1, _) = resolve_config_identity(&bal_watched, &[]);
        assert_eq!(p1, Some(BuiltinPreset::Realism));
        assert!(pid1.is_none());

        let bal_all = LeverConfig::realism();
        assert!(bal_watched.has_same_rules(&bal_all));
        assert!(!bal_watched.has_same_config(&bal_all));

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

        let (p3, pid3, _) = resolve_config_identity(&bal_all, &[saved_bal_watched]);
        assert_eq!(p3, Some(BuiltinPreset::Realism));
        assert!(pid3.is_none());

        let mut custom_all = LeverConfig::realism();
        custom_all.set_gap_a(22, 2.75, -30, &LeverConfig::realism());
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

        assert_eq!(
            advance_scroll_zoom_accum(&mut accum, ScrollDelta::Pixels(point(px(0.), px(45.))), 1.5),
            ScrollZoomStep::None
        );
        assert_eq!(
            advance_scroll_zoom_accum(&mut accum, ScrollDelta::Pixels(point(px(0.), px(20.))), 1.5),
            ScrollZoomStep::In
        );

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

    #[test]
    fn headroom_toggle_allows_upgrading_and_downgrading_intermediate_imported_caps() {
        for hi in [105, 110, 116] {
            assert!(!TunerApp::headroom_toggle_should_noop(hi, true));
            assert!(!TunerApp::headroom_toggle_should_noop(hi, false));
        }
        assert!(TunerApp::headroom_toggle_should_noop(127, true));
        assert!(!TunerApp::headroom_toggle_should_noop(127, false));
        assert!(!TunerApp::headroom_toggle_should_noop(100, true));
        assert!(TunerApp::headroom_toggle_should_noop(100, false));

        let mut cfg = LeverConfig::parse_strict("remap 41 1.675 -40.5 -27 110\n").unwrap();
        assert!(cfg.set_headroom_127(41, true));
        assert_eq!(cfg.channel(41).remap.unwrap().hi, 127);

        let mut cfg2 = LeverConfig::parse_strict("remap 41 1.675 -40.5 -27 110\n").unwrap();
        assert!(cfg2.set_headroom_127(41, false));
        assert_eq!(cfg2.channel(41).remap.unwrap().hi, 100);

        let f18 = feel_effective_raw(41, cfg.eval_channel_curve(41, 90.0)) as f64 / 5.0;
        let f8 = feel_effective_raw(41, cfg.eval_channel_curve(41, 40.0)) as f64 / 5.0;
        assert!((f18 - 22.0).abs() < 1e-6);
        assert!((f8 - 5.2).abs() < 1e-6);
        assert!(((f18 - f8) - 16.8).abs() < 1e-6);
    }

    #[test]
    fn validation_warning_summary_matches_topbar_diffs_labels() {
        let warns = vec!["w1".to_string(), "w2".to_string()];
        let en = TunerApp::validation_warning_summary(Lang::En, &warns);
        assert_eq!(en, "w1 (+1 more; see Diffs / Apply to FM27)");

        let ja = TunerApp::validation_warning_summary(Lang::Ja, &warns);
        assert_eq!(ja, "w1（他 1 件・変更一覧／「FM27へ反映」画面を参照）");

        let tw = TunerApp::validation_warning_summary(Lang::ZhTw, &warns);
        assert!(tw.contains("修改摘要"), "ZH-TW toast: {tw}");
        let cn = TunerApp::validation_warning_summary(Lang::ZhCn, &warns);
        assert!(cn.contains("修改摘要") && !cn.contains('「') && !cn.contains('」'), "ZH-CN toast: {cn}");
        let ko = TunerApp::validation_warning_summary(Lang::Ko, &warns);
        assert!(ko.contains("변경 요약"), "KO toast: {ko}");
    }

    #[test]
    fn linked_attr_off_sum_threshold_and_precision_match_non_unit_detection() {
        assert!(!mix_sum_is_off_unit(1.0));
        assert!(!mix_sum_is_off_unit(1.00005));
        assert!(mix_sum_is_off_unit(1.001));
        assert!(mix_sum_is_off_unit(1.0003));
        assert!(mix_sum_is_off_unit(0.9997));

        assert_eq!(format_off_sum_pct(1.001), "100.1");
        assert_eq!(format_off_sum_pct(0.999), "99.9");
        assert_eq!(format_off_sum_pct(1.0003), "100.03");
        assert_eq!(format_off_sum_pct(0.9997), "99.97");
        assert_eq!(format_off_sum_pct(1.0002), "100.02");
        assert_ne!(format_off_sum_pct(1.0002), "100.0");
    }

    #[test]
    fn option_c_action_skips_undo_when_empty_and_is_idempotent() {
        let mut undo_stack = Vec::new();
        let mut redo_stack = Vec::new();

        let off = LeverConfig::from_preset(BuiltinPreset::VanillaOff);
        assert!(off.preview_option_c_optimization().is_empty());
        let mut off_state = UndoSnapshot {
            config: off.clone(),
            baseline_config: off.clone(),
            active_preset: Some(BuiltinPreset::VanillaOff),
            baseline_preset: Some(BuiltinPreset::VanillaOff),
            active_profile_id: None,
            active_profile_name: None,
        };
        let off_rep = apply_option_c_with_undo(&mut off_state, &mut undo_stack, &mut redo_stack);
        assert!(off_rep.is_empty());
        assert!(undo_stack.is_empty());
        assert_eq!(off_state.active_preset, Some(BuiltinPreset::VanillaOff));

        let bal = LeverConfig::realism();
        let mut state = UndoSnapshot {
            config: bal.clone(),
            baseline_config: bal.clone(),
            active_preset: Some(BuiltinPreset::Realism),
            baseline_preset: Some(BuiltinPreset::Realism),
            active_profile_id: None,
            active_profile_name: None,
        };
        assert!(state.config.preview_option_c_optimization().is_empty());
        assert!(apply_option_c_with_undo(&mut state, &mut undo_stack, &mut redo_stack).is_empty());
        assert!(undo_stack.is_empty());
        assert_eq!(state.config, bal);
        assert_eq!(state.active_preset, Some(BuiltinPreset::Realism));

        state.config.ensure_channel(41).remap = Some(RemapRule { hi: 110, ..Default::default() });
        state.active_preset = None;
        let before_repair = state.config.clone();
        let preview = state.config.preview_option_c_optimization();
        assert_eq!(preview.upgraded_to_127, 1);
        assert_eq!(preview.total(), 1);

        let applied = apply_option_c_with_undo(&mut state, &mut undo_stack, &mut redo_stack);
        assert_eq!(applied, preview);
        assert_eq!(undo_stack.len(), 1);
        assert!(state.active_preset.is_none());
        assert!(state.config.preview_option_c_optimization().is_empty());

        let second = apply_option_c_with_undo(&mut state, &mut undo_stack, &mut redo_stack);
        assert!(second.is_empty());
        assert_eq!(undo_stack.len(), 1);

        let restored = undo_stack.pop().unwrap();
        assert_eq!(restored.config, before_repair);
        assert!(restored.active_preset.is_none());
    }

    #[test]
    fn external_import_auto_optimizes_with_two_step_undo_and_preserves_mixes() {
        let before_cfg = LeverConfig::realism();
        let mut state = UndoSnapshot {
            config: before_cfg.clone(),
            baseline_config: before_cfg.clone(),
            active_preset: Some(BuiltinPreset::Realism),
            baseline_preset: Some(BuiltinPreset::Realism),
            active_profile_id: None,
            active_profile_name: None,
        };
        let mut undo_stack = Vec::new();
        let mut redo_stack = vec![state.clone()];

        let raw_text = "\
scope watched_only
star_flair_mode vanilla_cap
mix 38 38 0.82
mix 38 41 0.19
remap 38 2.25 -75.0 -55 127
remap 53 1.5 -30.0 1 127
remap 41 1.0 0.0 1 110
";
        let raw_imported = LeverConfig::parse_strict(raw_text).unwrap();
        assert!(!raw_imported.preview_option_c_optimization().is_empty());

        let report = commit_external_import_with_undo(
            &mut state,
            &mut undo_stack,
            &mut redo_stack,
            &raw_imported,
            "LegacyExternal",
        );

        assert_eq!(report.upgraded_to_127, 1, "{report:?}");
        assert_eq!(state.config.channel(44).remap, None);
        assert_eq!(report.capped_to_100, 2, "{report:?}");
        assert_eq!(report.normalized_mixes, 1, "{report:?}");
        assert!(state.config.preview_option_c_optimization().is_empty());
        assert!(redo_stack.is_empty());

        let ch38 = state.config.channel(38);
        assert_eq!(ch38.mixes.len(), 2);
        assert_eq!(ch38.mixes[0].src, 38);
        assert_eq!(ch38.mixes[1].src, 41);
        assert!((ch38.mix_weight_sum() - 1.0).abs() <= 1e-4);
        assert_eq!(ch38.remap.unwrap().hi, 100);
        assert_eq!(state.config.channel(53).remap.unwrap().hi, 100);
        assert_eq!(state.config.channel(41).remap.unwrap().hi, 127);
        assert_eq!(state.config.scope, MatchScope::WatchedOnly);
        assert_eq!(state.config.star_flair.mode, crate::model::StarFlairMode::VanillaCap);

        assert_eq!(undo_stack.len(), 2);
        let undo_1 = undo_stack.pop().unwrap();
        assert!(undo_1.config.has_same_config(&raw_imported));
        assert_eq!(undo_1.config.channel(38).remap.unwrap().hi, 127);
        assert!((undo_1.config.channel(38).mix_weight_sum() - 1.01).abs() < 1e-6);
        assert_eq!(undo_1.active_profile_name.as_deref(), Some("LegacyExternal"));
        assert!(undo_1.active_profile_id.is_none());

        let undo_2 = undo_stack.pop().unwrap();
        assert!(undo_2.config.has_same_config(&before_cfg));
        assert_eq!(undo_2.active_preset, Some(BuiltinPreset::Realism));
        assert_eq!(undo_2.baseline_preset, Some(BuiltinPreset::Realism));
    }

    #[test]
    fn external_import_apply_and_save_ctrl_z_preserves_saved_profile_linkage_and_diff_count() {
        let before_cfg = LeverConfig::realism();
        let mut state = UndoSnapshot {
            config: before_cfg.clone(),
            baseline_config: before_cfg.clone(),
            active_preset: Some(BuiltinPreset::Realism),
            baseline_preset: Some(BuiltinPreset::Realism),
            active_profile_id: None,
            active_profile_name: None,
        };
        let mut undo_stack = Vec::new();
        let mut redo_stack = Vec::new();

        let raw_text = "\
mix 38 38 0.82
mix 38 41 0.19
remap 38 2.25 -75.0 -55 127
remap 53 1.5 -30.0 1 127
remap 41 1.0 0.0 1 110
";
        let raw_imported = LeverConfig::parse_strict(raw_text).unwrap();
        assert!(!raw_imported.preview_option_c_optimization().is_empty());

        let opt_report = commit_external_import_with_undo(
            &mut state,
            &mut undo_stack,
            &mut redo_stack,
            &raw_imported,
            "SuggestedRF",
        );
        assert!(!opt_report.is_empty());
        let opt_cfg = state.config.clone();

        let mut profiles: Vec<SavedProfile> = Vec::new();
        let (saved, _) = upsert_profile_lang(&mut profiles, "CustomRF", "", &state.config, Lang::En);
        link_saved_profile_after_external_import(&mut state, &mut undo_stack, opt_report, &saved);

        assert_eq!(state.active_profile_id.as_deref(), Some(saved.id.as_str()));
        assert_eq!(state.active_profile_name.as_deref(), Some("CustomRF"));
        assert!(state.baseline_config.has_same_config(&opt_cfg));
        assert_eq!(state.config.modified_channel_count(&state.baseline_config), 0);
        assert_eq!(undo_stack.len(), 2);

        let prev1 = undo_stack.pop().unwrap();
        redo_stack.push(state.clone());
        state = resolve_undo_profile_baseline(prev1, &profiles, &before_cfg);

        assert!(state.config.has_same_config(&raw_imported));
        assert_eq!(state.active_profile_id.as_deref(), Some(saved.id.as_str()));
        assert_eq!(state.active_profile_name.as_deref(), Some("CustomRF"));
        assert!(state.baseline_preset.is_none());
        assert!(state.baseline_config.has_same_config(&opt_cfg));
        let diff_count = state.config.modified_channel_count(&state.baseline_config);
        assert!(diff_count > 0, "Ctrl+Z #1 must show nonzero diffs vs saved optimized profile");
        let prof_edited = state.active_profile_id.is_some()
            && (diff_count > 0 || state.config.setting_diff_count(&state.baseline_config) > 0);
        assert!(prof_edited, "prof_edited must be true after Ctrl+Z #1");

        let prev2 = undo_stack.pop().unwrap();
        redo_stack.push(state.clone());
        state = resolve_undo_profile_baseline(prev2, &profiles, &before_cfg);

        assert!(state.config.has_same_config(&before_cfg));
        assert_eq!(state.active_preset, Some(BuiltinPreset::Realism));
        assert_eq!(state.baseline_preset, Some(BuiltinPreset::Realism));
        assert!(state.active_profile_id.is_none());
        assert!(state.active_profile_name.is_none());

        let next1 = redo_stack.pop().unwrap();
        undo_stack.push(state.clone());
        state = resolve_undo_profile_baseline(next1, &profiles, &before_cfg);
        assert!(state.config.has_same_config(&raw_imported));
        assert_eq!(state.active_profile_id.as_deref(), Some(saved.id.as_str()));
        assert!(state.config.modified_channel_count(&state.baseline_config) > 0);

        let next2 = redo_stack.pop().unwrap();
        undo_stack.push(state.clone());
        state = resolve_undo_profile_baseline(next2, &profiles, &before_cfg);
        assert!(state.config.has_same_config(&opt_cfg));
        assert_eq!(state.active_profile_id.as_deref(), Some(saved.id.as_str()));
        assert_eq!(state.active_profile_name.as_deref(), Some("CustomRF"));
        assert_eq!(state.config.modified_channel_count(&state.baseline_config), 0);

        let mut aligned_state = UndoSnapshot {
            config: before_cfg.clone(),
            baseline_config: before_cfg.clone(),
            active_preset: Some(BuiltinPreset::Realism),
            baseline_preset: Some(BuiltinPreset::Realism),
            active_profile_id: None,
            active_profile_name: None,
        };
        let mut aligned_undo = Vec::new();
        let mut aligned_redo = Vec::new();
        let aligned_rep = commit_external_import_with_undo(
            &mut aligned_state,
            &mut aligned_undo,
            &mut aligned_redo,
            &opt_cfg,
            "AlreadyAligned",
        );
        assert!(aligned_rep.is_empty());
        assert_eq!(aligned_undo.len(), 1);
        link_saved_profile_after_external_import(
            &mut aligned_state,
            &mut aligned_undo,
            aligned_rep,
            &saved,
        );
        assert_eq!(aligned_state.active_profile_id.as_deref(), Some(saved.id.as_str()));
        assert!(aligned_undo[0].active_profile_id.is_none());
        assert_eq!(aligned_undo[0].active_preset, Some(BuiltinPreset::Realism));
        assert_eq!(aligned_undo[0].baseline_preset, Some(BuiltinPreset::Realism));
    }

    #[test]
    fn external_import_already_aligned_or_vanilla_off_pushes_single_undo() {
        let before_cfg = LeverConfig::realism();
        let r19 = LeverConfig::parse_strict(crate::model::DEFAULT_REALISM_CFG).unwrap();
        assert!(r19.preview_option_c_optimization().is_empty());

        for (label, imported) in [
            ("Realism", LeverConfig::realism()),
            ("realism_v232_r19_full_detail_safe.cfg", r19),
            ("VanillaOff", LeverConfig::from_preset(BuiltinPreset::VanillaOff)),
        ] {
            let mut state = UndoSnapshot {
                config: before_cfg.clone(),
                baseline_config: before_cfg.clone(),
                active_preset: Some(BuiltinPreset::Realism),
                baseline_preset: Some(BuiltinPreset::Realism),
                active_profile_id: None,
                active_profile_name: None,
            };
            let mut undo_stack = Vec::new();
            let mut redo_stack = Vec::new();

            let rep = commit_external_import_with_undo(
                &mut state,
                &mut undo_stack,
                &mut redo_stack,
                &imported,
                label,
            );
            assert!(rep.is_empty(), "{label}: {rep:?}");
            assert_eq!(undo_stack.len(), 1, "{label} should push only 1 undo step");
            assert_eq!(state.config, imported);
            if label != "VanillaOff" {
                assert_eq!(state.config.active_channel_count(), 20);
                assert_eq!(state.config.active_rule_count(), 57);
                assert!(state.config.has_same_rules(&before_cfg));
            }
            let restored = undo_stack.pop().unwrap();
            assert!(restored.config.has_same_config(&before_cfg));
            assert_eq!(restored.active_preset, Some(BuiltinPreset::Realism));
        }
    }

    #[test]
    fn apply_saved_profile_auto_optimizes_legacy_warning_profile_with_two_step_undo() {
        let mut raw_saved = LeverConfig::realism();
        for flat_id in [15, 16, 17, 18, 19, 22, 24, 37, 38] {
            raw_saved.ensure_channel(flat_id).remap = Some(RemapRule {
                a: 2.25,
                b: -75.0,
                lo: -55,
                hi: 127,
            });
        }
        raw_saved.ensure_channel(15).mixes[0].weight = 0.851;
        raw_saved.ensure_channel(25).mixes[0].weight = 0.701;
        assert_eq!(raw_saved.active_channel_count(), 20);
        let raw_mix_count: usize = raw_saved.channels.values().map(|c| c.mixes.len()).sum();
        assert_eq!(raw_mix_count, 37, "expected 37 mixes, got {raw_mix_count}");
        assert_eq!(raw_saved.validate_lang(Lang::ZhTw).warnings.len(), 9);
        assert_eq!(raw_saved.non_unit_mix_channels().len(), 2);

        let mut profiles: Vec<SavedProfile> = Vec::new();
        let (saved, _) =
            upsert_profile_lang(&mut profiles, "AirMetro", "legacy", &raw_saved, Lang::ZhTw);

        let before_cfg = LeverConfig::realism();
        let mut state = UndoSnapshot {
            config: before_cfg.clone(),
            baseline_config: before_cfg.clone(),
            active_preset: Some(BuiltinPreset::Realism),
            baseline_preset: Some(BuiltinPreset::Realism),
            active_profile_id: None,
            active_profile_name: None,
        };
        let mut undo_stack = Vec::new();
        let mut redo_stack = vec![state.clone()];

        let parsed_saved = LeverConfig::parse(&saved.cfg_text);
        let opt_report = apply_saved_profile_with_undo(
            &mut state,
            &mut undo_stack,
            &mut redo_stack,
            &saved.id,
            &saved.name,
            &parsed_saved,
            Lang::ZhTw,
        );

        assert!(opt_report.total() > 0, "{opt_report:?}");
        assert_eq!(opt_report.capped_to_100, 9, "{opt_report:?}");
        assert_eq!(opt_report.normalized_mixes, 2, "{opt_report:?}");
        assert_eq!(opt_report.upgraded_to_127, 0, "{opt_report:?}");
        assert!(state.config.validate_lang(Lang::ZhTw).warnings.is_empty());
        assert!(state.config.non_unit_mix_channels().is_empty());
        assert!(state.config.preview_option_c_optimization().is_empty());
        assert!(redo_stack.is_empty());

        let post_mix_count: usize = state.config.channels.values().map(|c| c.mixes.len()).sum();
        assert_eq!(post_mix_count, raw_mix_count);
        assert!((state.config.channel(15).mix_weight_sum() - 1.0).abs() <= 1e-4);
        assert!((state.config.channel(25).mix_weight_sum() - 1.0).abs() <= 1e-4);

        assert_eq!(state.active_profile_id.as_deref(), Some(saved.id.as_str()));
        assert_eq!(state.active_profile_name.as_deref(), Some("AirMetro"));
        assert!(state.active_preset.is_none());
        assert!(state.baseline_preset.is_none());
        assert!(state.baseline_config.has_same_config(&parsed_saved));
        assert!(state.config.modified_channel_count(&state.baseline_config) > 0);
        assert_eq!(undo_stack.len(), 2);

        let prev1 = undo_stack.pop().unwrap();
        redo_stack.push(state.clone());
        state = resolve_undo_profile_baseline(prev1, &profiles, &before_cfg);
        assert!(state.config.has_same_config(&parsed_saved));
        assert_eq!(state.active_profile_id.as_deref(), Some(saved.id.as_str()));
        assert_eq!(state.active_profile_name.as_deref(), Some("AirMetro"));
        assert!(state.baseline_preset.is_none());
        assert_eq!(state.config.modified_channel_count(&state.baseline_config), 0);
        assert_eq!(state.config.channel(38).remap.unwrap().hi, 127);
        assert!((state.config.channel(15).mix_weight_sum() - 1.001).abs() < 1e-6);

        let prev2 = undo_stack.pop().unwrap();
        redo_stack.push(state.clone());
        state = resolve_undo_profile_baseline(prev2, &profiles, &before_cfg);
        assert!(state.config.has_same_config(&before_cfg));
        assert_eq!(state.active_preset, Some(BuiltinPreset::Realism));
        assert_eq!(state.baseline_preset, Some(BuiltinPreset::Realism));
        assert!(state.active_profile_id.is_none());
        assert!(state.active_profile_name.is_none());
    }

    #[test]
    fn apply_saved_profile_preserves_clean_custom_profile_without_forced_127() {
        let mut custom = LeverConfig::realism();
        let _ = custom.apply_option_c_recommended();
        assert!(custom.set_headroom_127(25, false));
        assert_eq!(custom.channel(25).remap.unwrap().hi, 100);
        assert!(custom.validate_lang(Lang::En).warnings.is_empty());
        assert!(custom.non_unit_mix_channels().is_empty());
        assert!(custom.preview_option_c_optimization().is_empty());

        let before_cfg = LeverConfig::from_preset(BuiltinPreset::VanillaPace);
        let mut state = UndoSnapshot {
            config: before_cfg.clone(),
            baseline_config: before_cfg.clone(),
            active_preset: Some(BuiltinPreset::VanillaPace),
            baseline_preset: Some(BuiltinPreset::VanillaPace),
            active_profile_id: None,
            active_profile_name: None,
        };
        let mut undo_stack = Vec::new();
        let mut redo_stack = Vec::new();

        let report = apply_saved_profile_with_undo(
            &mut state,
            &mut undo_stack,
            &mut redo_stack,
            "p-clean",
            "MyCustom100",
            &custom,
            Lang::En,
        );

        assert!(report.is_empty(), "clean custom profile must not auto-optimize: {report:?}");
        assert_eq!(undo_stack.len(), 1, "clean custom profile pushes only 1 undo step");
        assert_eq!(state.config.channel(25).remap.unwrap().hi, 100);
        assert!(state.config.has_same_config(&custom));
        assert_eq!(state.active_profile_id.as_deref(), Some("p-clean"));
        assert_eq!(state.active_profile_name.as_deref(), Some("MyCustom100"));
        assert_eq!(state.config.modified_channel_count(&state.baseline_config), 0);

        let restored = undo_stack.pop().unwrap();
        assert!(restored.config.has_same_config(&before_cfg));
        assert_eq!(restored.active_preset, Some(BuiltinPreset::VanillaPace));

        let mut custom_pmro = custom.clone();
        custom_pmro.star_flair.mode = crate::model::StarFlairMode::VanillaCap;
        custom_pmro.star_flair.t1.ppm_mask |= fm27_tuner_core::PPM_BIT_PMRO;
        assert!(!custom_pmro.validate_lang(Lang::En).warnings.is_empty());
        let mut undo_pmro = Vec::new();
        let mut redo_pmro = Vec::new();
        let pmro_report = apply_saved_profile_with_undo(
            &mut state,
            &mut undo_pmro,
            &mut redo_pmro,
            "p-pmro",
            "MyCustomPmro",
            &custom_pmro,
            Lang::En,
        );
        assert!(pmro_report.is_empty(), "{pmro_report:?}");
        assert_eq!(undo_pmro.len(), 1);
        assert_eq!(state.config.channel(25).remap.unwrap().hi, 100);
    }

    #[test]
    fn apply_saved_profile_with_residual_zero_mix_keeps_warning_after_auto_opt() {
        let raw = LeverConfig::parse_strict(
            "mix 41 41 0.0\nremap 38 2.25 -75.0 -55 127\n",
        )
        .unwrap();
        let before_cfg = LeverConfig::realism();
        let mut state = UndoSnapshot {
            config: before_cfg.clone(),
            baseline_config: before_cfg,
            active_preset: Some(BuiltinPreset::Realism),
            baseline_preset: Some(BuiltinPreset::Realism),
            active_profile_id: None,
            active_profile_name: None,
        };
        let mut undo_stack = Vec::new();
        let mut redo_stack = Vec::new();

        let rep = apply_saved_profile_with_undo(
            &mut state,
            &mut undo_stack,
            &mut redo_stack,
            "p-zm",
            "LegacyZeroMix",
            &raw,
            Lang::En,
        );
        assert_eq!(rep.capped_to_100, 1);
        assert_eq!(state.config.channel(38).remap.unwrap().hi, 100);
        assert_eq!(undo_stack.len(), 2);
        assert!(!state.config.validate_lang(Lang::En).warnings.is_empty());
    }

    #[test]
    fn comparator_realism_integer_anchors_match_fresh_engine_rows() {
        let cfg = LeverConfig::realism();
        for (id, fm, expected) in [(41, 12, 28), (38, 12, 38), (53, 13, 34)] {
            let (pivot_fm, _) = cfg.channel_pivot(id);
            assert_eq!(pivot_fm, fm, "#{id}");
            let tr = trace_attr_in_state(&cfg, id, pivot_fm, MatchStatePreview::fresh());
            assert_eq!(tr.v_out, expected, "#{id}");
            assert_eq!(tr.v_out, tr.m_out, "#{id}");
        }
    }

    #[test]
    fn comparator_anchor_header_merges_past_065_and_preserves_engine_anchor_value() {
        let tech_frac = 38.0_f32 / 50.0_f32;
        for lang in Lang::ALL {
            let hdr = comparator_anchor_header_merged(tech_frac, true, 12, 38, 50, lang)
                .expect("0.76 must merge to avoid overlapping Max 50");
            assert!(
                hdr.contains("12") && hdr.contains("38") && hdr.contains("50"),
                "{lang:?} merged engine header missing pivot/anchor/max: {hdr}"
            );
            assert!(
                comparator_anchor_header_merged(12.0 / 20.0, false, 12, 12, 20, lang).is_none(),
                "{lang:?} 0.60 should stay separate"
            );
            assert!(
                comparator_anchor_header_merged(0.65, true, 12, 32, 50, lang).is_none()
            );
            assert!(
                comparator_anchor_header_merged(0.66, true, 12, 33, 50, lang).is_some()
            );
            let feel_hdr = comparator_anchor_header_merged(1.0, false, 20, 20, 20, lang)
                .expect("1.0 must merge");
            assert!(feel_hdr.contains("20"), "{lang:?} feel merged header: {feel_hdr}");
        }
        assert_eq!(
            comparator_anchor_header_merged(tech_frac, true, 12, 38, 50, Lang::ZhTw).as_deref(),
            Some("12 分錨點 38 · 上限 50")
        );
        assert_eq!(
            comparator_anchor_header_merged(tech_frac, true, 12, 38, 50, Lang::En).as_deref(),
            Some("Anchor 12 → 38 · Max 50")
        );
    }

    #[test]
    fn rail_mix_pill_and_workbench_mult_sub_show_mix_without_duplication_across_five_langs() {
        use fm27_tuner_core::vocab;

        let has_cjk_or_fullwidth = |s: &str| {
            s.chars().any(|c| {
                ('\u{4E00}'..='\u{9FFF}').contains(&c)
                    || ('\u{3400}'..='\u{4DBF}').contains(&c)
                    || ('\u{3040}'..='\u{30FF}').contains(&c)
                    || ('\u{3000}'..='\u{303F}').contains(&c)
                    || ('\u{FF00}'..='\u{FFEF}').contains(&c)
            })
        };
        let check_hygiene = |lang: Lang, tag: &str, s: &str| {
            assert!(!s.trim().is_empty(), "{lang:?} {tag} empty");
            assert!(!s.contains("0x"), "{lang:?} {tag} hex leaked: {s}");
            if matches!(lang, Lang::En | Lang::Ko) {
                assert!(!has_cjk_or_fullwidth(s), "{lang:?} {tag} CJK/fullwidth leaked: {s}");
            }
            if lang == Lang::ZhTw {
                for form in vocab::ZH_TW_FORBIDDEN_SIMPLIFIED {
                    assert!(!s.contains(form), "zh-TW {tag} simplified {form}: {s}");
                }
            }
            if lang == Lang::ZhCn {
                assert!(
                    !s.contains('「') && !s.contains('」') && !s.contains("模组"),
                    "zh-CN {tag} hygiene violation: {s}"
                );
            }
            if lang == Lang::Ja {
                assert!(
                    !s.contains('〜') && !s.contains("フォルダー") && !s.contains("リスト"),
                    "ja {tag} hygiene violation: {s}"
                );
            }
        };

        let cfg = LeverConfig::parse_strict(
            "\
mix 49 49 0.772
mix 49 21 0.228
remap 49 0.819 10.89 1 100
mix 21 21 0.80
mix 21 15 0.20
remap 21 1.45 -27.0 1 100
mix 30 30 0.80
mix 30 15 0.20
remap 30 1.0 0.0 -10 100
mix 52 52 0.75
mix 52 44 0.25
remap 16 1.50 -30.0 1 100
remap 17 0.80 12.0 1 100
remap 18 1.0 0.0 -10 100
mix 41 41 1.001
mix 42 42 1.000
",
        )
        .unwrap();

        assert!(channel_has_active_mix(&cfg, 49));
        assert!(rail_show_mix_pill(&cfg, 49));
        assert_eq!(channel_mult_badge(&cfg, 49, Lang::ZhTw).0, "×0.82");
        assert_eq!(channel_mult_badge(&cfg, 49, Lang::En).0, "×0.82");

        assert!(channel_has_active_mix(&cfg, 21));
        assert!(rail_show_mix_pill(&cfg, 21));
        assert_eq!(channel_mult_badge(&cfg, 21, Lang::En).0, "×1.45");

        assert!(channel_has_active_mix(&cfg, 30));
        assert!(rail_show_mix_pill(&cfg, 30));

        assert!(channel_has_active_mix(&cfg, 52));
        assert!(!rail_show_mix_pill(&cfg, 52));
        assert_eq!(channel_mult_badge(&cfg, 52, Lang::ZhTw).0, "融合");
        assert_eq!(channel_mult_badge(&cfg, 52, Lang::En).0, "Mix");

        for id in [16, 17, 18] {
            assert!(!channel_has_active_mix(&cfg, id), "id={id}");
            assert!(!rail_show_mix_pill(&cfg, id), "id={id}");
        }

        assert!(channel_has_active_mix(&cfg, 41));
        assert!(!rail_show_mix_pill(&cfg, 41));
        assert_eq!(channel_mult_badge(&cfg, 41, Lang::En).0, "Mix");

        assert!(!channel_has_active_mix(&cfg, 42));
        assert!(!rail_show_mix_pill(&cfg, 42));

        assert!(!channel_has_active_mix(&cfg, 44));
        assert!(!rail_show_mix_pill(&cfg, 44));
        assert!(!channel_has_active_mix(&cfg, 43));
        assert!(!rail_show_mix_pill(&cfg, 43));

        let all_ids = [49, 21, 30, 52, 44, 16, 17, 18, 41, 42, 43];
        for lang in Lang::ALL {
            let pill = rail_mix_pill_label(lang);
            check_hygiene(lang, "rail_mix_pill", pill);

            assert_eq!(channel_mult_badge(&cfg, 52, lang).0, pill);

            for (mixed_id, plain_id) in [(49, 17), (21, 16), (30, 18)] {
                let sub_mix = workbench_mult_sub(&cfg, mixed_id, lang);
                let sub_plain = workbench_mult_sub(&cfg, plain_id, lang);
                assert_ne!(sub_mix, sub_plain, "{lang:?} #{mixed_id} vs #{plain_id}");
                assert!(
                    sub_mix.contains(pill),
                    "{lang:?} #{mixed_id} workbench_mult_sub missing mix indicator {pill:?}: {sub_mix}"
                );
            }

            for id in all_ids {
                let (badge, _) = channel_mult_badge(&cfg, id, lang);
                check_hygiene(lang, "mult_badge", &badge);
                let sub = workbench_mult_sub(&cfg, id, lang);
                check_hygiene(lang, "workbench_mult_sub", sub);
            }
        }
    }
}
