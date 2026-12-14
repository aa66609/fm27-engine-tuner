//! Pass 1/2 segment anchor chaining, 60Hz dynamic defender pursuit baking, and 2D cylinder separation.

use super::choreography_types::{ActorSegment, ActorSlot, DuelActorPlan};
use super::stage_physics::{
    AttackerTrackSample, CylinderActorEntry, PursuitSample, ResolvedSegment, STAGE_FPS,
    evaluate_segment,
};
use super::stage_pose::rotate_xz;
use crate::pose::{AnimPlaybackOptions, SianimPoseSolver, SolvedBonePose, Vec3, wrap_angle_pi};
use crate::sianim::AnimClipData;
use std::collections::{BTreeMap, HashMap};
use std::sync::Arc;

struct PursuitInput<'a> {
    seg: &'a ActorSegment,
    slot: ActorSlot,
    def_init_x: f64,
    att_init_x: f64,
    has_prev: bool,
    prev_hips: [f64; 2],
    prev_vel: [f64; 2],
    prev_live_yaw: f64,
    desired_yaw_rad: f64,
    eff_vel: [f64; 2],
    clip_nat_speed: f64,
}

/// Measures natural locomotion ground speed (`m/s`) from `seg.clip_speed_mps` or root offset.
pub fn measure_clip_natural_speed(solver: Option<&SianimPoseSolver>, clip: Option<&AnimClipData>, seg: &ActorSegment) -> f64 {
    if let Some(spd) = seg.clip_speed_mps.filter(|s| s.is_finite() && *s > 0.05) {
        return spd;
    }
    let (Some(sol), Some(cl)) = (solver, clip) else { return 3.0; };
    let fps = if cl.fps > 0 { f64::from(cl.fps) } else { STAGE_FPS };
    let last_f = f64::from(cl.total_frames.saturating_sub(1));
    let dur = (last_f / fps).max(1.0 / fps);
    let opts = AnimPlaybackOptions { mirror: seg.mirror, root_motion: true };
    let s_end = sol.evaluate(cl, last_f, opts);
    let avg_spd = s_end.root_offset_gltf[0].hypot(s_end.root_offset_gltf[2]) / dur;
    if avg_spd > 0.15 { return avg_spd; }
    let s_mid = sol.evaluate(cl, (last_f * 0.5).floor(), opts);
    s_mid.root_speed_ms.max(0.4)
}

/// Resolves all segments for one actor (Pass 1 attackers, Pass 2 defenders with optional pursuit table).
pub fn resolve_actor_segments(
    plan: &DuelActorPlan,
    clips: &HashMap<String, Arc<AnimClipData>>,
    solver: Option<&SianimPoseSolver>,
    att_track: Option<&[AttackerTrackSample]>,
    att_init_local_x: f64,
) -> Vec<ResolvedSegment> {
    let segs = &plan.segments;
    let is_attacker = plan.slot == ActorSlot::Attacker;
    let mut resolved = Vec::with_capacity(segs.len());
    let (mut has_prev, mut prev_hips, mut prev_anchor, mut prev_yaw, mut prev_live_yaw, mut prev_vel) =
        (false, [0.0; 2], [0.0; 2], 0.0, 0.0, [0.0; 2]);
    let (mut prev_pose, mut prev_ball): (Option<BTreeMap<String, SolvedBonePose>>, Option<Vec3>) = (None, None);

    for (i, seg) in segs.iter().enumerate() {
        let clip = clips.get(&seg.clip_key).cloned();
        let desired_yaw_rad = wrap_angle_pi(seg.start_yaw_deg.to_radians());
        let is_loco = clip.as_ref().is_some_and(|c| c.bank.as_str().starts_with("loco_"))
            || seg.clip_key.starts_with("loco_");
        let (mut eff_vx, mut eff_vz, mut use_vel) = (0.0, 0.0, false);
        if let Some([vx, vz]) = seg
            .velocity_xz
            .filter(|v| v[0].is_finite() && v[1].is_finite() && (v[0].abs() > 1e-4 || v[1].abs() > 1e-4))
        {
            (eff_vx, eff_vz, use_vel) = (vx, vz, true);
        } else if !seg.root_motion && i + 1 < segs.len() && seg.duration_sec > 0.05 && !seg.dynamic_track_attacker {
            let (dx, dz) = (segs[i + 1].start_pos[0] - seg.start_pos[0], segs[i + 1].start_pos[1] - seg.start_pos[1]);
            if dx.hypot(dz) > 0.05 {
                (eff_vx, eff_vz, use_vel) = (dx / seg.duration_sec, dz / seg.duration_sec, true);
            }
        }
        let nat_spd = measure_clip_natural_speed(solver, clip.as_deref(), seg);
        let playback_rate = if seg.playback_rate.is_finite() && seg.playback_rate > 0.0 {
            seg.playback_rate.clamp(0.55, 1.45)
        } else if is_loco && use_vel {
            let g_spd = eff_vx.hypot(eff_vz);
            if g_spd < 0.08 { 0.60 } else { (g_spd / nat_spd.max(0.4)).clamp(0.55, 1.45) }
        } else {
            1.0
        };
        let fps = clip.as_ref().map_or(STAGE_FPS, |c| if c.fps > 0 { f64::from(c.fps) } else { STAGE_FPS });
        let total_f = f64::from(clip.as_ref().map_or(60, |c| c.total_frames.max(1)));
        let xf_sec = seg.loop_crossfade_sec.filter(|&v| v > 0.0).unwrap_or(0.10);
        let loop_xf = if is_loco { (xf_sec * fps).round().max(2.0).min((total_f * 0.25).floor()) } else { 0.0 };

        let eval_rm0 = !use_vel && !seg.dynamic_track_attacker && seg.root_motion;
        let solved0 = solver.and_then(|s| {
            clip.as_deref()
                .map(|c| s.evaluate(c, 0.0, AnimPlaybackOptions { mirror: seg.mirror, root_motion: eval_rm0 }))
        });
        let baked_yaw0 = if seg.align_yaw { solved0.as_ref().map_or(0.0, |s| s.root_yaw_gltf) } else { 0.0 };
        let yaw_rad = wrap_angle_pi(desired_yaw_rad - baked_yaw0);
        let (anchor_x, anchor_z) = if !has_prev {
            (seg.start_pos[0], seg.start_pos[1])
        } else if let Some(s0) = solved0.as_ref() {
            let hp0 = s0.bone_world_gltf.get("Character_Hips");
            let (wx, wz) = rotate_xz(hp0.map_or(0.0, |b| b.pos[0]), hp0.map_or(0.0, |b| b.pos[2]), yaw_rad);
            (prev_hips[0] - wx, prev_hips[1] - wz)
        } else {
            (prev_hips[0], prev_hips[1])
        };

        let pursuit_table = if !is_attacker && seg.dynamic_track_attacker {
            att_track.filter(|t| !t.is_empty()).map(|track| {
                let def_init_x = segs.first().map_or(seg.start_pos[0], |s| s.start_pos[0]);
                build_pursuit_table(&PursuitInput {
                    seg, slot: plan.slot, def_init_x, att_init_x: att_init_local_x,
                    has_prev, prev_hips, prev_vel, prev_live_yaw, desired_yaw_rad,
                    eff_vel: [eff_vx, eff_vz], clip_nat_speed: nat_spd,
                }, track)
            })
        } else {
            None
        };
        let entry = ResolvedSegment {
            seg: seg.clone(), clip, anchor_x, anchor_z, desired_yaw_rad, yaw_rad, baked_yaw0,
            is_loco_clip: is_loco, align_yaw: seg.align_yaw, cancel_loco_yaw: is_loco,
            eff_vel_x: eff_vx, eff_vel_z: eff_vz, use_velocity_translation: use_vel, playback_rate,
            clip_nat_speed: nat_spd, loop_crossfade_frames: loop_xf,
            prev_end_anchor_x: prev_anchor[0], prev_end_anchor_z: prev_anchor[1],
            prev_end_yaw_rad: prev_yaw, prev_end_live_yaw: prev_live_yaw,
            prev_end_vel_x: prev_vel[0], prev_end_vel_z: prev_vel[1],
            prev_end_pose: prev_pose.clone(), prev_end_ball_world: prev_ball,
            incoming_ball_plan: None, pursuit_table,
        };
        if i + 1 < segs.len() {
            let next_start = segs[i + 1].start_sec;
            let end_lt = if next_start > seg.start_sec {
                (next_start - seg.start_sec).clamp(0.0, seg.duration_sec.max(0.0))
            } else {
                seg.duration_sec.max(0.0)
            };
            let allow_carry = seg.role_tag == "approach";
            let end_ev = evaluate_segment(&entry, end_lt, solver, is_attacker, allow_carry);
            prev_vel = if let Some(pt) = entry.pursuit_table.as_deref().filter(|t| !t.is_empty()) {
                let s = pt[((end_lt * STAGE_FPS).round() as usize).min(pt.len() - 1)];
                [s.vx, s.vz]
            } else if use_vel {
                [eff_vx, eff_vz]
            } else if end_lt >= 1.0 / STAGE_FPS {
                let pe = evaluate_segment(&entry, end_lt - 1.0 / STAGE_FPS, solver, is_attacker, allow_carry);
                [(end_ev.hips_world_x - pe.hips_world_x) * STAGE_FPS, (end_ev.hips_world_z - pe.hips_world_z) * STAGE_FPS]
            } else {
                [0.0, 0.0]
            };
            has_prev = true;
            prev_hips = [end_ev.hips_world_x, end_ev.hips_world_z];
            prev_anchor = [end_ev.root_anchor_x, end_ev.root_anchor_z];
            prev_yaw = end_ev.yaw_rad;
            prev_live_yaw = end_ev.live_yaw;
            prev_pose = end_ev.solved_pose;
            prev_ball = end_ev.ball_world;
        }
        resolved.push(entry);
    }
    resolved
}

fn build_pursuit_table(inp: &PursuitInput<'_>, track: &[AttackerTrackSample]) -> Vec<PursuitSample> {
    let stop_r = inp.seg.stop_radius_m.filter(|v| v.is_finite()).map_or(1.05, |v| v.clamp(0.72, 2.2));
    let max_spd = (if inp.clip_nat_speed > 0.8 { inp.clip_nat_speed * 1.25 } else { 4.0 }).clamp(2.6, 5.6);
    let dt = 1.0 / STAGE_FPS;
    let n_steps = ((inp.seg.duration_sec.max(0.05) * STAGE_FPS).ceil() as usize + 1).max(2);
    let (mut cx, mut cz) = if inp.has_prev { (inp.prev_hips[0], inp.prev_hips[1]) } else { (inp.seg.start_pos[0], inp.seg.start_pos[1]) };
    let (mut vx, mut vz) = if inp.has_prev { (inp.prev_vel[0], inp.prev_vel[1]) } else { (inp.eff_vel[0], inp.eff_vel[1]) };
    let mut cur_yaw = if inp.has_prev { inp.prev_live_yaw } else { inp.desired_yaw_rad };
    let mut anim_f = 0.0;
    let side_sign = if (inp.def_init_x - inp.att_init_x).abs() > 0.08 {
        (inp.def_init_x - inp.att_init_x).signum()
    } else if inp.slot == ActorSlot::Def2 { -1.0 } else { 1.0 };

    let mut table = Vec::with_capacity(n_steps);
    for k in 0..n_steps {
        let wt = inp.seg.start_sec + k as f64 * dt;
        let t_idx = ((wt * STAGE_FPS).round() as usize).min(track.len() - 1);
        let (att, att_prev) = (track[t_idx], track[t_idx.saturating_sub(1)]);
        let (att_vx, att_vz) = ((att.x - att_prev.x) * STAGE_FPS, (att.z - att_prev.z) * STAGE_FPS);
        let (to_x, to_z) = (att.x - cx, att.z - cz);
        let dist = to_x.hypot(to_z);
        let (mut des_vx, mut des_vz) = (0.0, 0.0);
        if dist > stop_r + 0.04 {
            let des_spd = max_spd.min(0.9 + (dist - stop_r) * 2.5);
            (des_vx, des_vz) = ((to_x / dist) * des_spd, (to_z / dist) * des_spd);
        } else if dist < stop_r - 0.08 && dist > 1e-4 {
            let (away_x, away_z) = (-to_x / dist, -to_z / dist);
            let att_spd = att_vx.hypot(att_vz);
            let (lat_x, lat_z) = if att_spd > 0.4 {
                ((-att_vz / att_spd) * side_sign, (att_vx / att_spd) * side_sign)
            } else { (side_sign, 0.0) };
            let push_spd = max_spd.min(1.4 + (stop_r - dist) * 3.8);
            let (mx, mz) = (away_x * 0.65 + lat_x * 0.76, away_z * 0.65 + lat_z * 0.76);
            let ml = mx.hypot(mz).max(1e-6);
            (des_vx, des_vz) = ((mx / ml) * push_spd, (mz / ml) * push_spd);
        }
        let max_dv = 6.5 * dt;
        let (dvx, dvz) = (des_vx - vx, des_vz - vz);
        let dv = dvx.hypot(dvz);
        if dv > max_dv && dv > 1e-6 {
            vx += (dvx / dv) * max_dv;
            vz += (dvz / dv) * max_dv;
        } else {
            (vx, vz) = (des_vx, des_vz);
        }
        let spd = vx.hypot(vz);
        if k > 0 { cx += vx * dt; cz += vz * dt; }
        let target_yaw = if dist > 0.15 { to_x.atan2(to_z) } else { cur_yaw };
        cur_yaw = wrap_angle_pi(cur_yaw + wrap_angle_pi(target_yaw - cur_yaw).clamp(-6.0 * dt, 6.0 * dt));
        if k > 0 {
            anim_f += if spd < 0.18 { 0.14 } else { (spd / inp.clip_nat_speed.max(0.45)).clamp(0.55, 1.45) };
        }
        table.push(PursuitSample { x: cx, z: cz, vx, vz, yaw: cur_yaw, anim_frame: anim_f, speed: spd });
    }
    table
}

/// Deterministic 6-iteration 2D pod-local cylinder separation (`0.72m` def-def, `0.68m` att-def, `0.54m` steal window).
pub fn solve_pod_cylinder_separation(
    actors: &mut [CylinderActorEntry],
    is_steal_window: bool,
    tackler_slot: Option<ActorSlot>,
) {
    let n = actors.len();
    for _ in 0..6 {
        for i in 0..n {
            for j in (i + 1)..n {
                let (dx, dz) = (
                    (actors[j].hips_x + actors[j].push_x) - (actors[i].hips_x + actors[i].push_x),
                    (actors[j].hips_z + actors[j].push_z) - (actors[i].hips_z + actors[i].push_z),
                );
                let dist = dx.hypot(dz);
                let (a_atk, b_atk) = (actors[i].slot == ActorSlot::Attacker, actors[j].slot == ActorSlot::Attacker);
                let (min_d, wa, wb) = if a_atk || b_atk {
                    let def_slot = if a_atk { actors[j].slot } else { actors[i].slot };
                    let min_d = if is_steal_window && tackler_slot == Some(def_slot) { 0.54 } else { 0.68 };
                    (min_d, if a_atk { 0.20 } else { 0.80 }, if b_atk { 0.20 } else { 0.80 })
                } else {
                    (0.72, 0.50, 0.50)
                };
                if dist < min_d {
                    let (nx, nz) = if dist > 1e-4 { (dx / dist, dz / dist) } else { let th = i as f64 * 1.9 + j as f64 * 2.7; (th.cos(), th.sin()) };
                    let ov = min_d - dist;
                    actors[i].push_x -= nx * ov * wa;
                    actors[i].push_z -= nz * ov * wa;
                    actors[j].push_x += nx * ov * wb;
                    actors[j].push_z += nz * ov * wb;
                }
            }
        }
    }
}
