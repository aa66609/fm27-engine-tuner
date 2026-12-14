//! Public data structures for solved 86-bone poses, 25-joint render frames, and contact summaries.

use super::math3d::{Quat, Vec3};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// Number of visual joints exported per frame for the 2.5D perspective mannequin renderer.
pub const RENDER_JOINT_COUNT: usize = 25;

/// Canonical 25 visual joints matching the Phase 0 visual specification.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[repr(usize)]
pub enum RenderJoint {
    Root = 0,
    Pelvis = 1,
    Spine = 2,
    Spine2 = 3,
    Spine3 = 4,
    Neck = 5,
    Head = 6,
    LeftShoulder = 7,
    LeftArm = 8,
    LeftForeArm = 9,
    LeftHand = 10,
    RightShoulder = 11,
    RightArm = 12,
    RightForeArm = 13,
    RightHand = 14,
    LeftUpLeg = 15,
    LeftLeg = 16,
    LeftFoot = 17,
    LeftToeBase = 18,
    LeftToeEnd = 19,
    RightUpLeg = 20,
    RightLeg = 21,
    RightFoot = 22,
    RightToeBase = 23,
    RightToeEnd = 24,
}

impl RenderJoint {
    /// Ordered bone names in `player_m.json` / `player_f.json` corresponding to each [`RenderJoint`].
    pub const BONE_NAMES: [&'static str; RENDER_JOINT_COUNT] = [
        "Character_Root",
        "Character_Hips",
        "Character_Spine",
        "Character_Spine2",
        "Character_Spine3",
        "Character_Neck",
        "Character_Head",
        "Character_LeftShoulder",
        "Character_LeftArm",
        "Character_LeftForeArm",
        "Character_LeftHand",
        "Character_RightShoulder",
        "Character_RightArm",
        "Character_RightForeArm",
        "Character_RightHand",
        "Character_LeftUpLeg",
        "Character_LeftLeg",
        "Character_LeftFoot",
        "Character_LeftToeBase",
        "Character_LeftToeBase_END",
        "Character_RightUpLeg",
        "Character_RightLeg",
        "Character_RightFoot",
        "Character_RightToeBase",
        "Character_RightToeBase_END",
    ];
}

/// Playback flags for [`super::solver::SianimPoseSolver::evaluate`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct AnimPlaybackOptions {
    pub mirror: bool,
    pub root_motion: bool,
}

impl Default for AnimPlaybackOptions {
    fn default() -> Self {
        Self { mirror: false, root_motion: true }
    }
}

/// World-space glTF Y-up transform of a single solved bone.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct SolvedBonePose {
    pub pos: Vec3,
    pub quat: Quat,
}

/// Complete frame evaluation output matching `sianimPlayer.ts` in Y-up glTF coordinates.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SolvedFrameResult {
    pub bone_world_gltf: BTreeMap<String, SolvedBonePose>,
    pub root_offset_gltf: Vec3,
    pub root_yaw_gltf: f64,
    pub root_speed_ms: f64,
    pub active_contact_node: Option<String>,
    pub ball_pos_gltf: Option<Vec3>,
    pub contact_flash: f64,
    #[serde(default)]
    pub ball_is_estimated: bool,
}

/// Compact 25-joint Y-up glTF skeleton frame ready for 60fps 2.5D stage rendering.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RenderSkeletonFrame {
    pub joints: [[f32; 3]; RENDER_JOINT_COUNT],
    pub pelvis_height: f32,
    pub root_offset_gltf: [f32; 3],
    pub root_yaw_rad: f32,
    pub root_speed_ms: f32,
    pub head_forward_gltf: [f32; 3],
    pub ball_pos_gltf: Option<[f32; 3]>,
    pub contact_flash: f32,
    pub active_contact_node: Option<String>,
    #[serde(default)]
    pub ball_is_estimated: bool,
    #[serde(default)]
    pub contact_world_xz: Option<[f32; 2]>,
}

impl RenderSkeletonFrame {
    /// Returns the `[x, y, z]` Y-up glTF world position of `joint`.
    pub fn joint(&self, joint: RenderJoint) -> [f32; 3] {
        self.joints[joint as usize]
    }
}

/// Single resolved contact entry returned by [`super::solver::SianimPoseSolver::get_ball_contact_summary`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct BallContactSummaryEntry {
    pub frame: u32,
    pub t: f64,
    pub action_id: u32,
    pub action_name: String,
    pub node_name: String,
    pub pos_gltf: Vec3,
}

/// Summary of all genuine ball contacts and native incoming/outgoing velocities in glTF space.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SianimBallContactSummary {
    pub contacts: Vec<BallContactSummaryEntry>,
    pub in_vel_gltf: Vec3,
    pub out_vel_gltf: Vec3,
    pub out_side_spin: f64,
    pub is_held_pre: bool,
    pub is_gk_punt: bool,
}

/// Resolved contact point in native `sianim` Z-up clip-world space for 16-D Motion-Matcher feature extraction.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ContactWorldSi {
    pub pos: Vec3,
    pub side: i32,
    pub part: i32,
    pub node_name: String,
}
