//! Persistent GPUI host for the offscreen `fm27-stage3d` renderer, async loader, and procedural linear-RGB kits.

use crate::stage25d::camera::StageCamera;
use fm27_stage3d::{KitStyle3d, Stage3dEngine, StageCamera3d, StageRenderRequest};
use gpui::{RenderImage, Window};
use std::collections::HashMap;
use std::fmt;
use std::path::{Path, PathBuf};
use std::sync::Arc;

const MIN_STAGE3D_DIM: u32 = 64;
const MAX_STAGE3D_DIM: u32 = 1280;

/// Linear RGB hair tones (`0x2B1D14`, `0x4A3020`, `0x7A4E2D`, `0xA88452`) cycled by actor slot.
const HAIR_LINEAR: [[f32; 3]; 4] = [
    [0.0242, 0.0123, 0.0070],
    [0.0685, 0.0296, 0.0144],
    [0.1946, 0.0762, 0.0262],
    [0.3916, 0.2307, 0.0844],
];
/// Linear RGB football boot tone (`0x1B211E`).
const BOOT_LINEAR: [f32; 3] = [0.0110, 0.0152, 0.0130];
/// Linear RGB `NERF` accent (`0x2563A6`) for Vanilla pod ring and attacker role ring.
const RING_NERF_LINEAR: [f32; 3] = [0.0185, 0.1248, 0.3813];
/// Linear RGB `PRIMARY` accent (`0x176B46`) for Tuned pod ring and attacker/solo role rings.
const RING_PRIMARY_LINEAR: [f32; 3] = [0.0086, 0.1470, 0.0612];
/// Linear RGB `GOLD` trim (`0xE3A82B`) for Tuned collar and cuffs.
const TRIM_GOLD_LINEAR: [f32; 3] = [0.7682, 0.3916, 0.0242];

/// Background extraction and GPU initialization lifecycle for `Stage3dEngine`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Stage3dLoadState {
    #[default]
    Idle,
    Loading { gen_id: u64 },
    Ready,
    Unavailable,
}

/// Persistent offscreen 3D engine and GPUI sprite-atlas image lifetime tracker stored on `Workspaces`.
#[derive(Default)]
pub struct Stage3dHost {
    load_state: Stage3dLoadState,
    load_gen: u64,
    loaded_dir: Option<PathBuf>,
    engine: Option<Stage3dEngine>,
    last_images: HashMap<String, Arc<RenderImage>>,
}

impl fmt::Debug for Stage3dHost {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Stage3dHost")
            .field("load_state", &self.load_state)
            .field("load_gen", &self.load_gen)
            .field("loaded_dir", &self.loaded_dir)
            .field("has_engine", &self.engine.is_some())
            .field("cached_slots", &self.last_images.len())
            .finish()
    }
}

impl Stage3dHost {
    /// Current background loading state.
    pub fn load_state(&self) -> Stage3dLoadState {
        self.load_state
    }

    /// Directory associated with the latest load attempt, if any.
    pub fn loaded_dir(&self) -> Option<&Path> {
        self.loaded_dir.as_deref()
    }

    /// Returns `true` when the `wgpu` 3D engine is uploaded and ready to render frames.
    pub fn is_ready(&self) -> bool {
        self.load_state == Stage3dLoadState::Ready && self.engine.is_some()
    }

    /// Starts a tracked background load for `dir`; skips in-flight loads for `dir`, and skips `Ready` unless `force`.
    pub fn begin_load(&mut self, dir: PathBuf, force: bool) -> Option<u64> {
        if self.loaded_dir.as_ref() == Some(&dir) {
            let skip = match self.load_state {
                Stage3dLoadState::Loading { .. } => true,
                Stage3dLoadState::Ready => !force,
                Stage3dLoadState::Idle | Stage3dLoadState::Unavailable => false,
            };
            if skip {
                return None;
            }
        }
        self.load_gen = self.load_gen.wrapping_add(1);
        let gen_id = self.load_gen;
        self.loaded_dir = Some(dir);
        self.load_state = Stage3dLoadState::Loading { gen_id };
        self.engine = None;
        Some(gen_id)
    }

    /// Marks 3D unavailable when no FM27 installation directory is configured, invalidating in-flight loads.
    pub fn reset_unavailable(&mut self) {
        self.load_gen = self.load_gen.wrapping_add(1);
        self.loaded_dir = None;
        self.engine = None;
        self.load_state = Stage3dLoadState::Unavailable;
    }

    /// Commits a background load result if `gen_id` is still current; stale completions are discarded.
    pub fn finish_load(&mut self, gen_id: u64, engine: Option<Stage3dEngine>) -> bool {
        if gen_id != self.load_gen {
            return false;
        }
        self.load_state = if engine.is_some() {
            Stage3dLoadState::Ready
        } else {
            Stage3dLoadState::Unavailable
        };
        self.engine = engine;
        true
    }

    /// Renders `req` via `wgpu`, wraps the sRGB BGRA8 buffer in a `RenderImage`, and evicts the prior slot texture.
    pub fn render_slot_image(
        &mut self,
        slot_id: &str,
        req: &StageRenderRequest,
        window: &mut Window,
    ) -> Option<Arc<RenderImage>> {
        let frame = self.engine.as_mut()?.render_frame(req).ok()?;
        let buf = image::RgbaImage::from_raw(frame.width, frame.height, frame.bgra)?;
        let img = Arc::new(RenderImage::new(smallvec::smallvec![image::Frame::new(buf)]));
        if let Some(prev) = self.last_images.insert(slot_id.to_owned(), img.clone()) {
            let _ = window.drop_image(prev);
        }
        Some(img)
    }

    /// Drops one named slot image from GPUI's texture atlas immediately.
    pub fn drop_slot_image(&mut self, slot_id: &str, window: &mut Window) {
        if let Some(prev) = self.last_images.remove(slot_id) {
            let _ = window.drop_image(prev);
        }
    }

    /// Drops all cached slot images whose keys are not in `keep`.
    pub fn retain_only_slots(&mut self, keep: &[&str], window: &mut Window) {
        for key in stale_slot_keys(self.last_images.keys().map(String::as_str), keep) {
            self.drop_slot_image(&key, window);
        }
    }
}

fn stale_slot_keys<'a>(keys: impl Iterator<Item = &'a str>, keep: &[&str]) -> Vec<String> {
    keys.filter(|k| !keep.contains(k)).map(str::to_owned).collect()
}

/// Computes aspect-preserving offscreen physical pixel dimensions clamped to `[64, 1280]` on the long edge.
pub fn clamp_stage3d_dimensions(width_px: f32, height_px: f32) -> (u32, u32) {
    let mut w = width_px.max(MIN_STAGE3D_DIM as f32);
    let mut h = height_px.max(MIN_STAGE3D_DIM as f32);
    let max_dim = w.max(h);
    if max_dim > MAX_STAGE3D_DIM as f32 {
        let scale = MAX_STAGE3D_DIM as f32 / max_dim;
        w *= scale;
        h *= scale;
    }
    (
        (w.round() as u32).clamp(MIN_STAGE3D_DIM, MAX_STAGE3D_DIM),
        (h.round() as u32).clamp(MIN_STAGE3D_DIM, MAX_STAGE3D_DIM),
    )
}

/// Converts a `stage25d::StageCamera` directly into a pixel-identical `StageCamera3d`.
pub const fn camera_to_3d(cam: &StageCamera) -> StageCamera3d {
    StageCamera3d {
        yaw_deg: cam.yaw_deg,
        pitch_deg: cam.pitch_deg,
        distance: cam.distance,
        fov_deg: cam.fov_deg,
        target: cam.target,
    }
}

/// Returns linear RGB pod-ring accent (`PRIMARY` for Tuned, `NERF` for Vanilla).
pub const fn pod_accent_linear_rgb(is_tuned: bool) -> [f32; 3] {
    if is_tuned { RING_PRIMARY_LINEAR } else { RING_NERF_LINEAR }
}

/// Linear-RGB Vanilla attacker kit (`0x7DB4E3` jersey, `0x1E3A66` shorts/collar, `NERF` ring).
pub const fn kit3d_vanilla() -> KitStyle3d {
    let jersey = [0.2051, 0.4564, 0.7682];
    let shorts = [0.0130, 0.0423, 0.1329];
    KitStyle3d {
        jersey_rgb: jersey,
        shorts_rgb: shorts,
        socks_rgb: jersey,
        trim_rgb: shorts,
        skin_idx: 0,
        hair_rgb: HAIR_LINEAR[0],
        boot_rgb: BOOT_LINEAR,
        ring_rgb: RING_NERF_LINEAR,
        breathing_aura: false,
    }
}

/// Linear-RGB Tuned attacker kit (`0x0F7A5C` jersey, `0xF5F3EA` shorts, `0xE3A82B` collar/cuffs, breathing aura).
pub const fn kit3d_tuned() -> KitStyle3d {
    let jersey = [0.0048, 0.1946, 0.1070];
    KitStyle3d {
        jersey_rgb: jersey,
        shorts_rgb: [0.9131, 0.8963, 0.8228],
        socks_rgb: jersey,
        trim_rgb: TRIM_GOLD_LINEAR,
        skin_idx: 0,
        hair_rgb: HAIR_LINEAR[0],
        boot_rgb: BOOT_LINEAR,
        ring_rgb: RING_PRIMARY_LINEAR,
        breathing_aura: true,
    }
}

/// Linear-RGB Defender kit (`0xB91C1C` jersey/ring, `0x334155` shorts/socks/collar) with diverse skin & hair.
pub const fn kit3d_defender(idx: usize) -> KitStyle3d {
    let jersey = [0.4851, 0.0116, 0.0116];
    let shorts = [0.0331, 0.0529, 0.0908];
    KitStyle3d {
        jersey_rgb: jersey,
        shorts_rgb: shorts,
        socks_rgb: shorts,
        trim_rgb: shorts,
        skin_idx: idx + 1,
        hair_rgb: HAIR_LINEAR[(idx + 1) % HAIR_LINEAR.len()],
        boot_rgb: BOOT_LINEAR,
        ring_rgb: jersey,
        breathing_aura: false,
    }
}

/// Linear-RGB Move Library solo kit (`0x0F7A5C` jersey, `0xF7F8F5` shorts/collar/cuffs, `PRIMARY` ring).
pub const fn kit3d_solo() -> KitStyle3d {
    let jersey = [0.0048, 0.1946, 0.1070];
    let white = [0.9301, 0.9387, 0.9131];
    KitStyle3d {
        jersey_rgb: jersey,
        shorts_rgb: white,
        socks_rgb: jersey,
        trim_rgb: white,
        skin_idx: 0,
        hair_rgb: HAIR_LINEAR[0],
        boot_rgb: BOOT_LINEAR,
        ring_rgb: RING_PRIMARY_LINEAR,
        breathing_aura: false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::stage25d::camera::CameraPreset;

    #[test]
    fn host_load_lifecycle_skips_same_dir_and_rejects_stale_generations() {
        let mut host = Stage3dHost::default();
        assert_eq!(host.load_state(), Stage3dLoadState::Idle);
        assert!(!host.is_ready());
        let g1 = host.begin_load(PathBuf::from("dir_a"), false).expect("first load");
        assert_eq!(host.load_state(), Stage3dLoadState::Loading { gen_id: g1 });
        assert_eq!(host.begin_load(PathBuf::from("dir_a"), false), None);
        assert_eq!(host.begin_load(PathBuf::from("dir_a"), true), None);
        let g2 = host.begin_load(PathBuf::from("dir_b"), false).expect("dir change starts new gen");
        assert_ne!(g1, g2);
        assert!(!host.finish_load(g1, None));
        assert_eq!(host.load_state(), Stage3dLoadState::Loading { gen_id: g2 });
        assert!(host.finish_load(g2, None));
        assert_eq!(host.load_state(), Stage3dLoadState::Unavailable);
        let g3 = host.begin_load(PathBuf::from("dir_b"), false).expect("retry after unavailable");
        assert!(g3 > g2);
        host.load_state = Stage3dLoadState::Ready;
        assert_eq!(host.begin_load(PathBuf::from("dir_b"), false), None);
        let g4 = host.begin_load(PathBuf::from("dir_b"), true).expect("force reload from Ready");
        assert!(g4 > g3);
        host.reset_unavailable();
        assert!(!host.finish_load(g4, None));
        assert_eq!(host.loaded_dir(), None);

        let all = ["sbx-pod-vanilla", "sbx-pod-tuned", "anim-solo-stage"];
        assert_eq!(stale_slot_keys(all.into_iter(), &["anim-solo-stage"]), vec!["sbx-pod-vanilla", "sbx-pod-tuned"]);
        assert_eq!(stale_slot_keys(all.into_iter(), &["sbx-pod-vanilla", "sbx-pod-tuned"]), vec!["anim-solo-stage"]);
        assert_eq!(stale_slot_keys(all.into_iter(), &[]), vec!["sbx-pod-vanilla", "sbx-pod-tuned", "anim-solo-stage"]);
    }

    #[test]
    fn linear_rgb_kits_camera_and_dimension_clamping_match_expected() {
        assert_eq!(clamp_stage3d_dimensions(10.0, 20.0), (64, 64));
        assert_eq!(clamp_stage3d_dimensions(800.0, 500.0), (800, 500));
        assert_eq!(clamp_stage3d_dimensions(2560.0, 1440.0), (1280, 720));
        assert_eq!(clamp_stage3d_dimensions(1000.0, 2000.0), (640, 1280));

        let cam = StageCamera::from_preset(CameraPreset::Closeup);
        let cam3 = camera_to_3d(&cam);
        assert_eq!((cam3.yaw_deg, cam3.pitch_deg, cam3.distance, cam3.fov_deg), (cam.yaw_deg, cam.pitch_deg, cam.distance, cam.fov_deg));
        assert_eq!(pod_accent_linear_rgb(false), RING_NERF_LINEAR);
        assert_eq!(pod_accent_linear_rgb(true), RING_PRIMARY_LINEAR);

        let (van, tun, solo) = (kit3d_vanilla(), kit3d_tuned(), kit3d_solo());
        assert_eq!(van.socks_rgb, van.jersey_rgb);
        assert_eq!(van.trim_rgb, van.shorts_rgb);
        assert!(!van.breathing_aura && tun.breathing_aura && !solo.breathing_aura);
        assert_eq!(tun.trim_rgb, TRIM_GOLD_LINEAR);
        assert_eq!(solo.trim_rgb, solo.shorts_rgb);
        let (d0, d1, d2) = (kit3d_defender(0), kit3d_defender(1), kit3d_defender(2));
        assert_eq!(d0.socks_rgb, d0.shorts_rgb);
        assert_eq!(d0.ring_rgb, d0.jersey_rgb);
        assert_ne!(d0.skin_idx, d1.skin_idx);
        assert_ne!(d1.skin_idx, d2.skin_idx);
        assert_ne!(d0.hair_rgb, d1.hair_rgb);
    }
}
