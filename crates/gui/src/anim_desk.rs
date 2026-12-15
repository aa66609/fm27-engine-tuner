//! Animation Library catalog/filter/LRU desk, solo playback state, and `sianim` deploy state.

use crate::stage25d::{CameraPreset, StageCamera, StageDragState, StageInteraction};
use fm27_sandbox::patch::{SchemaTier, SianimDiskStatus, hidden_patch_spec};
use fm27_sandbox::pose::{
    AnimPlaybackOptions, RenderSkeletonFrame, SianimPoseSolver, SolvedFrameResult,
    eval_spline_vec2, si_pos_to_gltf,
};
use fm27_sandbox::sianim::{
    AnimBankId, AnimCatalog, AnimCategoryId, AnimClipData, AnimClipMeta, AnimContactEvent, AnimGender,
    AnimSearchFilter, CatalogLoadStatus,
};
use gpui::{Bounds, Pixels, ScrollStrategy, UniformListScrollHandle};
use std::{cell::Cell, rc::Rc, sync::Arc, time::Instant};

pub const CLIP_LRU_CAPACITY: usize = 24;
pub const FILMSTRIP_PAGE_SIZE: usize = 7;
pub const REVERT_ARM_SECS: u64 = 4;
pub const SEARCH_DEBOUNCE_MS: u64 = 80;
pub const PLAYBACK_SPEEDS: [f32; 3] = [0.25, 0.5, 1.0];

/// Background loading lifecycle of the local FM27 `sianim` catalog.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum CatalogLoadState { #[default] Idle, Scanning { gen_id: u64 }, Loaded, Missing { status: CatalogLoadStatus } }

/// Shared state for opt-in `sianim` deployment and 4-second two-stage vanilla revert.
#[derive(Debug, Clone)]
pub struct SianimDeployState {
    pub opt_in: bool, pub disk_status: SianimDiskStatus, pub backup_corrupted: bool,
    pub disk_modified_schemas: [bool; 3], pub disk_status_loading: bool, pub disk_status_gen: u64,
    pub revert_armed_at: Option<Instant>, pub revert_busy: bool,
}

impl Default for SianimDeployState {
    fn default() -> Self {
        Self { opt_in: false, disk_status: SianimDiskStatus::MissingSianim, backup_corrupted: false, disk_modified_schemas: [false; 3], disk_status_loading: false, disk_status_gen: 0, revert_armed_at: None, revert_busy: false }
    }
}

impl SianimDeployState {
    pub fn is_read_only(&self) -> bool { matches!(self.disk_status, SianimDiskStatus::CodeSignedReadOnly) }
    pub fn is_patched(&self) -> bool { matches!(self.disk_status, SianimDiskStatus::PatchedByTuner { .. }) }
    pub fn can_opt_in(&self) -> bool {
        !self.disk_status_loading && !self.revert_busy && !self.backup_corrupted
            && matches!(self.disk_status, SianimDiskStatus::Vanilla2720 | SianimDiskStatus::PatchedByTuner { backup_valid: true, .. })
    }
    pub fn can_revert(&self) -> bool {
        !self.disk_status_loading && !self.revert_busy
            && matches!(self.disk_status, SianimDiskStatus::PatchedByTuner { backup_valid: true, .. })
    }
    pub fn disk_schema_modified(&self, tier: SchemaTier) -> bool {
        match tier { SchemaTier::Basic => self.disk_modified_schemas[0], SchemaTier::Flair => self.disk_modified_schemas[1], SchemaTier::Rare => self.disk_modified_schemas[2] }
    }
    pub fn disk_pack_has_patched_clips(&self) -> bool {
        matches!(&self.disk_status, SianimDiskStatus::PatchedByTuner { patched_clips, .. } if !patched_clips.is_empty())
    }
    fn revert_elapsed_secs(&self, now: Instant) -> Option<u64> {
        Some(now.saturating_duration_since(self.revert_armed_at?).as_secs())
    }
    pub fn revert_secs_left(&self, now: Instant) -> Option<u8> {
        let elapsed = self.revert_elapsed_secs(now)?;
        (elapsed < REVERT_ARM_SECS).then(|| (REVERT_ARM_SECS - elapsed) as u8)
    }
    pub fn disarm_revert(&mut self) { self.revert_armed_at = None; }
}

/// Cohesive playback clock, camera orbit, scrubber, and root-motion trail state for solo preview.
pub struct AnimPlaybackState {
    pub frame: f32, pub playing: bool, pub speed: f32, pub mirror: bool, pub root_motion: bool,
    pub camera: StageCamera, pub stage_drag: StageDragState, pub anim_clock_sec: f32,
    pub last_tick: Option<Instant>, pub scrubbing: bool,
    pub scrubber_bounds: Rc<Cell<Option<Bounds<Pixels>>>>,
    trail_sig: Option<(String, bool, bool)>,
    trail_xz: Vec<[f32; 2]>,
}

impl Default for AnimPlaybackState {
    fn default() -> Self {
        Self {
            frame: 0.0, playing: true, speed: 1.0, mirror: false, root_motion: true,
            camera: StageCamera::from_preset(CameraPreset::Closeup), stage_drag: StageDragState::default(),
            anim_clock_sec: 0.0, last_tick: None, scrubbing: false,
            scrubber_bounds: Rc::new(Cell::new(None)), trail_sig: None, trail_xz: Vec::new(),
        }
    }
}

impl AnimPlaybackState {
    pub fn reset_for_clip(&mut self, auto_play: bool) {
        self.clear_trail();
        self.anim_clock_sec = 0.0;
        (self.frame, self.playing, self.last_tick, self.scrubbing) = (0.0, auto_play, None, false);
    }
    pub fn clear_trail(&mut self) { self.trail_sig = None; self.trail_xz.clear(); }
    pub fn jump_to_frame_and_pause(&mut self, frame: f32, total_frames: u32) {
        (self.frame, self.playing, self.last_tick) = (frame.clamp(0.0, total_frames.saturating_sub(1) as f32), false, None);
    }
    pub fn step_frame(&mut self, delta: f32, total_frames: u32) {
        self.jump_to_frame_and_pause((self.frame + delta).round(), total_frames);
    }
    pub fn toggle_play(&mut self, total_frames: Option<u32>) {
        self.scrubbing = false;
        if !self.playing
            && let Some(total) = total_frames
            && self.frame >= (total.max(1) as f32 - 1.0 - 1e-3)
        {
            (self.frame, self.anim_clock_sec) = (0.0, 0.0);
        }
        self.playing = !self.playing;
        self.last_tick = None;
    }
    pub fn set_speed(&mut self, speed: f32) { self.speed = speed.clamp(0.1, 2.0); }
    pub fn toggle_mirror(&mut self) { self.mirror = !self.mirror; self.clear_trail(); }
    pub fn toggle_root_motion(&mut self) { self.root_motion = !self.root_motion; self.clear_trail(); }

    pub fn apply_interaction(&mut self, ev: StageInteraction) {
        match ev {
            StageInteraction::OrbitDelta { dx_px, dy_px } => self.camera.apply_orbit_drag(dx_px, dy_px),
            StageInteraction::ZoomLines(lines) => self.camera.apply_zoom_delta(lines),
            StageInteraction::ResetCamera => self.camera.reset_to_preset(),
        }
    }
    pub fn advance_clock_with_loop(&mut self, now: Instant, total_frames: Option<u32>, loop_enabled: bool) -> bool {
        let Some(total) = total_frames.filter(|_| self.playing && !self.scrubbing).map(|f| f.max(1) as f32) else {
            self.last_tick = None;
            return false;
        };
        if let Some(prev) = self.last_tick {
            let dt = now.saturating_duration_since(prev).as_secs_f32().min(0.1);
            self.anim_clock_sec += dt;
            let next = self.frame + dt * 60.0 * self.speed;
            if loop_enabled {
                self.frame = next.rem_euclid(total);
            } else if next >= total - 1.0 {
                self.frame = (total - 1.0).max(0.0);
                self.playing = false;
                self.last_tick = None;
                return false;
            } else {
                self.frame = next;
            }
        }
        self.last_tick = Some(now);
        true
    }
    pub fn evaluate_clip(&mut self, clip: &AnimClipData, solver: &SianimPoseSolver) -> (SolvedFrameResult, RenderSkeletonFrame, Vec<[f32; 2]>, [f32; 4]) {
        let opts = AnimPlaybackOptions { mirror: self.mirror, root_motion: self.root_motion };
        let (solved, render) = solver.evaluate_full_and_render(clip, f64::from(self.frame), opts);
        let spin_q = solver.sample_solo_ball_spin(clip, f64::from(self.frame), opts);
        let sig = (clip.key.clone(), self.mirror, self.root_motion);
        if self.trail_sig.as_ref() != Some(&sig) {
            self.trail_xz = sample_root_trail_xz(clip, self.mirror, self.root_motion);
            self.trail_sig = Some(sig);
        }
        (solved, render, self.trail_xz.clone(), spin_q)
    }
    pub fn active_contact_within<'a>(&self, clip: &'a AnimClipData, radius_frames: f32) -> Option<&'a AnimContactEvent> {
        clip.genuine_contacts()
            .filter_map(|c| { let d = (c.frame as f32 - self.frame).abs(); (d <= radius_frames).then_some((d, c)) })
            .min_by(|a, b| a.0.total_cmp(&b.0)).map(|(_, c)| c)
    }
    pub fn contact_ripple_age(&self, clip: &AnimClipData) -> Option<f32> {
        clip.genuine_contacts().filter_map(|c| { let age = self.frame - c.frame as f32; (0.0..=18.0).contains(&age).then_some(age) }).min_by(f32::total_cmp)
    }
}

/// Cohesive Move Library Solo Theater HUD visibility and auto-hide state.
pub struct AnimTheaterState {
    pub mode: bool, pub studio_fullscreen: bool, pub pinned: bool, pub last_activity: Instant, pub picker_open: bool,
}

impl Default for AnimTheaterState {
    fn default() -> Self {
        Self { mode: false, studio_fullscreen: false, pinned: false, last_activity: Instant::now(), picker_open: false }
    }
}

impl AnimTheaterState {
    pub fn set_mode(&mut self, on: bool, now: Instant) {
        self.mode = on;
        self.last_activity = now;
        if on { self.studio_fullscreen = false; } else { self.picker_open = false; }
    }
    pub fn touch(&mut self, now: Instant) { self.last_activity = now; }
    pub fn controls_active(&self, now: Instant, playing: bool) -> bool {
        self.pinned
            || !playing
            || self.picker_open
            || now.saturating_duration_since(self.last_activity) < std::time::Duration::from_millis(2400)
    }
}

/// Floating Studio island collapse, loop, and paginated filmstrip UI state.
pub struct AnimStudioState {
    pub finder_collapsed: bool, pub dossier_collapsed: bool, pub islands_hidden: bool,
    pub loop_enabled: bool, pub filmstrip_page: usize, pub theater: AnimTheaterState,
    pub warn_vanilla_hidden: Option<usize>, pub only_unlockable_7: bool,
}

impl Default for AnimStudioState {
    fn default() -> Self {
        Self {
            finder_collapsed: false, dossier_collapsed: false, islands_hidden: false,
            loop_enabled: true, filmstrip_page: 0, theater: AnimTheaterState::default(),
            warn_vanilla_hidden: None, only_unlockable_7: false,
        }
    }
}

impl AnimStudioState {
    pub fn toggle_collapse_both(&mut self) {
        let collapse = !(self.finder_collapsed && self.dossier_collapsed);
        self.islands_hidden = false;
        (self.finder_collapsed, self.dossier_collapsed) = (collapse, collapse);
    }
}

fn unlockable(meta: &AnimClipMeta) -> bool {
    meta.bank == AnimBankId::Pack && hidden_patch_spec(meta.id as u32).is_some()
}

/// Complete state of the Official Animation Library workspace (`Ctrl+5`).
pub struct AnimDesk {
    pub load_state: CatalogLoadState, load_gen: u64,
    catalog: Option<Arc<AnimCatalog>>, male_solver: Option<Arc<SianimPoseSolver>>,
    female_solver: Option<Arc<SianimPoseSolver>>,
    pub deploy: SianimDeployState, pub play: AnimPlaybackState,
    pub search_query: String, applied_query: String, search_gen: u64,
    pub category: Option<AnimCategoryId>, pub gender: Option<AnimGender>, pub hidden_only: bool,
    /// All clips at index 0, followed by `AnimCategoryId::ALL` at `1 + category as usize`.
    pub category_counts: [usize; 11], pub unlockable_7_count: usize,
    pub filtered_keys: Vec<String>, pub selected_key: Option<String>, pending_jump_key: Option<String>,
    lru_cache: Vec<(String, Arc<AnimClipData>)>, pub list_scroll: UniformListScrollHandle,
    pub studio: AnimStudioState,
}

impl Default for AnimDesk {
    fn default() -> Self {
        Self {
            load_state: CatalogLoadState::Idle, load_gen: 0, catalog: None, male_solver: None, female_solver: None,
            deploy: SianimDeployState::default(), play: AnimPlaybackState::default(),
            search_query: String::new(), applied_query: String::new(), search_gen: 0,
            category: Some(AnimCategoryId::Featured), gender: None, hidden_only: false,
            category_counts: [0; 11], unlockable_7_count: 0,
            filtered_keys: Vec::new(), selected_key: None, pending_jump_key: None,
            lru_cache: Vec::with_capacity(CLIP_LRU_CAPACITY), list_scroll: UniformListScrollHandle::new(),
            studio: AnimStudioState::default(),
        }
    }
}

impl AnimDesk {
    pub fn begin_catalog_load(&mut self) -> u64 {
        self.load_gen = self.load_gen.wrapping_add(1);
        self.load_state = CatalogLoadState::Scanning { gen_id: self.load_gen };
        self.load_gen
    }

    pub fn finish_catalog_load(&mut self, gen_id: u64, catalog: AnimCatalog) -> bool {
        if gen_id != self.load_gen { return false; }
        self.lru_cache.clear();
        self.play.clear_trail();
        self.studio.warn_vanilla_hidden = None;
        (self.category_counts, self.unlockable_7_count) = ([0; 11], 0);
        let missing_skeletons = catalog.skeleton(AnimGender::Male).is_none() && catalog.skeleton(AnimGender::Female).is_none();
        if catalog.status() != CatalogLoadStatus::Loaded || missing_skeletons {
            (self.catalog, self.male_solver, self.female_solver, self.selected_key) = (None, None, None, None);
            self.filtered_keys.clear();
            self.studio.filmstrip_page = 0;
            let status = if catalog.status() == CatalogLoadStatus::Loaded { CatalogLoadStatus::MissingPackCat } else { catalog.status() };
            self.load_state = CatalogLoadState::Missing { status };
            return true;
        }
        self.male_solver = catalog.skeleton(AnimGender::Male).cloned().map(|s| Arc::new(SianimPoseSolver::new(s)));
        self.female_solver = catalog.skeleton(AnimGender::Female).cloned().map(|s| Arc::new(SianimPoseSolver::new(s)));
        self.category_counts[0] = catalog.clips().len();
        for summary in catalog.categories() { self.category_counts[summary.id as usize + 1] = summary.count; }
        self.unlockable_7_count = catalog.clips().iter().filter(|m| unlockable(m)).count();
        self.selected_key = self.selected_key.take().filter(|key| catalog.clip_meta(key).is_some());
        self.catalog = Some(Arc::new(catalog));
        self.load_state = CatalogLoadState::Loaded;
        self.rebuild_filter();
        if let Some(pending) = self.pending_jump_key.take() { let _ = self.jump_to_clip_key(&pending); }
        true
    }

    pub fn is_loaded(&self) -> bool { self.load_state == CatalogLoadState::Loaded && self.catalog.is_some() }
    pub fn is_scanning(&self) -> bool { matches!(self.load_state, CatalogLoadState::Scanning { .. }) }
    pub fn total_clip_count(&self) -> usize { self.category_counts[0] }
    pub fn is_disk_patched(&self) -> bool { self.deploy.is_patched() }
    pub fn disk_status(&self) -> &SianimDiskStatus { &self.deploy.disk_status }
    pub fn deploy_opt_in(&self) -> bool { self.deploy.opt_in && self.deploy.can_opt_in() }
    pub fn catalog(&self) -> Option<&AnimCatalog> { self.catalog.as_deref() }
    pub fn catalog_arc(&self) -> Option<Arc<AnimCatalog>> { self.catalog.clone() }
    pub fn solver_for(&self, gender: AnimGender) -> Option<Arc<SianimPoseSolver>> {
        if gender.is_female() { self.female_solver.clone().or_else(|| self.male_solver.clone()) }
        else { self.male_solver.clone().or_else(|| self.female_solver.clone()) }
    }
    pub fn bump_search_gen(&mut self, query: &str) -> u64 {
        self.search_query = query.to_owned();
        self.studio.filmstrip_page = 0;
        self.search_gen = self.search_gen.wrapping_add(1);
        self.search_gen
    }
    pub fn apply_search_if_current(&mut self, gen_id: u64) -> bool {
        if gen_id != self.search_gen { return false; }
        self.applied_query = self.search_query.clone();
        self.rebuild_filter();
        true
    }
    pub fn set_category(&mut self, cat: Option<AnimCategoryId>) { self.category = cat; self.rebuild_filter(); }
    pub fn set_gender(&mut self, gender: Option<AnimGender>) { self.gender = gender; self.rebuild_filter(); }
    pub fn toggle_unlockable_7(&mut self) {
        self.studio.only_unlockable_7 = !self.studio.only_unlockable_7;
        self.hidden_only = false;
        if self.studio.only_unlockable_7 { self.category = None; }
        self.rebuild_filter();
    }
    pub fn toggle_hidden_only(&mut self) {
        self.studio.only_unlockable_7 = false;
        self.hidden_only = !self.hidden_only;
        if self.hidden_only && self.category == Some(AnimCategoryId::Featured) { self.category = None; }
        self.rebuild_filter();
    }
    pub fn clear_filters(&mut self) {
        self.bump_search_gen("");
        self.applied_query.clear();
        (self.category, self.gender, self.hidden_only) = (None, None, false);
        self.studio.only_unlockable_7 = false;
        self.rebuild_filter();
    }

    pub fn rebuild_filter(&mut self) {
        let vault = self.studio.only_unlockable_7;
        let count = self.category_counts[self.category.map_or(0, |cat| cat as usize + 1)];
        let filter = AnimSearchFilter {
            query: self.applied_query.clone(), category: self.category, gender: self.gender,
            hidden_only: self.hidden_only, bank: vault.then_some(AnimBankId::Pack),
        };
        self.filtered_keys = self.catalog.iter().filter(|_| count > 0 && (!vault || self.unlockable_7_count > 0))
            .flat_map(|cat| cat.search_and_filter(&filter)).filter(|m| !vault || unlockable(m)).map(|m| m.key.clone()).collect();
        if self.selected_key.is_none() && let Some(first) = self.filtered_keys.first().cloned() {
            self.select_clip_key(&first, true);
        }
        self.studio.filmstrip_page = self.studio.filmstrip_page.min(self.filmstrip_total_pages() - 1);
    }

    pub fn selected_meta(&self) -> Option<&AnimClipMeta> { self.catalog.as_deref()?.clip_meta(self.selected_key.as_deref()?) }
    pub fn selected_index(&self) -> Option<usize> { let k = self.selected_key.as_deref()?; self.filtered_keys.iter().position(|x| x == k) }
    pub fn peek_selected_clip(&self) -> Option<&AnimClipData> {
        let k = self.selected_key.as_deref()?;
        self.lru_cache.iter().rev().find(|(ck, _)| ck == k).map(|(_, clip)| clip.as_ref())
    }

    pub fn decode_cached(&mut self, key: &str) -> Option<Arc<AnimClipData>> {
        if let Some(pos) = self.lru_cache.iter().position(|(k, _)| k == key) {
            let entry = self.lru_cache.remove(pos);
            let arc = entry.1.clone();
            self.lru_cache.push(entry);
            return Some(arc);
        }
        let arc = Arc::new(self.catalog.as_deref()?.decode_clip_by_key(key).ok()?);
        if self.lru_cache.len() >= CLIP_LRU_CAPACITY { self.lru_cache.remove(0); }
        self.lru_cache.push((key.to_owned(), arc.clone()));
        Some(arc)
    }
    pub fn select_clip_key(&mut self, key: &str, auto_play: bool) -> bool {
        if self.catalog.as_deref().and_then(|c| c.clip_meta(key)).is_none() { return false; }
        self.studio.warn_vanilla_hidden = None;
        self.selected_key = Some(key.to_owned());
        self.play.reset_for_clip(auto_play);
        let _ = self.decode_cached(key);
        if let Some(idx) = self.selected_index() {
            self.list_scroll.scroll_to_item(idx, ScrollStrategy::Center);
            self.studio.filmstrip_page = idx / FILMSTRIP_PAGE_SIZE;
        }
        true
    }
    pub fn filmstrip_total_pages(&self) -> usize {
        self.filtered_keys.len().div_ceil(FILMSTRIP_PAGE_SIZE).max(1)
    }
    pub fn filmstrip_page_slice(&self) -> &[String] {
        let page = self.studio.filmstrip_page.min(self.filmstrip_total_pages() - 1);
        let start = page * FILMSTRIP_PAGE_SIZE;
        let end = (start + FILMSTRIP_PAGE_SIZE).min(self.filtered_keys.len());
        &self.filtered_keys[start..end]
    }
    pub fn can_prev_page(&self) -> bool { self.studio.filmstrip_page > 0 && self.filmstrip_total_pages() > 1 }
    pub fn can_next_page(&self) -> bool { self.studio.filmstrip_page < self.filmstrip_total_pages() - 1 }
    pub fn step_filmstrip_page(&mut self, delta: isize) {
        let last = self.filmstrip_total_pages() - 1;
        self.studio.filmstrip_page = self.studio.filmstrip_page.min(last).saturating_add_signed(delta).min(last);
    }
    pub fn step_clip(&mut self, delta: isize) -> bool {
        let len = self.filtered_keys.len();
        if len == 0 { return false; }
        let start = self.selected_index().unwrap_or(if delta > 0 { len - 1 } else { 0 });
        let next = (start as isize + delta).rem_euclid(len as isize) as usize;
        let key = self.filtered_keys[next].clone();
        self.select_clip_key(&key, true)
    }
    pub fn jump_to_clip_by_id(&mut self, clip_id: usize) -> bool { self.jump_to_clip_key(&format!("pack:{clip_id}")) }
    pub fn jump_to_clip_key(&mut self, key: &str) -> bool {
        let Some(cat) = self.catalog.as_deref() else { self.pending_jump_key = Some(key.to_owned()); return false; };
        if cat.clip_meta(key).is_none() { return false; }
        if !self.filtered_keys.iter().any(|k| k == key) { self.clear_filters(); }
        self.select_clip_key(key, true)
    }
    pub fn evaluate_current_frame(&mut self) -> Option<(Arc<AnimClipData>, SolvedFrameResult, RenderSkeletonFrame, Vec<[f32; 2]>, [f32; 4])> {
        let key = self.selected_key.clone()?;
        let clip = self.decode_cached(&key)?;
        let solver = self.solver_for(clip.rig_gender)?;
        let (solved, render, trail, spin_q) = self.play.evaluate_clip(&clip, &solver);
        Some((clip, solved, render, trail, spin_q))
    }
}

fn sample_root_trail_xz(clip: &AnimClipData, mirror: bool, root_motion: bool) -> Vec<[f32; 2]> {
    if !root_motion { return Vec::new(); }
    let Some(track8) = clip.tracks.get(&8) else { return Vec::new(); };
    let (r0, total) = (eval_spline_vec2(Some(track8), 0.0, [0.0, 0.0]), clip.total_frames.max(1));
    let step = (total / 90).max(2);
    let mut pts = Vec::with_capacity((total / step) as usize + 2);
    let mut f = 0u32;
    loop {
        let rc = eval_spline_vec2(Some(track8), f64::from(f), [0.0, 0.0]);
        let dx = if mirror { -(rc[0] - r0[0]) } else { rc[0] - r0[0] };
        let g = si_pos_to_gltf([dx, rc[1] - r0[1], 0.0]);
        pts.push([g[0] as f32, g[2] as f32]);
        if f >= total { break; }
        f = (f + step).min(total);
    }
    pts
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::Path;
    use std::time::Duration;

    #[test]
    fn deploy_state_arms_and_guards_locked_status() {
        let mut st = SianimDeployState::default();
        assert!(!st.can_opt_in() && !st.can_revert());
        st.disk_status = SianimDiskStatus::CodeSignedReadOnly;
        assert!(st.is_read_only());
        assert!(!st.can_opt_in() && !st.can_revert());
        st.disk_status = SianimDiskStatus::Vanilla2720;
        assert!(st.can_opt_in() && !st.can_revert());
        st.backup_corrupted = true;
        assert!(!st.can_opt_in());
        st.backup_corrupted = false;
        st.disk_status = SianimDiskStatus::UnsupportedVersionLocked { observed_sha256: "abc".into() };
        assert!(!st.can_opt_in() && !st.can_revert());
        st.disk_status = SianimDiskStatus::PatchedByTuner { backup_valid: true, patched_clips: vec![5098] };
        assert!(st.can_opt_in() && st.can_revert() && st.disk_pack_has_patched_clips());
        st.revert_busy = true;
        assert!(!st.can_opt_in() && !st.can_revert());
        st.revert_busy = false;
        st.disk_modified_schemas = [false, true, false];
        assert!(!st.disk_schema_modified(SchemaTier::Basic) && st.disk_schema_modified(SchemaTier::Flair) && !st.disk_schema_modified(SchemaTier::Rare));
        let t0 = Instant::now();
        st.revert_armed_at = Some(t0);
        assert_eq!((st.revert_secs_left(t0), st.revert_secs_left(t0 + Duration::from_secs(4))), (Some(4), None));
    }

    #[test]
    fn missing_dir_defers_jump_and_rejects_stale_load() {
        let mut desk = AnimDesk::default();
        assert!(!desk.jump_to_clip_by_id(5098));
        let (g1, g2) = (desk.begin_catalog_load(), desk.begin_catalog_load());
        assert!(!desk.finish_catalog_load(g1, AnimCatalog::load_from_sianim_dir(Path::new("/no/sianim"))));
        assert!(desk.finish_catalog_load(g2, AnimCatalog::load_from_sianim_dir(Path::new("/no/sianim"))));
        assert_eq!(desk.load_state, CatalogLoadState::Missing { status: CatalogLoadStatus::MissingDir });
    }
    #[test]
    fn optional_env_sianim_lru_and_stepping_work() {
        let Some(raw) = std::env::var_os("FM27_SIANIM_DIR").or_else(|| std::env::var_os("FM27_TEST_SIANIM_DIR")) else { return; };
        let dir = Path::new(&raw);
        if !dir.is_dir() { return; }
        let mut desk = AnimDesk::default();
        let g = desk.begin_catalog_load();
        assert!(desk.finish_catalog_load(g, AnimCatalog::load_from_sianim_dir(dir)));
        assert!(desk.jump_to_clip_by_id(5098));
        desk.studio.warn_vanilla_hidden = Some(desk.selected_meta().unwrap().id);
        assert!(desk.step_clip(1));
        assert_eq!(desk.studio.warn_vanilla_hidden, None);
        assert!(desk.step_clip(-1) && desk.selected_key.as_deref() == Some("pack:5098"));
        for key in desk.filtered_keys.iter().take(30).cloned().collect::<Vec<_>>() { let _ = desk.decode_cached(&key); }
        assert!(desk.lru_cache.len() <= CLIP_LRU_CAPACITY);
        let catalog = desk.catalog_arc().unwrap();
        assert_eq!(desk.category_counts[0], catalog.clips().len());
        for category in AnimCategoryId::ALL {
            let filter = AnimSearchFilter { category: Some(category), ..Default::default() };
            assert_eq!(desk.category_counts[category as usize + 1], catalog.search_and_filter(&filter).len());
        }
        desk.play.jump_to_frame_and_pause(8.0, 60);
        desk.set_category(Some(AnimCategoryId::Locomotion));
        assert!(!desk.filtered_keys.is_empty() && desk.selected_index().is_none());
        assert_eq!(desk.selected_key.as_deref(), Some("pack:5098"));
        assert_eq!(desk.play.frame, 8.0);
        assert_eq!(desk.unlockable_7_count, 7);
        desk.toggle_unlockable_7();
        assert_eq!(desk.filtered_keys.len(), 7);
        assert!(desk.filtered_keys.iter().all(|k| catalog.clip_meta(k).is_some_and(unlockable)));
        desk.set_gender(Some(AnimGender::Female));
        assert!(desk.filtered_keys.is_empty());
        assert_eq!(desk.selected_key.as_deref(), Some("pack:5098"));
        desk.clear_filters();
        assert_eq!(desk.filtered_keys.len(), desk.total_clip_count());
    }

    #[test]
    fn frame_steps_round_and_clamp_and_scrubbing_clears_on_play_or_reset() {
        let mut play = AnimPlaybackState { frame: 3.7, scrubbing: true, ..Default::default() };
        play.step_frame(-1.0, 6);
        assert_eq!(play.frame, 3.0);
        play.step_frame(9.0, 6);
        assert_eq!(play.frame, 5.0);
        play.toggle_play(Some(6));
        assert!(!play.scrubbing && play.playing);
        play.step_frame(-1.0, 6);
        assert_eq!(play.frame, 0.0);
        play.scrubbing = true;
        play.anim_clock_sec = 1.5;
        play.reset_for_clip(false);
        assert_eq!(play.anim_clock_sec, 0.0);
        assert!(!play.scrubbing && !play.playing);
    }

    #[test]
    fn new_search_returns_to_first_page_before_debounce() {
        let mut desk = AnimDesk::default();
        desk.studio.filmstrip_page = 3;
        desk.bump_search_gen("rabona");
        assert_eq!(desk.studio.filmstrip_page, 0);
    }

    #[test]
    fn empty_filter_results_preserve_stage_and_clear_invalidates_pending_query() {
        let mut desk = AnimDesk::default();
        desk.selected_key = Some("pack:5098".into());
        desk.play.frame = 17.0;
        desk.studio.filmstrip_page = 4;
        desk.toggle_unlockable_7();
        assert_eq!(desk.studio.filmstrip_page, 0);
        assert_eq!(desk.selected_key.as_deref(), Some("pack:5098"));
        let gen_id = desk.bump_search_gen("other");
        desk.clear_filters();
        assert!(!desk.apply_search_if_current(gen_id));
        assert!(!desk.studio.only_unlockable_7 && !desk.hidden_only && desk.search_query.is_empty());
        assert_eq!(desk.play.frame, 17.0);
        assert!(!desk.can_prev_page() && !desk.can_next_page());
    }

    #[test]
    fn studio_islands_stay_recoverable_and_theater_clears_lightweight_fullscreen() {
        let mut studio = AnimStudioState { finder_collapsed: true, islands_hidden: true, ..Default::default() };
        studio.toggle_collapse_both();
        assert!(!studio.islands_hidden && studio.finder_collapsed && studio.dossier_collapsed);
        studio.toggle_collapse_both();
        assert!(!studio.finder_collapsed && !studio.dossier_collapsed);
        studio.theater.studio_fullscreen = true;
        studio.theater.set_mode(true, Instant::now());
        assert!(studio.theater.mode && !studio.theater.studio_fullscreen);
    }

    #[test]
    fn non_loop_toggle_play_rewinds_final_frame_and_filmstrip_step_clamps() {
        let mut play = AnimPlaybackState { frame: 59.0, anim_clock_sec: 1.0, playing: false, ..Default::default() };
        play.toggle_play(Some(60));
        assert_eq!(play.anim_clock_sec, 0.0);
        assert!(play.playing && play.frame < 1e-3);

        let mut desk = AnimDesk::default();
        desk.filtered_keys = (0..10).map(|i| format!("pack:{i}")).collect();
        desk.step_filmstrip_page(-1);
        assert_eq!(desk.studio.filmstrip_page, 0);
        assert!(!desk.can_prev_page() && desk.can_next_page());
        desk.step_filmstrip_page(1);
        desk.step_filmstrip_page(1);
        assert_eq!(desk.studio.filmstrip_page, 1);
        assert!(desk.can_prev_page() && !desk.can_next_page());
        assert_eq!(desk.filmstrip_page_slice().len(), 3);
        desk.step_filmstrip_page(isize::MIN);
        assert_eq!(desk.studio.filmstrip_page, 0);
    }
}
