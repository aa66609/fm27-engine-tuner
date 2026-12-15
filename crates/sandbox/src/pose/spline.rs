//! 60fps Cubic Hermite spline evaluation, native polar velocity conversion, and damped ball bounce math.

use super::math3d::{BALL_RADIUS, BOUNCE_RESTITUTION, GRAVITY, Vec3, wrap_angle_pi};
use crate::sianim::DecodedTrack;
use std::f64::consts::{PI, TAU};

fn locate_spline_segment(times: &[i32], frame: f64) -> (usize, f64, f64) {
    let mut lo = 0usize;
    let mut hi = times.len() - 2;
    while lo < hi {
        let mid = (lo + hi).div_ceil(2);
        if f64::from(times[mid]) <= frame {
            lo = mid;
        } else {
            hi = mid - 1;
        }
    }
    let t0 = f64::from(times[lo]);
    let t1 = f64::from(times[lo + 1]);
    let span = (t1 - t0).max(1e-6);
    let u = ((frame - t0) / span).clamp(0.0, 1.0);
    (lo, u, span / 60.0)
}

fn hermite_dim(track: &DecodedTrack, lo: usize, u: f64, dt: f64, d: usize, is_angle: bool) -> f64 {
    let u2 = u * u;
    let u3 = u2 * u;
    let h01 = 3.0 * u2 - 2.0 * u3;
    let h00 = 1.0 - h01;
    let h10 = u3 - 2.0 * u2 + u;
    let h11 = u3 - u2;
    let b0 = lo * track.dim + d;
    let b1 = (lo + 1) * track.dim + d;
    let p0 = track.values[b0];
    let mut p1 = track.values[b1];
    if is_angle {
        let diff = p0 - p1;
        if diff > PI {
            p1 += TAU;
        } else if diff < -PI {
            p1 -= TAU;
        }
    }
    let m0 = track.tangents[b0] * dt;
    let m1 = track.tangents[b1] * dt;
    let res = p0 * h00 + p1 * h01 + m0 * h10 + m1 * h11;
    if is_angle { wrap_angle_pi(res) } else { res }
}

/// Evaluates a 60fps Cubic Hermite spline track (`0x1808b58d0` / `0x1808b6c80`).
pub fn eval_spline(
    track: Option<&DecodedTrack>,
    frame: f64,
    fallback: &[f64],
    is_angle: bool,
) -> Vec<f64> {
    let Some(tr) = track else {
        return fallback.to_vec();
    };
    let n = tr.times.len();
    if n == 0 || tr.dim == 0 {
        return fallback.to_vec();
    }
    if n == 1 || frame <= f64::from(tr.times[0]) {
        return tr.values[..tr.dim].to_vec();
    }
    if frame >= f64::from(tr.times[n - 1]) {
        let base = (n - 1) * tr.dim;
        return tr.values[base..base + tr.dim].to_vec();
    }
    let (lo, u, dt) = locate_spline_segment(&tr.times, frame);
    (0..tr.dim)
        .map(|d| hermite_dim(tr, lo, u, dt, d, is_angle))
        .collect()
}

/// Allocation-free 3D Cubic Hermite spline evaluation.
pub fn eval_spline_vec3(
    track: Option<&DecodedTrack>,
    frame: f64,
    fallback: Vec3,
    is_angle: bool,
) -> Vec3 {
    let Some(tr) = track else {
        return fallback;
    };
    let n = tr.times.len();
    if n == 0 || tr.dim < 3 {
        return fallback;
    }
    if n == 1 || frame <= f64::from(tr.times[0]) {
        return [tr.values[0], tr.values[1], tr.values[2]];
    }
    if frame >= f64::from(tr.times[n - 1]) {
        let b = (n - 1) * tr.dim;
        return [tr.values[b], tr.values[b + 1], tr.values[b + 2]];
    }
    let (lo, u, dt) = locate_spline_segment(&tr.times, frame);
    [
        hermite_dim(tr, lo, u, dt, 0, is_angle),
        hermite_dim(tr, lo, u, dt, 1, is_angle),
        hermite_dim(tr, lo, u, dt, 2, is_angle),
    ]
}

/// Allocation-free 2D Cubic Hermite spline evaluation.
pub fn eval_spline_vec2(
    track: Option<&DecodedTrack>,
    frame: f64,
    fallback: [f64; 2],
) -> [f64; 2] {
    let Some(tr) = track else {
        return fallback;
    };
    let n = tr.times.len();
    if n == 0 || tr.dim < 2 {
        return fallback;
    }
    if n == 1 || frame <= f64::from(tr.times[0]) {
        return [tr.values[0], tr.values[1]];
    }
    if frame >= f64::from(tr.times[n - 1]) {
        let b = (n - 1) * tr.dim;
        return [tr.values[b], tr.values[b + 1]];
    }
    let (lo, u, dt) = locate_spline_segment(&tr.times, frame);
    [
        hermite_dim(tr, lo, u, dt, 0, false),
        hermite_dim(tr, lo, u, dt, 1, false),
    ]
}

/// Allocation-free 1D Cubic Hermite spline evaluation.
pub fn eval_spline_scalar(
    track: Option<&DecodedTrack>,
    frame: f64,
    fallback: f64,
    is_angle: bool,
) -> f64 {
    let Some(tr) = track else {
        return fallback;
    };
    let n = tr.times.len();
    if n == 0 || tr.dim == 0 {
        return fallback;
    }
    if n == 1 || frame <= f64::from(tr.times[0]) {
        return tr.values[0];
    }
    if frame >= f64::from(tr.times[n - 1]) {
        return tr.values[(n - 1) * tr.dim];
    }
    let (lo, u, dt) = locate_spline_segment(&tr.times, frame);
    hermite_dim(tr, lo, u, dt, 0, is_angle)
}

/// Cubic Hermite smoothstep interpolation over `[edge0, edge1]`.
pub fn smoothstep(edge0: f64, edge1: f64, x: f64) -> f64 {
    let t = ((x - edge0) / (edge1 - edge0)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// Converts native `slot[91]` polar velocity `(speed, dir_deg, elev_deg)` to `sianim` Z-up Cartesian velocity.
pub fn native_vel_si(spd: f64, dir_deg: f64, elev_deg: f64, mirror: bool) -> Vec3 {
    let yaw_rad = (if mirror { -dir_deg } else { dir_deg }).to_radians();
    let clamped_elev = elev_deg.clamp(-89.0, 90.0);
    let elev_rad = clamped_elev.to_radians();
    let c_e = if clamped_elev == 90.0 { 0.0 } else { elev_rad.cos() };
    [spd * c_e * yaw_rad.sin(), spd * c_e * yaw_rad.cos(), spd * elev_rad.sin()]
}

/// Evaluates damped vertical turf bounce height and settle time `(z, settle_time)`.
pub fn eval_damped_bounce(z0: f64, vz0: f64, t: f64) -> (f64, f64) {
    let start_z = z0.max(BALL_RADIUS);
    if start_z <= BALL_RADIUS + 0.0005 && vz0.abs() < 0.05 {
        return (BALL_RADIUS, 0.0);
    }
    let disc = (vz0 * vz0 + 2.0 * GRAVITY * (start_z - BALL_RADIUS).max(0.0)).max(0.0);
    let v_impact = disc.sqrt();
    let t_hit = (vz0 + v_impact) / GRAVITY;

    let mut settle_time = t_hit;
    let mut vz_sim = v_impact * BOUNCE_RESTITUTION;
    for _ in 0..4 {
        if vz_sim < 0.35 {
            break;
        }
        settle_time += (2.0 * vz_sim) / GRAVITY;
        vz_sim *= BOUNCE_RESTITUTION;
    }

    if t <= t_hit {
        let z_free = start_z + vz0 * t - 0.5 * GRAVITY * t * t;
        return (z_free.max(BALL_RADIUS), settle_time);
    }

    let mut rem_t = t - t_hit;
    let mut vz_bounce = v_impact * BOUNCE_RESTITUTION;
    for _ in 0..4 {
        if vz_bounce < 0.35 {
            return (BALL_RADIUS, settle_time);
        }
        let t_flight = (2.0 * vz_bounce) / GRAVITY;
        if rem_t <= t_flight {
            let z = BALL_RADIUS + vz_bounce * rem_t - 0.5 * GRAVITY * rem_t * rem_t;
            return (z.max(BALL_RADIUS), settle_time);
        }
        rem_t -= t_flight;
        vz_bounce *= BOUNCE_RESTITUTION;
    }
    (BALL_RADIUS, settle_time)
}
