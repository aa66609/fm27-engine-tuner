//! Pass 3 unified pod ball plan builders (`ApproachDribblePlan`, Dispossessed, AerialCross, PossessionHermite).

use super::choreography_types::{ActorSlot, DispossessionKind, DuelPod};
use super::duel::{DecisionBranch, DefenderOutcomeKind};
use super::stage_ball::{
    AerialCrossPlan, ApproachDribblePlan, DispossessionBallPlan, HermiteSeg, PodBallMode,
    PodBallPlan, PostSeg1BallPlan, evaluate_approach_dribble, evaluate_hermite_seg,
    make_optimal_arrival_hermite,
};
use super::stage_physics::{
    AttackerTrackSample, CylinderActorEntry, ResolvedActor, ResolvedSegment, STAGE_FPS,
    STAGE_TURF_DECEL, evaluate_actor_blended, evaluate_segment, sample_push_table,
};
use super::stage_physics_resolve::solve_pod_cylinder_separation;
use super::stage_pose::{rotate_xz, smoothstep01};
use crate::pose::{BALL_RADIUS, GRAVITY, SianimBallContactSummary, SianimPoseSolver, Vec3};

/// Builds a stride-detected Segment 0 approach dribble tap plan.
pub fn build_approach_dribble_plan(res: &ResolvedSegment, solver: Option<&SianimPoseSolver>) -> ApproachDribblePlan {
    let dur = res.seg.duration_sec.max(0.0);
    let start_ev = evaluate_segment(res, 0.0, solver, true, false);
    let carrier_speed = if res.use_velocity_translation { res.eff_vel_x.hypot(res.eff_vel_z) } else { 0.0 };
    let (dir_x, dir_z) = if carrier_speed > 0.15 {
        (res.eff_vel_x / carrier_speed, res.eff_vel_z / carrier_speed)
    } else {
        (res.desired_yaw_rad.sin(), res.desired_yaw_rad.cos())
    };
    let (mut tap_times, mut tap_lat_sign) = (vec![0.0], vec![1.0]);
    if carrier_speed >= 0.15 && dur > 0.05 {
        let mut detected: Vec<(f64, f64)> = Vec::new();
        if solver.is_some() && res.clip.is_some() {
            let step_dt = 2.0 / STAGE_FPS;
            let (mut p_l, mut p_r, mut pp_l, mut pp_r, mut last_t) =
                (f64::NEG_INFINITY, f64::NEG_INFINITY, f64::NEG_INFINITY, f64::NEG_INFINITY, 0.0);
            let mut st = step_dt;
            while st <= dur - 0.10 {
                let ev = evaluate_segment(res, st, solver, true, false);
                let Some(pose) = ev.solved_pose.as_ref() else { break; };
                if let (Some(hips), Some(lt), Some(rt)) = (
                    pose.get("Character_Hips"),
                    pose.get("Character_LeftToeBase").or_else(|| pose.get("Character_LeftFoot")),
                    pose.get("Character_RightToeBase").or_else(|| pose.get("Character_RightFoot")),
                ) {
                    let proj = |p: Vec3| {
                        let (wx, wz) = rotate_xz(p[0] - hips.pos[0], p[2] - hips.pos[2], ev.yaw_rad);
                        wx * dir_x + wz * dir_z
                    };
                    let (ld, rd) = (proj(lt.pos), proj(rt.pos));
                    if st - last_t >= 0.24 {
                        if p_l > pp_l && p_l > ld && p_l > 0.12 {
                            detected.push((st - step_dt, -1.0));
                            last_t = st - step_dt;
                        } else if p_r > pp_r && p_r > rd && p_r > 0.12 {
                            detected.push((st - step_dt, 1.0));
                            last_t = st - step_dt;
                        }
                    }
                    (pp_l, pp_r, p_l, p_r) = (p_l, p_r, ld, rd);
                }
                st += step_dt;
            }
        }
        if detected.is_empty() {
            let stride = (0.42 / res.playback_rate.max(0.55)).clamp(0.28, 0.50);
            let (mut tt, mut sign) = (stride, 1.0);
            while tt < dur - 0.12 {
                detected.push((tt, sign));
                sign = -sign;
                tt += stride;
            }
        }
        for (tt, sign) in detected {
            if tt > 0.08 && tt < dur - 0.06 {
                tap_times.push(tt);
                tap_lat_sign.push(sign);
            }
        }
        tap_times.push(dur);
        tap_lat_sign.push(-tap_lat_sign.last().copied().unwrap_or(1.0));
    } else if dur > 0.0 {
        tap_times.push(dur);
        tap_lat_sign.push(1.0);
    }
    let mut plan = ApproachDribblePlan {
        start_hips_x: start_ev.hips_world_x, start_hips_z: start_ev.hips_world_z,
        dir_x, dir_z, carrier_speed, duration_sec: dur, tap_times, tap_lat_sign,
        end_pos: [0.0; 3], end_vel: [0.0; 3],
    };
    let (ep, ev) = evaluate_approach_dribble(&plan, dur);
    plan.end_pos = ep;
    plan.end_vel = ev;
    plan
}

fn apply_att_push(att: &ResolvedActor, wt: f64, hips_xz: [f64; 2], mut pos: Vec3) -> Vec3 {
    let (px, pz) = sample_push_table(&att.collision_push_table, wt);
    if px.abs() > 1e-4 || pz.abs() > 1e-4 {
        let d_att = (pos[0] - hips_xz[0]).hypot(pos[2] - hips_xz[1]);
        let w = 1.0 - smoothstep01((d_att - 0.8) / 1.0);
        pos[0] += px * w;
        pos[2] += pz * w;
    }
    pos
}

fn build_post_seg1(
    att_actor: &ResolvedActor,
    active_seg: Option<&ResolvedSegment>,
    seg2: Option<&ResolvedSegment>,
    has_approach: bool,
    solver: Option<&SianimPoseSolver>,
) -> Option<PostSeg1BallPlan> {
    let seg = active_seg?;
    let sol = solver?;
    let cl = seg.clip.as_deref()?;
    let fps = if cl.fps > 0 { f64::from(cl.fps) } else { STAGE_FPS };
    let clip_dur = (f64::from(cl.total_frames.saturating_sub(1)) / fps).max(1.0 / fps);
    let next_start = if has_approach { seg2.map_or(seg.seg.start_sec + seg.seg.duration_sec, |s| s.seg.start_sec) } else { seg.seg.start_sec + seg.seg.duration_sec };
    let end_lt = clip_dur.min((next_start - seg.seg.start_sec).clamp(0.0, seg.seg.duration_sec.max(0.0)));
    if end_lt <= 1.0 / STAGE_FPS { return None; }
    let t_end = seg.seg.start_sec + end_lt;
    let ev_end = evaluate_segment(seg, end_lt, Some(sol), true, false);
    let p_end = apply_att_push(att_actor, t_end, [ev_end.hips_world_x, ev_end.hips_world_z], ev_end.ball_world?);
    let dt = 1.0 / STAGE_FPS;
    let ev_prev = evaluate_segment(seg, (end_lt - dt).max(0.0), Some(sol), true, false);
    let vel0 = ev_prev.ball_world.map_or([0.0; 3], |raw_pp| {
        let pp = apply_att_push(att_actor, (t_end - dt).max(0.0), [ev_prev.hips_world_x, ev_prev.hips_world_z], raw_pp);
        [(p_end[0] - pp[0]) * STAGE_FPS, (p_end[1] - pp[1]) * STAGE_FPS, (p_end[2] - pp[2]) * STAGE_FPS]
    });
    Some(PostSeg1BallPlan { t_start: t_end, pos0: p_end, vel0, decel: STAGE_TURF_DECEL })
}

fn resolve_steal_pos_and_roll(
    kind: DispossessionKind,
    tackler: Option<&ResolvedActor>,
    att_pos: [f64; 2],
    att_fwd: [f64; 2],
    cyl: &[CylinderActorEntry],
    t_steal: f64,
    approach_dribble: Option<&ApproachDribblePlan>,
    solver: Option<&SianimPoseSolver>,
) -> (Vec3, f64, f64, f64) {
    let (mut steal_pos, mut roll_dx, mut roll_dz, mut roll_spd) =
        ([att_pos[0] + att_fwd[0] * 0.40, BALL_RADIUS, att_pos[1] + att_fwd[1] * 0.40], att_fwd[0], att_fwd[1], 3.6);
    if kind == DispossessionKind::Steal {
        if let Some(tk) = tackler {
            let def_b = evaluate_actor_blended(tk, t_steal, solver, solver.is_some());
            let def_c = cyl.iter().find(|c| c.slot == tk.plan.slot);
            let (px, pz) = (def_c.map_or(0.0, |c| c.push_x), def_c.map_or(0.0, |c| c.push_z));
            let (mut fx, mut fz) = (def_b.hips_world_x + px + def_b.display_yaw.sin() * 0.35, def_b.hips_world_z + pz + def_b.display_yaw.cos() * 0.35);
            if let Some(pose) = def_b.pose_to_apply.as_ref() {
                let mut best_d = f64::INFINITY;
                for bn in ["Character_RightFoot", "Character_LeftFoot", "Character_RightToeBase", "Character_LeftToeBase"] {
                    if let Some(bp) = pose.get(bn) {
                        let (rx, rz) = rotate_xz(bp.pos[0], bp.pos[2], def_b.yaw_rad);
                        let (wx, wz) = (def_b.root_anchor_x + px + rx, def_b.root_anchor_z + pz + rz);
                        let d = (wx - att_pos[0]).hypot(wz - att_pos[1]);
                        if d < best_d { (best_d, fx, fz) = (d, wx, wz); }
                    }
                }
            }
            let (mut sx, mut sz) = (fx * 0.65 + (att_pos[0] + att_fwd[0] * 0.38) * 0.35, fz * 0.65 + (att_pos[1] + att_fwd[1] * 0.38) * 0.35);
            let ds = (sx - att_pos[0]).hypot(sz - att_pos[1]);
            if ds > 0.65 { (sx, sz) = (att_pos[0] + ((sx - att_pos[0]) / ds) * 0.65, att_pos[1] + ((sz - att_pos[1]) / ds) * 0.65); }
            steal_pos = [sx, BALL_RADIUS, sz];
            let tseg = tk.resolved.iter().find(|s| !s.is_loco_clip).or_else(|| tk.resolved.first());
            let tsum = tseg.and_then(|s| solver.and_then(|sol| s.clip.as_deref().and_then(|c| sol.get_ball_contact_summary(c, s.seg.mirror))));
            if let (Some(ts), Some(sum)) = (tseg, tsum.filter(|s| s.out_vel_gltf[0].hypot(s.out_vel_gltf[2]) > 1.2)) {
                let (ox, oz) = rotate_xz(sum.out_vel_gltf[0], sum.out_vel_gltf[2], ts.yaw_rad);
                let ol = ox.hypot(oz).max(1e-6);
                (roll_dx, roll_dz) = (ox / ol, oz / ol);
            } else {
                (roll_dx, roll_dz) = (def_b.display_yaw.sin(), def_b.display_yaw.cos());
            }
            roll_spd = 4.5;
        }
    } else {
        let pre_v = approach_dribble.map_or([att_fwd[0] * 3.0, 0.0, att_fwd[1] * 3.0], |d| d.end_vel);
        let pre_spd = pre_v[0].hypot(pre_v[2]);
        if pre_spd > 0.4 { (roll_dx, roll_dz) = (pre_v[0] / pre_spd, pre_v[2] / pre_spd); }
        roll_spd = (pre_spd * 1.1).clamp(2.8, 4.6);
    }
    let rl = roll_dx.hypot(roll_dz).max(1e-6);
    (steal_pos, roll_dx / rl, roll_dz / rl, roll_spd)
}

fn build_dispossessed_plan(
    pod: &DuelPod,
    actors: &[ResolvedActor],
    att_actor: &ResolvedActor,
    approach_sec: f64,
    approach_dribble: Option<ApproachDribblePlan>,
    total_sec: f64,
    solver: Option<&SianimPoseSolver>,
) -> PodBallPlan {
    let kind = pod.dispossession_kind.unwrap_or_else(|| {
        let has_tackle = pod.trace.defender_outcomes.iter().any(|o| matches!(
            o.outcome,
            DefenderOutcomeKind::TackleStanding | DefenderOutcomeKind::TackleSliding | DefenderOutcomeKind::TackleLunge
        ));
        if has_tackle { DispossessionKind::Steal } else { DispossessionKind::FoulLoose }
    });
    let tackler_slot = pod.tackler_slot.or_else(|| {
        (kind == DispossessionKind::Steal).then(|| {
            actors.iter()
                .find(|a| a.plan.slot != ActorSlot::Attacker && a.resolved.iter().any(|r| !r.seg.hide_ball))
                .map_or(ActorSlot::Def1, |a| a.plan.slot)
        })
    });
    let tackler = tackler_slot.and_then(|sl| actors.iter().find(|a| a.plan.slot == sl));
    let mut t_steal = pod.tackle_contact_sec.filter(|v| v.is_finite()).unwrap_or(approach_sec + 0.45);
    if pod.tackle_contact_sec.is_none() {
        if let (Some(tk), Some(sol)) = (tackler, solver) {
            if let Some(tseg) = tk.resolved.iter().find(|s| !s.is_loco_clip).or_else(|| tk.resolved.first()) {
                if let Some(first_t) = tseg.clip.as_deref()
                    .and_then(|c| sol.get_ball_contact_summary(c, tseg.seg.mirror))
                    .and_then(|s| s.contacts.first().map(|c| c.t))
                {
                    t_steal = tseg.seg.start_sec + first_t / tseg.playback_rate.max(0.55);
                }
            }
        }
    }
    t_steal = t_steal.clamp(approach_sec + 0.14, (total_sec - 0.25).max(approach_sec + 0.18));

    let mut cyl: Vec<CylinderActorEntry> = actors.iter().filter(|a| !a.resolved.is_empty()).map(|a| {
        let b = evaluate_actor_blended(a, t_steal, solver, solver.is_some());
        let (px, pz) = sample_push_table(&a.collision_push_table, t_steal);
        CylinderActorEntry { slot: a.plan.slot, hips_x: b.hips_world_x, hips_z: b.hips_world_z, push_x: px, push_z: pz }
    }).collect();
    solve_pod_cylinder_separation(&mut cyl, kind == DispossessionKind::Steal, tackler_slot);

    let att_b = evaluate_actor_blended(att_actor, t_steal, solver, solver.is_some());
    let att_c = cyl.iter().find(|c| c.slot == ActorSlot::Attacker);
    let att_pos = [att_b.hips_world_x + att_c.map_or(0.0, |c| c.push_x), att_b.hips_world_z + att_c.map_or(0.0, |c| c.push_z)];
    let att_fwd = [att_b.display_yaw.sin(), att_b.display_yaw.cos()];
    let (steal_pos, roll_dx, roll_dz, roll_spd) =
        resolve_steal_pos_and_roll(kind, tackler, att_pos, att_fwd, &cyl, t_steal, approach_dribble.as_ref(), solver);

    let approach_bridge = if let Some(drib) = approach_dribble.as_ref() {
        let dt_p = 1.0 / STAGE_FPS;
        let p0 = drib.end_pos;
        let v0 = if approach_sec > dt_p {
            let pp = evaluate_approach_dribble(drib, (approach_sec - dt_p).max(0.0)).0;
            [(p0[0] - pp[0]) / dt_p, (p0[1] - pp[1]) / dt_p, (p0[2] - pp[2]) / dt_p]
        } else {
            drib.end_vel
        };
        Some(make_optimal_arrival_hermite(approach_sec, t_steal, p0, v0, steal_pos))
    } else {
        let s0 = &att_actor.resolved[0].seg;
        Some(make_optimal_arrival_hermite(0.0, t_steal, [s0.start_pos[0], BALL_RADIUS, s0.start_pos[1]], [att_fwd[0] * 2.0, 0.0, att_fwd[1] * 2.0], steal_pos))
    };

    PodBallPlan {
        mode: PodBallMode::Dispossessed, approach_sec, approach_dribble, hermite_segs: Vec::new(),
        t_bridge_start: approach_sec, t_contact_world: t_steal, aerial_cross: None,
        dispossession: Some(DispossessionBallPlan {
            kind, t_approach: approach_sec, t_steal, approach_bridge, steal_pos,
            roll_dir_x: roll_dx, roll_dir_z: roll_dz, roll_speed: roll_spd, decel: STAGE_TURF_DECEL,
        }),
        post_seg1: None, seg1_out_side_spin: 0.0, seg1_last_contact_world_t: t_steal,
    }
}

/// Builds the unified Pass 3 [`PodBallPlan`] for one pod in pod-local `(0, 0)` coordinates.
pub fn build_pod_ball_plan(
    pod: &DuelPod,
    actors: &[ResolvedActor],
    att_track: &[AttackerTrackSample],
    total_sec: f64,
    solver: Option<&SianimPoseSolver>,
) -> Option<PodBallPlan> {
    let att_actor = actors.iter().find(|a| a.plan.slot == ActorSlot::Attacker)?;
    let seg0 = att_actor.resolved.first()?;
    let (seg1, seg2) = (att_actor.resolved.get(1), att_actor.resolved.get(2));
    let has_approach = seg1.is_some() && (seg0.seg.role_tag == "approach" || (seg0.is_loco_clip && !seg0.seg.hide_ball));
    let approach_sec = if has_approach { seg1.map_or(0.0, |s| s.seg.start_sec) } else { 0.0 };
    let is_dispossessed = pod.is_dispossessed || pod.trace.chosen_branch == DecisionBranch::Dispossessed;
    let is_aerial = !is_dispossessed && (pod.use_aerial_cross_in || pod.trace.chosen_branch == DecisionBranch::Overhead);
    let approach_dribble = (has_approach && !is_aerial).then(|| build_approach_dribble_plan(seg0, solver));

    if is_dispossessed {
        return Some(build_dispossessed_plan(pod, actors, att_actor, approach_sec, approach_dribble, total_sec, solver));
    }
    solver?;
    let active_seg = if has_approach { seg1 } else { Some(seg0) };
    let active_summary: Option<SianimBallContactSummary> = active_seg
        .and_then(|s| solver.and_then(|sol| s.clip.as_deref().and_then(|c| sol.get_ball_contact_summary(c, s.seg.mirror))));
    let seg1_out_side_spin = active_summary.as_ref().map_or(0.0, |s| s.out_side_spin);
    let seg1_last_contact_world_t = active_seg
        .zip(active_summary.as_ref().and_then(|s| s.contacts.last()))
        .map_or(approach_sec, |(s, c)| s.seg.start_sec + c.t);
    let post_seg1 = build_post_seg1(att_actor, active_seg, seg2, has_approach, solver);

    if is_aerial {
        if let (Some(aseg), Some(sum)) = (active_seg, active_summary.as_ref()) {
            if let Some(first) = sum.contacts.first() {
                let t_end = aseg.seg.start_sec + first.t;
                if t_end > 0.05 {
                    let (rx, rz) = rotate_xz(first.pos_gltf[0], first.pos_gltf[2], aseg.yaw_rad);
                    let ev_c = evaluate_segment(aseg, first.t, solver, true, false);
                    let target = apply_att_push(att_actor, t_end, [ev_c.hips_world_x, ev_c.hips_world_z], [aseg.anchor_x + rx, first.pos_gltf[1].max(BALL_RADIUS), aseg.anchor_z + rz]);
                    let (vx_w, vz_w) = rotate_xz(sum.in_vel_gltf[0], sum.in_vel_gltf[2], aseg.yaw_rad);
                    let v_h = vx_w.hypot(vz_w);
                    let (bx, bz) = if v_h > 0.2 { (-vx_w / v_h, -vz_w / v_h) } else { (0.78, 0.62) };
                    let r_cross = (v_h * 0.42).clamp(3.6, 5.0);
                    let origin = [target[0] + bx * r_cross, 1.35_f64.max(target[1] + 0.50), target[2] + bz * r_cross];
                    let g_eff = GRAVITY.min(6.2 / t_end.max(0.45));
                    let vy0 = (target[1] - origin[1]) / t_end + 0.5 * g_eff * t_end;
                    return Some(PodBallPlan {
                        mode: PodBallMode::AerialCross, approach_sec, approach_dribble: None,
                        hermite_segs: Vec::new(), t_bridge_start: 0.0, t_contact_world: t_end,
                        aerial_cross: Some(AerialCrossPlan { t_end, origin, target, vy0, g_eff }),
                        dispossession: None, post_seg1, seg1_out_side_spin, seg1_last_contact_world_t,
                    });
                }
            }
        }
    }

    if has_approach {
        if let (Some(drib), Some(s1), Some(sum)) = (
            approach_dribble.as_ref(), seg1,
            active_summary.as_ref().filter(|s| !s.contacts.is_empty() && !s.is_held_pre && !s.is_gk_punt),
        ) {
            let first = &sum.contacts[0];
            let t_contact_world = s1.seg.start_sec + first.t.min(s1.seg.duration_sec);
            let (rx, rz) = rotate_xz(first.pos_gltf[0], first.pos_gltf[2], s1.yaw_rad);
            let p_contact = [s1.anchor_x + rx, first.pos_gltf[1].max(BALL_RADIUS), s1.anchor_z + rz];
            let lead_sec = if first.t < 0.25 { (approach_sec * 0.48).min(0.25 - first.t) } else { 0.0 };
            let t_bridge_start = (approach_sec - lead_sec).max(0.0);
            let dt_p = 1.0 / STAGE_FPS;
            let (p0, v0_raw) = evaluate_approach_dribble(drib, t_bridge_start);
            let v0 = if t_bridge_start >= dt_p {
                let pp = evaluate_approach_dribble(drib, t_bridge_start - dt_p).0;
                [(p0[0] - pp[0]) / dt_p, (p0[1] - pp[1]) / dt_p, (p0[2] - pp[2]) / dt_p]
            } else {
                v0_raw
            };
            let bridge_dur = (t_contact_world - t_bridge_start).max(1.0 / STAGE_FPS);
            let mut hermite_segs = Vec::new();
            let mut used_mid = false;
            if bridge_dur > 0.90 && p_contact[1] <= 0.24 && !att_track.is_empty() {
                let t_mid = t_bridge_start + bridge_dur * 0.5;
                let straight = make_optimal_arrival_hermite(t_bridge_start, t_contact_world, p0, v0, p_contact);
                let mid_b = evaluate_hermite_seg(&straight, t_mid);
                let att_m = att_track[((t_mid * STAGE_FPS).round() as usize).min(att_track.len() - 1)];
                if (mid_b[0] - att_m.x).hypot(mid_b[2] - att_m.z) > 0.95 {
                    let p_mid = [att_m.x + att_m.yaw.sin() * 0.42, BALL_RADIUS, att_m.z + att_m.yaw.cos() * 0.42];
                    let v_mid = [(p_contact[0] - p0[0]) / bridge_dur, 0.0, (p_contact[2] - p0[2]) / bridge_dur];
                    hermite_segs.push(HermiteSeg { t0: t_bridge_start, t1: t_mid, p0, v0: [v0[0], 0.0, v0[2]], p1: p_mid, v1: v_mid, is_ground: true });
                    hermite_segs.push(make_optimal_arrival_hermite(t_mid, t_contact_world, p_mid, v_mid, p_contact));
                    used_mid = true;
                }
            }
            if !used_mid {
                hermite_segs.push(make_optimal_arrival_hermite(t_bridge_start, t_contact_world, p0, v0, p_contact));
            }
            return Some(PodBallPlan {
                mode: PodBallMode::PossessionHermite, approach_sec, approach_dribble, hermite_segs,
                t_bridge_start, t_contact_world, aerial_cross: None, dispossession: None,
                post_seg1, seg1_out_side_spin, seg1_last_contact_world_t,
            });
        }
    }

    let fallback_post = post_seg1.or_else(|| {
        approach_dribble.as_ref().map(|d| PostSeg1BallPlan {
            t_start: approach_sec, pos0: d.end_pos, vel0: d.end_vel, decel: STAGE_TURF_DECEL,
        })
    });
    Some(PodBallPlan {
        mode: PodBallMode::ClipDirect, approach_sec, approach_dribble, hermite_segs: Vec::new(),
        t_bridge_start: approach_sec, t_contact_world: approach_sec, aerial_cross: None,
        dispossession: None, post_seg1: fallback_post, seg1_out_side_spin, seg1_last_contact_world_t,
    })
}
