//! Deterministic 60Hz segment kinematics DTOs, segment evaluator, cross-segment blending, and incoming ball math.

use super::choreography_types::{ActorSegment, ActorSlot, DuelActorPlan, PodVariant};
use super::stage_pose::{
    BoneBlendFrame, LoopCrossfadeReq, blend_bone_poses_fk, eval_looping_pose_with_crossfade,
    rotate_xz, smoothstep01,
};
use crate::pose::{
    AnimPlaybackOptions, BALL_RADIUS, GRAVITY, SianimPoseSolver, SolvedBonePose, TURF_DECEL, Vec3,
    wrap_angle_pi,
};
use crate::sianim::AnimClipData;
use std::collections::BTreeMap;
use std::sync::Arc;

/// Canonical simulation sampling rate (`60 Hz`).
pub const STAGE_FPS: f64 = 60.0;
/// Base segment handoff pose-blend duration (`10 / 60s`).
pub const STAGE_BLEND_SEC: f64 = 10.0 / 60.0;
/// Extended blend duration for `post_recovery` segments (`12 / 60s`).
pub const STAGE_POST_RECOVERY_BLEND_SEC: f64 = 12.0 / 60.0;
/// Ground turf rolling deceleration (`m/s^2`).
pub const STAGE_TURF_DECEL: f64 = TURF_DECEL;
/// Radial distance from pod origin `(0, 0)` where ball opacity fade begins.
pub const STAGE_BALL_FADE_START_R: f64 = 4.8;
/// Radial distance from pod origin `(0, 0)` where ball opacity reaches zero.
pub const STAGE_BALL_FADE_END_R: f64 = 6.0;

/// Pre-baked 60Hz dynamic pursuit sample for a defender tracking the live attacker.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PursuitSample {
    pub x: f64,
    pub z: f64,
    pub vx: f64,
    pub vz: f64,
    pub yaw: f64,
    pub anim_frame: f64,
    pub speed: f64,
}

/// Pre-baked 60Hz attacker hips trajectory sample used by Pass 2 defender pursuit and Pass 3 Hermite midpoints.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct AttackerTrackSample {
    pub x: f64,
    pub z: f64,
    pub yaw: f64,
}

/// Back-integrated incoming pass/cross plan targeting a segment handoff point.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct IncomingBallPlan {
    pub target_pos: Vec3,
    pub target_vel: Vec3,
    pub duration_sec: f64,
}

/// Resolved actor segment with exact anchor chaining, `baked_yaw0` cancellation, and optional 60Hz pursuit table.
#[derive(Debug, Clone)]
pub struct ResolvedSegment {
    pub seg: ActorSegment,
    pub clip: Option<Arc<AnimClipData>>,
    pub anchor_x: f64,
    pub anchor_z: f64,
    pub desired_yaw_rad: f64,
    pub yaw_rad: f64,
    pub baked_yaw0: f64,
    pub is_loco_clip: bool,
    pub align_yaw: bool,
    pub cancel_loco_yaw: bool,
    pub eff_vel_x: f64,
    pub eff_vel_z: f64,
    pub use_velocity_translation: bool,
    pub playback_rate: f64,
    pub clip_nat_speed: f64,
    pub loop_crossfade_frames: f64,
    pub prev_end_anchor_x: f64,
    pub prev_end_anchor_z: f64,
    pub prev_end_yaw_rad: f64,
    pub prev_end_live_yaw: f64,
    pub prev_end_vel_x: f64,
    pub prev_end_vel_z: f64,
    pub prev_end_pose: Option<BTreeMap<String, SolvedBonePose>>,
    pub prev_end_ball_world: Option<Vec3>,
    pub incoming_ball_plan: Option<IncomingBallPlan>,
    pub pursuit_table: Option<Vec<PursuitSample>>,
}

/// Resolved runtime state for a single actor inside one pod.
#[derive(Debug, Clone)]
pub struct ResolvedActor {
    pub variant: PodVariant,
    pub plan: DuelActorPlan,
    pub resolved: Vec<ResolvedSegment>,
    pub collision_push_table: Vec<[f64; 2]>,
}

/// Single-segment evaluation result before cross-segment blending and cylinder separation.
#[derive(Debug, Clone)]
pub struct EvaluatedSegment {
    pub solved_pose: Option<BTreeMap<String, SolvedBonePose>>,
    pub root_anchor_x: f64,
    pub root_anchor_z: f64,
    pub yaw_rad: f64,
    pub hips_world_x: f64,
    pub hips_world_z: f64,
    pub hips_y: f64,
    pub live_yaw: f64,
    pub ball_world: Option<Vec3>,
    pub ball_from_clip: bool,
    pub ball_is_estimated: bool,
    pub contact_flash: f64,
    pub active_contact_node: Option<String>,
    pub root_speed_ms: f64,
}

/// Blended actor evaluation prior to pod-wide 2D cylinder separation.
#[derive(Debug, Clone)]
pub struct BlendedActorEval {
    pub seg_idx: usize,
    pub local_t: f64,
    pub pose_to_apply: Option<BTreeMap<String, SolvedBonePose>>,
    pub root_anchor_x: f64,
    pub root_anchor_z: f64,
    pub yaw_rad: f64,
    pub hips_world_x: f64,
    pub hips_world_z: f64,
    pub hips_y: f64,
    pub display_yaw: f64,
    pub evaluated: EvaluatedSegment,
}

/// Mutable 2D collision entry passed into cylinder separation.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CylinderActorEntry {
    pub slot: ActorSlot,
    pub hips_x: f64,
    pub hips_z: f64,
    pub push_x: f64,
    pub push_z: f64,
}

struct SegBallCtx {
    is_attacker: bool,
    allow_carry: bool,
    clamped_t: f64,
    anchor_xz: [f64; 2],
    eff_yaw: f64,
    hips_xz: [f64; 2],
    live_yaw: f64,
}

/// Evaluates an incoming aerial or ground pass back-integrated from `(target_pos, target_vel)`.
pub fn evaluate_incoming_ball(plan: &IncomingBallPlan, clamped_t: f64) -> Vec3 {
    let (p1, v1, d) = (plan.target_pos, plan.target_vel, plan.duration_sec);
    let tau = (d - clamped_t).max(0.0);
    if d <= 1e-4 || tau <= 1e-6 {
        return p1;
    }
    let horiz = v1[0].hypot(v1[2]);
    let (dir_x, dir_z) = if horiz > 0.05 { (v1[0] / horiz, v1[2] / horiz) } else { (0.0, 0.0) };
    if p1[1] > BALL_RADIUS + 0.05 || v1[1] > 0.25 {
        let y_free = p1[1] - v1[1] * d - 0.5 * GRAVITY * d * d;
        let y = if y_free >= 1.2 {
            p1[1] - v1[1] * tau - 0.5 * GRAVITY * tau * tau
        } else {
            let y0 = 1.35_f64.max(p1[1] + 0.45);
            let u = (clamped_t / d).clamp(0.0, 1.0);
            let (u2, u3) = (u * u, u * u * u);
            let vy0 = ((p1[1] - y0) / d) * 0.6;
            ((2.0 * u3 - 3.0 * u2 + 1.0) * y0 + (-2.0 * u3 + 3.0 * u2) * p1[1]
                + (u3 - 2.0 * u2 + u) * vy0 * d + (u3 - u2) * v1[1] * d)
                .max(BALL_RADIUS)
        };
        return [p1[0] - v1[0] * tau, y, p1[2] - v1[2] * tau];
    }
    let a_turf = STAGE_TURF_DECEL.min(horiz * 0.22);
    let back_dist = horiz * tau + 0.5 * a_turf * tau * tau;
    [p1[0] - dir_x * back_dist, BALL_RADIUS, p1[2] - dir_z * back_dist]
}

/// Locates the active segment index at world timeline timestamp `t_sec`.
pub fn active_seg_index(resolved: &[ResolvedSegment], t_sec: f64) -> usize {
    let mut idx = 0;
    for (i, r) in resolved.iter().enumerate() {
        if t_sec >= r.seg.start_sec { idx = i; } else { break; }
    }
    idx
}

/// Samples a baked 60Hz world-space XZ collision push table with linear interpolation.
pub fn sample_push_table(tbl: &[[f64; 2]], t: f64) -> (f64, f64) {
    if tbl.is_empty() { return (0.0, 0.0); }
    let f_idx = (t * STAGE_FPS).clamp(0.0, (tbl.len() - 1) as f64);
    let i0 = f_idx.floor() as usize;
    let i1 = (i0 + 1).min(tbl.len() - 1);
    let frac = f_idx - i0 as f64;
    (tbl[i0][0] + (tbl[i1][0] - tbl[i0][0]) * frac, tbl[i0][1] + (tbl[i1][1] - tbl[i0][1]) * frac)
}

/// Evaluates one [`ResolvedSegment`] at segment-local timestamp `local_t`.
pub fn evaluate_segment(
    res: &ResolvedSegment,
    local_t: f64,
    solver: Option<&SianimPoseSolver>,
    is_attacker: bool,
    allow_approach_carry: bool,
) -> EvaluatedSegment {
    let seg = &res.seg;
    let clamped_t = local_t.clamp(0.0, seg.duration_sec.max(0.0));
    if let Some(tbl) = res.pursuit_table.as_deref().filter(|t| !t.is_empty()) {
        return eval_pursuit_segment(res, tbl, clamped_t, solver);
    }
    let (Some(sol), Some(cl)) = (solver, res.clip.as_deref()) else {
        return eval_synthetic_segment(res, clamped_t, is_attacker, allow_approach_carry);
    };

    let fps = if cl.fps > 0 { f64::from(cl.fps) } else { STAGE_FPS };
    let total_f = f64::from(cl.total_frames.max(1));
    let last_f = (total_f - 1.0).max(0.0);
    let is_looping = res.use_velocity_translation || res.is_loco_clip;
    let rate = res.playback_rate.clamp(0.55, 1.45);
    let raw_f = clamped_t * fps * rate;

    if res.use_velocity_translation || (is_looping && !seg.root_motion) {
        let ax = res.anchor_x + if res.use_velocity_translation { res.eff_vel_x * clamped_t } else { 0.0 };
        let az = res.anchor_z + if res.use_velocity_translation { res.eff_vel_z * clamped_t } else { 0.0 };
        let ev = eval_looping_pose_with_crossfade(sol, cl, &LoopCrossfadeReq {
            raw_f, total_f, xf: res.loop_crossfade_frames, mirror: seg.mirror,
            desired_yaw_rad: res.desired_yaw_rad, cancel_yaw: res.cancel_loco_yaw,
            fallback_yaw_rad: res.yaw_rad, root_anchor_xz: [ax, az],
        });
        let hp = ev.pose.get("Character_Hips").copied();
        let (lx, lz) = hp.map_or((ev.root_offset_gltf[0], ev.root_offset_gltf[2]), |b| (b.pos[0], b.pos[2]));
        let (rx, rz) = rotate_xz(lx, lz, ev.eff_yaw_rad);
        let (hx, hz) = (ax + rx, az + rz);
        let ctx = SegBallCtx { is_attacker, allow_carry: allow_approach_carry, clamped_t, anchor_xz: [ax, az], eff_yaw: ev.eff_yaw_rad, hips_xz: [hx, hz], live_yaw: ev.live_yaw };
        let (ball_world, ball_from_clip) = resolve_seg_ball(seg, ev.ball_pos_gltf, res.incoming_ball_plan.as_ref(), &ctx);
        return EvaluatedSegment {
            solved_pose: Some(ev.pose), root_anchor_x: ax, root_anchor_z: az, yaw_rad: ev.eff_yaw_rad,
            hips_world_x: hx, hips_world_z: hz, hips_y: hp.map_or(0.95, |b| b.pos[1]),
            live_yaw: ev.live_yaw, ball_world, ball_from_clip, ball_is_estimated: ev.ball_is_estimated,
            contact_flash: ev.contact_flash, active_contact_node: ev.active_contact_node,
            root_speed_ms: if res.use_velocity_translation { res.eff_vel_x.hypot(res.eff_vel_z) } else { ev.root_speed_ms * rate },
        };
    }

    let (mut ax, mut az) = (res.anchor_x, res.anchor_z);
    let (eval_rm, frame) = if seg.root_motion && is_looping && raw_f > last_f {
        let cycles = (raw_f / total_f).floor();
        let end_step = sol.evaluate(cl, last_f, AnimPlaybackOptions { mirror: seg.mirror, root_motion: true }).root_offset_gltf;
        let (sx, sz) = rotate_xz(end_step[0], end_step[2], res.yaw_rad);
        (ax, az) = (ax + sx * cycles, az + sz * cycles);
        (true, raw_f - cycles * total_f)
    } else {
        (seg.root_motion, if is_looping { raw_f.rem_euclid(total_f) } else { raw_f.clamp(0.0, last_f) })
    };
    let solved = sol.evaluate(cl, frame, AnimPlaybackOptions { mirror: seg.mirror, root_motion: eval_rm });
    let hp = solved.bone_world_gltf.get("Character_Hips").copied();
    let (lx, lz) = hp.map_or((solved.root_offset_gltf[0], solved.root_offset_gltf[2]), |b| (b.pos[0], b.pos[2]));
    let (rx, rz) = rotate_xz(lx, lz, res.yaw_rad);
    let (hx, hz) = (ax + rx, az + rz);
    let live_yaw = wrap_angle_pi(res.yaw_rad + solved.root_yaw_gltf);
    let ctx = SegBallCtx { is_attacker, allow_carry: allow_approach_carry, clamped_t, anchor_xz: [ax, az], eff_yaw: res.yaw_rad, hips_xz: [hx, hz], live_yaw };
    let (ball_world, ball_from_clip) = resolve_seg_ball(seg, solved.ball_pos_gltf, res.incoming_ball_plan.as_ref(), &ctx);
    EvaluatedSegment {
        solved_pose: Some(solved.bone_world_gltf), root_anchor_x: ax, root_anchor_z: az, yaw_rad: res.yaw_rad,
        hips_world_x: hx, hips_world_z: hz, hips_y: hp.map_or(0.95, |b| b.pos[1]), live_yaw,
        ball_world, ball_from_clip, ball_is_estimated: solved.ball_is_estimated,
        contact_flash: solved.contact_flash, active_contact_node: solved.active_contact_node,
        root_speed_ms: solved.root_speed_ms * rate,
    }
}

fn eval_pursuit_segment(res: &ResolvedSegment, tbl: &[PursuitSample], clamped_t: f64, solver: Option<&SianimPoseSolver>) -> EvaluatedSegment {
    let f_idx = (clamped_t * STAGE_FPS).clamp(0.0, (tbl.len() - 1) as f64);
    let i0 = f_idx.floor() as usize;
    let i1 = (i0 + 1).min(tbl.len() - 1);
    let frac = f_idx - i0 as f64;
    let (s0, s1) = (tbl[i0], tbl[i1]);
    let (ax, az) = (s0.x + (s1.x - s0.x) * frac, s0.z + (s1.z - s0.z) * frac);
    let desired_yaw = wrap_angle_pi(s0.yaw + wrap_angle_pi(s1.yaw - s0.yaw) * frac);
    let anim_f = s0.anim_frame + (s1.anim_frame - s0.anim_frame) * frac;
    let speed = s0.speed + (s1.speed - s0.speed) * frac;
    let (Some(sol), Some(cl)) = (solver, res.clip.as_deref()) else {
        return EvaluatedSegment {
            solved_pose: None, root_anchor_x: ax, root_anchor_z: az, yaw_rad: desired_yaw,
            hips_world_x: ax, hips_world_z: az, hips_y: 0.95, live_yaw: desired_yaw,
            ball_world: None, ball_from_clip: false, ball_is_estimated: false,
            contact_flash: 0.0, active_contact_node: None, root_speed_ms: speed,
        };
    };
    let ev = eval_looping_pose_with_crossfade(sol, cl, &LoopCrossfadeReq {
        raw_f: anim_f.max(0.0), total_f: f64::from(cl.total_frames.max(1)), xf: res.loop_crossfade_frames,
        mirror: res.seg.mirror, desired_yaw_rad: desired_yaw, cancel_yaw: true,
        fallback_yaw_rad: desired_yaw, root_anchor_xz: [ax, az],
    });
    let hp = ev.pose.get("Character_Hips").copied();
    let (hx, hz) = rotate_xz(hp.map_or(0.0, |b| b.pos[0]), hp.map_or(0.0, |b| b.pos[2]), ev.eff_yaw_rad);
    EvaluatedSegment {
        solved_pose: Some(ev.pose), root_anchor_x: ax, root_anchor_z: az, yaw_rad: ev.eff_yaw_rad,
        hips_world_x: ax + hx, hips_world_z: az + hz, hips_y: hp.map_or(0.95, |b| b.pos[1]),
        live_yaw: ev.live_yaw, ball_world: None, ball_from_clip: false, ball_is_estimated: false,
        contact_flash: 0.0, active_contact_node: None, root_speed_ms: speed,
    }
}

fn eval_synthetic_segment(res: &ResolvedSegment, clamped_t: f64, is_attacker: bool, allow_carry: bool) -> EvaluatedSegment {
    let wx = res.anchor_x + if res.use_velocity_translation { res.eff_vel_x * clamped_t } else { 0.0 };
    let wz = res.anchor_z + if res.use_velocity_translation { res.eff_vel_z * clamped_t } else { 0.0 };
    let ball_world = if is_attacker && !res.seg.hide_ball {
        if let Some(inc) = res.incoming_ball_plan.as_ref() {
            Some(evaluate_incoming_ball(inc, clamped_t))
        } else if allow_carry {
            Some([wx + res.desired_yaw_rad.sin() * 0.40, BALL_RADIUS, wz + res.desired_yaw_rad.cos() * 0.40])
        } else {
            None
        }
    } else {
        None
    };
    EvaluatedSegment {
        solved_pose: None, root_anchor_x: wx, root_anchor_z: wz, yaw_rad: res.desired_yaw_rad,
        hips_world_x: wx, hips_world_z: wz, hips_y: 0.95, live_yaw: res.desired_yaw_rad,
        ball_world, ball_from_clip: false, ball_is_estimated: false, contact_flash: 0.0,
        active_contact_node: None,
        root_speed_ms: if res.use_velocity_translation { res.eff_vel_x.hypot(res.eff_vel_z) } else { 0.0 },
    }
}

fn resolve_seg_ball(seg: &ActorSegment, clip_ball: Option<Vec3>, incoming: Option<&IncomingBallPlan>, c: &SegBallCtx) -> (Option<Vec3>, bool) {
    if seg.hide_ball { return (None, false); }
    if let Some(bp) = clip_ball {
        let (rx, rz) = rotate_xz(bp[0], bp[2], c.eff_yaw);
        return (Some([c.anchor_xz[0] + rx, bp[1].max(BALL_RADIUS), c.anchor_xz[1] + rz]), true);
    }
    if c.is_attacker {
        if let Some(inc) = incoming { return (Some(evaluate_incoming_ball(inc, c.clamped_t)), false); }
        if c.allow_carry { return (Some([c.hips_xz[0] + c.live_yaw.sin() * 0.40, BALL_RADIUS, c.hips_xz[1] + c.live_yaw.cos() * 0.40]), false); }
    }
    (None, false)
}

/// Evaluates an actor with 10-frame (`12/60s` for `post_recovery`, up to `0.36s` on large turns) C1 bone blending.
pub fn evaluate_actor_blended(actor: &ResolvedActor, t_sec: f64, solver: Option<&SianimPoseSolver>, allow_carry: bool) -> BlendedActorEval {
    let seg_idx = active_seg_index(&actor.resolved, t_sec);
    let res = &actor.resolved[seg_idx];
    let local_t = (t_sec - res.seg.start_sec).max(0.0);
    let is_attacker = actor.plan.slot == ActorSlot::Attacker;
    let carry = allow_carry && seg_idx == 0 && res.seg.role_tag == "approach";
    let ev = evaluate_segment(res, local_t, solver, is_attacker, carry);
    let mut pose_to_apply = ev.solved_pose.clone();
    let mut display_yaw = ev.live_yaw;
    let (mut hx, mut hz, mut hy) = (ev.hips_world_x, ev.hips_world_z, ev.hips_y);

    let base_blend = if res.seg.role_tag == "post_recovery" { STAGE_POST_RECOVERY_BLEND_SEC } else { STAGE_BLEND_SEC };
    let init_yaw_diff = wrap_angle_pi(res.desired_yaw_rad - res.prev_end_live_yaw).abs();
    let blend_sec = (base_blend.max(init_yaw_diff / 4.2)).min(0.36);
    if seg_idx > 0 && local_t < blend_sec {
        if let (Some(prev_pose), Some(cur_pose)) = (res.prev_end_pose.as_ref(), pose_to_apply.as_ref()) {
            let alpha = smoothstep01(local_t / blend_sec);
            let vel_carry = local_t * (1.0 - alpha);
            let blended = blend_bone_poses_fk(
                BoneBlendFrame { pose: prev_pose, anchor_xz: [res.prev_end_anchor_x + res.prev_end_vel_x * vel_carry, res.prev_end_anchor_z + res.prev_end_vel_z * vel_carry], yaw_rad: res.prev_end_yaw_rad },
                BoneBlendFrame { pose: cur_pose, anchor_xz: [ev.root_anchor_x, ev.root_anchor_z], yaw_rad: ev.yaw_rad },
                alpha, solver.map(|s| s.skeleton()),
            );
            display_yaw = wrap_angle_pi(res.prev_end_live_yaw + wrap_angle_pi(ev.live_yaw - res.prev_end_live_yaw) * alpha);
            if let Some(bh) = blended.get("Character_Hips") {
                let (rx, rz) = rotate_xz(bh.pos[0], bh.pos[2], ev.yaw_rad);
                (hx, hz, hy) = (ev.root_anchor_x + rx, ev.root_anchor_z + rz, bh.pos[1]);
            }
            pose_to_apply = Some(blended);
        }
    }
    BlendedActorEval {
        seg_idx, local_t, pose_to_apply, root_anchor_x: ev.root_anchor_x, root_anchor_z: ev.root_anchor_z,
        yaw_rad: ev.yaw_rad, hips_world_x: hx, hips_world_z: hz, hips_y: hy, display_yaw, evaluated: ev,
    }
}
