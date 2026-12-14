//! Exact 2-bone analytical IK solver with soft-extension clamping (`0x1808f5bb0`, `0x1808d48e0`).

use super::math3d::{
    Quat, Vec3, basis8c0, q_from_axis_angle, q_from_mat_cols, q_from_to, q_rot, v_add, v_cross,
    v_dot, v_len, v_norm, v_scale, v_sub,
};

/// Input geometry and pole parameters for [`solve_2bone_ik`].
#[derive(Debug, Clone, Copy)]
pub struct IkInput {
    pub l1: f64,
    pub l2: f64,
    pub parent_cols: [Vec3; 3],
    pub root_pos: Vec3,
    pub target_pos: Vec3,
    pub side_sign: f64,
    pub pole_sign: f64,
    pub swivel_rad: f64,
}

/// Output joint position and segment orientations of [`solve_2bone_ik`].
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct IkResult {
    pub mid_pos: Vec3,
    pub up_q: Quat,
    pub low_q: Quat,
    pub clamped_target: Vec3,
}

/// Solves 2-bone limb IK matching native `0x1808f5bb0` and `0x1808d48e0` soft-extension clamp.
pub fn solve_2bone_ik(input: &IkInput) -> IkResult {
    let mut diff = v_sub(input.target_pos, input.root_pos);
    let mut dist2 = v_dot(diff, diff);
    let mut dist = dist2.max(1e-10).sqrt();
    let max_len = input.l1 + input.l2;
    let soft_margin = max_len * 0.005;
    let mut clamped_target = input.target_pos;

    let hard_max = max_len - 0.002;
    if dist > max_len - soft_margin && dist > 1e-6 {
        let exp_term = ((max_len - soft_margin - dist) / soft_margin).exp();
        let soft_dist = hard_max.min(max_len - soft_margin * exp_term);
        diff = v_scale(diff, soft_dist / dist);
        dist = soft_dist;
        dist2 = dist * dist;
        clamped_target = v_add(input.root_pos, diff);
    }

    let min_dist = (input.l1 - input.l2).abs() + 0.015;
    if dist < min_dist {
        let d_len = v_len(diff);
        let u_dir = if d_len > 1e-6 {
            v_scale(diff, 1.0 / d_len)
        } else {
            v_scale(input.parent_cols[2], -1.0)
        };
        diff = v_scale(u_dir, min_dist);
        dist = min_dist;
        dist2 = dist * dist;
        clamped_target = v_add(input.root_pos, diff);
    }

    let dir_v = v_scale(diff, 1.0 / v_len(diff).max(1e-6));
    let bend_ref = v_scale(input.parent_cols[1], input.pole_sign);
    let ref_dir = if input.pole_sign <= 0.0 {
        v_scale(input.parent_cols[0], input.side_sign)
    } else {
        v_scale(input.parent_cols[2], -1.0)
    };

    let q_align = q_from_to(ref_dir, dir_v);
    let mut pole_v = q_rot(q_align, bend_ref);
    if input.swivel_rad.abs() > 1e-7 {
        pole_v = q_rot(q_from_axis_angle(dir_v, input.swivel_rad), pole_v);
    }
    pole_v = v_norm(pole_v);

    let l1_sq = input.l1 * input.l1;
    let l2_sq = input.l2 * input.l2;
    let a = (dist2 + (l1_sq - l2_sq)) / (2.0 * dist);
    let h = (l1_sq - a * a).max(0.000_244_140_62).sqrt();
    let upper_vec = v_add(v_scale(dir_v, a), v_scale(pole_v, h));
    let mid_pos = v_add(input.root_pos, upper_vec);

    let lower_x = v_scale(v_norm(v_sub(clamped_target, mid_pos)), input.side_sign);
    let hinge = v_cross(v_scale(pole_v, -input.pole_sign), dir_v);
    let low_cols = basis8c0(lower_x, hinge);
    let low_q = q_from_mat_cols(low_cols[0], low_cols[1], low_cols[2]);

    let upper_x = v_scale(v_norm(upper_vec), input.side_sign);
    let up_cols = basis8c0(upper_x, low_cols[2]);
    let up_q = q_from_mat_cols(up_cols[0], up_cols[1], up_cols[2]);

    IkResult {
        mid_pos,
        up_q,
        low_q,
        clamped_target,
    }
}
