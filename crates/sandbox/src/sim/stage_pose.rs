//! World-space bone pose blending, 6-frame cyclic locomotion crossfade, and 25-joint world skeleton projection.

pub use crate::pose::q_slerp;
use crate::pose::{
    AnimPlaybackOptions, RENDER_JOINT_COUNT, RenderJoint, RenderSkeletonFrame, SianimPoseSolver,
    SolvedBonePose, Vec3, q_conj, q_from_axis_angle, q_mul, q_norm, q_rot, v_add, v_len, v_norm,
    v_scale, v_sub, wrap_angle_pi,
};
use crate::sianim::{AnimClipData, SkeletonData};
use std::collections::{BTreeMap, HashMap};

/// Cubic Hermite smoothstep clamped to `[0.0, 1.0]`.
pub fn smoothstep01(t: f64) -> f64 {
    let c = t.clamp(0.0, 1.0);
    c * c * (3.0 - 2.0 * c)
}

/// Rotates a glTF XZ offset around `+Y` by `yaw_rad` (`x' = x cos + z sin`, `z' = -x sin + z cos`).
pub fn rotate_xz(x: f64, z: f64, yaw_rad: f64) -> (f64, f64) {
    let (sy, cy) = yaw_rad.sin_cos();
    (x * cy + z * sy, -x * sy + z * cy)
}

/// World-anchored pose frame bundled for [`blend_bone_poses_fk`].
#[derive(Clone, Copy)]
pub struct BoneBlendFrame<'a> {
    pub pose: &'a BTreeMap<String, SolvedBonePose>,
    pub anchor_xz: [f64; 2],
    pub yaw_rad: f64,
}

fn resolve_fk_bone(
    name: &str,
    prev_in_cur: &BTreeMap<String, SolvedBonePose>,
    cur_pose: &BTreeMap<String, SolvedBonePose>,
    parents: &HashMap<&str, &str>,
    alpha: f64,
    out: &mut BTreeMap<String, SolvedBonePose>,
) {
    if out.contains_key(name) { return; }
    let Some(&cur_b) = cur_pose.get(name) else { return; };
    let Some(&prev_b) = prev_in_cur.get(name) else {
        out.insert(name.to_owned(), cur_b);
        return;
    };
    let parent = (name != "Character_Hips" && name != "Character_Root")
        .then(|| parents.get(name).copied())
        .flatten()
        .filter(|p| prev_in_cur.contains_key(*p) && cur_pose.contains_key(*p));
    let Some(p_name) = parent else {
        let pos = [
            prev_b.pos[0] + (cur_b.pos[0] - prev_b.pos[0]) * alpha,
            prev_b.pos[1] + (cur_b.pos[1] - prev_b.pos[1]) * alpha,
            prev_b.pos[2] + (cur_b.pos[2] - prev_b.pos[2]) * alpha,
        ];
        out.insert(name.to_owned(), SolvedBonePose { pos, quat: q_slerp(prev_b.quat, cur_b.quat, alpha) });
        return;
    };
    resolve_fk_bone(p_name, prev_in_cur, cur_pose, parents, alpha, out);
    let (prev_p, cur_p, out_p) = (prev_in_cur[p_name], cur_pose[p_name], out[p_name]);
    let (prev_pi, cur_pi) = (q_conj(prev_p.quat), q_conj(cur_p.quat));
    let q_rel = q_slerp(q_norm(q_mul(prev_pi, prev_b.quat)), q_norm(q_mul(cur_pi, cur_b.quat)), alpha);
    let quat = q_norm(q_mul(out_p.quat, q_rel));
    let vp = q_rot(prev_pi, v_sub(prev_b.pos, prev_p.pos));
    let vc = q_rot(cur_pi, v_sub(cur_b.pos, cur_p.pos));
    let target_len = v_len(vp) * (1.0 - alpha) + v_len(vc) * alpha;
    let vm = [vp[0] + (vc[0] - vp[0]) * alpha, vp[1] + (vc[1] - vp[1]) * alpha, vp[2] + (vc[2] - vp[2]) * alpha];
    let vm_len = v_len(vm);
    let v_loc = if vm_len > 1e-6 { v_scale(vm, target_len / vm_len) } else { vc };
    out.insert(name.to_owned(), SolvedBonePose { pos: v_add(out_p.pos, q_rot(out_p.quat, v_loc)), quat });
}

/// Blends two local bone maps in world space using parent-relative FK to preserve rigid limb lengths.
pub fn blend_bone_poses_fk(
    prev: BoneBlendFrame<'_>,
    cur: BoneBlendFrame<'_>,
    alpha: f64,
    skel: Option<&SkeletonData>,
) -> BTreeMap<String, SolvedBonePose> {
    let (sin_prev, cos_prev) = prev.yaw_rad.sin_cos();
    let (sin_neg_cur, cos_neg_cur) = (-cur.yaw_rad).sin_cos();
    let q_delta_y = q_from_axis_angle([0.0, 1.0, 0.0], prev.yaw_rad - cur.yaw_rad);
    let mut prev_in_cur = BTreeMap::new();
    for (name, &prev_b) in prev.pose {
        let wx = prev.anchor_xz[0] + prev_b.pos[0] * cos_prev + prev_b.pos[2] * sin_prev;
        let wz = prev.anchor_xz[1] - prev_b.pos[0] * sin_prev + prev_b.pos[2] * cos_prev;
        let (dx, dz) = (wx - cur.anchor_xz[0], wz - cur.anchor_xz[1]);
        let (lx, lz) = (dx * cos_neg_cur + dz * sin_neg_cur, -dx * sin_neg_cur + dz * cos_neg_cur);
        prev_in_cur.insert(name.clone(), SolvedBonePose { pos: [lx, prev_b.pos[1], lz], quat: q_norm(q_mul(q_delta_y, prev_b.quat)) });
    }
    let mut parents: HashMap<&str, &str> = HashMap::new();
    if let Some(s) = skel {
        for b in &s.bones {
            if let Some(p) = usize::try_from(b.parent_index).ok().and_then(|idx| s.bones.get(idx)) {
                parents.insert(b.name.as_str(), p.name.as_str());
            }
        }
    }
    let mut out = BTreeMap::new();
    for name in cur.pose.keys() {
        resolve_fk_bone(name, &prev_in_cur, cur.pose, &parents, alpha, &mut out);
    }
    out
}

/// Blends two local bone maps in world space and projects the result back into `cur`'s root frame.
pub fn blend_bone_poses(
    prev_pose: &BTreeMap<String, SolvedBonePose>,
    prev_anchor_xz: [f64; 2],
    prev_yaw: f64,
    cur_pose: &BTreeMap<String, SolvedBonePose>,
    cur_anchor_xz: [f64; 2],
    cur_yaw: f64,
    alpha: f64,
) -> BTreeMap<String, SolvedBonePose> {
    blend_bone_poses_fk(
        BoneBlendFrame { pose: prev_pose, anchor_xz: prev_anchor_xz, yaw_rad: prev_yaw },
        BoneBlendFrame { pose: cur_pose, anchor_xz: cur_anchor_xz, yaw_rad: cur_yaw },
        alpha,
        None,
    )
}

/// Parameters for [`eval_looping_pose_with_crossfade`].
#[derive(Debug, Clone, Copy)]
pub struct LoopCrossfadeReq {
    pub raw_f: f64,
    pub total_f: f64,
    pub xf: f64,
    pub mirror: bool,
    pub desired_yaw_rad: f64,
    pub cancel_yaw: bool,
    pub fallback_yaw_rad: f64,
    pub root_anchor_xz: [f64; 2],
}

/// Output of cyclic locomotion evaluation with smooth tail-to-head crossfade.
#[derive(Debug, Clone)]
pub struct LoopingPoseEval {
    pub pose: BTreeMap<String, SolvedBonePose>,
    pub eff_yaw_rad: f64,
    pub live_yaw: f64,
    pub root_offset_gltf: Vec3,
    pub root_speed_ms: f64,
    pub ball_pos_gltf: Option<Vec3>,
    pub contact_flash: f64,
    pub active_contact_node: Option<String>,
    pub ball_is_estimated: bool,
}

fn eval_single_loop_frame(
    solver: &SianimPoseSolver,
    clip: &AnimClipData,
    frame: f64,
    req: &LoopCrossfadeReq,
) -> LoopingPoseEval {
    let solved = solver.evaluate(clip, frame, AnimPlaybackOptions { mirror: req.mirror, root_motion: false });
    let eff_yaw_rad = if req.cancel_yaw { wrap_angle_pi(req.desired_yaw_rad - solved.root_yaw_gltf) } else { req.fallback_yaw_rad };
    let live_yaw = if req.cancel_yaw { req.desired_yaw_rad } else { wrap_angle_pi(eff_yaw_rad + solved.root_yaw_gltf) };
    LoopingPoseEval {
        pose: solved.bone_world_gltf, eff_yaw_rad, live_yaw,
        root_offset_gltf: solved.root_offset_gltf, root_speed_ms: solved.root_speed_ms,
        ball_pos_gltf: solved.ball_pos_gltf, contact_flash: solved.contact_flash,
        active_contact_node: solved.active_contact_node, ball_is_estimated: solved.ball_is_estimated,
    }
}

/// Evaluates an in-place looping locomotion clip with 6-frame cyclic crossfade eliminating wrap snaps.
pub fn eval_looping_pose_with_crossfade(
    solver: &SianimPoseSolver,
    clip: &AnimClipData,
    req: &LoopCrossfadeReq,
) -> LoopingPoseEval {
    let safe_total_f = req.total_f.max(1.0);
    let safe_xf = if safe_total_f > 12.0 { req.xf.max(0.0).min((safe_total_f * 0.25).floor()) } else { 0.0 };
    let cycle_f = (safe_total_f - safe_xf).max(1.0);

    if safe_xf >= 2.0 && req.raw_f >= cycle_f {
        let phase = (req.raw_f - cycle_f).rem_euclid(cycle_f);
        if phase < safe_xf {
            let opts = AnimPlaybackOptions { mirror: req.mirror, root_motion: false };
            let s_tail = solver.evaluate(clip, (cycle_f + phase).min(safe_total_f - 0.001), opts);
            let s_head = solver.evaluate(clip, phase, opts);
            let yaw_tail = if req.cancel_yaw { wrap_angle_pi(req.desired_yaw_rad - s_tail.root_yaw_gltf) } else { req.fallback_yaw_rad };
            let yaw_head = if req.cancel_yaw { wrap_angle_pi(req.desired_yaw_rad - s_head.root_yaw_gltf) } else { req.fallback_yaw_rad };
            let w = smoothstep01(phase / safe_xf);
            let pose = blend_bone_poses_fk(
                BoneBlendFrame { pose: &s_tail.bone_world_gltf, anchor_xz: req.root_anchor_xz, yaw_rad: yaw_tail },
                BoneBlendFrame { pose: &s_head.bone_world_gltf, anchor_xz: req.root_anchor_xz, yaw_rad: yaw_head },
                w, Some(solver.skeleton()),
            );
            let live_yaw = if req.cancel_yaw { req.desired_yaw_rad } else { wrap_angle_pi(yaw_head + s_head.root_yaw_gltf) };
            return LoopingPoseEval {
                pose, eff_yaw_rad: yaw_head, live_yaw, root_offset_gltf: s_head.root_offset_gltf,
                root_speed_ms: s_tail.root_speed_ms * (1.0 - w) + s_head.root_speed_ms * w,
                ball_pos_gltf: s_head.ball_pos_gltf, contact_flash: s_tail.contact_flash.max(s_head.contact_flash),
                active_contact_node: s_head.active_contact_node.or(s_tail.active_contact_node),
                ball_is_estimated: s_head.ball_is_estimated,
            };
        }
        return eval_single_loop_frame(solver, clip, phase, req);
    }
    eval_single_loop_frame(solver, clip, req.raw_f.rem_euclid(safe_total_f), req)
}

/// World-space placement and metadata inputs for [`build_world_skeleton_from_bones`].
#[derive(Debug, Clone)]
pub struct WorldSkeletonInput {
    pub root_anchor_xz: [f64; 2],
    pub yaw_rad: f64,
    pub display_yaw: f64,
    pub root_speed_ms: f64,
    pub contact_flash: f64,
    pub active_contact_node: Option<String>,
    pub ball_pos_world: Option<[f32; 3]>,
    pub ball_is_estimated: bool,
}

/// Builds a world-space 25-joint [`RenderSkeletonFrame`] directly from blended local bones and root transform.
pub fn build_world_skeleton_from_bones(
    pose_local: &BTreeMap<String, SolvedBonePose>,
    inp: WorldSkeletonInput,
    solver: Option<&SianimPoseSolver>,
) -> RenderSkeletonFrame {
    let (sy, cy) = inp.yaw_rad.sin_cos();
    let to_world = |p: Vec3| -> [f32; 3] {
        [
            (inp.root_anchor_xz[0] + p[0] * cy + p[2] * sy) as f32,
            p[1] as f32,
            (inp.root_anchor_xz[1] - p[0] * sy + p[2] * cy) as f32,
        ]
    };
    let mut joints = [[0.0f32; 3]; RENDER_JOINT_COUNT];
    for (idx, bone_name) in RenderJoint::BONE_NAMES.iter().enumerate() {
        let local_p = pose_local
            .get(*bone_name)
            .map(|b| b.pos)
            .or_else(|| solver.and_then(|s| s.resolve_bone_gltf_pos(bone_name, pose_local)))
            .or_else(|| {
                let pb = pose_local.get(bone_name.strip_suffix("_END")?)?;
                Some(v_add(pb.pos, q_rot(pb.quat, [0.0, 0.0, 0.08])))
            });
        if let Some(p) = local_p {
            joints[idx] = to_world(p);
        }
    }
    let hf_loc = pose_local
        .get("Character_Head")
        .map(|h| v_norm(q_rot(h.quat, [0.0, 0.0, 1.0])))
        .unwrap_or([0.0, 0.0, 1.0]);
    let head_forward_gltf = [
        (hf_loc[0] * cy + hf_loc[2] * sy) as f32,
        hf_loc[1] as f32,
        (-hf_loc[0] * sy + hf_loc[2] * cy) as f32,
    ];
    RenderSkeletonFrame {
        joints,
        pelvis_height: joints[RenderJoint::Pelvis as usize][1],
        root_offset_gltf: joints[RenderJoint::Root as usize],
        root_yaw_rad: inp.display_yaw as f32,
        root_speed_ms: inp.root_speed_ms as f32,
        head_forward_gltf,
        ball_pos_gltf: inp.ball_pos_world,
        contact_flash: inp.contact_flash as f32,
        active_contact_node: inp.active_contact_node,
        ball_is_estimated: inp.ball_is_estimated,
        contact_world_xz: None,
    }
}

/// Builds a calibrated procedural 25-joint world [`RenderSkeletonFrame`] when `sianim` clips are unavailable.
pub fn build_synthetic_world_skeleton(
    world_xz: [f64; 2],
    yaw_rad: f64,
    stride_phase: f64,
    lean_fwd: f64,
    root_speed_ms: f64,
) -> RenderSkeletonFrame {
    let (sw, cw) = ((stride_phase.sin() * 0.28) as f32, (stride_phase.cos() * 0.14) as f32);
    let lf = lean_fwd as f32;
    let mut loc = [[0.0f32; 3]; RENDER_JOINT_COUNT];
    loc[RenderJoint::Pelvis as usize] = [0.0, 0.94, lf * 0.04];
    loc[RenderJoint::Spine as usize] = [0.0, 1.08, lf * 0.07];
    loc[RenderJoint::Spine2 as usize] = [0.0, 1.24, lf * 0.10];
    loc[RenderJoint::Spine3 as usize] = [0.0, 1.41, lf * 0.13];
    loc[RenderJoint::Neck as usize] = [0.0, 1.50, lf * 0.14];
    loc[RenderJoint::Head as usize] = [0.0, 1.65, lf * 0.16];
    let sides = [
        (1.0_f32, RenderJoint::LeftShoulder, RenderJoint::LeftArm, RenderJoint::LeftForeArm, RenderJoint::LeftHand, RenderJoint::LeftUpLeg, RenderJoint::LeftLeg, RenderJoint::LeftFoot, RenderJoint::LeftToeBase, RenderJoint::LeftToeEnd),
        (-1.0_f32, RenderJoint::RightShoulder, RenderJoint::RightArm, RenderJoint::RightForeArm, RenderJoint::RightHand, RenderJoint::RightUpLeg, RenderJoint::RightLeg, RenderJoint::RightFoot, RenderJoint::RightToeBase, RenderJoint::RightToeEnd),
    ];
    for (sign, sh, ar, fa, ha, ul, lg, ft, tb, te) in sides {
        let (s_leg, s_arm) = (sw * sign, -sw * 0.75 * sign);
        let lift = (-s_leg).max(0.0);
        loc[sh as usize] = [sign * 0.18, 1.42, lf * 0.12];
        loc[ar as usize] = [sign * 0.23, 1.38, lf * 0.11 + s_arm * 0.25];
        loc[fa as usize] = [sign * 0.26, 1.12, lf * 0.12 + s_arm * 0.65];
        loc[ha as usize] = [sign * 0.24, 0.92 + cw.max(0.0) * 0.4, lf * 0.15 + s_arm];
        loc[ul as usize] = [sign * 0.11, 0.90, lf * 0.03];
        loc[lg as usize] = [sign * 0.11, 0.50 + lift * 0.22, s_leg * 0.65 + 0.04];
        loc[ft as usize] = [sign * 0.11, 0.08 + lift * 0.35, s_leg];
        loc[tb as usize] = [sign * 0.11, 0.03 + lift * 0.28, s_leg + 0.14];
        loc[te as usize] = [sign * 0.11, 0.02 + lift * 0.25, s_leg + 0.21];
    }
    let (sy, cy) = (yaw_rad.sin() as f32, yaw_rad.cos() as f32);
    let (wx, wz) = (world_xz[0] as f32, world_xz[1] as f32);
    let mut joints = [[0.0f32; 3]; RENDER_JOINT_COUNT];
    for (i, p) in loc.iter().enumerate() {
        joints[i] = [wx + p[0] * cy + p[2] * sy, p[1], wz - p[0] * sy + p[2] * cy];
    }
    RenderSkeletonFrame {
        joints, pelvis_height: 0.94, root_offset_gltf: [wx, 0.0, wz], root_yaw_rad: yaw_rad as f32,
        root_speed_ms: root_speed_ms as f32, head_forward_gltf: [sy, 0.0, cy], ball_pos_gltf: None,
        contact_flash: 0.0, active_contact_node: None, ball_is_estimated: false, contact_world_xz: None,
    }
}
