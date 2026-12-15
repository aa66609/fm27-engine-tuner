//! Deterministic Pass 1–4 pod baker producing warm-started 60Hz collision pushes, spin tables, and flight arcs.

use super::choreography_types::{
    ActorSlot, BallTrajectoryPlan, DispossessionKind, DuelActorPlan, DuelPod,
};
use super::stage_ball::{
    PodBallMode, PodBallPlan, evaluate_ball_opacity, evaluate_pod_ball,
};
use super::stage_ball_plan::build_pod_ball_plan;
use super::stage_physics::{
    AttackerTrackSample, CylinderActorEntry, ResolvedActor, STAGE_FPS,
    active_seg_index, evaluate_actor_blended, evaluate_segment, sample_push_table,
};
use super::stage_physics_resolve::{resolve_actor_segments, solve_pod_cylinder_separation};
use super::stage_pose::{rotate_xz, smoothstep01};
use crate::pose::{BALL_RADIUS, BallSpinStep, Quat, SianimPoseSolver, Vec3, compute_ball_spin_step};
use crate::sianim::AnimClipData;
use std::collections::HashMap;
use std::sync::Arc;

#[derive(Debug, Clone)]
pub(crate) struct ResolvedPodRuntime {
    pub actors: Vec<ResolvedActor>,
    pub ball_plan: Option<PodBallPlan>,
    pub fallback_ball_plan: BallTrajectoryPlan,
    pub tackler_slot: Option<ActorSlot>,
    pub total_sec: f64,
    pub spin_table: Vec<BallSpinStep>,
    pub contact_events: Vec<(f64, [f32; 2])>,
    pub aerial_arc_pre: Vec<[f32; 3]>,
    pub airborne_arc_post: Vec<[f32; 3]>,
    pub airborne_post_start_sec: f64,
}

pub(crate) fn is_in_steal_window(plan: Option<&PodBallPlan>, t: f64) -> bool {
    plan.is_some_and(|p| {
        p.mode == PodBallMode::Dispossessed
            && p.dispossession
                .as_ref()
                .is_some_and(|d| d.kind == DispossessionKind::Steal && (t - d.t_steal).abs() <= 0.15)
    })
}

fn subsample_arc(pts: &[[f32; 3]], max_pts: usize) -> Vec<[f32; 3]> {
    if pts.len() <= max_pts {
        return pts.to_vec();
    }
    (0..max_pts)
        .map(|k| pts[(k * (pts.len() - 1)) / (max_pts - 1)])
        .collect()
}

pub(crate) fn build_pod_runtime(
    pod: &DuelPod,
    total_sec: f64,
    clips: &HashMap<String, Arc<AnimClipData>>,
    solver: Option<&SianimPoseSolver>,
) -> ResolvedPodRuntime {
    let mut actors: Vec<ResolvedActor> = pod
        .actors
        .iter()
        .map(|p| {
            let mut sorted_segs = p.segments.clone();
            sorted_segs.sort_by(|a, b| a.start_sec.total_cmp(&b.start_sec));
            ResolvedActor {
                variant: pod.variant,
                plan: DuelActorPlan { slot: p.slot, label: p.label.clone(), badge: p.badge.clone(), segments: sorted_segs },
                resolved: Vec::new(),
                collision_push_table: Vec::new(),
            }
        })
        .collect();

    let n_frames = ((total_sec * STAGE_FPS).ceil() as usize + 1).max(2);
    let mut att_track = Vec::with_capacity(n_frames);
    let mut att_init_x = 0.0;
    for a in &mut actors {
        if a.plan.slot != ActorSlot::Attacker {
            continue;
        }
        att_init_x = a.plan.segments.first().map_or(0.0, |s| s.start_pos[0]);
        a.resolved = resolve_actor_segments(&a.plan, clips, solver, None, att_init_x);
        for f in 0..n_frames {
            let wt = f as f64 / STAGE_FPS;
            if a.resolved.is_empty() {
                att_track.push(AttackerTrackSample { x: 0.0, z: 0.0, yaw: 0.0 });
            } else {
                let r = &a.resolved[active_seg_index(&a.resolved, wt)];
                let ev = evaluate_segment(r, (wt - r.seg.start_sec).max(0.0), solver, true, false);
                att_track.push(AttackerTrackSample { x: ev.hips_world_x, z: ev.hips_world_z, yaw: ev.live_yaw });
            }
        }
    }
    for a in &mut actors {
        if a.plan.slot != ActorSlot::Attacker {
            a.resolved = resolve_actor_segments(&a.plan, clips, solver, Some(&att_track), att_init_x);
        }
    }

    let mut ball_plan = build_pod_ball_plan(pod, &actors, &att_track, total_sec, solver);
    let tackler_slot = pod.tackler_slot.or(Some(ActorSlot::Def1));
    bake_collision_pushes(&mut actors, ball_plan.as_ref(), tackler_slot, total_sec, n_frames, solver);
    if ball_plan.is_some() {
        ball_plan = build_pod_ball_plan(pod, &actors, &att_track, total_sec, solver);
    }
    let (spin_table, airborne_arc_post, airborne_post_start_sec) =
        bake_spin_and_post_arc(pod, &actors, ball_plan.as_ref(), total_sec, n_frames, solver);
    let aerial_arc_pre = build_aerial_arc_pre(ball_plan.as_ref());
    let contact_events = collect_contact_events(pod, &actors, ball_plan.as_ref(), solver);

    ResolvedPodRuntime {
        actors, ball_plan, fallback_ball_plan: pod.ball_plan.clone(), tackler_slot, total_sec,
        spin_table, contact_events, aerial_arc_pre, airborne_arc_post, airborne_post_start_sec,
    }
}

fn bake_collision_pushes(
    actors: &mut [ResolvedActor],
    ball_plan: Option<&PodBallPlan>,
    tackler_slot: Option<ActorSlot>,
    total_sec: f64,
    n_frames: usize,
    solver: Option<&SianimPoseSolver>,
) {
    let active_idxs: Vec<usize> = actors.iter().enumerate().filter(|(_, a)| !a.resolved.is_empty()).map(|(i, _)| i).collect();
    for a in actors.iter_mut() {
        a.collision_push_table = Vec::with_capacity(n_frames);
    }
    let att_init_x = actors.iter().find(|a| a.plan.slot == ActorSlot::Attacker)
        .and_then(|a| a.plan.segments.first()).map_or(0.0, |s| s.start_pos[0]);
    let side_signs: Vec<f64> = active_idxs.iter().enumerate().map(|(pos, &ai)| {
        let lx = actors[ai].plan.segments.first().map_or(0.0, |s| s.start_pos[0]);
        if (lx - att_init_x).abs() > 0.08 { (lx - att_init_x).signum() } else if pos % 2 == 0 { 1.0 } else { -1.0 }
    }).collect();

    let mut prev_push = vec![[0.0_f64; 2]; active_idxs.len()];
    for f in 0..n_frames {
        let wt = (f as f64 / STAGE_FPS).min(total_sec);
        let mut cyl = Vec::with_capacity(active_idxs.len());
        for (k, &ai) in active_idxs.iter().enumerate() {
            let b = evaluate_actor_blended(&actors[ai], wt, solver, false);
            cyl.push(CylinderActorEntry {
                slot: actors[ai].plan.slot, hips_x: b.hips_world_x, hips_z: b.hips_world_z,
                push_x: prev_push[k][0] * 0.84, push_z: prev_push[k][1] * 0.84,
            });
        }
        if active_idxs.len() >= 2 {
            for i in 0..cyl.len() {
                for j in (i + 1)..cyl.len() {
                    let dx = (cyl[j].hips_x + cyl[j].push_x) - (cyl[i].hips_x + cyl[i].push_x);
                    let dz = (cyl[j].hips_z + cyl[j].push_z) - (cyl[i].hips_z + cyl[i].push_z);
                    if dx.hypot(dz) < 0.32 {
                        cyl[j].push_x += side_signs[j] * 0.04;
                    }
                }
            }
            solve_pod_cylinder_separation(&mut cyl, is_in_steal_window(ball_plan, wt), tackler_slot);
            for (k, &ai) in active_idxs.iter().enumerate() {
                prev_push[k] = [cyl[k].push_x, cyl[k].push_z];
                actors[ai].collision_push_table.push(prev_push[k]);
            }
        } else {
            for &ai in &active_idxs {
                actors[ai].collision_push_table.push([0.0, 0.0]);
            }
        }
    }
}

fn bake_spin_and_post_arc(
    pod: &DuelPod,
    actors: &[ResolvedActor],
    ball_plan: Option<&PodBallPlan>,
    total_sec: f64,
    n_frames: usize,
    solver: Option<&SianimPoseSolver>,
) -> (Vec<BallSpinStep>, Vec<[f32; 3]>, f64) {
    let att_actor = actors.iter().find(|a| a.plan.slot == ActorSlot::Attacker && !a.resolved.is_empty());
    let mut spin_table: Vec<BallSpinStep> = Vec::with_capacity(n_frames);
    let mut cur_q: Quat = [0.0, 0.0, 0.0, 1.0];
    let mut prev_ball: Option<Vec3> = None;
    let mut post_air_pts: Vec<[f32; 3]> = Vec::new();
    let mut post_air_start = total_sec;
    let t_post_gate = ball_plan.map_or(pod.contact_sec, |p| p.t_contact_world);

    for f in 0..n_frames {
        let wt = (f as f64 / STAGE_FPS).min(total_sec);
        let att_b = att_actor.map(|a| evaluate_actor_blended(a, wt, solver, false));
        let b_eval = evaluate_pod_ball(
            ball_plan, wt, att_b.as_ref().map(|b| &b.evaluated), att_b.as_ref().map_or(0, |b| b.seg_idx),
        );
        let mut bpos_opt = b_eval.pos.or_else(|| solver.is_none().then(|| pod.ball_plan.sample_pos_gltf(wt)));
        if let (Some(bpos), Some(att), Some(ab)) = (bpos_opt.as_mut(), att_actor, att_b.as_ref()) {
            let (px, pz) = sample_push_table(&att.collision_push_table, wt);
            if b_eval.attacker_control_weight > 1e-4 && (px.abs() > 1e-4 || pz.abs() > 1e-4) {
                let d_att = (bpos[0] - ab.hips_world_x).hypot(bpos[2] - ab.hips_world_z);
                let w = (1.0 - smoothstep01((d_att - 0.8) / 1.0)) * b_eval.attacker_control_weight;
                bpos[0] += px * w;
                bpos[2] += pz * w;
            }
        }
        if let Some(bp) = bpos_opt {
            if let Some(pp) = prev_ball {
                let (step, next_q) = compute_ball_spin_step(cur_q, pp, bp, 1.0 / STAGE_FPS, b_eval.side_spin_rad_per_sec);
                if let Some(prev_slot) = spin_table.last_mut() { *prev_slot = step; }
                cur_q = next_q;
            }
            prev_ball = Some(bp);
            if wt >= t_post_gate - 1e-4 && bp[1] > BALL_RADIUS + 0.14 && evaluate_ball_opacity(bp) > 0.05 {
                if post_air_pts.is_empty() {
                    post_air_start = wt;
                }
                post_air_pts.push([bp[0] as f32, bp[1] as f32, bp[2] as f32]);
            }
        }
        spin_table.push(BallSpinStep { q: cur_q, ..BallSpinStep::default() });
    }
    let arc_post = if post_air_pts.len() >= 2 { subsample_arc(&post_air_pts, 15) } else { Vec::new() };
    (spin_table, arc_post, post_air_start)
}

fn build_aerial_arc_pre(plan: Option<&PodBallPlan>) -> Vec<[f32; 3]> {
    let Some(ac) = plan.and_then(|p| p.aerial_cross) else { return Vec::new(); };
    (0..=14)
        .map(|k| {
            let u = f64::from(k) / 14.0;
            let ct = ac.t_end * u;
            let x = ac.origin[0] + (ac.target[0] - ac.origin[0]) * u;
            let z = ac.origin[2] + (ac.target[2] - ac.origin[2]) * u;
            let y = (ac.origin[1] + ac.vy0 * ct - 0.5 * ac.g_eff * ct * ct).max(BALL_RADIUS);
            [x as f32, y as f32, z as f32]
        })
        .collect()
}

fn collect_contact_events(
    pod: &DuelPod,
    actors: &[ResolvedActor],
    plan: Option<&PodBallPlan>,
    solver: Option<&SianimPoseSolver>,
) -> Vec<(f64, [f32; 2])> {
    if let Some(dp) = plan.and_then(|p| p.dispossession.as_ref()) {
        return vec![(dp.t_steal, [dp.steal_pos[0] as f32, dp.steal_pos[2] as f32])];
    }
    let mut events = Vec::new();
    if let (Some(att), Some(sol)) = (actors.iter().find(|a| a.plan.slot == ActorSlot::Attacker), solver) {
        for r in &att.resolved {
            if let Some(sum) = r.clip.as_deref().and_then(|c| sol.get_ball_contact_summary(c, r.seg.mirror)) {
                for c in sum.contacts {
                    let wt = r.seg.start_sec + c.t;
                    if c.t <= r.seg.duration_sec + 1e-4 && wt <= pod.total_sec + 1e-4 {
                        let (rx, rz) = rotate_xz(c.pos_gltf[0], c.pos_gltf[2], r.yaw_rad);
                        let (px, pz) = sample_push_table(&att.collision_push_table, wt);
                        events.push((wt, [(r.anchor_x + rx + px) as f32, (r.anchor_z + rz + pz) as f32]));
                    }
                }
            }
        }
    }
    if events.is_empty() {
        events.push((pod.contact_sec, [pod.ball_plan.contact_xz[0] as f32, pod.ball_plan.contact_xz[1] as f32]));
    }
    events
}
