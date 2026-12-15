//! Public `SianimPoseSolver` facade orchestrating 86-bone pose evaluation, ball caching, and 25-joint frames.

use super::math3d::{
    BALL_RADIUS, BallSpinStep, GRAVITY, Quat, Vec3, compute_ball_spin_step, q_mul, q_norm, q_rot,
    sample_ball_spin_table_f32, si_pos_to_gltf, si_quat_to_gltf, v_add, v_len, v_norm, v_sub,
};
use super::solver_ball::{BallEvalContext, evaluate_ball_trajectory, evaluate_estimated_ball_si};
use super::solver_cache::{
    CachedContactPoint, EstimatedBallMeta, GkPuntDropPlan, PoseCaches, clip_cache_key,
    clip_spin_cache_key, compute_estimated_ball_meta, filter_valid_contacts,
    is_estimated_ball_clip_path, resolve_held_ball_for_pose,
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
        let ball = self.eval_ball_for_pose(clip, &pose, f, opts);
        self.build_solved_result(&pose, opts.root_motion, ball)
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
        let ball = self.eval_ball_for_pose(clip, &pose, f, opts);
        self.build_render_frame(&pose, opts.root_motion, ball)
    }

    /// Evaluates BOTH full solved bone transforms and the 25-joint [`RenderSkeletonFrame`] in one `solve_pose_si` pass.
    pub fn evaluate_full_and_render(
        &self,
        clip: &AnimClipData,
        frame: f64,
        opts: AnimPlaybackOptions,
    ) -> (SolvedFrameResult, RenderSkeletonFrame) {
        let f = frame.clamp(0.0, f64::from(clip.total_frames));
        let pose = solve_pose_si(&self.rig, clip, f, opts.mirror, opts.root_motion);
        let ball = self.eval_ball_for_pose(clip, &pose, f, opts);
        let full = self.build_solved_result(&pose, opts.root_motion, ball.clone());
        let render = self.build_render_frame(&pose, opts.root_motion, ball);
        (full, render)
    }

    /// Resolves any rig bone position in glTF Y-up space from a solved bone pose map (including `_END` leaf joints).
    pub fn resolve_bone_gltf_pos(&self, bone_name: &str, bones: &BTreeMap<String, SolvedBonePose>) -> Option<Vec3> {
        self.resolve_bone_gltf_tr(bone_name, bones).map(|(p, _)| p)
    }

    fn resolve_bone_gltf_tr(&self, bone_name: &str, bones: &BTreeMap<String, SolvedBonePose>) -> Option<(Vec3, Quat)> {
        if let Some(b) = bones.get(bone_name) {
            return Some((b.pos, b.quat));
        }
        let local = self.rig.bone_bind_local.get(bone_name)?;
        let parent_name = local.parent_name.as_deref()?;
        let (pp, pq) = self.resolve_bone_gltf_tr(parent_name, bones)?;
        let lp_gltf = si_pos_to_gltf(local.local_pos);
        let lq_gltf = si_quat_to_gltf(local.local_rot);
        Some((v_add(pp, q_rot(pq, lp_gltf)), q_norm(q_mul(pq, lq_gltf))))
    }

    fn build_solved_result(
        &self,
        pose: &SolvedPoseSi,
        root_motion: bool,
        ball: (Option<String>, f64, Option<Vec3>, bool, Option<[f32; 2]>),
    ) -> SolvedFrameResult {
        let mut bone_world_gltf = BTreeMap::new();
        for (name, &p) in &pose.si_pos {
            if let Some(&q) = pose.si_rot.get(name) {
                bone_world_gltf.insert(name.clone(), SolvedBonePose { pos: si_pos_to_gltf(p), quat: si_quat_to_gltf(q) });
            }
        }
        let root_offset_gltf = if root_motion { si_pos_to_gltf([pose.rcx - pose.r0x, pose.rcy - pose.r0y, 0.0]) } else { [0.0, 0.0, 0.0] };
        SolvedFrameResult {
            bone_world_gltf, root_offset_gltf, root_yaw_gltf: pose.root_yaw, root_speed_ms: pose.root_speed_ms,
            active_contact_node: ball.0, contact_flash: ball.1, ball_pos_gltf: ball.2, ball_is_estimated: ball.3,
        }
    }

    fn build_render_frame(
        &self,
        pose: &SolvedPoseSi,
        root_motion: bool,
        ball: (Option<String>, f64, Option<Vec3>, bool, Option<[f32; 2]>),
    ) -> RenderSkeletonFrame {
        let root = (pose.root_cur_si_pos, pose.root_cur_si_q);
        let mut joints = [[0.0f32; 3]; RENDER_JOINT_COUNT];
        for (idx, bone_name) in RenderJoint::BONE_NAMES.iter().enumerate() {
            if let Some((p_si, _)) = self.rig.resolve_bone_world_si(bone_name, &pose.si_pos, &pose.si_rot, root) {
                let g = si_pos_to_gltf(p_si);
                joints[idx] = [g[0] as f32, g[1] as f32, g[2] as f32];
            }
        }
        let head_fwd_si = pose.si_rot.get("Character_Head").map(|&hq| v_norm(q_rot(hq, [0.0, 1.0, 0.0]))).unwrap_or([0.0, 1.0, 0.0]);
        let hf_g = si_pos_to_gltf(head_fwd_si);
        let root_off = if root_motion { si_pos_to_gltf([pose.rcx - pose.r0x, pose.rcy - pose.r0y, 0.0]) } else { [0.0, 0.0, 0.0] };
        RenderSkeletonFrame {
            joints, pelvis_height: joints[RenderJoint::Pelvis as usize][1],
            root_offset_gltf: [root_off[0] as f32, root_off[1] as f32, root_off[2] as f32],
            root_yaw_rad: pose.root_yaw as f32, root_speed_ms: pose.root_speed_ms as f32,
            head_forward_gltf: [hf_g[0] as f32, hf_g[1] as f32, hf_g[2] as f32],
            ball_pos_gltf: ball.2.map(|b| [b[0] as f32, b[1] as f32, b[2] as f32]),
            contact_flash: ball.1 as f32, active_contact_node: ball.0, ball_is_estimated: ball.3,
            contact_world_xz: ball.4,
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
    ) -> (Option<String>, f64, Option<Vec3>, bool, Option<[f32; 2]>) {
        let c_pts = self.get_cached_contacts(clip, opts.mirror);
        if c_pts.is_empty() {
            if is_estimated_ball_clip_path(&clip.path) {
                let meta = self.get_cached_estimated_ball(clip, opts.mirror);
                let pos_si = evaluate_estimated_ball_si(&self.rig, pose, meta, frame, clip.total_frames, opts.mirror, opts.root_motion);
                return (None, 0.0, Some(si_pos_to_gltf(pos_si)), true, None);
            }
            return (None, 0.0, None, false, None);
        }
        let gk_plan = if c_pts[0].action_id == 7 { Some(self.get_cached_gk_punt(clip, &c_pts[0], opts.mirror)) } else { None };
        let out = evaluate_ball_trajectory(&BallEvalContext {
            rig: &self.rig, clip, pose, c_pts: &c_pts, gk_plan: gk_plan.as_ref(),
            frame, mirror: opts.mirror, root_motion: opts.root_motion,
        });
        let r_xz = out.ripple_pos_si.map(|p| { let g = si_pos_to_gltf(p); [g[0] as f32, g[2] as f32] });
        (out.active_contact_node, out.contact_flash, Some(si_pos_to_gltf(out.ball_pos_si)), false, r_xz)
    }

    /// Samples a scrub-deterministic signed rolling and side-spin ball quaternion for solo preview playback.
    pub fn sample_solo_ball_spin(&self, clip: &AnimClipData, frame: f64, opts: AnimPlaybackOptions) -> [f32; 4] {
        if filter_valid_contacts(clip).is_empty() && !is_estimated_ball_clip_path(&clip.path) {
            return [0.0, 0.0, 0.0, 1.0];
        }
        let key = clip_spin_cache_key(clip, opts);
        if let Ok(mut g) = self.caches.lock() && let Some(hit) = g.solo_spin.get(&key) {
            return sample_ball_spin_table_f32(&hit, frame);
        }
        let n = clip.total_frames.max(1) as usize;
        let dt = 1.0 / if clip.fps > 0 { f64::from(clip.fps) } else { 60.0 };
        let last_f = self.get_cached_contacts(clip, opts.mirror).last().map_or(u32::MAX, |c| c.frame);
        let out_side = clip.ball.out_side_spin * if opts.mirror { -1.0 } else { 1.0 };
        let (mut tbl, mut cur_q, mut prev_pos) = (Vec::with_capacity(n + 1), [0.0, 0.0, 0.0, 1.0], None);
        for f in 0..=n {
            let pose = solve_pose_si(&self.rig, clip, f as f64, opts.mirror, opts.root_motion);
            if let Some(bp) = self.eval_ball_for_pose(clip, &pose, f as f64, opts).2 {
                if let Some(pp) = prev_pos {
                    let side = if (f as u32) > last_f { out_side } else { 0.0 };
                    let (step, next_q) = compute_ball_spin_step(cur_q, pp, bp, dt, side);
                    if let Some(prev_slot) = tbl.last_mut() { *prev_slot = step; }
                    cur_q = next_q;
                }
                prev_pos = Some(bp);
            }
            tbl.push(BallSpinStep { q: cur_q, ..BallSpinStep::default() });
        }
        let out = sample_ball_spin_table_f32(&tbl, frame);
        if let Ok(mut g) = self.caches.lock() { g.solo_spin.insert(key, tbl); }
        out
    }

    fn get_cached_estimated_ball(&self, clip: &AnimClipData, mirror: bool) -> EstimatedBallMeta {
        let key = clip_cache_key(clip, mirror);
        if let Ok(mut guard) = self.caches.lock() && let Some(hit) = guard.estimated_ball.get(&key) {
            return hit;
        }
        let p0 = solve_pose_si(&self.rig, clip, 0.0, mirror, true);
        let meta = compute_estimated_ball_meta(&self.rig, clip, &p0);
        if let Ok(mut guard) = self.caches.lock() { guard.estimated_ball.insert(key, meta); }
        meta
    }

    fn get_cached_contacts(&self, clip: &AnimClipData, mirror: bool) -> Vec<CachedContactPoint> {
        let valid = filter_valid_contacts(clip);
        if valid.is_empty() { return Vec::new(); }
        let key = clip_cache_key(clip, mirror);
        if let Ok(mut guard) = self.caches.lock() && let Some(hit) = guard.contacts.get(&key) {
            return hit;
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
                    root_delta: [p.rcx - p.r0x, p.rcy - p.r0y],
                }
            })
            .collect();
        if let Ok(mut guard) = self.caches.lock() { guard.contacts.insert(key, computed.clone()); }
        computed
    }

    fn get_cached_gk_punt(&self, clip: &AnimClipData, first: &CachedContactPoint, mirror: bool) -> GkPuntDropPlan {
        let key = clip_cache_key(clip, mirror);
        if let Ok(mut guard) = self.caches.lock() && let Some(hit) = guard.gk_punt.get(&key) {
            return hit;
        }
        let plan = self.compute_gk_punt_drop_plan(clip, first, mirror);
        if let Ok(mut guard) = self.caches.lock() { guard.gk_punt.insert(key, plan.clone()); }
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
