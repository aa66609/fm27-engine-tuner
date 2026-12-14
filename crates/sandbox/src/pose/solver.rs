//! Public `SianimPoseSolver` facade orchestrating 86-bone pose evaluation, ball caching, and 25-joint frames.

use super::math3d::{
    BALL_RADIUS, GRAVITY, Vec3, q_rot, si_pos_to_gltf, si_quat_to_gltf, v_add, v_len, v_norm, v_sub,
};
use super::solver_ball::{BallEvalContext, evaluate_ball_trajectory};
use super::solver_cache::{
    CachedContactPoint, GkPuntDropPlan, PoseCaches, clip_cache_key, filter_valid_contacts,
    resolve_held_ball_for_pose,
};
use super::solver_pose::{solve_contact_pose_raw, solve_pose_si};
use super::solver_rig::{SolvedPoseSi, SolverRig};
use super::spline::native_vel_si;
use super::types::{
    AnimPlaybackOptions, BallContactSummaryEntry, ContactWorldSi, RENDER_JOINT_COUNT, RenderJoint,
    RenderSkeletonFrame, SianimBallContactSummary, SolvedBonePose, SolvedFrameResult,
};
use crate::sianim::{AnimClipData, DecodedTrack, SkeletonData};
use std::collections::BTreeMap;
use std::sync::Mutex;

/// Thread-safe (`Send + Sync`) 86-bone FM27 `sianim` pose and ball trajectory solver.
pub struct SianimPoseSolver {
    rig: SolverRig,
    caches: Mutex<PoseCaches>,
}

impl SianimPoseSolver {
    /// Builds a solver from an 86-bone `player_m.json` or `player_f.json` [`SkeletonData`].
    pub fn new(skel: SkeletonData) -> Self {
        Self {
            rig: SolverRig::new(skel),
            caches: Mutex::new(PoseCaches::default()),
        }
    }

    /// Borrows the underlying skeleton definition.
    pub fn skeleton(&self) -> &SkeletonData {
        &self.rig.skel
    }

    /// Evaluates full bone transforms, root motion, and native ball physics in glTF Y-up space.
    pub fn evaluate(&self, clip: &AnimClipData, frame: f64, opts: AnimPlaybackOptions) -> SolvedFrameResult {
        let f = frame.clamp(0.0, f64::from(clip.total_frames));
        let pose = solve_pose_si(&self.rig, clip, f, opts.mirror, opts.root_motion);

        let mut bone_world_gltf = BTreeMap::new();
        for (name, &p) in &pose.si_pos {
            if let Some(&q) = pose.si_rot.get(name) {
                bone_world_gltf.insert(name.clone(), SolvedBonePose { pos: si_pos_to_gltf(p), quat: si_quat_to_gltf(q) });
            }
        }
        let (active_contact_node, contact_flash, ball_pos_gltf) = self.eval_ball_for_pose(clip, &pose, f, opts);
        let root_offset_gltf = if opts.root_motion {
            si_pos_to_gltf([pose.rcx - pose.r0x, pose.rcy - pose.r0y, 0.0])
        } else {
            [0.0, 0.0, 0.0]
        };
        SolvedFrameResult {
            bone_world_gltf,
            root_offset_gltf,
            root_yaw_gltf: pose.root_yaw,
            root_speed_ms: pose.root_speed_ms,
            active_contact_node,
            ball_pos_gltf,
            contact_flash,
        }
    }

    /// Evaluates the 25-joint Y-up glTF [`RenderSkeletonFrame`] ready for 60fps 2.5D rendering.
    pub fn evaluate_render_frame(
        &self,
        clip: &AnimClipData,
        frame: f64,
        opts: AnimPlaybackOptions,
    ) -> RenderSkeletonFrame {
        let f = frame.clamp(0.0, f64::from(clip.total_frames));
        let pose = solve_pose_si(&self.rig, clip, f, opts.mirror, opts.root_motion);
        let root = (pose.root_cur_si_pos, pose.root_cur_si_q);

        let mut joints = [[0.0f32; 3]; RENDER_JOINT_COUNT];
        for (idx, bone_name) in RenderJoint::BONE_NAMES.iter().enumerate() {
            if let Some((p_si, _)) = self.rig.resolve_bone_world_si(bone_name, &pose.si_pos, &pose.si_rot, root) {
                let g = si_pos_to_gltf(p_si);
                joints[idx] = [g[0] as f32, g[1] as f32, g[2] as f32];
            }
        }
        let head_fwd_si = pose
            .si_rot
            .get("Character_Head")
            .map(|&hq| v_norm(q_rot(hq, [0.0, 1.0, 0.0])))
            .unwrap_or([0.0, 1.0, 0.0]);
        let hf_g = si_pos_to_gltf(head_fwd_si);
        let (active_contact_node, contact_flash, ball_pos_gltf) = self.eval_ball_for_pose(clip, &pose, f, opts);
        let root_off = if opts.root_motion {
            si_pos_to_gltf([pose.rcx - pose.r0x, pose.rcy - pose.r0y, 0.0])
        } else {
            [0.0, 0.0, 0.0]
        };
        RenderSkeletonFrame {
            joints,
            pelvis_height: joints[RenderJoint::Pelvis as usize][1],
            root_offset_gltf: [root_off[0] as f32, root_off[1] as f32, root_off[2] as f32],
            root_yaw_rad: pose.root_yaw as f32,
            root_speed_ms: pose.root_speed_ms as f32,
            head_forward_gltf: [hf_g[0] as f32, hf_g[1] as f32, hf_g[2] as f32],
            ball_pos_gltf: ball_pos_gltf.map(|b| [b[0] as f32, b[1] as f32, b[2] as f32]),
            contact_flash: contact_flash as f32,
            active_contact_node,
        }
    }

    /// Returns cached ball contact locations and native velocities in glTF Y-up space.
    pub fn get_ball_contact_summary(&self, clip: &AnimClipData, mirror: bool) -> Option<SianimBallContactSummary> {
        let c_pts = self.get_cached_contacts(clip, mirror);
        let first = c_pts.first()?;
        let is_held_pre = matches!(first.action_id, 14 | 15 | 16 | 17 | 18);
        let is_gk_punt = first.action_id == 7;
        let is_first_gk_save = (19..=25).contains(&first.action_id) || first.action_id == 45;

        let v_in_si = if clip.ball.in_speed > 0.0 {
            native_vel_si(clip.ball.in_speed, clip.ball.in_dir_deg, clip.ball.in_elev_deg, mirror)
        } else if is_first_gk_save {
            [0.0, -14.0, 0.0]
        } else if first.pos_si[2] > 0.35 && !is_held_pre && !is_gk_punt {
            [0.0, -6.0, 0.0]
        } else {
            [0.0, 0.0, 0.0]
        };
        let v_out_si = if clip.ball.out_speed > 0.0 {
            native_vel_si(clip.ball.out_speed, clip.ball.out_dir_deg, clip.ball.out_elev_deg, mirror)
        } else {
            [0.0, 0.0, 0.0]
        };
        Some(SianimBallContactSummary {
            contacts: c_pts
                .into_iter()
                .map(|c| BallContactSummaryEntry {
                    frame: c.frame, t: c.t, action_id: c.action_id, action_name: c.action_name,
                    node_name: c.node_name, pos_gltf: si_pos_to_gltf(c.pos_si),
                })
                .collect(),
            in_vel_gltf: si_pos_to_gltf(v_in_si),
            out_vel_gltf: si_pos_to_gltf(v_out_si),
            out_side_spin: clip.ball.out_side_spin * if mirror { -1.0 } else { 1.0 },
            is_held_pre,
            is_gk_punt,
        })
    }

    /// Resolves a `slot[88]` contact node in raw clip-world `sianim` Z-up space for 16-D Motion-Matching.
    pub fn resolve_contact_world_si_for_tracks(
        &self,
        tracks: &BTreeMap<usize, DecodedTrack>,
        frame: f64,
        node_hash: u32,
    ) -> ContactWorldSi {
        let (si_pos, si_rot, root, hips_pos) = solve_contact_pose_raw(&self.rig, tracks, frame);
        let Some((node_name, bcn)) = self.rig.bcn_by_hash.get(&node_hash) else {
            return ContactWorldSi {
                pos: [hips_pos[0], hips_pos[1], hips_pos[2].max(BALL_RADIUS)],
                side: 1, part: 0, node_name: String::new(),
            };
        };
        let p = self
            .rig
            .bone_name_by_hash
            .get(&bcn.attach_bone_id)
            .and_then(|bn| self.rig.resolve_bone_world_si(bn, &si_pos, &si_rot, root))
            .map(|(bp, bq)| v_add(bp, q_rot(bq, bcn.position_offset)))
            .unwrap_or([hips_pos[0], hips_pos[1], BALL_RADIUS]);
        ContactWorldSi {
            pos: [p[0], p[1], p[2].max(BALL_RADIUS)],
            side: bcn.skeleton_side.unwrap_or(0),
            part: bcn.skeleton_part.unwrap_or(0),
            node_name: node_name.clone(),
        }
    }

    fn eval_ball_for_pose(
        &self,
        clip: &AnimClipData,
        pose: &SolvedPoseSi,
        frame: f64,
        opts: AnimPlaybackOptions,
    ) -> (Option<String>, f64, Option<Vec3>) {
        let c_pts = self.get_cached_contacts(clip, opts.mirror);
        if c_pts.is_empty() {
            return (None, 0.0, None);
        }
        let gk_plan = if c_pts[0].action_id == 7 {
            Some(self.get_cached_gk_punt(clip, &c_pts[0], opts.mirror))
        } else {
            None
        };
        let out = evaluate_ball_trajectory(&BallEvalContext {
            rig: &self.rig, clip, pose, c_pts: &c_pts, gk_plan: gk_plan.as_ref(),
            frame, mirror: opts.mirror, root_motion: opts.root_motion,
        });
        (out.active_contact_node, out.contact_flash, Some(si_pos_to_gltf(out.ball_pos_si)))
    }

    fn get_cached_contacts(&self, clip: &AnimClipData, mirror: bool) -> Vec<CachedContactPoint> {
        let valid = filter_valid_contacts(clip);
        if valid.is_empty() {
            return Vec::new();
        }
        let key = clip_cache_key(clip, mirror);
        if let Ok(mut guard) = self.caches.lock() {
            if let Some(hit) = guard.get_contacts(&key) {
                return hit;
            }
        }
        let computed: Vec<CachedContactPoint> = valid
            .into_iter()
            .map(|idx| {
                let c = &clip.contacts[idx];
                let p = solve_pose_si(&self.rig, clip, f64::from(c.frame), mirror, true);
                let root = (p.root_cur_si_pos, p.root_cur_si_q);
                let pos_si = match self.rig.resolve_contact_world_si(&c.node_name, mirror, &p.si_pos, &p.si_rot, root) {
                    Some(r) => [r[0], r[1], r[2].max(BALL_RADIUS)],
                    None => [p.hips_pos[0], p.hips_pos[1] + 0.35, BALL_RADIUS],
                };
                CachedContactPoint {
                    frame: c.frame, t: f64::from(c.frame) / 60.0, action_id: c.action_id,
                    action_name: c.action_name.clone(), node_name: c.node_name.clone(), pos_si,
                }
            })
            .collect();
        if let Ok(mut guard) = self.caches.lock() {
            guard.insert_contacts(key, computed.clone());
        }
        computed
    }

    fn get_cached_gk_punt(&self, clip: &AnimClipData, first: &CachedContactPoint, mirror: bool) -> GkPuntDropPlan {
        let key = clip_cache_key(clip, mirror);
        if let Ok(mut guard) = self.caches.lock() {
            if let Some(hit) = guard.get_gk_punt(&key) {
                return hit;
            }
        }
        let plan = self.compute_gk_punt_drop_plan(clip, first, mirror);
        if let Ok(mut guard) = self.caches.lock() {
            guard.insert_gk_punt(key, plan.clone());
        }
        plan
    }

    fn compute_gk_punt_drop_plan(&self, clip: &AnimClipData, first: &CachedContactPoint, mirror: bool) -> GkPuntDropPlan {
        let fc = first.frame;
        if fc <= 2 {
            let p0 = solve_pose_si(&self.rig, clip, 0.0, mirror, true);
            return GkPuntDropPlan {
                t_drop: 0.0,
                carry_hand: "right_hand_temp",
                p_drop_si: resolve_held_ball_for_pose(&self.rig, &p0, mirror, Some("right_hand_temp"), first.pos_si, [0.0, 0.0]),
            };
        }
        let f_ref = fc.saturating_sub(12);
        let p_foot = solve_pose_si(&self.rig, clip, f64::from(fc), mirror, true);
        let p_ref = solve_pose_si(&self.rig, clip, f64::from(f_ref), mirror, true);
        let dt_ref = (f64::from(fc - f_ref) / 60.0).max(1.0 / 60.0);
        let (v_rx, v_ry) = ((p_foot.rcx - p_ref.rcx) / dt_ref, (p_foot.rcy - p_ref.rcy) / dt_ref);

        let f_start = fc.saturating_sub(38);
        let f_end = fc.saturating_sub(10).max(f_start);
        let mut best = (f64::INFINITY, fc.saturating_sub(18), "right_hand_temp");
        for fr in f_start..=f_end {
            let p = solve_pose_si(&self.rig, clip, f64::from(fr), mirror, true);
            let dt = f64::from(fc - fr) / 60.0;
            let ideal = [first.pos_si[0] - v_rx * dt, first.pos_si[1] - v_ry * dt, first.pos_si[2] + 0.5 * GRAVITY * dt * dt];
            let root = (p.root_cur_si_pos, p.root_cur_si_q);
            for hand in ["left_hand", "right_hand_temp"] {
                if let Some(hp) = self.rig.resolve_contact_world_si(hand, mirror, &p.si_pos, &p.si_rot, root) {
                    let score = v_len(v_sub(hp, ideal));
                    if score < best.0 {
                        best = (score, fr, hand);
                    }
                }
            }
        }
        let p_drop = solve_pose_si(&self.rig, clip, f64::from(best.1), mirror, true);
        GkPuntDropPlan {
            t_drop: f64::from(best.1) / 60.0,
            carry_hand: best.2,
            p_drop_si: resolve_held_ball_for_pose(&self.rig, &p_drop, mirror, Some(best.2), first.pos_si, [0.0, 0.0]),
        }
    }
}
