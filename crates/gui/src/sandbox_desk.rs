//! Cohesive state clusters for the Sandbox (`Ctrl+4`) workspace: player, scenario, What-If layer,
//! background run/reel results, playback clock, and camera state.

use crate::sandbox_deck_state::{ComparisonMode, SandboxDeckState, SandboxPopover};
pub use crate::sandbox_deck_state::SandboxWhatIfState;
use crate::stage_text::{StageText, stext};
use crate::stage25d::{CameraPreset, StageCamera, StageDragState};
use crate::ui_radar_pad::RadarPadState;
use fm27_sandbox::patch::{PassSkillTarget, SianimPatchConfig, hidden_patch_spec};
use fm27_sandbox::sianim::{AnimCatalog, AnimClipData};
use fm27_sandbox::sim::{
    DangerZone, DefenderProfileKind, DefenderRole, DefenderSlot, DivergentReelPayload, DuelPayload,
    PlayerGender, ResolvedDuelRuntime, SandboxEngine, SandboxHeroEvalTarget, SandboxPlayerProfile,
    SandboxScenarioConfig, SandboxWhatIfOverrides, SimResult, player_preset_by_id, player_presets,
    scenario_preset_by_id,
};
use fm27_tuner_core::{BuiltinPreset, HeroConfig, HeroMode, HeroPresetKind, Lang, LeverConfig, StarFlairMode};
use gpui::{Bounds, Pixels, ScrollHandle, point, px};
use std::{cell::Cell, collections::HashMap, rc::Rc, sync::Arc, time::{Duration, Instant}};

/// Collapsible left-rail sections in display order.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SandboxSection { Player = 0, Scenario = 1, Weights = 2, Hidden = 3 }
/// Right-hand dossier tabs (`Divergence & Stats` vs `Anim Patch`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum SandboxDossierTab { #[default] Stats, Patch }
/// Active viewport focus mode for the dual-pod 2.5D stage.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum StageFocus { #[default] Dual, Left, Right }
/// Active display mode for the 16-D Motion-Matcher cost breakdown.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum CostViewMode { #[default] Tuned, Vanilla, Both }
/// Stage playback speed multiplier (`0.25x`, `0.5x`, `1x`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum PlaybackSpeed { Quarter, Half, #[default] Normal }

impl PlaybackSpeed {
    pub const ALL: [Self; 3] = [Self::Quarter, Self::Half, Self::Normal];
    pub const fn factor(self) -> f64 { match self { Self::Quarter => 0.25, Self::Half => 0.5, Self::Normal => 1.0 } }
    pub const fn label(self) -> &'static str { match self { Self::Quarter => "0.25×", Self::Half => "0.5×", Self::Normal => "1×" } }
}

/// The 12 core editable player attributes (`fm27_tuner_core::attr_name` IDs).
pub const SANDBOX_ATTR_IDS: [i32; 12] = [41, 16, 38, 37, 33, 25, 22, 67, 57, 61, 53, 51];
/// Default hex seed displayed on first open.
pub const INITIAL_SANDBOX_SEED: u32 = 0x3F2A_91C4;

/// Test player attributes, preset, PPM traits, and Hero Roster binding.
pub struct SandboxPlayerState {
    pub preset_id: String, pub profile: SandboxPlayerProfile,
    pub hero_target: SandboxHeroEvalTarget, pub hero_picker_open: bool,
    pre_hero_identity: Option<(String, String)>,
}

impl Default for SandboxPlayerState {
    fn default() -> Self {
        let p = player_preset_by_id("superstar", Lang::En);
        Self { preset_id: p.id.to_string(), profile: p.profile, hero_target: SandboxHeroEvalTarget::default(), hero_picker_open: false, pre_hero_identity: None }
    }
}

impl SandboxPlayerState {
    pub fn apply_preset(&mut self, preset_id: &str, lang: Lang) {
        let p = player_preset_by_id(preset_id, lang);
        self.preset_id = p.id.to_string(); self.profile = p.profile;
        self.hero_target.selected_uid = None; self.hero_target.apply_to_sandbox_player = false;
        self.hero_picker_open = false; self.pre_hero_identity = None;
    }
    pub fn localize_for_lang(&mut self, lang: Lang) {
        let (id, name) = match self.pre_hero_identity.as_mut() {
            Some((id, name)) => (id, name),
            None if self.hero_target.selected_uid.is_none() => (&mut self.preset_id, &mut self.profile.name),
            None => return,
        };
        if !id.is_empty() { *name = player_preset_by_id(id, lang).profile.name; }
        else if let Some(p) = Lang::ALL.into_iter().flat_map(player_presets).find(|p| p.profile.name == *name) {
            *name = player_preset_by_id(p.id, lang).profile.name;
        }
    }
    pub fn display_name(&self, lang: Lang) -> String {
        let name = &self.profile.name;
        if !self.preset_id.is_empty() || self.hero_target.selected_uid.is_some() { return name.clone(); }
        let base_name = name.strip_suffix(')').and_then(|s| s.rsplit_once(" (F"))
            .filter(|(_, suffix)| suffix.starts_with(|c: char| c.is_ascii_digit())).map_or(name.as_str(), |(base, _)| base);
        format!("{} · {}", stext(StageText::CustomPrefix, lang), base_name)
    }
    fn mark_custom(&mut self) {
        self.preset_id.clear();
        if let Some((id, _)) = &mut self.pre_hero_identity { id.clear(); }
    }
    pub fn set_gender(&mut self, gender: PlayerGender) {
        if self.profile.gender != gender { self.profile.gender = gender; self.mark_custom(); }
    }
    pub fn set_goalkeeper(&mut self, goalkeeper: bool) {
        if self.profile.is_goalkeeper != goalkeeper { self.profile.is_goalkeeper = goalkeeper; self.mark_custom(); }
    }
    pub fn bind_hero(&mut self, cfg: Option<&HeroConfig>, uid: Option<u32>) {
        self.hero_picker_open = false;
        let Some(id) = uid else {
            self.hero_target.selected_uid = None; self.hero_target.apply_to_sandbox_player = false;
            if let Some(identity) = self.pre_hero_identity.take() { (self.preset_id, self.profile.name) = identity; }
            self.profile.uid = None; return;
        };
        if let Some(player) = cfg.and_then(|c| c.find_player(id)) {
            if self.hero_target.selected_uid.is_none() {
                self.pre_hero_identity = Some((std::mem::take(&mut self.preset_id), std::mem::take(&mut self.profile.name)));
            }
            self.hero_target.selected_uid = Some(id); self.hero_target.apply_to_sandbox_player = true;
            self.hero_target.fallback_preset = player.preset; self.profile.uid = Some(id);
            self.profile.name = player.note.as_deref().filter(|n| !n.trim().is_empty())
                .map_or_else(|| format!("Hero #{id}"), |n| format!("{n} (#{id})"));
        }
    }
    pub fn attr_value(&self, attr_id: i32) -> u8 {
        match attr_id {
            41 => self.profile.flair, 16 => self.profile.dribbling, 38 => self.profile.technique,
            37 => self.profile.first_touch, 33 => self.profile.decisions, 25 => self.profile.vision,
            22 => self.profile.passing, 67 => self.profile.composure, 57 => self.profile.balance,
            61 => self.profile.agility, 53 => self.profile.pace,
            51 if self.profile.strength == 0 => ((u16::from(self.profile.balance.clamp(1, 20)) + u16::from(self.profile.pace.clamp(1, 20)) + 1) / 2).clamp(1, 20) as u8,
            51 => self.profile.strength,
            _ => 12,
        }
    }
    pub fn step_attr(&mut self, attr_id: i32, delta: i32) {
        let next = (i32::from(self.attr_value(attr_id)) + delta).clamp(1, 20) as u8;
        match attr_id {
            41 => self.profile.flair = next, 16 => self.profile.dribbling = next,
            38 => self.profile.technique = next, 37 => self.profile.first_touch = next,
            33 => self.profile.decisions = next, 25 => self.profile.vision = next,
            22 => self.profile.passing = next, 67 => self.profile.composure = next,
            57 => self.profile.balance = next, 61 => self.profile.agility = next,
            53 => self.profile.pace = next, 51 => self.profile.strength = next, _ => {}
        }
        self.mark_custom();
    }
    pub fn step_meta(&mut self, kind: u8, delta: i32) {
        match kind {
            0 => { self.profile.ca = (i32::from(self.profile.ca) + delta).clamp(1, 200) as u16; self.profile.pa = self.profile.pa.max(self.profile.ca); }
            1 => self.profile.reputation = (i32::from(self.profile.reputation) + delta).clamp(0, 10_000) as u16,
            _ => self.profile.creative_freedom = (i32::from(self.profile.creative_freedom) + delta).clamp(1, 20) as u8,
        }
        self.mark_custom();
    }
    pub fn toggle_ppm(&mut self, bit: u32) {
        if bit < 64 { self.profile.ppm_mask ^= 1u64 << bit; self.mark_custom(); }
    }
}

/// 1vN duel scenario geometry, defender slots, and 360-degree radar drag state.
pub struct SandboxScenarioState {
    pub preset_id: String, pub config: SandboxScenarioConfig,
    pub selected_defender: usize, pub radar_state: RadarPadState,
}

impl Default for SandboxScenarioState {
    fn default() -> Self {
        let s = scenario_preset_by_id("1v1_front", Lang::En);
        Self { preset_id: s.id.to_string(), config: s.scenario, selected_defender: 0, radar_state: RadarPadState::default() }
    }
}

impl SandboxScenarioState {
    pub fn apply_preset(&mut self, preset_id: &str, lang: Lang) {
        let s = scenario_preset_by_id(preset_id, lang);
        self.preset_id = s.id.to_string(); self.config = s.scenario; self.selected_defender = 0;
    }
    pub fn localize_for_lang(&mut self, lang: Lang) {
        let preset_slots = (!self.preset_id.is_empty()).then(|| scenario_preset_by_id(&self.preset_id, lang).scenario.defenders).unwrap_or_default();
        let old_presets: Vec<Vec<DefenderSlot>> = if self.preset_id.is_empty() { Vec::new() }
            else { Lang::ALL.into_iter().map(|l| scenario_preset_by_id(&self.preset_id, l).scenario.defenders).collect() };
        for def in &mut self.config.defenders {
            if let Some(target) = preset_slots.iter().find(|s| s.id == def.id && s.role == def.role)
                && old_presets.iter().any(|slots| slots.iter().any(|s| s.id == def.id && s.label == def.label))
            { def.label = target.label.clone(); continue; }
            for old_lang in Lang::ALL {
                let old_lbl = def.role.label(old_lang);
                if def.label == old_lbl { def.label = def.role.label(lang).to_string(); break; }
                if let Some(rest) = def.label.strip_prefix(old_lbl)
                    && rest.len() > 1 && rest.starts_with(' ') && rest[1..].bytes().all(|b| b.is_ascii_digit())
                { def.label = format!("{}{rest}", def.role.label(lang)); break; }
            }
        }
    }
    pub fn add_defender(&mut self, lang: Lang) {
        if self.config.defenders.len() >= 3 { return; }
        let idx = self.config.defenders.len();
        let slot_n = (1..=3).find(|n| !self.config.defenders.iter().any(|d| d.id == format!("def{n}"))).unwrap_or(idx + 1);
        let (angle, role) = if idx == 1 { (155.0, DefenderRole::RearChase) } else { (-48.0, DefenderRole::Flank) };
        self.config.defenders.push(DefenderSlot {
            id: format!("def{slot_n}"), label: format!("{} {slot_n}", role.label(lang)),
            angle_deg: angle, dist_m: 1.8, closing_speed: 4.0, role,
            profile: DefenderProfileKind::Average, approach_delay_sec: None,
        });
        self.selected_defender = idx;
    }
    pub fn remove_defender(&mut self, idx: usize) {
        if self.config.defenders.len() <= 1 || idx >= self.config.defenders.len() { return; }
        self.config.defenders.remove(idx);
        self.selected_defender = self.selected_defender.min(self.config.defenders.len() - 1);
    }
    pub fn update_defender_polar(&mut self, idx: usize, angle_deg: f64, dist_m: f64) {
        if let Some(def) = self.config.defenders.get_mut(idx) {
            let mut a = angle_deg.round();
            while a > 180.0 { a -= 360.0; } while a < -180.0 { a += 360.0; }
            def.angle_deg = a; def.dist_m = (dist_m.clamp(0.5, 10.0) * 10.0).round() / 10.0;
            self.selected_defender = idx;
        }
    }
    pub fn cycle_defender_role(&mut self, idx: usize, lang: Lang) {
        if let Some(def) = self.config.defenders.get_mut(idx) {
            def.role = match def.role {
                DefenderRole::Front => DefenderRole::Flank, DefenderRole::Flank => DefenderRole::RearChase,
                DefenderRole::RearChase => DefenderRole::PocketClose, DefenderRole::PocketClose => DefenderRole::Front,
            };
            def.label = def.role.label(lang).to_string();
        }
    }
    pub fn cycle_defender_profile(&mut self, idx: usize) {
        if let Some(def) = self.config.defenders.get_mut(idx) {
            def.profile = match def.profile {
                DefenderProfileKind::Average => DefenderProfileKind::Elite,
                DefenderProfileKind::Elite => DefenderProfileKind::AggressiveSlider,
                DefenderProfileKind::AggressiveSlider => DefenderProfileKind::Average,
            };
        }
    }
    pub fn set_danger_zone(&mut self, zone: DangerZone) { self.config.danger_zone = zone; }
}

/// Playback clock, gate-flash timer, and 2.5D stage camera/focus state.
pub struct SandboxPlaybackState {
    pub playing: bool, pub playhead_sec: f64, pub speed: PlaybackSpeed,
    pub last_frame_at: Option<Instant>, pub flash_gate: Option<(u8, Instant)>,
    pub camera: StageCamera, pub stage_drag: StageDragState,
    pub scrubber_bounds: Rc<Cell<Option<Bounds<Pixels>>>>,
    pub focus: StageFocus, pub show_overlays: bool, pub scrubbing: bool,
    pub orbit_hint_hovers: u8, pub stage_hovered: bool,
}

impl Default for SandboxPlaybackState {
    fn default() -> Self {
        Self {
            playing: false, playhead_sec: 0.0, speed: PlaybackSpeed::Normal, last_frame_at: None,
            flash_gate: None, camera: StageCamera::from_preset(CameraPreset::Broadcast),
            stage_drag: StageDragState::default(), scrubber_bounds: Rc::new(Cell::new(None)),
            focus: StageFocus::Dual, show_overlays: true, scrubbing: false, orbit_hint_hovers: 0, stage_hovered: false,
        }
    }
}

impl SandboxPlaybackState {
    pub fn advance_clock(&mut self, now: Instant, total_sec: f64) {
        self.advance_clock_with_loop(now, total_sec, true);
    }
    pub fn advance_clock_with_loop(&mut self, now: Instant, total_sec: f64, loop_enabled: bool) {
        if !self.playing { self.last_frame_at = None; return; }
        let dt = self.last_frame_at.map_or(0.0, |p| now.duration_since(p).as_secs_f64().min(0.08));
        self.last_frame_at = Some(now);
        let limit = total_sec.max(0.5);
        let next = self.playhead_sec + dt * self.speed.factor();
        if loop_enabled {
            self.playhead_sec = next % limit;
        } else if next >= limit {
            self.playhead_sec = limit;
            self.playing = false;
            self.last_frame_at = None;
        } else {
            self.playhead_sec = next;
        }
    }
    pub fn step_frame(&mut self, delta_frames: i32, total_sec: f64) {
        self.playing = false; self.last_frame_at = None;
        self.playhead_sec = (self.playhead_sec + f64::from(delta_frames) / 60.0).clamp(0.0, total_sec.max(0.5));
    }
    pub fn jump_to_gate_frame(&mut self, gate_index: u8, contact_sec: f64, total_sec: f64) {
        let total = total_sec.max(0.5);
        self.playhead_sec = match gate_index {
            1 => 0.0, 2 => (contact_sec * 0.48).clamp(0.0, total), 3 => (contact_sec - 0.14).clamp(0.0, total),
            4 => contact_sec.clamp(0.0, total), _ => (contact_sec + 0.35).clamp(0.0, total),
        };
        self.playing = false; self.last_frame_at = None;
        self.scrubbing = false; self.flash_gate = Some((gate_index, Instant::now()));
    }
    pub fn active_flash_gate(&self, now: Instant) -> Option<u8> {
        let (gate, at) = self.flash_gate?;
        (now.duration_since(at) < Duration::from_millis(1200)).then_some(gate)
    }
    pub fn toggle_play(&mut self, total_sec: f64) {
        let limit = total_sec.max(0.5);
        if !self.playing && self.playhead_sec >= limit - 1e-4 {
            self.playhead_sec = 0.0;
        }
        self.playing = !self.playing;
        self.last_frame_at = self.playing.then(Instant::now);
    }
    pub fn restart(&mut self) { self.playhead_sec = 0.0; self.playing = true; self.last_frame_at = Some(Instant::now()); }
}

/// Divergent reel payload bundled with its pre-baked off-thread per-step runtimes & 8-scenario previews.
pub struct BakedDivergentReel {
    pub payload: DivergentReelPayload, pub runtimes: Vec<Arc<ResolvedDuelRuntime>>,
    pub previews: Vec<Vec<fm27_sandbox::sim::ScenarioPreviewRow>>,
    pub gender: PlayerGender, pub tuned_gender: PlayerGender, pub has_solver: bool,
}

/// Seed workflow, Divergent Reel, cached engine, and background worker generation state.
pub struct SandboxRunState {
    pub seed: u32, pub seed_locked: bool, pub seed_input: String,
    pub reel: Option<BakedDivergentReel>, pub reel_index: usize,
    pub scan_progress: Option<(u32, u32)>, pub catalog: Option<Arc<AnimCatalog>>,
    pub engine_epoch: u64, pub cached_engine_epoch: u64, pub cached_engine: Option<Arc<SandboxEngine>>,
    pub sim_result: Option<SimResult>, pub duel: Option<DuelPayload>,
    pub decoded_clips: Arc<HashMap<String, Arc<AnimClipData>>>,
    pub duel_rev: u64, pub duel_runtime: Option<Arc<ResolvedDuelRuntime>>,
    pub duel_runtime_sig: Option<(u64, PlayerGender, PlayerGender, bool)>,
    pub sim_gen: u64, pub duel_gen: u64, pub sim_busy: bool, pub duel_busy: bool,
    pub initialized: bool, pub workbench_dirty: bool, pub debounce_gen: u64,
}

impl Default for SandboxRunState {
    fn default() -> Self {
        Self {
            seed: INITIAL_SANDBOX_SEED, seed_locked: false, seed_input: format!("{INITIAL_SANDBOX_SEED:08X}"),
            reel: None, reel_index: 0, scan_progress: None, catalog: None, engine_epoch: 0,
            cached_engine_epoch: u64::MAX, cached_engine: None, sim_result: None, duel: None,
            decoded_clips: Arc::new(HashMap::new()), duel_rev: 0, duel_runtime: None, duel_runtime_sig: None,
            sim_gen: 0, duel_gen: 0, sim_busy: false, duel_busy: false, initialized: false,
            workbench_dirty: false, debounce_gen: 0,
        }
    }
}

impl SandboxRunState {
    pub fn set_seed(&mut self, seed: u32) { self.seed = seed; self.seed_input = format!("{seed:08X}"); }
    pub fn parse_and_set_seed(&mut self, raw: &str) -> bool {
        let s = raw.trim().trim_start_matches('#');
        let parsed = s.strip_prefix("0x").or_else(|| s.strip_prefix("0X"))
            .map_or_else(|| u32::from_str_radix(s, 16).ok().or_else(|| s.parse().ok()), |h| u32::from_str_radix(h, 16).ok());
        if let Some(v) = parsed { self.set_seed(v); true } else { self.seed_input = format!("{:08X}", self.seed); false }
    }
    pub fn duel_total_sec(&self) -> f64 { self.duel.as_ref().map_or(2.8, |d| d.total_sec.max(0.5)) }
    pub fn is_synthetic(&self) -> bool { self.cached_engine.as_ref().map_or(self.catalog.is_none(), |e| e.is_synthetic_fallback()) }
}

/// Top-level Sandbox (`Ctrl+4`) desk container held inside `Workspaces`.
pub struct SandboxDesk {
    pub player: SandboxPlayerState, pub right_player: SandboxPlayerState,
    pub scenario: SandboxScenarioState,
    pub what_if: SandboxWhatIfState, pub playback: SandboxPlaybackState,
    pub run: SandboxRunState, pub deck: SandboxDeckState, pub open_sections: [bool; 4],
    pub rail_scroll: ScrollHandle,
    pub dossier_tab: SandboxDossierTab, pub cost_mode: CostViewMode,
}

impl Default for SandboxDesk {
    fn default() -> Self {
        Self {
            player: SandboxPlayerState::default(), right_player: SandboxPlayerState::default(),
            scenario: SandboxScenarioState::default(),
            what_if: SandboxWhatIfState::default(), playback: SandboxPlaybackState::default(),
            run: SandboxRunState::default(), deck: SandboxDeckState::default(),
            open_sections: [true, false, false, false],
            rail_scroll: ScrollHandle::new(),
            dossier_tab: SandboxDossierTab::Stats, cost_mode: CostViewMode::Tuned,
        }
    }
}

impl SandboxDesk {
    pub fn remaining_secs(&self, now: Instant) -> Option<u64> {
        self.what_if.remaining_secs(now, self.deck.comparison_mode, self.effective_right_player().hero_target.selected_uid)
    }
    pub fn press_write_back(&mut self, now: Instant) -> bool {
        self.what_if.press_write_back(now, self.deck.comparison_mode, self.effective_right_player().hero_target.selected_uid)
    }
    pub fn clear_reel(&mut self) {
        self.run.reel = None; self.deck.overlays.reel_auto_playing = false;
        if self.deck.overlays.popover == Some(SandboxPopover::Reel) { self.deck.overlays.popover = None; }
    }
    pub fn notify_catalog_ready(&mut self, catalog: Option<Arc<AnimCatalog>>) {
        self.run.catalog = catalog; self.run.engine_epoch = self.run.engine_epoch.wrapping_add(1);
    }
    pub fn sync_hero_roster(&mut self, cfg: Option<&HeroConfig>) {
        let Some(c) = cfg else { return; };
        for pl in [&mut self.player, &mut self.right_player] {
            if let Some(uid) = pl.hero_target.selected_uid {
                pl.bind_hero(Some(c), c.find_player(uid).map(|_| uid));
            }
        }
    }
    pub(crate) fn localize_for_lang(&mut self, lang: Lang) {
        self.player.localize_for_lang(lang);
        self.right_player.localize_for_lang(lang);
        self.scenario.localize_for_lang(lang);
        self.deck.clip_handoff_banner = None;
        self.clear_reel();
        if self.run.initialized { self.run.workbench_dirty = true; self.run.debounce_gen = self.run.debounce_gen.wrapping_add(1); }
    }
    /// Returns the effective Right (`Tuned`) player state (independent in Dual-Player PK, else Left).
    pub fn effective_right_player(&self) -> &SandboxPlayerState {
        if self.deck.comparison_mode == ComparisonMode::DualPlayerPk { &self.right_player } else { &self.player }
    }
    /// Returns mutable reference to the effective Right (`Tuned`) player state.
    pub fn effective_right_player_mut(&mut self) -> &mut SandboxPlayerState {
        if self.deck.comparison_mode == ComparisonMode::DualPlayerPk { &mut self.right_player } else { &mut self.player }
    }
    pub fn reset_side_to_default(&mut self, is_right: bool, lang: Lang) {
        self.what_if.armed_write_back = None;
        if !is_right { self.player.apply_preset("avg", lang); return; }
        if self.deck.comparison_mode == ComparisonMode::DualPlayerPk { self.right_player.apply_preset("superstar", lang); }
        self.what_if.overrides = SandboxWhatIfOverrides::default();
    }
    /// Returns the independent Right profile override only when Dual-Player PK is active.
    pub fn tuned_player_override(&self) -> Option<&SandboxPlayerProfile> {
        (self.deck.comparison_mode == ComparisonMode::DualPlayerPk).then_some(&self.right_player.profile)
    }
    /// Switches between `SamePlayer` and `DualPlayerPk`, preserving custom edits and Hero bindings.
    pub fn set_comparison_mode(&mut self, mode: ComparisonMode, lang: Lang) {
        if self.deck.comparison_mode == mode { return; }
        self.deck.comparison_mode = mode;
        if mode == ComparisonMode::DualPlayerPk {
            let uncustomized_pair = !self.deck.pk_initialized && !self.player.preset_id.is_empty()
                && self.player.hero_target.selected_uid.is_none() && self.right_player.hero_target.selected_uid.is_none()
                && self.player.preset_id == self.right_player.preset_id
                && self.player.profile == self.right_player.profile;
            if uncustomized_pair {
                self.player.apply_preset("avg", lang);
                self.right_player.apply_preset("superstar", lang);
            }
            self.deck.pk_initialized = true;
        }
    }
    pub fn what_if_override_count(&self) -> usize { self.what_if.overrides.override_count() }
    pub fn is_computing(&self) -> bool { self.run.sim_busy || self.run.duel_busy }
    pub fn seed_input_text(&self) -> String { self.run.seed_input.clone() }
    pub fn toggle_reel_autoplay(&mut self) {
        if std::mem::take(&mut self.deck.overlays.reel_auto_playing) {
            self.playback.playing = false;
            self.playback.last_frame_at = None;
        } else if !self.run.duel_busy && self.select_reel_step(0) {
            self.deck.overlays.reel_auto_playing = true;
            self.deck.overlays.popover = None;
        }
    }
    pub fn select_reel_step(&mut self, index: usize) -> bool {
        if self.run.seed_locked { self.deck.overlays.reel_auto_playing = false; return false; }
        let Some(reel) = &self.run.reel else { return false; };
        let Some(item) = reel.payload.duels.get(index).cloned() else { return false; };
        let rt = reel.runtimes.get(index).cloned();
        let (gender, tuned_gender, has_solver) = (reel.gender, reel.tuned_gender, reel.has_solver);
        if let Some(pv) = reel.previews.get(index) { self.deck.scenario_previews.clone_from(pv); }
        self.run.reel_index = index; self.run.set_seed(item.seed);
        self.run.duel = Some(item); self.run.duel_rev = self.run.duel_rev.wrapping_add(1);
        self.run.duel_runtime_sig = rt.is_some().then_some((self.run.duel_rev, gender, tuned_gender, has_solver));
        self.run.duel_runtime = rt;
        self.playback.scrubbing = false;
        self.playback.restart();
        true
    }
    pub fn toggle_section(&mut self, sec: SandboxSection) {
        let (idx, opening) = (sec as usize, !self.open_sections[sec as usize]);
        self.open_sections = [false; 4];
        if opening { self.open_sections[idx] = true; self.rail_scroll.set_offset(point(px(0.), px(0.))); }
    }
    pub fn prepare_hidden_clip_test(&mut self, clip_id: u32, patch: &mut SianimPatchConfig, lang: Lang) {
        if hidden_patch_spec(clip_id).is_some() {
            if !patch.is_hidden_enabled(clip_id) { patch.toggle_hidden(clip_id); }
            let rare = clip_id != 5253 && !(clip_id == 4716 && patch.pass_skill_target == PassSkillTarget::Kick);
            if rare && self.what_if.overrides.star_mode == Some(StarFlairMode::Off) {
                self.what_if.overrides.star_mode = None;
            }
        }
        let scen_id = match clip_id { 5253 => "1v2_front_rear", 4716 => "1v1_wing_cut", _ => "1v1_front" };
        self.scenario.apply_preset(scen_id, lang);
        let right = &self.effective_right_player().profile;
        if right.is_goalkeeper || right.flair < 16 || right.gender != PlayerGender::Male {
            self.deck.comparison_mode = ComparisonMode::DualPlayerPk;
            self.deck.pk_initialized = true;
            self.right_player.apply_preset("superstar", lang);
        }
        self.open_sections = [false, false, false, true]; self.dossier_tab = SandboxDossierTab::Stats;
        self.rail_scroll.set_offset(point(px(0.), px(0.)));
    }
}

/// Pure write-back sequencing plan separated from GPUI async dispatch for deterministic testing.
#[derive(Debug, PartialEq, Eq)]
pub(crate) struct HeroWriteBackPlan {
    pub start_mode: Option<HeroMode>, pub start_preset: Option<(u32, HeroPresetKind)>,
    pub pending_preset: Option<(u32, HeroPresetKind)>, pub hero_skipped: bool, pub mutates_levers: bool,
}

/// Partitions Sandbox What-If overrides into applied vs. preserved Hero entries and queues mode/preset sequencing.
pub(crate) fn plan_what_if_write_back(
    overrides: &mut SandboxWhatIfOverrides, target: &mut SandboxHeroEvalTarget,
    hero_busy: bool, hero_cfg: Option<&HeroConfig>,
) -> (SandboxWhatIfOverrides, HeroWriteBackPlan) {
    let (want_mode, raw_preset) = (overrides.hero_mode, overrides.hero_preset);
    let want_preset = raw_preset.zip(target.selected_uid);
    let wants_hero_io = want_mode.is_some() || raw_preset.is_some();
    let eligible = !hero_busy && hero_cfg.is_some()
        && (raw_preset.is_none() || want_preset.is_some_and(|(_, uid)| hero_cfg.and_then(|c| c.find_player(uid)).is_some()));
    let mut applied = std::mem::take(overrides);
    let mut plan = HeroWriteBackPlan {
        start_mode: None, start_preset: None, pending_preset: None, hero_skipped: false,
        mutates_levers: applied.curve_preset.is_some() || applied.levers_override.is_some()
            || applied.star_mode.is_some() || applied.star_flair_override.is_some(),
    };
    if let Some(zone) = applied.hero_zone_preview { target.zone_preview_active = zone; }
    if wants_hero_io && !eligible {
        (overrides.hero_mode, overrides.hero_preset, plan.hero_skipped) = (applied.hero_mode.take(), applied.hero_preset.take(), true);
    } else {
        match (want_mode, want_preset) {
            (Some(mode), Some((preset, uid))) => { plan.start_mode = Some(mode); plan.pending_preset = Some((uid, preset)); }
            (Some(mode), None) => plan.start_mode = Some(mode),
            (None, Some((preset, uid))) => plan.start_preset = Some((uid, preset)),
            (None, None) => {}
        }
    }
    (applied, plan)
}

/// Resyncs workbench preset/profile identity, baseline config, and Star drafts after What-If write-back.
#[allow(clippy::too_many_arguments)]
pub(crate) fn sync_workbench_identity_after_what_if(
    what_if: &SandboxWhatIfOverrides, config: &LeverConfig, baseline_config: &mut LeverConfig,
    active_preset: &mut Option<BuiltinPreset>, baseline_preset: &mut Option<BuiltinPreset>,
    active_profile_id: &mut Option<String>, active_profile_name: &mut Option<String>,
    star_desk: &mut crate::star_desk::StarDesk,
) {
    if what_if.star_mode.is_some() || what_if.star_flair_override.is_some() {
        star_desk.clear_drafts();
        if *active_preset == Some(BuiltinPreset::VanillaOff) && !config.is_empty() { *active_preset = None; }
    }
    if let Some(preset) = what_if.curve_preset {
        *baseline_config = LeverConfig::from_preset(preset);
        *active_preset = (preset != BuiltinPreset::VanillaOff || config.is_empty()).then_some(preset);
        (*baseline_preset, *active_profile_id, *active_profile_name) = (Some(preset), None, None);
    } else if what_if.levers_override.is_some() {
        *baseline_config = config.clone();
        (*active_preset, *baseline_preset, *active_profile_id, *active_profile_name) = (None, None, None, None);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unbinding_hero_restores_localized_identity_but_keeps_edits_custom() {
        let mut player = SandboxPlayerState::default();
        let mut cfg = HeroConfig::default();
        cfg.players.extend([7, 8].map(|uid| fm27_tuner_core::HeroPlayerEntry::new(uid, HeroPresetKind::Showman)));
        player.apply_preset("avg", Lang::En);
        player.bind_hero(Some(&cfg), Some(7));
        player.bind_hero(Some(&cfg), Some(8));
        player.localize_for_lang(Lang::ZhTw);
        assert_eq!(player.display_name(Lang::ZhTw), "Hero #8");
        player.bind_hero(None, None);
        assert_eq!(player.preset_id, "avg");
        assert_eq!(player.profile.name, player_preset_by_id("avg", Lang::ZhTw).profile.name);
        assert_eq!(player.profile.uid, None);
        for edit in [0, 1, 2] {
            player.apply_preset("avg", Lang::ZhTw);
            player.bind_hero(Some(&cfg), Some(7));
            match edit { 0 => player.step_attr(41, 1), 1 => player.step_meta(0, 1), _ => player.toggle_ppm(35) }
            player.bind_hero(None, None);
            assert!(player.preset_id.is_empty());
            assert_eq!(player.display_name(Lang::ZhTw), "自訂 · 普通球員");
        }
    }

    #[test]
    fn roster_sync_refreshes_survivors_and_restores_each_removed_hero_identity() {
        fn assert_restored(player: &SandboxPlayerState, preset: &str) {
            assert_eq!(player.hero_target.selected_uid, None);
            assert!(!player.hero_target.apply_to_sandbox_player);
            assert_eq!(player.preset_id, preset);
            assert_eq!(player.profile, player_preset_by_id(preset, Lang::En).profile);
        }
        let mut desk = SandboxDesk::default();
        desk.player.apply_preset("avg", Lang::En);
        let mut cfg = HeroConfig::parse_strict("hero_mode on\nhero_player 7 steady\nhero_player 8 steady\n").unwrap();
        desk.player.bind_hero(Some(&cfg), Some(7));
        desk.right_player.bind_hero(Some(&cfg), Some(8));
        desk.sync_hero_roster(None);
        assert_eq!(desk.player.hero_target.selected_uid, Some(7));
        cfg.players.remove(0);
        cfg.players[0].preset = HeroPresetKind::Overload;
        cfg.players[0].note = Some("Updated".into());
        desk.sync_hero_roster(Some(&cfg));
        assert_restored(&desk.player, "avg");
        assert_eq!(desk.right_player.hero_target.selected_uid, Some(8));
        assert_eq!(desk.right_player.hero_target.fallback_preset, HeroPresetKind::Overload);
        assert_eq!(desk.right_player.profile.name, "Updated (#8)");
        cfg.players.clear();
        desk.sync_hero_roster(Some(&cfg));
        assert_restored(&desk.right_player, "superstar");
    }

    #[test]
    fn reset_side_to_default_respects_pk_and_clears_only_right_overrides() {
        let mut desk = SandboxDesk::default();
        let mut cfg = HeroConfig::default();
        cfg.players.push(fm27_tuner_core::HeroPlayerEntry::new(42, HeroPresetKind::Showman));
        desk.player.bind_hero(Some(&cfg), Some(42));
        desk.what_if.overrides.hero_mode = Some(HeroMode::On);
        desk.reset_side_to_default(false, Lang::En);
        desk.player.bind_hero(None, None);
        assert_eq!(desk.player.hero_target.selected_uid, None);
        assert_eq!(desk.player.preset_id, "avg");
        assert!(!desk.what_if.overrides.is_empty());
        desk.reset_side_to_default(true, Lang::En);
        assert!(desk.what_if.overrides.is_empty());
        assert_eq!(desk.player.preset_id, "avg");
        desk.set_comparison_mode(ComparisonMode::DualPlayerPk, Lang::En);
        desk.right_player.bind_hero(Some(&cfg), Some(42));
        desk.reset_side_to_default(true, Lang::En);
        assert_eq!(desk.right_player.preset_id, "superstar");
        assert_eq!(desk.right_player.hero_target.selected_uid, None);
    }

    #[test]
    fn write_back_requires_rearming_after_mode_uid_or_override_changes() {
        let mut desk = SandboxDesk::default();
        desk.player.hero_target.selected_uid = Some(7);
        desk.right_player.hero_target.selected_uid = Some(7);
        desk.what_if.overrides.hero_preset = Some(HeroPresetKind::Steady);
        let now = Instant::now();
        let changes: [fn(&mut SandboxDesk); 4] = [
            |d| d.deck.comparison_mode = crate::sandbox_deck_state::ComparisonMode::DualPlayerPk,
            |d| d.right_player.hero_target.selected_uid = Some(8),
            |d| d.what_if.overrides.hero_preset = Some(HeroPresetKind::Overload),
            |d| d.right_player.hero_target.selected_uid = None,
        ];
        for change in changes {
            assert!(!desk.press_write_back(now));
            assert_eq!(desk.remaining_secs(now), Some(3));
            change(&mut desk);
            assert_eq!(desk.remaining_secs(now), None);
            assert!(!desk.press_write_back(now));
            assert!(desk.press_write_back(now));
        }
        assert!(!desk.press_write_back(now));
        assert_eq!(desk.remaining_secs(now + Duration::from_secs(3)), None);
    }

    #[test]
    fn language_change_clears_handoff_banner_and_closes_only_the_reel() {
        let mut desk = SandboxDesk::default();
        desk.deck.clip_handoff_banner = Some(("#5098".into(), "Hidden move".into(), fm27_sandbox::sim::PodVariant::Tuned));
        desk.deck.overlays.popover = Some(SandboxPopover::Reel);
        desk.localize_for_lang(Lang::Ja);
        assert!(desk.deck.clip_handoff_banner.is_none());
        assert_eq!(desk.deck.overlays.popover, None);
        desk.deck.overlays.popover = Some(SandboxPopover::LeftPlayer);
        desk.localize_for_lang(Lang::En);
        assert_eq!(desk.deck.overlays.popover, Some(SandboxPopover::LeftPlayer));
    }

    #[test]
    fn sandbox_gate_seek_pauses_at_tick_without_changing_overlay_visibility() {
        let mut desk = SandboxDesk::default();
        for (gate, time) in (1..=5).zip(SandboxPlaybackState::gate_time_sec(&desk.run)) {
            desk.playback.restart();
            desk.playback.show_overlays = gate % 2 == 0;
            desk.playback.scrubbing = true;
            desk.deck.overlays.reel_auto_playing = true;
            desk.seek_sandbox_gate(gate);
            assert_eq!(desk.playback.playhead_sec, time);
            assert_eq!(desk.playback.show_overlays, gate % 2 == 0);
            assert!(!desk.playback.playing && desk.playback.last_frame_at.is_none());
            assert!(!desk.playback.scrubbing && !desk.deck.overlays.reel_auto_playing);
        }
    }

    #[test]
    fn gender_and_keeper_changes_invalidate_current_and_saved_presets_only_on_change() {
        let cfg = HeroConfig::parse_strict("hero_mode on\nhero_player 77 steady\n").unwrap();
        for bound in [false, true] {
            for keeper_edit in [false, true] {
                let mut player = SandboxPlayerState::default();
                player.apply_preset("gk_sweeper", Lang::En);
                player.set_gender(PlayerGender::Male);
                player.set_goalkeeper(true);
                assert_eq!(player.preset_id, "gk_sweeper");
                if bound { player.bind_hero(Some(&cfg), Some(77)); }
                if keeper_edit { player.set_goalkeeper(false); } else { player.set_gender(PlayerGender::Female); }
                if bound { player.bind_hero(None, None); }
                assert!(player.preset_id.is_empty());
            }
        }
    }

    #[test]
    fn hidden_clip_promotes_only_b_and_preserves_same_player_edits_and_hero() {
        let mut desk = SandboxDesk::default();
        let cfg = HeroConfig::parse_strict("hero_mode on\nhero_player 77 steady\n").unwrap();
        desk.player.apply_preset("avg", Lang::En);
        desk.player.bind_hero(Some(&cfg), Some(77));
        desk.player.step_attr(16, 1);
        let profile = desk.player.profile.clone();
        let target = desk.player.hero_target.clone();
        assert_eq!(desk.deck.comparison_mode, ComparisonMode::SamePlayer);
        assert_eq!(target.selected_uid, Some(77));
        desk.prepare_hidden_clip_test(5098, &mut SianimPatchConfig::default(), Lang::En);
        assert_eq!(desk.deck.comparison_mode, ComparisonMode::DualPlayerPk);
        assert!(desk.deck.pk_initialized);
        assert_eq!(desk.player.profile, profile);
        assert_eq!(desk.player.hero_target, target);
        assert_eq!(desk.right_player.profile, player_preset_by_id("superstar", Lang::En).profile);
        assert_eq!(desk.right_player.hero_target.selected_uid, None);
    }

    #[test]
    fn hidden_handoff_only_clears_explicit_off_for_rare_targets() {
        let mut desk = SandboxDesk::default();
        let mut patch = SianimPatchConfig::default();
        for (id, target, rare) in [
            (5253, PassSkillTarget::KickSkillRare, false), (4716, PassSkillTarget::Kick, false),
            (4716, PassSkillTarget::KickSkillRare, true), (5098, PassSkillTarget::Kick, true),
        ] {
            patch.pass_skill_target = target;
            desk.what_if.overrides.star_mode = Some(StarFlairMode::Off);
            desk.prepare_hidden_clip_test(id, &mut patch, Lang::En);
            assert_eq!(desk.what_if.overrides.star_mode, (!rare).then_some(StarFlairMode::Off));
        }
        desk.what_if.overrides.star_mode = Some(StarFlairMode::BeyondCap);
        desk.prepare_hidden_clip_test(5098, &mut patch, Lang::En);
        assert_eq!(desk.what_if.overrides.star_mode, Some(StarFlairMode::BeyondCap));
    }

    #[test]
    fn write_back_arm_seed_parse_and_hidden_bridge_behave_deterministically() {
        let mut desk = SandboxDesk::default();
        let t0 = Instant::now();
        assert!(!desk.press_write_back(t0));
        desk.what_if.overrides.star_mode = Some(fm27_tuner_core::StarFlairMode::BeyondCap);
        assert!(!desk.press_write_back(t0));
        assert!(desk.remaining_secs(t0 + Duration::from_secs(1)).is_some());
        assert!(desk.press_write_back(t0 + Duration::from_secs(2)));
        assert!(desk.run.parse_and_set_seed("#00FF10A2") && desk.run.seed == 0x00FF_10A2);
        assert!(!desk.run.parse_and_set_seed("not_hex"));
        let mut patch = SianimPatchConfig::default();
        desk.prepare_hidden_clip_test(5098, &mut patch, Lang::En);
        assert!(patch.is_hidden_enabled(5098) && desk.open_sections == [false, false, false, true]);
        let mut patch_4716 = SianimPatchConfig::default();
        desk.prepare_hidden_clip_test(4716, &mut patch_4716, Lang::En);
        assert_eq!(desk.scenario.preset_id, "1v1_wing_cut");
        assert_eq!(desk.scenario.config.mode, fm27_sandbox::sim::ScenarioMode::DribbleDuel);
        let eng = SandboxEngine::from_catalog(None);
        let vanilla = fm27_tuner_core::LeverConfig::from_preset(fm27_tuner_core::BuiltinPreset::VanillaOff);
        let req = fm27_sandbox::sim::DuelRequest {
            profile: &desk.player.profile, scenario: &desk.scenario.config, tuned_levers: &vanilla,
            tuned_hero: None, hero_target: &desk.player.hero_target, patch_cfg: &patch_4716,
            is_watched_match: true, lang: Lang::En,
        };
        assert!(eng.find_divergent_duel(&req, 1, 1024).divergent);
    }

    #[test]
    fn defender_ids_stay_unique_and_zero_strength_sentinel_resolves() {
        let mut desk = SandboxDesk::default();
        desk.scenario.apply_preset("1v2_front_rear", Lang::En);
        desk.scenario.remove_defender(0);
        desk.scenario.add_defender(Lang::En);
        let ids: std::collections::HashSet<&str> = desk.scenario.config.defenders.iter().map(|d| d.id.as_str()).collect();
        assert_eq!(ids.len(), desk.scenario.config.defenders.len());
        desk.player.apply_preset("winger", Lang::En);
        assert_eq!(desk.player.profile.strength, 0);
        assert_eq!(desk.player.attr_value(51), 16);
        desk.player.step_attr(51, 1);
        assert_eq!(desk.player.profile.strength, 17);
    }

    #[test]
    fn what_if_write_back_plan_preserves_ineligible_hero_and_sequences_mode_plus_preset() {
        let mut ov = SandboxWhatIfOverrides {
            curve_preset: Some(BuiltinPreset::VanillaPace),
            hero_mode: Some(HeroMode::On),
            hero_preset: Some(HeroPresetKind::Overload),
            hero_zone_preview: Some(true),
            ..Default::default()
        };
        let mut target = SandboxHeroEvalTarget { selected_uid: Some(77), ..Default::default() };
        let (applied, plan) = plan_what_if_write_back(&mut ov, &mut target, false, None);
        assert!(plan.hero_skipped && plan.mutates_levers && target.zone_preview_active);
        assert_eq!(applied.curve_preset, Some(BuiltinPreset::VanillaPace));
        assert_eq!(ov.hero_mode, Some(HeroMode::On));
        assert_eq!(ov.hero_preset, Some(HeroPresetKind::Overload));

        let mut cfg = HeroConfig::default();
        cfg.players.push(fm27_tuner_core::HeroPlayerEntry::new(77, HeroPresetKind::Showman));
        let (_, plan2) = plan_what_if_write_back(&mut ov, &mut target, false, Some(&cfg));
        assert!(!plan2.hero_skipped && !plan2.mutates_levers && ov.is_empty());
        assert_eq!(plan2.start_mode, Some(HeroMode::On));
        assert_eq!(plan2.pending_preset, Some((77, HeroPresetKind::Overload)));
        assert_eq!(plan2.start_preset, None);
        assert_eq!(target.fallback_preset, HeroPresetKind::Showman);

        let mut unbound_ov = SandboxWhatIfOverrides { hero_preset: Some(HeroPresetKind::Overload), ..Default::default() };
        let mut unbound_target = SandboxHeroEvalTarget::default();
        let (_, plan3) = plan_what_if_write_back(&mut unbound_ov, &mut unbound_target, false, Some(&cfg));
        assert!(plan3.hero_skipped && unbound_ov.hero_preset == Some(HeroPresetKind::Overload));
        assert_eq!(unbound_target.fallback_preset, HeroPresetKind::Showman);
    }

    #[test]
    fn sync_workbench_identity_after_what_if_resyncs_presets_profiles_and_star_drafts() {
        use crate::star_desk::{CellRef, CellTier, StarDesk, StarField};
        let mut config = LeverConfig::from_preset(BuiltinPreset::VanillaPace);
        let mut baseline = LeverConfig::from_preset(BuiltinPreset::Realism);
        let mut active_preset = Some(BuiltinPreset::Realism);
        let mut baseline_preset = Some(BuiltinPreset::Realism);
        let mut prof_id = Some("p1".to_owned());
        let mut prof_name = Some("Custom".to_owned());
        let mut star = StarDesk::default();
        let ov1 = SandboxWhatIfOverrides { curve_preset: Some(BuiltinPreset::VanillaPace), ..Default::default() };
        sync_workbench_identity_after_what_if(
            &ov1, &config, &mut baseline, &mut active_preset, &mut baseline_preset, &mut prof_id, &mut prof_name, &mut star,
        );
        assert_eq!(active_preset, Some(BuiltinPreset::VanillaPace));
        assert_eq!(baseline_preset, Some(BuiltinPreset::VanillaPace));
        assert_eq!(baseline.serialize(), LeverConfig::from_preset(BuiltinPreset::VanillaPace).serialize());
        assert!(prof_id.is_none() && prof_name.is_none());

        config = LeverConfig::from_preset(BuiltinPreset::VanillaOff);
        config.star_flair.mode = fm27_tuner_core::StarFlairMode::BeyondCap;
        active_preset = Some(BuiltinPreset::VanillaOff);
        let cell = CellRef { tier: CellTier::One, field: StarField::MinCa };
        star.edit_draft(cell, "199");
        let ov2 = SandboxWhatIfOverrides { star_mode: Some(fm27_tuner_core::StarFlairMode::BeyondCap), ..Default::default() };
        sync_workbench_identity_after_what_if(
            &ov2, &config, &mut baseline, &mut active_preset, &mut baseline_preset, &mut prof_id, &mut prof_name, &mut star,
        );
        assert_eq!(active_preset, None);
        assert!(star.draft_text(cell).is_none());
    }

    #[test]
    fn pk_mode_preserves_custom_profiles_and_non_loop_toggle_play_rewinds_end() {
        use crate::sandbox_deck_state::ComparisonMode;
        let mut desk = SandboxDesk::default();
        desk.set_comparison_mode(ComparisonMode::DualPlayerPk, Lang::En);
        assert_eq!((desk.player.preset_id.as_str(), desk.right_player.preset_id.as_str()), ("avg", "superstar"));
        desk.player.step_attr(41, 2);
        desk.right_player.step_attr(41, -1);
        let (l_flair, r_flair) = (desk.player.profile.flair, desk.right_player.profile.flair);
        desk.set_comparison_mode(ComparisonMode::SamePlayer, Lang::En);
        desk.set_comparison_mode(ComparisonMode::DualPlayerPk, Lang::En);
        assert_eq!((desk.player.profile.flair, desk.right_player.profile.flair), (l_flair, r_flair));

        desk.right_player.apply_preset("avg", Lang::En);
        let mut patch = SianimPatchConfig::default();
        desk.prepare_hidden_clip_test(5098, &mut patch, Lang::En);
        assert_eq!(desk.player.profile.flair, l_flair);
        assert_eq!(desk.right_player.preset_id, "superstar");

        desk.playback.playhead_sec = 2.8;
        desk.playback.playing = false;
        desk.playback.toggle_play(2.8);
        assert!(desk.playback.playing && desk.playback.playhead_sec < 1e-6);
    }
}
