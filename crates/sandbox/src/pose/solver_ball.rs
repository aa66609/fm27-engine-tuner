//! 3-phase native FM27 ballistic ball trajectory solver (pre-contact, inter-contact, post-contact).

use super::math3d::{BALL_RADIUS, GRAVITY, TURF_DECEL, Vec3};
use super::solver_cache::{
    CachedContactPoint, EstimatedBallKind, EstimatedBallMeta, GkPuntDropPlan,
    resolve_held_ball_for_pose,
};
use super::solver_rig::{SolvedPoseSi, SolverRig, mirror_contact_node_name};
use super::spline::{eval_damped_bounce, eval_spline_vec2, native_vel_si, smoothstep};
use crate::sianim::AnimClipData;

pub(crate) struct BallEvalOutput {
    pub active_contact_node: Option<String>,
    pub contact_flash: f64,
    pub ball_pos_si: Vec3,
    pub ripple_pos_si: Option<Vec3>,
}

pub(crate) struct BallEvalContext<'a> {
    pub rig: &'a SolverRig,
    pub clip: &'a AnimClipData,
    pub pose: &'a SolvedPoseSi,
    pub c_pts: &'a [CachedContactPoint],
    pub gk_plan: Option<&'a GkPuntDropPlan>,
    pub frame: f64,
    pub mirror: bool,
    pub root_motion: bool,
}

struct PhaseState<'a> {
    ctx: &'a BallEvalContext<'a>,
    t: f64,
    clip_off: [f64; 2],
    v_in: Vec3,
    is_synth_aerial: bool,
    v_out: Vec3,
    last_primary_aid: u32,
}

fn contact_clip_world(st: &PhaseState<'_>, node: &str) -> Vec3 {
    let p = st.ctx.pose;
    let root = (p.root_cur_si_pos, p.root_cur_si_q);
    match st.ctx.rig.resolve_contact_world_si(node, st.ctx.mirror, &p.si_pos, &p.si_rot, root) {
        Some(pt) => [pt[0] + st.clip_off[0], pt[1] + st.clip_off[1], pt[2].max(BALL_RADIUS)],
        None => [p.hips_pos[0] + st.clip_off[0], p.hips_pos[1] + st.clip_off[1] + 0.35, BALL_RADIUS],
    }
}

fn push_outside_torso(xy: &mut [f64; 2], center: [f64; 2], min_r: f64, env: f64, root_yaw: f64) {
    let (dx, dy) = (xy[0] - center[0], xy[1] - center[1]);
    let dist = dx.hypot(dy);
    if dist < min_r {
        let (nx, ny) = if dist > 1e-4 { (dx / dist, dy / dist) } else { (root_yaw.sin(), -root_yaw.cos()) };
        let shift = (min_r - dist) * env;
        xy[0] += nx * shift;
        xy[1] += ny * shift;
    }
}

fn apply_torso_clearance(st: &PhaseState<'_>, xy: &mut [f64; 2], z: f64, env: f64, interp_spine: bool) {
    let p = st.ctx.pose;
    let to_c = |v: Vec3| [v[0] + st.clip_off[0], v[1] + st.clip_off[1], v[2]];
    let hip_w = to_c(p.hips_pos);
    let sp2_w = to_c(p.si_pos.get("Character_Spine2").copied().unwrap_or(p.hips_pos));
    let sp3_w = to_c(p.si_pos.get("Character_Spine3").copied().unwrap_or(sp2_w));
    if interp_spine {
        let frac = ((z - hip_w[2]) / (sp3_w[2] - hip_w[2]).max(0.15)).clamp(0.0, 1.0);
        push_outside_torso(xy, [hip_w[0] + (sp3_w[0] - hip_w[0]) * frac, hip_w[1] + (sp3_w[1] - hip_w[1]) * frac], 0.36, env, p.root_yaw);
    } else {
        push_outside_torso(xy, [sp3_w[0], sp3_w[1]], 0.36, env, p.root_yaw);
    }
    push_outside_torso(xy, [sp2_w[0], sp2_w[1]], 0.36, env, p.root_yaw);
    push_outside_torso(xy, [hip_w[0], hip_w[1]], 0.36, env, p.root_yaw);
}

fn is_stop_or_stand_path(path: &str) -> bool {
    let low = path.to_ascii_lowercase();
    ["stop", "stand", "turn", "control", "tackle", "drag_back", "fake_pass", "ball_rolls"]
        .iter()
        .any(|kw| low.contains(kw))
}

fn infer_velocities(ctx: &BallEvalContext<'_>, last_primary_aid: u32) -> (Vec3, bool, Vec3) {
    let (first, last) = (&ctx.c_pts[0], &ctx.c_pts[ctx.c_pts.len() - 1]);
    let is_held_pre = matches!(first.action_id, 14 | 15 | 16 | 17 | 18);
    let is_first_gk_save = (19..=25).contains(&first.action_id) || first.action_id == 45;
    let is_gk_catch = matches!(last_primary_aid, 19 | 20);
    let is_last_gk_save = (19..=25).contains(&last_primary_aid) || last_primary_aid == 45;

    let mut is_synth_aerial = false;
    let v_in = if ctx.clip.ball.in_speed > 0.0 {
        native_vel_si(ctx.clip.ball.in_speed, ctx.clip.ball.in_dir_deg, ctx.clip.ball.in_elev_deg, ctx.mirror)
    } else if is_first_gk_save {
        is_synth_aerial = true;
        [0.0, -14.0, 0.0]
    } else if first.pos_si[2] > 0.35 && !is_held_pre && first.action_id != 7 {
        is_synth_aerial = true;
        [0.0, -6.0, 0.0]
    } else {
        [0.0, 0.0, 0.0]
    };

    let mut v_out = [0.0, 0.0, 0.0];
    if ctx.clip.ball.out_speed > 0.0 {
        v_out = native_vel_si(ctx.clip.ball.out_speed, ctx.clip.ball.out_dir_deg, ctx.clip.ball.out_elev_deg, ctx.mirror);
    } else if last_primary_aid == 25 {
        v_out = v_in;
    } else if is_last_gk_save && !is_gk_catch {
        let side_x = if last.node_name.contains("left") { -2.5 } else { 2.5 };
        v_out = [if ctx.mirror { -side_x } else { side_x }, 6.0, 1.2];
    } else if !is_gk_catch && !matches!(last_primary_aid, 13 | 14 | 8 | 15) && ctx.c_pts.len() >= 2
        && !is_stop_or_stand_path(&ctx.clip.path) && ctx.clip.total_frames > last.frame + 2
    {
        let f_post = ctx.clip.total_frames.min(last.frame + 18);
        let r_at_l = eval_spline_vec2(ctx.clip.tracks.get(&8), f64::from(last.frame), ctx.rig.bk2(8));
        let r_at_p = eval_spline_vec2(ctx.clip.tracks.get(&8), f64::from(f_post), ctx.rig.bk2(8));
        let dt_post = (f64::from(f_post - last.frame) / 60.0).max(1.0 / 60.0);
        if (r_at_p[0] - r_at_l[0]).hypot(r_at_p[1] - r_at_l[1]) / dt_post > 1.0 {
            let prev = &ctx.c_pts[ctx.c_pts.len() - 2];
            let dt_last = (last.t - prev.t).max(0.1);
            v_out = [(last.pos_si[0] - prev.pos_si[0]) / dt_last, (last.pos_si[1] - prev.pos_si[1]) / dt_last, 0.0];
        }
    }
    (v_in, is_synth_aerial, v_out)
}

pub(crate) fn evaluate_ball_trajectory(ctx: &BallEvalContext<'_>) -> BallEvalOutput {
    let (first, last) = (&ctx.c_pts[0], &ctx.c_pts[ctx.c_pts.len() - 1]);
    let (nearest, nearest_dist) = ctx
        .c_pts
        .iter()
        .map(|c| (c, (ctx.frame - f64::from(c.frame)).abs()))
        .min_by(|a, b| a.1.total_cmp(&b.1))
        .unwrap_or((first, 0.0));
    let active_contact_node = if nearest_dist <= 6.0 {
        let raw_lbl = if !nearest.node_name.is_empty() { &nearest.node_name } else { &nearest.action_name };
        Some(if ctx.mirror { mirror_contact_node_name(raw_lbl) } else { raw_lbl.to_string() })
    } else {
        None
    };
    let contact_flash = if nearest_dist <= 4.0 { (1.0 - nearest_dist / 4.0).max(0.0) } else { 0.0 };
    let last_primary_aid = ctx.c_pts.iter().rev().find(|c| c.action_id != 46 && c.action_id != 0).map(|c| c.action_id).unwrap_or(last.action_id);

    let (v_in, is_synth_aerial, v_out) = infer_velocities(ctx, last_primary_aid);
    let root_delta = [ctx.pose.rcx - ctx.pose.r0x, ctx.pose.rcy - ctx.pose.r0y];
    let st = PhaseState {
        ctx,
        t: ctx.frame / 60.0,
        clip_off: if ctx.root_motion { [0.0, 0.0] } else { root_delta },
        v_in, is_synth_aerial, v_out, last_primary_aid,
    };

    let ball_clip_si = if ctx.frame < f64::from(first.frame) {
        eval_pre_contact(&st, first)
    } else if ctx.frame <= f64::from(last.frame) && ctx.c_pts.len() > 1 {
        eval_inter_contact(&st)
    } else {
        eval_post_contact(&st, last)
    };
    let ball_pos_si = if ctx.root_motion {
        ball_clip_si
    } else {
        [ball_clip_si[0] - root_delta[0], ball_clip_si[1] - root_delta[1], ball_clip_si[2]]
    };
    let ripple_pos_si = ctx.c_pts.iter().rev()
        .find(|c| ctx.frame >= f64::from(c.frame) && ctx.frame - f64::from(c.frame) <= 18.0)
        .map(|c| if ctx.root_motion { c.pos_si } else { [c.pos_si[0] - c.root_delta[0], c.pos_si[1] - c.root_delta[1], c.pos_si[2]] });
    BallEvalOutput { active_contact_node, contact_flash, ball_pos_si, ripple_pos_si }
}

fn lerp_ball(a: Vec3, b: Vec3, w: f64) -> Vec3 {
    [a[0] + (b[0] - a[0]) * w, a[1] + (b[1] - a[1]) * w, (a[2] + (b[2] - a[2]) * w).max(BALL_RADIUS)]
}

fn eval_pre_contact(st: &PhaseState<'_>, first: &CachedContactPoint) -> Vec3 {
    let dt = first.t - st.t;
    if matches!(first.action_id, 14 | 15 | 16 | 17 | 18) {
        let pref = first.node_name.contains("hand").then_some(first.node_name.as_str());
        let held = resolve_held_ball_for_pose(st.ctx.rig, st.ctx.pose, st.ctx.mirror, pref, first.pos_si, st.clip_off);
        if dt < 0.08 {
            if let Some(hand_name) = pref {
                return lerp_ball(held, contact_clip_world(st, hand_name), 1.0 - dt / 0.08);
            }
        }
        return held;
    }
    if let Some(plan) = st.ctx.gk_plan {
        let drop_dur = first.t - plan.t_drop;
        if drop_dur <= 1e-4 || st.t <= plan.t_drop {
            return resolve_held_ball_for_pose(st.ctx.rig, st.ctx.pose, st.ctx.mirror, Some(plan.carry_hand), first.pos_si, st.clip_off);
        }
        let (tau, u) = (st.t - plan.t_drop, (st.t - plan.t_drop) / drop_dur);
        let vz = (first.pos_si[2] - plan.p_drop_si[2]) / drop_dur + 0.5 * GRAVITY * drop_dur;
        return [
            plan.p_drop_si[0] + (first.pos_si[0] - plan.p_drop_si[0]) * u,
            plan.p_drop_si[1] + (first.pos_si[1] - plan.p_drop_si[1]) * u,
            (plan.p_drop_si[2] + vz * tau - 0.5 * GRAVITY * tau * tau).max(BALL_RADIUS),
        ];
    }
    if st.v_in == [0.0, 0.0, 0.0] {
        return first.pos_si;
    }
    let z0 = first.pos_si[2];
    let bz = if z0 <= 0.24 && st.ctx.clip.ball.in_elev_deg == 0.0 && !st.is_synth_aerial {
        z0
    } else {
        let total_t = first.t.max(1.0 / 60.0);
        let z_free = z0 - st.v_in[2] * total_t - 0.5 * GRAVITY * total_t * total_t;
        if !st.is_synth_aerial && z_free >= BALL_RADIUS {
            (z0 - st.v_in[2] * dt - 0.5 * GRAVITY * dt * dt).max(BALL_RADIUS)
        } else {
            let g_eff = if total_t > 1.2 { GRAVITY * (1.2 / total_t) } else { GRAVITY };
            let vz_launch = (z0 - BALL_RADIUS) / total_t + 0.5 * g_eff * total_t;
            (BALL_RADIUS + vz_launch * st.t - 0.5 * g_eff * st.t * st.t).max(BALL_RADIUS)
        }
    };
    [first.pos_si[0] - st.v_in[0] * dt, first.pos_si[1] - st.v_in[1] * dt, bz]
}

fn eval_inter_contact(st: &PhaseState<'_>) -> Vec3 {
    let c_pts = st.ctx.c_pts;
    let mut k = 0usize;
    while k < c_pts.len() - 2 && st.ctx.frame > f64::from(c_pts[k + 1].frame) {
        k += 1;
    }
    let (a, b) = (&c_pts[k], &c_pts[k + 1]);
    let dt_seg = b.t - a.t;
    if dt_seg <= 1e-5 {
        return b.pos_si;
    }
    let tau = (st.t - a.t).clamp(0.0, dt_seg);
    if matches!(a.action_id, 19 | 20 | 13) && matches!(b.action_id, 17 | 18 | 7 | 14 | 15 | 16) {
        let pref = if b.node_name.contains("hand") { Some(b.node_name.as_str()) } else if a.node_name.contains("hand") { Some(a.node_name.as_str()) } else { None };
        let carry = resolve_held_ball_for_pose(st.ctx.rig, st.ctx.pose, st.ctx.mirror, pref, b.pos_si, st.clip_off);
        if tau < 0.06 && a.node_name.contains("hand") {
            return lerp_ball(contact_clip_world(st, &a.node_name), carry, tau / 0.06);
        }
        if dt_seg - tau < 0.06 && b.node_name.contains("hand") {
            return lerp_ball(carry, contact_clip_world(st, &b.node_name), 1.0 - (dt_seg - tau) / 0.06);
        }
        return carry;
    }

    let u = tau / dt_seg;
    let is_ground = a.pos_si[2] <= 0.24 && b.pos_si[2] <= 0.24;
    let u_h = if is_ground && dt_seg > 0.08 { u + 0.18 * u * (1.0 - u) } else { u };
    let mut xy = [a.pos_si[0] + (b.pos_si[0] - a.pos_si[0]) * u_h, a.pos_si[1] + (b.pos_si[1] - a.pos_si[1]) * u_h];
    let bz = if is_ground {
        (a.pos_si[2] + (b.pos_si[2] - a.pos_si[2]) * u).max(BALL_RADIUS)
    } else {
        let g_eff = if dt_seg > 0.8 { GRAVITY * (0.8 / dt_seg) } else { GRAVITY };
        let vz0 = (b.pos_si[2] - a.pos_si[2]) / dt_seg + 0.5 * g_eff * dt_seg;
        let z = (a.pos_si[2] + vz0 * tau - 0.5 * g_eff * tau * tau).max(BALL_RADIUS);
        if a.pos_si[2].max(b.pos_si[2]) > 0.28 && (0.16..=1.54).contains(&z) {
            let env = smoothstep(0.0, 0.10, u) * smoothstep(0.0, 0.10, 1.0 - u)
                * smoothstep(0.16, 0.26, z) * (1.0 - smoothstep(1.44, 1.54, z));
            if env > 1e-4 {
                apply_torso_clearance(st, &mut xy, z, env, true);
            }
        }
        z
    };
    [xy[0], xy[1], bz]
}

fn eval_post_contact(st: &PhaseState<'_>, last: &CachedContactPoint) -> Vec3 {
    let dt = (st.t - last.t).max(0.0);
    let aid = st.last_primary_aid;
    if aid == 13 && !last.node_name.contains("hand") {
        let hand = if last.node_name.contains("left") { "left_hand" } else { "right_hand_temp" };
        let hands = resolve_held_ball_for_pose(st.ctx.rig, st.ctx.pose, st.ctx.mirror, Some(hand), last.pos_si, st.clip_off);
        if dt >= 0.45 {
            return hands;
        }
        let u = dt / 0.45;
        let sp2 = st.ctx.pose.si_pos.get("Character_Spine2").copied().unwrap_or(st.ctx.pose.hips_pos);
        let (mut ox, mut oy) = ((hands[0] + last.pos_si[0]) * 0.5 - (sp2[0] + st.clip_off[0]), (hands[1] + last.pos_si[1]) * 0.5 - (sp2[1] + st.clip_off[1]));
        let olen = ox.hypot(oy);
        if olen > 1e-4 { ox /= olen; oy /= olen; } else { ox = -st.ctx.pose.root_yaw.sin(); oy = st.ctx.pose.root_yaw.cos(); }
        let push = 0.30 * (u * std::f64::consts::PI).sin();
        let vz = (hands[2] - last.pos_si[2]) / 0.45 + 0.5 * GRAVITY * 0.45;
        return [last.pos_si[0] + (hands[0] - last.pos_si[0]) * u + ox * push, last.pos_si[1] + (hands[1] - last.pos_si[1]) * u + oy * push, (last.pos_si[2] + vz * dt - 0.5 * GRAVITY * dt * dt).max(BALL_RADIUS)];
    }
    if matches!(aid, 19 | 20 | 13) {
        let pref = last.node_name.contains("hand").then_some(last.node_name.as_str());
        let hands = resolve_held_ball_for_pose(st.ctx.rig, st.ctx.pose, st.ctx.mirror, pref, last.pos_si, st.clip_off);
        if dt < 0.08 {
            if let Some(hand_name) = pref {
                return lerp_ball(contact_clip_world(st, hand_name), hands, dt / 0.08);
            }
        } else if pref.is_none() && dt < 0.1 {
            return lerp_ball(last.pos_si, hands, dt / 0.1);
        }
        return hands;
    }
    if matches!(aid, 14 | 8) {
        return [last.pos_si[0], last.pos_si[1], eval_damped_bounce(last.pos_si[2], 0.0, dt).0];
    }
    if aid == 15 {
        return [last.pos_si[0] + st.v_out[0] * dt, last.pos_si[1] + st.v_out[1] * dt, eval_damped_bounce(last.pos_si[2], 0.0, dt).0];
    }

    let v_horiz = st.v_out[0].hypot(st.v_out[1]);
    let is_ground = last.pos_si[2] <= 0.22 && st.v_out[2].abs() <= 0.15;
    let (bz, settle_time) = eval_damped_bounce(last.pos_si[2], if is_ground { 0.0 } else { st.v_out[2] }, dt);
    let settle_t = if is_ground { 0.0 } else { settle_time };
    let (dist_scale, t_curve) = if v_horiz > 0.01 && dt > settle_t {
        let t_eff = (dt - settle_t).min(v_horiz / TURF_DECEL);
        (settle_t + t_eff - 0.5 * (TURF_DECEL / v_horiz) * t_eff * t_eff, settle_t + t_eff)
    } else {
        (dt, dt)
    };
    let mut xy = [last.pos_si[0] + st.v_out[0] * dist_scale, last.pos_si[1] + st.v_out[1] * dist_scale];
    let side_spin = st.ctx.clip.ball.out_side_spin * if st.ctx.mirror { -1.0 } else { 1.0 };
    if side_spin != 0.0 && v_horiz > 3.0 {
        let curve = (side_spin * 0.12).clamp(-6.0, 6.0);
        xy[0] += 0.5 * curve * (-st.v_out[1] / v_horiz) * t_curve * t_curve;
        xy[1] += 0.5 * curve * (st.v_out[0] / v_horiz) * t_curve * t_curve;
    }
    if dt > 0.0 && dt < 0.35 && last.pos_si[2] > 0.30 && st.v_out[2] > 2.0 && (0.25..=1.45).contains(&bz) {
        let env = smoothstep(0.0, 0.03, dt) * (1.0 - smoothstep(0.22, 0.35, dt));
        apply_torso_clearance(st, &mut xy, bz, env, false);
    }
    [xy[0], xy[1], bz]
}

pub(crate) fn evaluate_estimated_ball_si(
    rig: &SolverRig,
    pose: &SolvedPoseSi,
    meta: EstimatedBallMeta,
    frame: f64,
    total_frames: u32,
    mirror: bool,
    root_motion: bool,
) -> Vec3 {
    let (sy, cy) = pose.root_yaw.sin_cos();
    let (fwd_x, fwd_y, rgt_x, rgt_y) = (-sy, cy, cy, sy);
    match meta.kind {
        EstimatedBallKind::HandHold => {
            let anchor = [pose.hips_pos[0] + fwd_x * 0.25, pose.hips_pos[1] + fwd_y * 0.25, pose.hips_pos[2] + 0.15];
            return resolve_held_ball_for_pose(rig, pose, mirror, Some("right_hand_temp"), anchor, [0.0, 0.0]);
        }
        EstimatedBallKind::Header => {
            let hd = pose.si_pos.get("Character_Head").copied().unwrap_or([pose.hips_pos[0], pose.hips_pos[1], 1.65]);
            return [hd[0] + fwd_x * 0.24, hd[1] + fwd_y * 0.24, (hd[2] + 0.10).max(BALL_RADIUS)];
        }
        EstimatedBallKind::GkDive => {
            let u = (frame / f64::from(total_frames.max(1))).clamp(0.0, 1.0);
            let lh = pose.si_pos.get("Character_LeftHand").copied().unwrap_or(pose.hips_pos);
            let rh = pose.si_pos.get("Character_RightHand").copied().unwrap_or(pose.hips_pos);
            let hc = [(lh[0] + rh[0]) * 0.5, (lh[1] + rh[1]) * 0.5, ((lh[2] + rh[2]) * 0.5).max(0.55)];
            let d = (0.48 - u) * 7.0;
            return [hc[0] + fwd_x * d, hc[1] + fwd_y * d, (hc[2] + 0.18).max(BALL_RADIUS)];
        }
        EstimatedBallKind::FootDribble => {}
    }
    if !meta.is_moving {
        if root_motion { return meta.stationary_anchor_si; }
        return [meta.stationary_anchor_si[0] - (pose.rcx - pose.r0x), meta.stationary_anchor_si[1] - (pose.rcy - pose.r0y), BALL_RADIUS];
    }
    let mut bx = pose.hips_pos[0] + fwd_x * 0.44;
    let mut by = pose.hips_pos[1] + fwd_y * 0.44;
    if let (Some(&lt), Some(&rt)) = (pose.si_pos.get("Character_LeftToeBase"), pose.si_pos.get("Character_RightToeBase")) {
        let l_fwd = (lt[0] - pose.hips_pos[0]) * fwd_x + (lt[1] - pose.hips_pos[1]) * fwd_y;
        let r_fwd = (rt[0] - pose.hips_pos[0]) * fwd_x + (rt[1] - pose.hips_pos[1]) * fwd_y;
        let w_r = smoothstep(-0.18, 0.18, r_fwd - l_fwd);
        let (lx, ly) = (lt[0] + (rt[0] - lt[0]) * w_r, lt[1] + (rt[1] - lt[1]) * w_r);
        let lat = ((lx - pose.hips_pos[0]) * rgt_x + (ly - pose.hips_pos[1]) * rgt_y).clamp(-0.22, 0.22);
        let ext = (l_fwd.max(r_fwd) - 0.18).clamp(0.0, 0.16);
        (bx, by) = (bx + rgt_x * (lat * 0.35) + fwd_x * (ext * 0.45), by + rgt_y * (lat * 0.35) + fwd_y * (ext * 0.45));
        let min_r = BALL_RADIUS + 0.085;
        for foot in [lt, rt] {
            if foot[2] < 0.32 {
                let d = (bx - foot[0]).hypot(by - foot[1]);
                if d < min_r { let push = min_r - d; (bx, by) = (bx + fwd_x * push, by + fwd_y * push); }
            }
        }
    }
    [bx, by, BALL_RADIUS]
}
