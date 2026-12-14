//! Animation Library catalog/filter/LRU desk, solo playback state, and `sianim` deploy state.

use crate::stage25d::{CameraPreset, StageCamera, StageDragState, StageInteraction};
use fm27_sandbox::patch::{SchemaTier, SianimDiskStatus};
use fm27_sandbox::pose::{
    AnimPlaybackOptions, RenderSkeletonFrame, SianimPoseSolver, SolvedFrameResult,
    eval_spline_vec2, si_pos_to_gltf,
};
use fm27_sandbox::sianim::{
    AnimCatalog, AnimCategoryId, AnimClipData, AnimClipMeta, AnimContactEvent, AnimGender,
    AnimSearchFilter, CatalogLoadStatus,
};
use gpui::{Bounds, Pixels, ScrollStrategy, UniformListScrollHandle};
use std::{cell::Cell, rc::Rc, sync::Arc, time::Instant};

pub const CLIP_LRU_CAPACITY: usize = 24;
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
    pub fn revert_secs_left(&self, now: Instant) -> Option<u8> {
        let elapsed = now.saturating_duration_since(self.revert_armed_at?).as_secs_f32();
        (elapsed < REVERT_ARM_SECS as f32).then(|| (REVERT_ARM_SECS as f32 - elapsed).ceil().clamp(1.0, REVERT_ARM_SECS as f32) as u8)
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
        (self.frame, self.playing, self.last_tick) = (0.0, auto_play, None);
    }
    pub fn clear_trail(&mut self) { self.trail_sig = None; self.trail_xz.clear(); }
    pub fn jump_to_frame_and_pause(&mut self, frame: f32, total_frames: u32) {
        (self.frame, self.playing, self.last_tick) = (frame.clamp(0.0, total_frames.saturating_sub(1) as f32), false, None);
    }
    pub fn step_frame(&mut self, delta: f32, total_frames: u32) {
        (self.frame, self.playing, self.last_tick) = ((self.frame + delta).rem_euclid(total_frames.max(1) as f32), false, None);
    }
    pub fn toggle_play(&mut self) { self.playing = !self.playing; self.last_tick = None; }
    pub fn set_speed(&mut self, speed: f32) { self.speed = speed.clamp(0.1, 2.0); }
    pub fn toggle_mirror(&mut self) { self.mirror = !self.mirror; }
    pub fn toggle_root_motion(&mut self) { self.root_motion = !self.root_motion; }

    pub fn apply_interaction(&mut self, ev: StageInteraction) {
        match ev {
            StageInteraction::OrbitDelta { dx_px, dy_px } => self.camera.apply_orbit_drag(dx_px, dy_px),
            StageInteraction::ZoomLines(lines) => self.camera.apply_zoom_delta(lines),
            StageInteraction::ResetCamera => self.camera.reset_to_preset(),
        }
    }
    pub fn advance_clock(&mut self, now: Instant, total_frames: Option<u32>) -> bool {
        let Some(total) = total_frames.filter(|_| self.playing && !self.scrubbing).map(|f| f.max(1) as f32) else {
            self.last_tick = None;
            return false;
        };
        if let Some(prev) = self.last_tick {
            let dt = now.saturating_duration_since(prev).as_secs_f32().min(0.1);
            self.anim_clock_sec += dt;
            self.frame = (self.frame + dt * 60.0 * self.speed).rem_euclid(total);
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

/// Complete state of the Official Animation Library workspace (`Ctrl+5`).
pub struct AnimDesk {
    pub load_state: CatalogLoadState, load_gen: u64,
    catalog: Option<Arc<AnimCatalog>>, male_solver: Option<Arc<SianimPoseSolver>>,
    female_solver: Option<Arc<SianimPoseSolver>>,
    pub deploy: SianimDeployState, pub play: AnimPlaybackState,
    pub search_query: String, applied_query: String, search_gen: u64,
    pub category: Option<AnimCategoryId>, pub gender: Option<AnimGender>, pub hidden_only: bool,
    pub filtered_keys: Vec<String>, pub selected_key: Option<String>, pending_jump_key: Option<String>,
    lru_cache: Vec<(String, Arc<AnimClipData>)>, pub list_scroll: UniformListScrollHandle,
}

impl Default for AnimDesk {
    fn default() -> Self {
        Self {
            load_state: CatalogLoadState::Idle, load_gen: 0, catalog: None, male_solver: None, female_solver: None,
            deploy: SianimDeployState::default(), play: AnimPlaybackState::default(),
            search_query: String::new(), applied_query: String::new(), search_gen: 0,
            category: Some(AnimCategoryId::Featured), gender: None, hidden_only: false,
            filtered_keys: Vec::new(), selected_key: None, pending_jump_key: None,
            lru_cache: Vec::with_capacity(CLIP_LRU_CAPACITY), list_scroll: UniformListScrollHandle::new(),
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
        let missing_skeletons = catalog.skeleton(AnimGender::Male).is_none() && catalog.skeleton(AnimGender::Female).is_none();
        if catalog.status() != CatalogLoadStatus::Loaded || missing_skeletons {
            (self.catalog, self.male_solver, self.female_solver, self.selected_key) = (None, None, None, None);
            self.filtered_keys.clear();
            let status = if catalog.status() == CatalogLoadStatus::Loaded { CatalogLoadStatus::MissingPackCat } else { catalog.status() };
            self.load_state = CatalogLoadState::Missing { status };
            return true;
        }
        self.male_solver = catalog.skeleton(AnimGender::Male).cloned().map(|s| Arc::new(SianimPoseSolver::new(s)));
        self.female_solver = catalog.skeleton(AnimGender::Female).cloned().map(|s| Arc::new(SianimPoseSolver::new(s)));
        self.catalog = Some(Arc::new(catalog));
        self.load_state = CatalogLoadState::Loaded;
        self.rebuild_filter();
        if let Some(pending) = self.pending_jump_key.take() { let _ = self.jump_to_clip_key(&pending); }
        true
    }

    pub fn is_loaded(&self) -> bool { self.load_state == CatalogLoadState::Loaded && self.catalog.is_some() }
    pub fn is_scanning(&self) -> bool { matches!(self.load_state, CatalogLoadState::Scanning { .. }) }
    pub fn total_clip_count(&self) -> usize { self.catalog.as_ref().map_or(0, |c| c.clips().len()) }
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
    pub fn toggle_hidden_only(&mut self) {
        self.hidden_only = !self.hidden_only;
        if self.hidden_only && self.category == Some(AnimCategoryId::Featured) {
            self.category = None;
        }
        self.rebuild_filter();
    }
    pub fn clear_filters(&mut self) {
        self.search_query.clear();
        self.applied_query.clear();
        self.search_gen = self.search_gen.wrapping_add(1);
        (self.category, self.gender, self.hidden_only) = (None, None, false);
        self.rebuild_filter();
    }

    pub fn rebuild_filter(&mut self) {
        let Some(cat) = self.catalog.as_ref() else { self.filtered_keys.clear(); return; };
        let filter = AnimSearchFilter {
            query: self.applied_query.clone(), category: self.category,
            gender: self.gender, hidden_only: self.hidden_only, bank: None,
        };
        self.filtered_keys = cat.search_and_filter(&filter).into_iter().map(|m| m.key.clone()).collect();
        if !self.selected_key.as_ref().is_some_and(|k| self.filtered_keys.iter().any(|x| x == k)) {
            if let Some(first) = self.filtered_keys.first().cloned() { let _ = self.select_clip_key(&first, true); }
            else { self.selected_key = None; }
        }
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
        self.selected_key = Some(key.to_owned());
        self.play.reset_for_clip(auto_play);
        let _ = self.decode_cached(key);
        if let Some(idx) = self.selected_index() { self.list_scroll.scroll_to_item(idx, ScrollStrategy::Center); }
        true
    }
    pub fn step_clip(&mut self, delta: isize) -> bool {
        let len = self.filtered_keys.len();
        if len == 0 { return false; }
        let next = (self.selected_index().unwrap_or(0) as isize + delta).rem_euclid(len as isize) as usize;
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
        assert!(desk.jump_to_clip_by_id(5098) && desk.step_clip(1) && desk.step_clip(-1) && desk.selected_key.as_deref() == Some("pack:5098"));
        for key in desk.filtered_keys.iter().take(30).cloned().collect::<Vec<_>>() { let _ = desk.decode_cached(&key); }
        assert!(desk.lru_cache.len() <= CLIP_LRU_CAPACITY);
    }
}
