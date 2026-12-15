//! Unified per-pod ball trajectory DTOs, Hermite/dribble/bounce evaluators, opacity fade, and rolling spin math.

use super::choreography_types::DispossessionKind;
use super::stage_physics::{
    EvaluatedSegment, STAGE_BALL_FADE_END_R, STAGE_BALL_FADE_START_R, STAGE_FPS, STAGE_TURF_DECEL,
};
use super::stage_pose::smoothstep01;
use crate::pose::{BALL_RADIUS, Vec3, eval_damped_bounce};
pub use crate::pose::step_ball_spin_quat;
use std::f64::consts::PI;

/// Stride-synced Segment 0 approach dribble tap plan.
#[derive(Debug, Clone)]
pub struct ApproachDribblePlan {
    pub start_hips_x: f64,
    pub start_hips_z: f64,
    pub dir_x: f64,
    pub dir_z: f64,
    pub carrier_speed: f64,
    pub duration_sec: f64,
    pub tap_times: Vec<f64>,
    pub tap_lat_sign: Vec<f64>,
    pub end_pos: Vec3,
    pub end_vel: Vec3,
}

/// C1-continuous cubic Hermite ball bridge segment in pod-local glTF space.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct HermiteSeg {
    pub t0: f64,
    pub t1: f64,
    pub p0: Vec3,
    pub v0: Vec3,
    pub p1: Vec3,
    pub v1: Vec3,
    pub is_ground: bool,
}

/// Airborne cross-in parabola targeting an aerial first contact (e.g. overhead kick).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct AerialCrossPlan {
    pub t_end: f64,
    pub origin: Vec3,
    pub target: Vec3,
    pub vy0: f64,
    pub g_eff: f64,
}

/// Dispossession ball plan (tackle steal or foul loose ball rollout).
#[derive(Debug, Clone)]
pub struct DispossessionBallPlan {
    pub kind: DispossessionKind,
    pub t_approach: f64,
    pub t_steal: f64,
    pub approach_bridge: Option<HermiteSeg>,
    pub steal_pos: Vec3,
    pub roll_dir_x: f64,
    pub roll_dir_z: f64,
    pub roll_speed: f64,
    pub decel: f64,
}

/// Post-Segment-1 damped bounce and turf-friction rollout continuation.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PostSeg1BallPlan {
    pub t_start: f64,
    pub pos0: Vec3,
    pub vel0: Vec3,
    pub decel: f64,
}

/// High-level unified pod ball trajectory mode.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PodBallMode {
    Dispossessed,
    AerialCross,
    PossessionHermite,
    ClipDirect,
}

/// Unified per-pod ball plan produced by Pass 3 of `ResolvedDuelRuntime::build`.
#[derive(Debug, Clone)]
pub struct PodBallPlan {
    pub mode: PodBallMode,
    pub approach_sec: f64,
    pub approach_dribble: Option<ApproachDribblePlan>,
    pub hermite_segs: Vec<HermiteSeg>,
    pub t_bridge_start: f64,
    pub t_contact_world: f64,
    pub aerial_cross: Option<AerialCrossPlan>,
    pub dispossession: Option<DispossessionBallPlan>,
    pub post_seg1: Option<PostSeg1BallPlan>,
    pub seg1_out_side_spin: f64,
    pub seg1_last_contact_world_t: f64,
}

/// Single-frame ball evaluation output prior to collision coupling and opacity fade.
#[derive(Debug, Clone, Copy)]
pub struct PodBallEval {
    pub pos: Option<Vec3>,
    pub flash: f64,
    pub attacker_control_weight: f64,
    pub side_spin_rad_per_sec: f64,
}

/// Evaluates stride-synced approach dribble position and velocity `(pos, vel)` at time `t`.
pub fn evaluate_approach_dribble(plan: &ApproachDribblePlan, t: f64) -> (Vec3, Vec3) {
    let ct = t.clamp(0.0, plan.duration_sec.max(0.0));
    let d_touch = 0.40;
    if plan.carrier_speed < 0.15 || plan.tap_times.len() < 2 {
        return (
            [plan.start_hips_x + plan.dir_x * d_touch, BALL_RADIUS, plan.start_hips_z + plan.dir_z * d_touch],
            [0.0, 0.0, 0.0],
        );
    }
    let mut k = 0usize;
    while k < plan.tap_times.len() - 2 && ct > plan.tap_times[k + 1] {
        k += 1;
    }
    let (t_a, t_b) = (plan.tap_times[k], plan.tap_times[k + 1]);
    let dt = (t_b - t_a).max(1e-4);
    let u = (ct - t_a).clamp(0.0, dt);
    let a_drag = STAGE_TURF_DECEL.min((0.38 * plan.carrier_speed) / dt.max(0.22));
    let v_tap = plan.carrier_speed + 0.5 * a_drag * dt;
    let s = plan.carrier_speed * t_a + d_touch + v_tap * u - 0.5 * a_drag * u * u;
    let v_now = (v_tap - a_drag * u).max(0.75 * plan.carrier_speed);
    let (lat_x, lat_z) = (plan.dir_z, -plan.dir_x);
    let sign = plan.tap_lat_sign.get(k).copied().unwrap_or(1.0);
    let lat_off = ((u / dt) * PI).sin() * 0.045 * sign;
    (
        [plan.start_hips_x + plan.dir_x * s + lat_x * lat_off, BALL_RADIUS, plan.start_hips_z + plan.dir_z * s + lat_z * lat_off],
        [plan.dir_x * v_now, 0.0, plan.dir_z * v_now],
    )
}

/// Evaluates a C1 cubic Hermite ball bridge segment at timestamp `t`.
pub fn evaluate_hermite_seg(seg: &HermiteSeg, t: f64) -> Vec3 {
    let dt = (seg.t1 - seg.t0).max(1e-5);
    let u = ((t - seg.t0) / dt).clamp(0.0, 1.0);
    let (u2, u3) = (u * u, u * u * u);
    let (h00, h10, h01, h11) = (2.0 * u3 - 3.0 * u2 + 1.0, u3 - 2.0 * u2 + u, -2.0 * u3 + 3.0 * u2, u3 - u2);
    let x = h00 * seg.p0[0] + h01 * seg.p1[0] + h10 * seg.v0[0] * dt + h11 * seg.v1[0] * dt;
    let z = h00 * seg.p0[2] + h01 * seg.p1[2] + h10 * seg.v0[2] * dt + h11 * seg.v1[2] * dt;
    let y = if seg.is_ground {
        BALL_RADIUS + (seg.p1[1] - BALL_RADIUS) * smoothstep01((u - 0.72) / 0.28)
    } else {
        (h00 * seg.p0[1] + h01 * seg.p1[1] + h10 * seg.v0[1] * dt + h11 * seg.v1[1] * dt).max(BALL_RADIUS)
    };
    [x, y, z]
}

/// Builds a minimum-acceleration C1 arrival Hermite segment preserving entry velocity `v0` without reversing.
pub fn make_optimal_arrival_hermite(t0: f64, t1: f64, p0: Vec3, v0: Vec3, p1: Vec3) -> HermiteSeg {
    let dt = (t1 - t0).max(1.0 / STAGE_FPS);
    let (avg_vx, avg_vz) = ((p1[0] - p0[0]) / dt, (p1[2] - p0[2]) / dt);
    let (cand_vx, cand_vz) = (2.0 * avg_vx - v0[0], 2.0 * avg_vz - v0[2]);
    let (v1x, v1z) = if cand_vx * avg_vx + cand_vz * avg_vz >= 0.0 {
        (cand_vx, cand_vz)
    } else {
        (avg_vx * 0.35, avg_vz * 0.35)
    };
    let is_ground = p0[1] <= 0.24 && p1[1] <= 0.24;
    HermiteSeg {
        t0, t1, p0, v0: [v0[0], 0.0, v0[2]], p1,
        v1: [v1x, if is_ground { 0.0 } else { (p1[1] - p0[1]) / dt }, v1z],
        is_ground,
    }
}

/// Evaluates radial pod-local boundary fade opacity (`4.8m..6.0m` from pod origin `(0, 0)`).
pub fn evaluate_ball_opacity(pos: Vec3) -> f64 {
    let r = pos[0].hypot(pos[2]);
    1.0 - smoothstep01((r - STAGE_BALL_FADE_START_R) / (STAGE_BALL_FADE_END_R - STAGE_BALL_FADE_START_R))
}

/// Evaluates damped vertical bounce and turf rolling rollout after Segment 1 finishes.
pub fn eval_post_seg1_ball(plan: &PostSeg1BallPlan, t: f64) -> Vec3 {
    let dt = (t - plan.t_start).max(0.0);
    let v_horiz = plan.vel0[0].hypot(plan.vel0[2]);
    let is_ground = plan.pos0[1] <= 0.22 && plan.vel0[1].abs() <= 0.15;
    let (by, settle_raw) = eval_damped_bounce(plan.pos0[1], if is_ground { 0.0 } else { plan.vel0[1] }, dt);
    let settle_t = if is_ground { 0.0 } else { settle_raw };
    let dist_scale = if v_horiz > 0.01 && dt > settle_t {
        let t_eff = (dt - settle_t).min(v_horiz / plan.decel.max(0.1));
        settle_t + t_eff - 0.5 * (plan.decel / v_horiz) * t_eff * t_eff
    } else {
        dt
    };
    [plan.pos0[0] + plan.vel0[0] * dist_scale, by, plan.pos0[2] + plan.vel0[2] * dist_scale]
}

/// Evaluates the unified [`PodBallPlan`] at timestamp `t` in pod-local coordinates.
pub fn evaluate_pod_ball(
    plan: Option<&PodBallPlan>,
    t: f64,
    att_eval: Option<&EvaluatedSegment>,
    att_seg_idx: usize,
) -> PodBallEval {
    let Some(plan) = plan else {
        return PodBallEval {
            pos: att_eval.and_then(|e| e.ball_world),
            flash: att_eval.map_or(0.0, |e| e.contact_flash),
            attacker_control_weight: if att_eval.is_some_and(|e| e.ball_world.is_some()) { 1.0 } else { 0.0 },
            side_spin_rad_per_sec: 0.0,
        };
    };
    let active_spin = if t >= plan.seg1_last_contact_world_t { plan.seg1_out_side_spin } else { 0.0 };
    if plan.mode == PodBallMode::Dispossessed {
        if let Some(dp) = plan.dispossession.as_ref() {
            if let Some(drib) = plan.approach_dribble.as_ref().filter(|_| t <= plan.approach_sec) {
                return PodBallEval { pos: Some(evaluate_approach_dribble(drib, t).0), flash: 0.0, attacker_control_weight: 1.0, side_spin_rad_per_sec: 0.0 };
            }
            let flash = (1.0 - (t - dp.t_steal).abs() / (4.0 / STAGE_FPS)).max(0.0);
            if t < dp.t_steal {
                if let Some(br) = dp.approach_bridge.as_ref() {
                    let u = ((t - br.t0) / (br.t1 - br.t0).max(1e-5)).clamp(0.0, 1.0);
                    return PodBallEval {
                        pos: Some(evaluate_hermite_seg(br, t)),
                        flash,
                        attacker_control_weight: 1.0 - smoothstep01(u),
                        side_spin_rad_per_sec: 0.0,
                    };
                }
            }
            let tau = (t - dp.t_steal).max(0.0);
            let t_eff = tau.min(dp.roll_speed / dp.decel.max(0.1));
            let dist = dp.roll_speed * t_eff - 0.5 * dp.decel * t_eff * t_eff;
            return PodBallEval {
                pos: Some([dp.steal_pos[0] + dp.roll_dir_x * dist, BALL_RADIUS, dp.steal_pos[2] + dp.roll_dir_z * dist]),
                flash, attacker_control_weight: 0.0, side_spin_rad_per_sec: 0.0,
            };
        }
    }
    if plan.mode == PodBallMode::AerialCross {
        if let Some(ac) = plan.aerial_cross.as_ref().filter(|ac| t < ac.t_end) {
            let ct = t.clamp(0.0, ac.t_end);
            let u = if ac.t_end > 1e-4 { ct / ac.t_end } else { 1.0 };
            let y = (ac.origin[1] + ac.vy0 * ct - 0.5 * ac.g_eff * ct * ct).max(BALL_RADIUS);
            return PodBallEval {
                pos: Some([ac.origin[0] + (ac.target[0] - ac.origin[0]) * u, y, ac.origin[2] + (ac.target[2] - ac.origin[2]) * u]),
                flash: att_eval.map_or(0.0, |e| e.contact_flash), attacker_control_weight: 0.0, side_spin_rad_per_sec: 0.0,
            };
        }
    }
    if plan.mode == PodBallMode::PossessionHermite {
        if let Some(drib) = plan.approach_dribble.as_ref().filter(|_| t <= plan.t_bridge_start) {
            return PodBallEval { pos: Some(evaluate_approach_dribble(drib, t).0), flash: 0.0, attacker_control_weight: 1.0, side_spin_rad_per_sec: 0.0 };
        }
        if !plan.hermite_segs.is_empty() && t <= plan.t_contact_world {
            let mut h_seg = &plan.hermite_segs[0];
            for s in &plan.hermite_segs { if t >= s.t0 { h_seg = s; } }
            return PodBallEval { pos: Some(evaluate_hermite_seg(h_seg, t)), flash: att_eval.map_or(0.0, |e| e.contact_flash), attacker_control_weight: 1.0, side_spin_rad_per_sec: 0.0 };
        }
    }
    if plan.mode == PodBallMode::ClipDirect && t < plan.approach_sec {
        if let Some(drib) = plan.approach_dribble.as_ref() {
            return PodBallEval { pos: Some(evaluate_approach_dribble(drib, t).0), flash: 0.0, attacker_control_weight: 1.0, side_spin_rad_per_sec: 0.0 };
        }
    }
    if let Some(ps1) = plan.post_seg1.as_ref().filter(|ps1| t > ps1.t_start + 1e-4 || att_seg_idx >= 2) {
        return PodBallEval { pos: Some(eval_post_seg1_ball(ps1, t)), flash: 0.0, attacker_control_weight: 0.0, side_spin_rad_per_sec: active_spin };
    }
    if let Some(ev) = att_eval.filter(|e| e.ball_from_clip && e.ball_world.is_some()) {
        return PodBallEval { pos: ev.ball_world, flash: ev.contact_flash, attacker_control_weight: 1.0, side_spin_rad_per_sec: active_spin };
    }
    if let Some(ps1) = plan.post_seg1.as_ref() {
        return PodBallEval { pos: Some(eval_post_seg1_ball(ps1, t)), flash: 0.0, attacker_control_weight: 0.0, side_spin_rad_per_sec: 0.0 };
    }
    PodBallEval { pos: None, flash: 0.0, attacker_control_weight: 0.0, side_spin_rad_per_sec: 0.0 }
}
