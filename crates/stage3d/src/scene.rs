//! Public 3D stage scene description DTOs shared between `fm27-stage3d` and the GPUI host.

use fm27_sandbox::pose::SolvedBonePose;
use fm27_sandbox::sianim::AnimGender;
use fm27_sandbox::sim::DangerZone;
use std::collections::BTreeMap;

/// Orbit camera matching `stage25d::StageCamera` conventions (`+Z` forward, `-X` right, `+Y` up).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct StageCamera3d {
    pub yaw_deg: f32,
    pub pitch_deg: f32,
    pub distance: f32,
    pub fov_deg: f32,
    pub target: [f32; 3],
}

impl Default for StageCamera3d {
    fn default() -> Self {
        Self {
            yaw_deg: 18.0,
            pitch_deg: 30.0,
            distance: 15.0,
            fov_deg: 38.0,
            target: [0.0, 0.85, 0.0],
        }
    }
}

/// Visual kit and appearance parameters for one 3D FM27 player rig.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct KitStyle3d {
    pub jersey_rgb: [f32; 3],
    pub shorts_rgb: [f32; 3],
    pub socks_rgb: [f32; 3],
    pub trim_rgb: [f32; 3],
    pub skin_idx: usize,
    pub hair_rgb: [f32; 3],
    pub boot_rgb: [f32; 3],
    pub ring_rgb: [f32; 3],
    pub breathing_aura: bool,
}

/// One animated 86-bone player instance placed on the 3D pitch.
#[derive(Debug, Clone)]
pub struct ActorRender3d {
    pub gender: AnimGender,
    pub world_anchor_xz: [f32; 2],
    pub yaw_rad: f32,
    pub hips_world_xz: [f32; 2],
    pub pelvis_height: f32,
    pub bone_world_local: Option<BTreeMap<String, SolvedBonePose>>,
    pub kit: KitStyle3d,
}

/// Official FM27 football state with quaternion spin, contact ripple, and aerial flight arc.
#[derive(Debug, Clone)]
pub struct BallRender3d {
    pub pos: [f32; 3],
    pub spin_quat: [f32; 4],
    pub opacity: f32,
    pub contact_flash: f32,
    pub contact_ripple_age_frames: Option<f32>,
    pub contact_world_xz: Option<[f32; 2]>,
    pub flight_arc: Vec<[f32; 3]>,
}

/// Tactical pitch-floor overlays rendered in true 3D depth on the turf.
#[derive(Debug, Clone)]
pub struct OverlayRender3d {
    pub show_pod_ring: bool,
    pub show_actor_rings: bool,
    pub pod_accent_rgb: [f32; 3],
    pub danger_zone: DangerZone,
    pub attacker_xz: Option<[f32; 2]>,
    pub exit_angle_deg: f32,
    pub narrow_veto_active: bool,
    pub defenders_xz: Vec<[f32; 2]>,
    pub root_trail_xz: Vec<[f32; 2]>,
    pub flash_gate: Option<u8>,
}

impl Default for OverlayRender3d {
    fn default() -> Self {
        Self {
            show_pod_ring: false,
            show_actor_rings: true,
            pod_accent_rgb: [0.0; 3],
            danger_zone: DangerZone::Open,
            attacker_xz: None,
            exit_angle_deg: 0.0,
            narrow_veto_active: false,
            defenders_xz: Vec::new(),
            root_trail_xz: Vec::new(),
            flash_gate: None,
        }
    }
}

/// Complete single-frame render specification for `Stage3dEngine::render_frame`.
#[derive(Debug, Clone)]
pub struct StageRenderRequest {
    pub width: u32,
    pub height: u32,
    pub camera: StageCamera3d,
    pub actors: Vec<ActorRender3d>,
    pub ball: Option<BallRender3d>,
    pub overlay: OverlayRender3d,
    pub anim_time_sec: f32,
}

/// Offscreen rendered sRGB BGRA8 image ready for zero-swizzle `gpui::RenderImage` display.
#[derive(Debug, Clone)]
pub struct RenderedFrameBgra {
    pub width: u32,
    pub height: u32,
    pub bgra: Vec<u8>,
}
