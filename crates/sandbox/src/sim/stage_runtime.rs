//! Full-parity deterministic dual-pod runtime (`ResolvedDuelRuntime`) and per-frame stage evaluation API.

use super::choreography_types::{ActorSlot, DuelPayload, PodVariant};
use super::stage_ball::{PodBallPlan, evaluate_ball_opacity, evaluate_pod_ball};
use super::stage_physics::{CylinderActorEntry, evaluate_actor_blended, sample_push_table};
use super::stage_physics_resolve::solve_pod_cylinder_separation;
use super::stage_pose::{
    WorldSkeletonInput, build_synthetic_world_skeleton, build_world_skeleton_from_bones,
    smoothstep01,
};
use super::stage_runtime_bake::{ResolvedPodRuntime, build_pod_runtime, is_in_steal_window};
use crate::pose::{
    BALL_RADIUS, RenderSkeletonFrame, SianimPoseSolver, SolvedBonePose, sample_ball_spin_table,
};
use crate::sianim::AnimClipData;
use std::collections::{BTreeMap, HashMap};
use std::sync::Arc;

/// Evaluated single-actor state for one frame ready for both 3D skinned rendering and 2.5D mannequin fallback.
#[derive(Debug, Clone)]
pub struct EvaluatedActorFrame {
    pub slot: ActorSlot,
    pub pose_local: Option<BTreeMap<String, SolvedBonePose>>,
    pub root_anchor_xz: [f32; 2],
    pub yaw_rad: f32,
    pub hips_world_xz: [f32; 2],
    pub pelvis_height: f32,
    pub display_yaw: f32,
    pub skeleton_world: RenderSkeletonFrame,
    pub root_speed_ms: f32,
}

/// Evaluated football state for one frame including deterministic spin quaternion, ripple, and airborne arc.
#[derive(Debug, Clone)]
pub struct EvaluatedBallFrame {
    pub pos_world: [f32; 3],
    pub spin_quat: [f32; 4],
    pub opacity: f32,
    pub contact_flash: f32,
    pub contact_world_xz: Option<[f32; 2]>,
    pub contact_ripple_age_frames: Option<f32>,
    pub flight_arc: Vec<[f32; 3]>,
    pub active_contact_node: Option<String>,
}

/// Complete single-pod evaluated stage frame at timestamp `t_sec` in pod-local coordinates centered at `(0, 0)`.
#[derive(Debug, Clone)]
pub struct EvaluatedPodFrame {
    pub actors: Vec<EvaluatedActorFrame>,
    pub ball: Option<EvaluatedBallFrame>,
    pub attacker_xz: [f32; 2],
    pub attacker_yaw: f32,
    pub defenders_xz: Vec<[f32; 2]>,
}

/// Pre-resolved dual-pod duel runtime executing Passes 1–4 with full scrub determinism.
#[derive(Debug, Clone)]
pub struct ResolvedDuelRuntime {
    total_sec: f64,
    vanilla: ResolvedPodRuntime,
    tuned: ResolvedPodRuntime,
}

impl ResolvedDuelRuntime {
    /// Runs Passes 1–4 (attackers, defender pursuit, unified ball plan, warm-started 60Hz collision & spin tables).
    pub fn build(
        duel: &DuelPayload,
        clips: &HashMap<String, Arc<AnimClipData>>,
        solver: Option<&SianimPoseSolver>,
    ) -> Self {
        Self::build_with_solvers(duel, clips, solver, solver)
    }

    /// Runs Passes 1–4 using independent Vanilla and Tuned skeleton solvers (for cross-gender Dual-Player PK).
    pub fn build_with_solvers(
        duel: &DuelPayload,
        clips: &HashMap<String, Arc<AnimClipData>>,
        van_solver: Option<&SianimPoseSolver>,
        tun_solver: Option<&SianimPoseSolver>,
    ) -> Self {
        let total_sec = duel.total_sec.max(0.1);
        let vanilla = build_pod_runtime(&duel.vanilla, total_sec, clips, van_solver);
        let tuned = build_pod_runtime(&duel.tuned, total_sec, clips, tun_solver);
        Self { total_sec, vanilla, tuned }
    }

    /// Total synchronized duel timeline duration in seconds.
    pub fn total_sec(&self) -> f64 {
        self.total_sec
    }

    /// Borrows the resolved unified [`PodBallPlan`] for `variant`.
    pub fn pod_ball_plan(&self, variant: PodVariant) -> Option<&PodBallPlan> {
        match variant {
            PodVariant::Vanilla => self.vanilla.ball_plan.as_ref(),
            PodVariant::Tuned => self.tuned.ball_plan.as_ref(),
        }
    }

    /// Primary contact timestamp in seconds synchronized with rendered ripple, flash, scrubber, and Gate 4.
    pub fn primary_contact_sec(&self, variant: PodVariant) -> f64 {
        let pod = match variant {
            PodVariant::Vanilla => &self.vanilla,
            PodVariant::Tuned => &self.tuned,
        };
        let target = pod.ball_plan.as_ref().and_then(|p| p.dispossession.as_ref())
            .map_or(pod.fallback_ball_plan.contact_sec, |d| d.t_steal);
        let is_vis = |xz: [f32; 2]| evaluate_ball_opacity([f64::from(xz[0]), BALL_RADIUS, f64::from(xz[1])]) > 0.015;
        let raw_hit = pod.contact_events.iter().copied()
            .min_by(|a, b| (a.0 - target).abs().total_cmp(&(b.0 - target).abs()));
        if let Some((t, _)) = raw_hit.filter(|&(_, xz)| is_vis(xz)) {
            return t;
        }
        let eff_target = pod.ball_plan.as_ref().map_or(target, |p| p.t_contact_world);
        pod.contact_events.iter().filter(|&&(_, xz)| is_vis(xz)).map(|&(t, _)| t)
            .min_by(|a, b| (*a - eff_target).abs().total_cmp(&(*b - eff_target).abs()))
            .or_else(|| raw_hit.map(|(t, _)| t))
            .unwrap_or(target)
    }

    /// Evaluates one pod (`Vanilla` or `Tuned`) deterministically at timestamp `t_sec` in pod-local `(0, 0)` space.
    pub fn step_pod(
        &self,
        variant: PodVariant,
        t_sec: f64,
        solver: Option<&SianimPoseSolver>,
    ) -> EvaluatedPodFrame {
        let pod = match variant {
            PodVariant::Vanilla => &self.vanilla,
            PodVariant::Tuned => &self.tuned,
        };
        let t = t_sec.clamp(0.0, pod.total_sec);
        let mut blended = Vec::with_capacity(pod.actors.len());
        let mut cyl = Vec::with_capacity(pod.actors.len());
        for actor in &pod.actors {
            if actor.resolved.is_empty() {
                continue;
            }
            let b = evaluate_actor_blended(actor, t, solver, solver.is_some());
            let (wx, wz) = sample_push_table(&actor.collision_push_table, t);
            cyl.push(CylinderActorEntry {
                slot: actor.plan.slot, hips_x: b.hips_world_x, hips_z: b.hips_world_z, push_x: wx, push_z: wz,
            });
            blended.push((actor, b));
        }
        solve_pod_cylinder_separation(&mut cyl, is_in_steal_window(pod.ball_plan.as_ref(), t), pod.tackler_slot);

        let (mut att_idx, mut attacker_xz, mut attacker_yaw, mut defenders_xz) = (None, [0.0f32; 2], 0.0f32, Vec::new());
        let (mut att_push, mut att_unpushed_hips, mut active_contact_node) = ([0.0_f64; 2], [0.0_f64; 2], None);
        for (i, (actor, b)) in blended.iter().enumerate() {
            let (hx, hz) = (b.hips_world_x + cyl[i].push_x, b.hips_world_z + cyl[i].push_z);
            if actor.plan.slot == ActorSlot::Attacker {
                att_idx = Some(i);
                attacker_xz = [hx as f32, hz as f32];
                attacker_yaw = b.display_yaw as f32;
                att_push = [cyl[i].push_x, cyl[i].push_z];
                att_unpushed_hips = [b.hips_world_x, b.hips_world_z];
                active_contact_node = b.evaluated.active_contact_node.clone();
            } else {
                defenders_xz.push([hx as f32, hz as f32]);
            }
        }

        let att_ref = att_idx.map(|i| &blended[i].1);
        let ball_eval = evaluate_pod_ball(
            pod.ball_plan.as_ref(), t, att_ref.map(|b| &b.evaluated), att_ref.map_or(0, |b| b.seg_idx),
        );
        let raw_ball = ball_eval.pos.or_else(|| solver.is_none().then(|| pod.fallback_ball_plan.sample_pos_gltf(t)));
        let ball = raw_ball.and_then(|mut bpos| {
            if ball_eval.attacker_control_weight > 1e-4 && (att_push[0].abs() > 1e-4 || att_push[1].abs() > 1e-4) {
                let d_att = (bpos[0] - att_unpushed_hips[0]).hypot(bpos[2] - att_unpushed_hips[1]);
                let w = (1.0 - smoothstep01((d_att - 0.8) / 1.0)) * ball_eval.attacker_control_weight;
                bpos[0] += att_push[0] * w;
                bpos[2] += att_push[1] * w;
            }
            let opacity = evaluate_ball_opacity(bpos);
            if opacity <= 0.01 {
                return None;
            }
            let sq = sample_ball_spin_table(&pod.spin_table, t * super::stage_physics::STAGE_FPS);
            let (contact_ripple_age_frames, contact_world_xz) = sample_contact_ripple(&pod.contact_events, t);
            Some(EvaluatedBallFrame {
                pos_world: [bpos[0] as f32, bpos[1] as f32, bpos[2] as f32],
                spin_quat: [sq[0] as f32, sq[1] as f32, sq[2] as f32, sq[3] as f32],
                opacity: opacity as f32,
                contact_flash: ball_eval.flash as f32,
                contact_world_xz,
                contact_ripple_age_frames,
                flight_arc: select_flight_arc(pod, t),
                active_contact_node: active_contact_node.clone(),
            })
        });

        let ball_pos_opt = ball.as_ref().map(|b| b.pos_world);
        let mut actors_out = Vec::with_capacity(blended.len());
        for (i, (actor, b)) in blended.into_iter().enumerate() {
            let (px, pz) = (cyl[i].push_x, cyl[i].push_z);
            let (ax, az) = (b.root_anchor_x + px, b.root_anchor_z + pz);
            let (hx, hz) = (b.hips_world_x + px, b.hips_world_z + pz);
            let is_att = actor.plan.slot == ActorSlot::Attacker;
            let skeleton_world = if let Some(pose) = b.pose_to_apply.as_ref() {
                build_world_skeleton_from_bones(
                    pose,
                    WorldSkeletonInput {
                        root_anchor_xz: [ax, az],
                        yaw_rad: b.yaw_rad,
                        display_yaw: b.display_yaw,
                        root_speed_ms: b.evaluated.root_speed_ms,
                        contact_flash: if is_att { b.evaluated.contact_flash } else { 0.0 },
                        active_contact_node: if is_att { b.evaluated.active_contact_node.clone() } else { None },
                        ball_pos_world: if is_att { ball_pos_opt } else { None },
                        ball_is_estimated: if is_att { b.evaluated.ball_is_estimated } else { false },
                    },
                    solver,
                )
            } else {
                let role_tag = &actor.resolved[b.seg_idx].seg.role_tag;
                let lean = if role_tag.contains("Slip") { 0.85 } else { 0.25 };
                let stride = b.local_t * b.evaluated.root_speed_ms.max(0.5) * 2.2;
                build_synthetic_world_skeleton([hx, hz], b.display_yaw, stride, lean, b.evaluated.root_speed_ms)
            };
            actors_out.push(EvaluatedActorFrame {
                slot: actor.plan.slot, pose_local: b.pose_to_apply,
                root_anchor_xz: [ax as f32, az as f32], yaw_rad: b.yaw_rad as f32,
                hips_world_xz: [hx as f32, hz as f32], pelvis_height: b.hips_y as f32,
                display_yaw: b.display_yaw as f32, skeleton_world,
                root_speed_ms: b.evaluated.root_speed_ms as f32,
            });
        }
        EvaluatedPodFrame { actors: actors_out, ball, attacker_xz, attacker_yaw, defenders_xz }
    }
}

fn sample_contact_ripple(events: &[(f64, [f32; 2])], t: f64) -> (Option<f32>, Option<[f32; 2]>) {
    let mut best: Option<(f32, [f32; 2])> = None;
    for &(ev_t, xz) in events {
        let age = ((t - ev_t) * super::stage_physics::STAGE_FPS) as f32;
        if (0.0..=18.0).contains(&age) && best.is_none_or(|(b_age, _)| age < b_age) {
            best = Some((age, xz));
        }
    }
    match best {
        Some((age, xz)) => (Some(age), Some(xz)),
        None => (None, events.first().map(|(_, xz)| *xz)),
    }
}

fn select_flight_arc(pod: &ResolvedPodRuntime, t: f64) -> Vec<[f32; 3]> {
    if !pod.aerial_arc_pre.is_empty() {
        let t_end = pod.ball_plan.as_ref().and_then(|p| p.aerial_cross).map_or(0.0, |a| a.t_end);
        if t <= t_end + 0.15 || pod.airborne_arc_post.is_empty() {
            return pod.aerial_arc_pre.clone();
        }
    }
    if !pod.airborne_arc_post.is_empty() && t >= pod.airborne_post_start_sec - 0.15 {
        return pod.airborne_arc_post.clone();
    }
    Vec::new()
}
