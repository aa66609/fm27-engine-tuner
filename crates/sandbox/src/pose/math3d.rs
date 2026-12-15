//! 3D vector, quaternion, orthonormal basis, and Z-up to glTF Y-up coordinate math.

use std::f64::consts::{FRAC_1_SQRT_2, PI, TAU};

/// 3D vector in double precision.
pub type Vec3 = [f64; 3];

/// Quaternion stored as `[x, y, z, w]`.
pub type Quat = [f64; 4];

/// Native FM27 ball radius constant (`0x184cfecf4`) in meters.
pub const BALL_RADIUS: f64 = 0.1112;

/// Gravitational acceleration (`m/s^2`).
pub const GRAVITY: f64 = 9.81;

/// Turf bounce restitution coefficient.
pub const BOUNCE_RESTITUTION: f64 = 0.52;

/// Rolling turf deceleration (`m/s^2`).
pub const TURF_DECEL: f64 = 1.6;

const Q_M: Quat = [0.0, FRAC_1_SQRT_2, FRAC_1_SQRT_2, 0.0];
const Q_M_INV: Quat = [0.0, -FRAC_1_SQRT_2, -FRAC_1_SQRT_2, 0.0];

/// Component-wise vector addition.
pub fn v_add(a: Vec3, b: Vec3) -> Vec3 {
    [a[0] + b[0], a[1] + b[1], a[2] + b[2]]
}

/// Component-wise vector subtraction.
pub fn v_sub(a: Vec3, b: Vec3) -> Vec3 {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

/// Scalar multiplication of a 3D vector.
pub fn v_scale(a: Vec3, s: f64) -> Vec3 {
    [a[0] * s, a[1] * s, a[2] * s]
}

/// Dot product of two 3D vectors.
pub fn v_dot(a: Vec3, b: Vec3) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

/// Cross product of two 3D vectors.
pub fn v_cross(a: Vec3, b: Vec3) -> Vec3 {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}

/// Euclidean length of a 3D vector.
pub fn v_len(a: Vec3) -> f64 {
    (a[0] * a[0] + a[1] * a[1] + a[2] * a[2]).sqrt()
}

/// Unit-length normalization with zero fallback below `1e-10`.
pub fn v_norm(a: Vec3) -> Vec3 {
    let l = v_len(a);
    if l < 1e-10 {
        [0.0, 0.0, 0.0]
    } else {
        [a[0] / l, a[1] / l, a[2] / l]
    }
}

/// Hamilton quaternion product `a * b`.
pub fn q_mul(a: Quat, b: Quat) -> Quat {
    let [ax, ay, az, aw] = a;
    let [bx, by, bz, bw] = b;
    [
        aw * bx + ax * bw + ay * bz - az * by,
        aw * by - ax * bz + ay * bw + az * bx,
        aw * bz + ax * by - ay * bx + az * bw,
        aw * bw - ax * bx - ay * by - az * bz,
    ]
}

/// Quaternion conjugate.
pub fn q_conj(q: Quat) -> Quat {
    [-q[0], -q[1], -q[2], q[3]]
}

/// Normalizes a quaternion to unit length with identity fallback below `1e-10`.
pub fn q_norm(q: Quat) -> Quat {
    let l = (q[0] * q[0] + q[1] * q[1] + q[2] * q[2] + q[3] * q[3]).sqrt();
    if l < 1e-10 {
        [0.0, 0.0, 0.0, 1.0]
    } else {
        [q[0] / l, q[1] / l, q[2] / l, q[3] / l]
    }
}

/// Rotates 3D vector `v` by unit quaternion `q`.
pub fn q_rot(q: Quat, v: Vec3) -> Vec3 {
    let [x, y, z, w] = q;
    let [vx, vy, vz] = v;
    let tx = 2.0 * (y * vz - z * vy);
    let ty = 2.0 * (z * vx - x * vz);
    let tz = 2.0 * (x * vy - y * vx);
    [
        vx + w * tx + (y * tz - z * ty),
        vy + w * ty + (z * tx - x * tz),
        vz + w * tz + (x * ty - y * tx),
    ]
}

/// Converts intrinsic ZYX Euler angles `(ex, ey, ez)` to quaternion (`0x180862800`).
pub fn q_from_euler_zyx(ex: f64, ey: f64, ez: f64) -> Quat {
    let (sx, cx) = (ex * 0.5).sin_cos();
    let (sy, cy) = (ey * 0.5).sin_cos();
    let (sz, cz) = (ez * 0.5).sin_cos();
    q_norm([
        sx * cy * cz - cx * sy * sz,
        cx * sy * cz + sx * cy * sz,
        cx * cy * sz - sx * sy * cz,
        cx * cy * cz + sx * sy * sz,
    ])
}

/// Builds a quaternion from a unit `axis` and angle in radians.
pub fn q_from_axis_angle(axis: Vec3, rad: f64) -> Quat {
    let (s, c) = (rad * 0.5).sin_cos();
    [axis[0] * s, axis[1] * s, axis[2] * s, c]
}

/// Extracts the 3 basis column vectors `[col0, col1, col2]` from a unit quaternion.
pub fn q_to_cols(q: Quat) -> [Vec3; 3] {
    let [x, y, z, w] = q;
    [
        [1.0 - 2.0 * (y * y + z * z), 2.0 * (x * y + z * w), 2.0 * (x * z - y * w)],
        [2.0 * (x * y - z * w), 1.0 - 2.0 * (x * x + z * z), 2.0 * (y * z + x * w)],
        [2.0 * (x * z + y * w), 2.0 * (y * z - x * w), 1.0 - 2.0 * (x * x + y * y)],
    ]
}

/// Converts an orthonormal 3x3 column basis `(cx, cy, cz)` into a unit quaternion.
pub fn q_from_mat_cols(cx: Vec3, cy: Vec3, cz: Vec3) -> Quat {
    let (r00, r01, r02) = (cx[0], cy[0], cz[0]);
    let (r10, r11, r12) = (cx[1], cy[1], cz[1]);
    let (r20, r21, r22) = (cx[2], cy[2], cz[2]);
    let tr = r00 + r11 + r22;
    let q = if tr > 0.0 {
        let s = (tr + 1.0).sqrt() * 2.0;
        [(r21 - r12) / s, (r02 - r20) / s, (r10 - r01) / s, 0.25 * s]
    } else if r00 > r11 && r00 > r22 {
        let s = (1.0 + r00 - r11 - r22).max(1e-12).sqrt() * 2.0;
        [0.25 * s, (r01 + r10) / s, (r02 + r20) / s, (r21 - r12) / s]
    } else if r11 > r22 {
        let s = (1.0 + r11 - r00 - r22).max(1e-12).sqrt() * 2.0;
        [(r01 + r10) / s, 0.25 * s, (r12 + r21) / s, (r02 - r20) / s]
    } else {
        let s = (1.0 + r22 - r00 - r11).max(1e-12).sqrt() * 2.0;
        [(r02 + r20) / s, (r12 + r21) / s, 0.25 * s, (r10 - r01) / s]
    };
    q_norm(q)
}

/// Builds an orthonormal right-handed basis matching `0x1845c78c0`.
pub fn basis8c0(vx: Vec3, vref: Vec3) -> [Vec3; 3] {
    let c0 = v_norm(vx);
    let mut c1 = v_cross(vref, c0);
    if v_len(c1) < 1e-6 {
        let fallback = if c0[2].abs() < 0.9 { [0.0, 0.0, 1.0] } else { [0.0, 1.0, 0.0] };
        c1 = v_cross(fallback, c0);
    }
    c1 = v_norm(c1);
    let c2 = v_cross(c0, c1);
    [c0, c1, c2]
}

/// Shortest-arc quaternion rotating direction `u_in` onto `v_in` (`0x184352090`).
pub fn q_from_to(u_in: Vec3, v_in: Vec3) -> Quat {
    let u = v_norm(u_in);
    let v = v_norm(v_in);
    let d = v_dot(u, v).clamp(-1.0, 1.0);
    if d < -0.999_999 {
        let mut o = v_cross([1.0, 0.0, 0.0], u);
        if v_len(o) < 1e-4 {
            o = v_cross([0.0, 1.0, 0.0], u);
        }
        o = v_norm(o);
        return [o[0], o[1], o[2], 0.0];
    }
    let c = v_cross(u, v);
    q_norm([c[0], c[1], c[2], 1.0 + d])
}

/// Wraps an angle in radians into `[-PI, PI]`.
pub fn wrap_angle_pi(a: f64) -> f64 {
    if !a.is_finite() {
        return 0.0;
    }
    if a.abs() > 16.0 * TAU {
        let w = (a + PI).rem_euclid(TAU) - PI;
        return if w == -PI && a > 0.0 { PI } else { w };
    }
    let mut r = a;
    while r > PI {
        r -= TAU;
    }
    while r < -PI {
        r += TAU;
    }
    r
}

/// Converts a `sianim` Z-up world position to glTF Y-up coordinates (`(-x, z, y)`).
pub fn si_pos_to_gltf(p: Vec3) -> Vec3 {
    [-p[0], p[2], p[1]]
}

/// Converts a `sianim` Z-up world quaternion to glTF Y-up space via `Q_M * q * Q_M_INV`.
pub fn si_quat_to_gltf(q: Quat) -> Quat {
    q_norm(q_mul(q_mul(Q_M, q), Q_M_INV))
}

/// Shortest-arc spherical linear interpolation between two unit quaternions `[x, y, z, w]`.
pub fn q_slerp(a: Quat, b: Quat, alpha: f64) -> Quat {
    let t = alpha.clamp(0.0, 1.0);
    let mut dot = a[0] * b[0] + a[1] * b[1] + a[2] * b[2] + a[3] * b[3];
    let mut b_eff = b;
    if dot < 0.0 {
        dot = -dot;
        b_eff = [-b[0], -b[1], -b[2], -b[3]];
    }
    if dot > 0.9995 {
        return q_norm([
            a[0] + (b_eff[0] - a[0]) * t,
            a[1] + (b_eff[1] - a[1]) * t,
            a[2] + (b_eff[2] - a[2]) * t,
            a[3] + (b_eff[3] - a[3]) * t,
        ]);
    }
    let theta = dot.clamp(-1.0, 1.0).acos();
    let sin_t = theta.sin();
    let (w0, w1) = (((1.0 - t) * theta).sin() / sin_t, (t * theta).sin() / sin_t);
    q_norm([
        a[0] * w0 + b_eff[0] * w1,
        a[1] * w0 + b_eff[1] * w1,
        a[2] * w0 + b_eff[2] * w1,
        a[3] * w0 + b_eff[3] * w1,
    ])
}

/// Single baked frame step preserving signed roll and side-spin increments above `PI` rad/frame.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct BallSpinStep {
    pub q: Quat,
    pub roll_axis: Vec3,
    pub roll_angle: f64,
    pub side_angle: f64,
}

impl Default for BallSpinStep {
    fn default() -> Self {
        Self { q: [0.0, 0.0, 0.0, 1.0], roll_axis: [0.0, 1.0, 0.0], roll_angle: 0.0, side_angle: 0.0 }
    }
}

/// Computes the signed per-frame rolling and side-spin step plus the resulting next quaternion.
pub fn compute_ball_spin_step(
    prev_q: Quat,
    prev_pos: Vec3,
    cur_pos: Vec3,
    dt: f64,
    side_spin: f64,
) -> (BallSpinStep, Quat) {
    let mut q = prev_q;
    let (dx, dz) = (cur_pos[0] - prev_pos[0], cur_pos[2] - prev_pos[2]);
    let horiz = dx.hypot(dz);
    let (roll_axis, roll_angle) = if horiz > 1e-5 {
        let axis = [dz / horiz, 0.0, -dx / horiz];
        let airborne_scale = if cur_pos[1] > BALL_RADIUS + 0.08 { 0.72 } else { 1.0 };
        let angle = (horiz / BALL_RADIUS) * airborne_scale;
        q = q_norm(q_mul(q_from_axis_angle(axis, angle), q));
        (axis, angle)
    } else {
        ([0.0, 1.0, 0.0], 0.0)
    };
    let side_angle = if side_spin.abs() > 0.05 && dt.abs() > 1e-5 {
        let a = side_spin * dt;
        q = q_norm(q_mul(q_from_axis_angle([0.0, 1.0, 0.0], a), q));
        a
    } else {
        0.0
    };
    (BallSpinStep { q: prev_q, roll_axis, roll_angle, side_angle }, q)
}

/// Integrates one deterministic rolling plus vertical side-spin quaternion step for a football.
pub fn step_ball_spin_quat(prev_q: Quat, prev_pos: Vec3, cur_pos: Vec3, dt: f64, side_spin: f64) -> Quat {
    compute_ball_spin_step(prev_q, prev_pos, cur_pos, dt, side_spin).1
}

/// Samples a signed [`BallSpinStep`] table at fractional frame `frame` without shortest-path reversal.
pub fn sample_ball_spin_table(tbl: &[BallSpinStep], frame: f64) -> Quat {
    if tbl.is_empty() {
        return [0.0, 0.0, 0.0, 1.0];
    }
    let f = frame.clamp(0.0, (tbl.len() - 1) as f64);
    let i0 = f.floor() as usize;
    let frac = f - i0 as f64;
    let step = tbl[i0];
    let mut q = step.q;
    if frac > 1e-9 {
        if step.roll_angle.abs() > 1e-9 {
            q = q_norm(q_mul(q_from_axis_angle(step.roll_axis, step.roll_angle * frac), q));
        }
        if step.side_angle.abs() > 1e-9 {
            q = q_norm(q_mul(q_from_axis_angle([0.0, 1.0, 0.0], step.side_angle * frac), q));
        }
    }
    q
}

/// Samples a signed [`BallSpinStep`] table at fractional frame `frame` into `[f32; 4]`.
pub fn sample_ball_spin_table_f32(tbl: &[BallSpinStep], frame: f64) -> [f32; 4] {
    let q = sample_ball_spin_table(tbl, frame);
    [q[0] as f32, q[1] as f32, q[2] as f32, q[3] as f32]
}

/// Samples a pre-baked quaternion table at fractional frame `frame` into `[f32; 4]`.
pub fn sample_quat_table_f32(tbl: &[Quat], frame: f64) -> [f32; 4] {
    if tbl.is_empty() {
        return [0.0, 0.0, 0.0, 1.0];
    }
    let f = frame.clamp(0.0, (tbl.len() - 1) as f64);
    let i0 = f.floor() as usize;
    let i1 = (i0 + 1).min(tbl.len() - 1);
    let q = q_slerp(tbl[i0], tbl[i1], f - i0 as f64);
    [q[0] as f32, q[1] as f32, q[2] as f32, q[3] as f32]
}
