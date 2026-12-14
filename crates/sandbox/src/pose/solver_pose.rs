//! Per-frame 86-bone pose evaluation, spine/neck Hermite, boot-sole grounding, and raw contact solver.

use super::ik::{IkInput, solve_2bone_ik};
use super::math3d::{
    Quat, Vec3, basis8c0, q_from_axis_angle, q_from_euler_zyx, q_from_mat_cols, q_mul, q_norm,
    q_rot, q_to_cols, v_add, v_norm, v_scale, v_sub,
};
use super::solver_rig::{
    ArmBindConstants, FEMALE_HIPS_BIND, FEMALE_HIPS_Z, FEMALE_SP0_FROM_BK9, FEMALE_SP3_FROM_BK12,
    FEMALE_SPINE_FLEX, FEMALE_TOE_Z, LegBindConstants, MALE_HIPS_BIND, MALE_HIPS_Z,
    MALE_SP0_FROM_BK9, MALE_SP3_FROM_BK12, MALE_SPINE_FLEX, MALE_TOE_Z, SolvedPoseSi, SolverRig,
};
use super::spline::{eval_spline_scalar, eval_spline_vec2, eval_spline_vec3};
use crate::sianim::{AnimClipData, DecodedTrack};
use std::collections::{BTreeMap, HashMap};

struct TorsoFrame {
    hips_pos: Vec3,
    hips_q: Quat,
    hips_cols: [Vec3; 3],
    torso_pos: Vec3,
    torso_q: Quat,
    torso_cols: [Vec3; 3],
}

struct LegTarget {
    foot_target: Vec3,
    foot_slot_q: Quat,
    swivel_rad: f64,
    toe_roll: f64,
    has_foot_track: bool,
}

struct ArmTarget {
    hand_target: Vec3,
    hand_slot_q: Quat,
    sh_slot_q: Quat,
    swivel_rad: f64,
}

struct BoneTables {
    si_pos: HashMap<String, Vec3>,
    si_rot: HashMap<String, Quat>,
}

impl BoneTables {
    fn set(&mut self, name: &str, pos: Vec3, quat: Quat) {
        self.si_pos.insert(name.to_string(), pos);
        self.si_rot.insert(name.to_string(), q_norm(quat));
    }
}

fn hermite_vec3(p0: Vec3, p1: Vec3, t0: Vec3, t1: Vec3, u: f64) -> Vec3 {
    let (u2, u3) = (u * u, u * u * u);
    let h01 = 3.0 * u2 - 2.0 * u3;
    let (h00, h10, h11) = (1.0 - h01, u3 - 2.0 * u2 + u, u3 - u2);
    [
        p0[0] * h00 + p1[0] * h01 + t0[0] * h10 + t1[0] * h11,
        p0[1] * h00 + p1[1] * h01 + t0[1] * h10 + t1[1] * h11,
        p0[2] * h00 + p1[2] * h01 + t0[2] * h10 + t1[2] * h11,
    ]
}

fn lerp_vec3(a: Vec3, b: Vec3, t: f64) -> Vec3 {
    [a[0] * (1.0 - t) + b[0] * t, a[1] * (1.0 - t) + b[1] * t, a[2] * (1.0 - t) + b[2] * t]
}

fn retarget_hips_torso(
    rig: &SolverRig,
    clip: &AnimClipData,
    mirror: bool,
    shift: [f64; 2],
    quats: (Quat, Quat),
    raw: (Vec3, Vec3),
) -> (Vec3, Vec3, f64, f64, f64) {
    let clip_female = clip.rig_gender.is_female();
    let (src_hz, src_tz, src_flex) = if clip_female { (FEMALE_HIPS_Z, FEMALE_TOE_Z, FEMALE_SPINE_FLEX) } else { (MALE_HIPS_Z, MALE_TOE_Z, MALE_SPINE_FLEX) };
    let (dst_hz, dst_tz, dst_flex) = if rig.is_female { (FEMALE_HIPS_Z, FEMALE_TOE_Z, FEMALE_SPINE_FLEX) } else { (MALE_HIPS_Z, MALE_TOE_Z, MALE_SPINE_FLEX) };
    if clip_female == rig.is_female {
        return (raw.0, raw.1, src_tz, dst_tz, 1.0);
    }
    let leg_scale = (dst_hz - dst_tz) / (src_hz - src_tz);
    if !clip.tracks.contains_key(&9) && !clip.tracks.contains_key(&12) {
        return (raw.0, raw.1, src_tz, dst_tz, leg_scale);
    }
    let src_hb = if clip_female { FEMALE_HIPS_BIND } else { MALE_HIPS_BIND };
    let dst_hb = if rig.is_female { FEMALE_HIPS_BIND } else { MALE_HIPS_BIND };
    let src_hp = if clip.tracks.contains_key(&9) {
        raw.0
    } else {
        [if mirror { -src_hb[0] } else { src_hb[0] } - shift[0], src_hb[1] - shift[1], src_hb[2]]
    };
    let hp_out = if clip.tracks.contains_key(&9) {
        [raw.0[0], raw.0[1] + (dst_hb[1] - src_hb[1]), (raw.0[2] - src_tz) * leg_scale + dst_tz]
    } else {
        raw.0
    };
    let tp_out = if clip.tracks.contains_key(&12) {
        let (s0, s3) = if clip_female { (FEMALE_SP0_FROM_BK9, FEMALE_SP3_FROM_BK12) } else { (MALE_SP0_FROM_BK9, MALE_SP3_FROM_BK12) };
        let src_sp0 = v_add(src_hp, q_rot(quats.0, s0));
        let src_sp3 = v_add(raw.1, q_rot(quats.1, s3));
        let dst_hp = v_add(hp_out, q_rot(quats.0, rig.hips_off));
        let dst_sp0 = v_add(dst_hp, q_rot(quats.0, rig.sp0_off));
        let dst_sp3 = v_add(dst_sp0, v_scale(v_sub(src_sp3, src_sp0), dst_flex / src_flex));
        v_sub(dst_sp3, q_rot(quats.1, rig.sp3_off))
    } else {
        raw.1
    };
    (hp_out, tp_out, src_tz, dst_tz, leg_scale)
}

fn solve_spine_and_neck(rig: &SolverRig, tf: &TorsoFrame, head_pos: Vec3, head_q: Quat, out: &mut BoneTables) {
    let sp0 = v_add(tf.hips_pos, q_rot(tf.hips_q, rig.sp0_off));
    let sp3 = v_add(tf.torso_pos, q_rot(tf.torso_q, rig.sp3_off));
    let sp3_q = q_mul(tf.torso_q, rig.sp3_bind_q);
    out.set("Character_Spine3", sp3, sp3_q);

    let (sp_t0, sp_t1) = (q_rot(tf.hips_q, rig.sp_t0_local), q_rot(sp3_q, rig.sp_t1_local));
    let sp_pts = [
        sp0,
        hermite_vec3(sp0, sp3, sp_t0, sp_t1, rig.sp_ts[1]),
        hermite_vec3(sp0, sp3, sp_t0, sp_t1, rig.sp_ts[2]),
        sp3,
    ];
    for (k, name) in ["Character_Spine", "Character_Spine1", "Character_Spine2"].iter().enumerate() {
        let fb = (rig.sp_ts[k] + rig.sp_ts[k + 1]) * 0.5;
        let cols = basis8c0(v_norm(v_sub(sp_pts[k], sp_pts[k + 1])), v_scale(lerp_vec3(tf.hips_cols[0], tf.torso_cols[0], fb), -1.0));
        out.set(name, sp_pts[k], q_from_mat_cols(cols[0], cols[1], cols[2]));
    }

    let neck0 = v_add(tf.torso_pos, q_rot(tf.torso_q, rig.neck0_off));
    let neck1 = hermite_vec3(neck0, head_pos, q_rot(tf.torso_q, rig.neck_t0_local), q_rot(head_q, rig.neck_t1_local), rig.neck_t);
    let head_x = q_to_cols(head_q)[0];
    let n0 = basis8c0(v_norm(v_sub(neck0, neck1)), v_scale(lerp_vec3(tf.torso_cols[0], head_x, 0.35), -1.0));
    let n1 = basis8c0(v_norm(v_sub(neck1, head_pos)), v_scale(lerp_vec3(tf.torso_cols[0], head_x, 0.75), -1.0));
    out.set("Character_Neck", neck0, q_from_mat_cols(n0[0], n0[1], n0[2]));
    out.set("Character_Neck1", neck1, q_from_mat_cols(n1[0], n1[1], n1[2]));
    out.set("Character_Head", head_pos, head_q);
}

fn solve_leg_into(leg: &LegBindConstants, tf: &TorsoFrame, tgt: &LegTarget, out: &mut BoneTables) {
    let hip_pos = v_add(tf.hips_pos, q_rot(tf.hips_q, leg.hip_off));
    let foot_q = q_mul(tgt.foot_slot_q, leg.foot_bind_q);
    let toe_q = q_mul(q_mul(foot_q, leg.foot_to_toe_q), q_from_axis_angle([0.0, 0.0, 1.0], tgt.toe_roll));
    let mut grounded = tgt.foot_target;
    if tgt.has_foot_track {
        let ankle_pre = v_add(tgt.foot_target, q_rot(tgt.foot_slot_q, leg.ankle_off));
        let mut min_z = f64::INFINITY;
        for &p in &leg.foot_sole_probes {
            min_z = min_z.min(ankle_pre[2] + q_rot(foot_q, p)[2]);
        }
        for &p in &leg.toe_sole_probes {
            min_z = min_z.min(tgt.foot_target[2] + q_rot(toe_q, p)[2]);
        }
        if min_z < 0.0 {
            grounded[2] -= min_z;
        }
    }
    let ankle_raw = v_add(grounded, q_rot(tgt.foot_slot_q, leg.ankle_off));
    let res = solve_2bone_ik(&IkInput {
        l1: leg.l1, l2: leg.l2, parent_cols: tf.hips_cols, root_pos: hip_pos,
        target_pos: ankle_raw, side_sign: leg.side_sign, pole_sign: 1.0, swivel_rad: tgt.swivel_rad,
    });
    out.set(leg.up_name, hip_pos, res.up_q);
    out.set(leg.leg_name, res.mid_pos, res.low_q);
    out.set(leg.foot_name, res.clamped_target, foot_q);
    out.set(leg.toe_name, v_add(grounded, v_sub(res.clamped_target, ankle_raw)), toe_q);
}

fn solve_arm_into(arm: &ArmBindConstants, tf: &TorsoFrame, tgt: &ArmTarget, out: &mut BoneTables) {
    let sh_pos = v_add(tf.torso_pos, q_rot(tf.torso_q, arm.sh_off));
    let sh_q = q_mul(tf.torso_q, q_mul(arm.sh_bind_q, tgt.sh_slot_q));
    let arm_pos = v_add(sh_pos, v_scale(q_to_cols(sh_q)[0], arm.sh_len * arm.side_sign));
    let res = solve_2bone_ik(&IkInput {
        l1: arm.l1, l2: arm.l2, parent_cols: tf.torso_cols, root_pos: arm_pos,
        target_pos: tgt.hand_target, side_sign: arm.side_sign, pole_sign: -1.0, swivel_rad: tgt.swivel_rad,
    });
    let hand_q = q_mul(q_mul(res.low_q, tgt.hand_slot_q), arm.fa_to_hand_q);
    out.set(arm.sh_name, sh_pos, sh_q);
    out.set(arm.arm_name, arm_pos, res.up_q);
    out.set(arm.fa_name, res.mid_pos, res.low_q);
    out.set(arm.hand_name, res.clamped_target, hand_q);
}

pub(crate) fn solve_pose_si(
    rig: &SolverRig,
    clip: &AnimClipData,
    frame: f64,
    mirror: bool,
    root_motion: bool,
) -> SolvedPoseSi {
    let f = frame.clamp(0.0, f64::from(clip.total_frames));
    let tracks = &clip.tracks;
    let get_pos = |slot: usize, swap: Option<usize>| -> Vec3 {
        let s = if mirror { swap.unwrap_or(slot) } else { slot };
        let v = eval_spline_vec3(tracks.get(&s), f, rig.bk3(s), false);
        if mirror { [-v[0], v[1], v[2]] } else { v }
    };
    let get_rot = |slot: usize, swap: Option<usize>, flip: bool| -> Quat {
        let s = if mirror { swap.unwrap_or(slot) } else { slot };
        let e = eval_spline_vec3(tracks.get(&s), f, rig.bk3(s), true);
        if mirror && flip { q_from_euler_zyx(e[0], -e[1], -e[2]) } else { q_from_euler_zyx(e[0], e[1], e[2]) }
    };
    let get_ang = |slot: usize, swap: Option<usize>, flip: bool| -> f64 {
        let s = if mirror { swap.unwrap_or(slot) } else { slot };
        let a = eval_spline_scalar(tracks.get(&s), f, rig.bk1(s), true);
        if mirror && flip { -a } else { a }
    };

    let r0_raw = eval_spline_vec2(tracks.get(&8), 0.0, rig.bk2(8));
    let rc_raw = eval_spline_vec2(tracks.get(&8), f, rig.bk2(8));
    let rn_raw = eval_spline_vec2(tracks.get(&8), (f + 1.0).min(f64::from(clip.total_frames)), rig.bk2(8));
    let (r0x, r0y) = (if mirror { -r0_raw[0] } else { r0_raw[0] }, r0_raw[1]);
    let (rcx, rcy) = (if mirror { -rc_raw[0] } else { rc_raw[0] }, rc_raw[1]);
    let (rnx, rny) = (if mirror { -rn_raw[0] } else { rn_raw[0] }, rn_raw[1]);
    let root_speed_ms = (rnx - rcx).hypot(rny - rcy) * 60.0;
    let shift = if root_motion { [r0x, r0y] } else { [rcx, rcy] };
    let shift_v = |v: Vec3| [v[0] - shift[0], v[1] - shift[1], v[2]];

    let (hips_q, torso_q) = (get_rot(52, None, true), get_rot(55, None, true));
    let (hips_slot_pos, torso_pos, src_tz, dst_tz, leg_scale) = retarget_hips_torso(
        rig, clip, mirror, shift, (hips_q, torso_q), (shift_v(get_pos(9, None)), shift_v(get_pos(12, None))),
    );
    let tf = TorsoFrame {
        hips_pos: v_add(hips_slot_pos, q_rot(hips_q, rig.hips_off)),
        hips_q,
        hips_cols: q_to_cols(hips_q),
        torso_pos,
        torso_q,
        torso_cols: q_to_cols(torso_q),
    };
    let root_cur_si_pos = [rcx - shift[0], rcy - shift[1], 0.0];
    let root_yaw = get_ang(47, None, true);
    let root_cur_si_q = q_from_axis_angle([0.0, 0.0, 1.0], root_yaw);

    let mut out = BoneTables { si_pos: HashMap::with_capacity(32), si_rot: HashMap::with_capacity(32) };
    out.set("Character_Root", root_cur_si_pos, root_cur_si_q);
    out.set("Character_Hips", tf.hips_pos, tf.hips_q);
    let head_pos = v_add(tf.torso_pos, q_rot(tf.torso_q, get_pos(13, None)));
    let head_q = q_mul(tf.torso_q, q_mul(get_rot(56, None, true), rig.head_bind_q));
    solve_spine_and_neck(rig, &tf, head_pos, head_q, &mut out);

    let needs_retarget = clip.rig_gender.is_female() != rig.is_female;
    let retarget_foot = |raw: Vec3, has: bool| {
        if needs_retarget && has { [raw[0], raw[1], (raw[2] - src_tz) * leg_scale + dst_tz] } else { raw }
    };
    let has_lf = tracks.contains_key(&if mirror { 11 } else { 10 });
    let has_rf = tracks.contains_key(&if mirror { 10 } else { 11 });
    solve_leg_into(&rig.left_leg, &tf, &LegTarget {
        foot_target: retarget_foot(shift_v(get_pos(10, Some(11))), has_lf),
        foot_slot_q: get_rot(53, Some(54), true),
        swivel_rad: get_ang(48, Some(49), true),
        toe_roll: get_ang(41, Some(42), false),
        has_foot_track: has_lf,
    }, &mut out);
    solve_leg_into(&rig.right_leg, &tf, &LegTarget {
        foot_target: retarget_foot(shift_v(get_pos(11, Some(10))), has_rf),
        foot_slot_q: get_rot(54, Some(53), true),
        swivel_rad: get_ang(49, Some(48), true),
        toe_roll: get_ang(42, Some(41), false),
        has_foot_track: has_rf,
    }, &mut out);
    solve_arm_into(&rig.left_arm, &tf, &ArmTarget {
        hand_target: v_add(tf.torso_pos, q_rot(tf.torso_q, get_pos(14, Some(15)))),
        hand_slot_q: get_rot(57, Some(58), false),
        sh_slot_q: get_rot(61, Some(62), false),
        swivel_rad: get_ang(50, Some(51), true),
    }, &mut out);
    solve_arm_into(&rig.right_arm, &tf, &ArmTarget {
        hand_target: v_add(tf.torso_pos, q_rot(tf.torso_q, get_pos(15, Some(14)))),
        hand_slot_q: get_rot(58, Some(57), false),
        sh_slot_q: get_rot(62, Some(61), false),
        swivel_rad: get_ang(51, Some(50), true),
    }, &mut out);

    SolvedPoseSi {
        si_pos: out.si_pos, si_rot: out.si_rot, hips_pos: tf.hips_pos,
        r0x, r0y, rcx, rcy, root_yaw, root_speed_ms, root_cur_si_pos, root_cur_si_q,
    }
}

pub(crate) fn solve_contact_pose_raw(
    rig: &SolverRig,
    tracks: &BTreeMap<usize, DecodedTrack>,
    frame: f64,
) -> (HashMap<String, Vec3>, HashMap<String, Quat>, (Vec3, Quat), Vec3) {
    let get_p = |s: usize| eval_spline_vec3(tracks.get(&s), frame, rig.bk3(s), false);
    let get_r = |s: usize| {
        let e = eval_spline_vec3(tracks.get(&s), frame, rig.bk3(s), true);
        q_from_euler_zyx(e[0], e[1], e[2])
    };
    let get_a = |s: usize| eval_spline_scalar(tracks.get(&s), frame, rig.bk1(s), true);

    let root_xy = eval_spline_vec2(tracks.get(&8), frame, rig.bk2(8));
    let root = ([root_xy[0], root_xy[1], 0.0], q_from_axis_angle([0.0, 0.0, 1.0], get_a(47)));
    let (hips_q, torso_pos, torso_q) = (get_r(52), get_p(12), get_r(55));
    let tf = TorsoFrame {
        hips_pos: v_add(get_p(9), q_rot(hips_q, rig.hips_off)),
        hips_q,
        hips_cols: q_to_cols(hips_q),
        torso_pos,
        torso_q,
        torso_cols: q_to_cols(torso_q),
    };
    let mut out = BoneTables { si_pos: HashMap::with_capacity(28), si_rot: HashMap::with_capacity(28) };
    out.set("Character_Hips", tf.hips_pos, tf.hips_q);
    out.set("Character_Spine3", v_add(torso_pos, q_rot(torso_q, rig.sp3_off)), q_mul(torso_q, rig.sp3_bind_q));
    out.set("Character_Head", v_add(torso_pos, q_rot(torso_q, get_p(13))), q_mul(torso_q, q_mul(get_r(56), rig.head_bind_q)));

    solve_leg_into(&rig.left_leg, &tf, &LegTarget {
        foot_target: get_p(10), foot_slot_q: get_r(53), swivel_rad: get_a(48), toe_roll: get_a(41), has_foot_track: false,
    }, &mut out);
    solve_leg_into(&rig.right_leg, &tf, &LegTarget {
        foot_target: get_p(11), foot_slot_q: get_r(54), swivel_rad: get_a(49), toe_roll: get_a(42), has_foot_track: false,
    }, &mut out);
    solve_arm_into(&rig.left_arm, &tf, &ArmTarget {
        hand_target: v_add(torso_pos, q_rot(torso_q, get_p(14))), hand_slot_q: get_r(57), sh_slot_q: get_r(61), swivel_rad: get_a(50),
    }, &mut out);
    solve_arm_into(&rig.right_arm, &tf, &ArmTarget {
        hand_target: v_add(torso_pos, q_rot(torso_q, get_p(15))), hand_slot_q: get_r(58), sh_slot_q: get_r(62), swivel_rad: get_a(51),
    }, &mut out);

    let sp0 = v_add(tf.hips_pos, q_rot(hips_q, rig.sp0_off));
    let sp3 = v_add(torso_pos, q_rot(torso_q, rig.sp3_off));
    let cols = basis8c0(v_norm(v_sub(sp0, sp3)), v_scale(tf.hips_cols[0], -1.0));
    out.set("Character_Spine", sp0, q_from_mat_cols(cols[0], cols[1], cols[2]));
    (out.si_pos, out.si_rot, root, tf.hips_pos)
}
