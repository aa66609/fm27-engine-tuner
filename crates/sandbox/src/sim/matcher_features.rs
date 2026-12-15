//! 16-D `sianim` feature extraction (`0x180845030`), mirroring, MAD action-set
//! construction (`0x180847c10`), and in-match query synthesis.

use serde::{Deserialize, Serialize};

use crate::patch::SkillSchema;
use crate::pose::BALL_RADIUS;

use super::pcg32::{ClipLabels, Pcg32, angle_diff, angle_from_dir, wrap_pi};
use super::presets::SandboxScenarioConfig;
use super::pressure::DangerZone;

/// Guard epsilon matching `0x180845030`.
pub const EPS: f64 = 1.421_085_5e-14;

/// Native motion-matcher tie-break jitter scale (`0x395e98cb` in `0x180846f20`).
pub const JITTER_SCALE: f64 = 0.000_212_284_896_406_345_07;

/// Bitmask of angular features among the 16-D descriptor (indices 2, 4, 8, 9, 11, 14).
pub const ANG_MASK: u32 = 0x4b14;

/// Action-set configuration flags and demotion target matching `game_plugin.dll`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ActionSetConfig {
    pub fallback_id: u32,
    pub flag21: u8,
    pub flag22: u8,
}

/// Returns the native `ActionSetConfig` for FM27 action IDs `1..=6`.
pub const fn action_set_config(action_id: u32) -> ActionSetConfig {
    match action_id {
        1 => ActionSetConfig { fallback_id: 0, flag21: 0x0f, flag22: 0x00 },
        2 | 3 => ActionSetConfig { fallback_id: 1, flag21: 0x0f, flag22: 0x00 },
        4 => ActionSetConfig { fallback_id: 1, flag21: 0x0f, flag22: 0x40 },
        5 => ActionSetConfig { fallback_id: 4, flag21: 0x0f, flag22: 0x40 },
        6 => ActionSetConfig { fallback_id: 5, flag21: 0x0f, flag22: 0x40 },
        _ => ActionSetConfig { fallback_id: 0, flag21: 0x0f, flag22: 0x00 },
    }
}

/// Unnormalized contact event in native `sianim` Z-up clip-world coordinates.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct MotionEvent {
    pub t_contact: f64,
    pub t_in: f64,
    pub t_out: f64,
    pub root_c: [f64; 3],
    pub root_in: [f64; 3],
    pub root_out: [f64; 3],
    pub ball_pos: [f64; 3],
    pub ball_vel_in: [f64; 3],
    pub ball_vel_out: [f64; 3],
    pub side_spin: f64,
    pub side: i8,
}

/// Single indexed clip contact candidate (original or mirrored) in an [`ActionSet`].
#[derive(Debug, Clone, PartialEq)]
pub struct MatcherEntry {
    pub clip_id: u32,
    pub base_name: String,
    pub labels: ClipLabels,
    pub action_id: u32,
    pub frame: u32,
    pub total_frames: u32,
    pub duration_sec: f64,
    pub t_contact: f64,
    pub t_blend_in: f64,
    pub t_blend_out: f64,
    pub side: i8,
    pub gender_byte: u8,
    pub mirror: bool,
    pub is_hidden_unlock: bool,
    pub feats: [f64; 16],
}

/// Precomputed MAD-normalized action pool with flat arrays for fast Monte Carlo loops.
#[derive(Debug, Clone)]
pub struct ActionSet {
    pub action_id: u32,
    pub entries: Vec<MatcherEntry>,
    pub flat_feats: Vec<f64>,
    pub flat_lead_in: Vec<f64>,
    pub flat_follow_out: Vec<f64>,
    pub flat_side: Vec<i8>,
    pub flat_gender: Vec<u8>,
    pub means: [f64; 16],
    pub mads: [f64; 16],
    pub raw_w: [f64; 16],
    pub norm_w: [f64; 16],
    pub w_sum: f64,
    pub eff_w: [f64; 16],
    pub fallback_id: u32,
    pub flag21: u8,
    pub flag22: u8,
    pub fallback_thresh_sq: f64,
    pub min_lead_in: f64,
    pub min_follow_out: f64,
}

/// Per-query player metadata passed to the motion matcher.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct QueryMeta {
    pub gender: u8,
    pub side: i8,
    pub seed_byte: u8,
}

/// Synthesized 16-D in-match motion query and cadence bounds.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct MatchQuery {
    pub feats: [f64; 16],
    pub meta: QueryMeta,
    pub param6: f64,
    pub param7: f64,
}

/// Per-dimension cost breakdown returned by detailed motion matching.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct FeatureCostItem {
    pub index: usize,
    pub name: String,
    pub weight: f64,
    pub normalized_weight: f64,
    pub mad: f64,
    pub query_val: f64,
    pub clip_val: f64,
    pub delta: f64,
    pub cost: f64,
}

/// Top ranked clip candidate returned for single-duel inspection.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct MatcherCandidate {
    pub clip_key: String,
    pub label: String,
    pub mirror: bool,
    pub cost: f64,
    pub is_hidden: bool,
    pub action_id: u32,
}

/// Exact FM27 `0x180845030` 16-D motion feature extractor.
pub fn extract_features(ev: &MotionEvent, scale: f64) -> [f64; 16] {
    let (ref_x, ref_y, ref_yaw) = (ev.ball_pos[0], ev.ball_pos[1], ev.root_c[2]);
    let (c, s) = (ref_yaw.cos(), ref_yaw.sin());
    let rot_local = |vx: f64, vy: f64| (vx * c + vy * s, -vx * s + vy * c);
    let rel_tr = |tr: [f64; 3]| {
        let (lx, ly) = rot_local(tr[0] - ref_x, tr[1] - ref_y);
        [lx, ly, wrap_pi(tr[2] - ref_yaw)]
    };

    let (r_c, r_in, r_out) = (rel_tr(ev.root_c), rel_tr(ev.root_in), rel_tr(ev.root_out));
    let mut f = [0.0_f64; 16];

    f[0] = ev.ball_pos[2] / scale;
    let bin_spd = (ev.ball_vel_in[0].powi(2) + ev.ball_vel_in[1].powi(2) + ev.ball_vel_in[2].powi(2)).sqrt();
    f[1] = (bin_spd / scale).sqrt();
    let (bin_lx, bin_ly) = rot_local(ev.ball_vel_in[0], ev.ball_vel_in[1]);
    let bin_n = 1.0 / (bin_lx * bin_lx + bin_ly * bin_ly + EPS).sqrt();
    f[2] = angle_from_dir(bin_lx * bin_n, bin_ly * bin_n);

    let bout_len2 = ev.ball_vel_out[0].powi(2) + ev.ball_vel_out[1].powi(2) + ev.ball_vel_out[2].powi(2);
    f[3] = (bout_len2.sqrt() / scale).sqrt();
    let (bout_lx, bout_ly) = rot_local(ev.ball_vel_out[0], ev.ball_vel_out[1]);
    let bout_n = 1.0 / (bout_lx * bout_lx + bout_ly * bout_ly + EPS).sqrt();
    f[4] = angle_from_dir(bout_lx * bout_n, bout_ly * bout_n);
    f[5] = (ev.ball_vel_out[2] / (bout_len2 + EPS).sqrt()).clamp(-1.0, 1.0).asin();
    f[6] = if ev.side_spin == 0.0 { 0.0 } else { ev.side_spin.signum() * ev.side_spin.abs().sqrt() };

    let r_dist2 = r_c[0] * r_c[0] + r_c[1] * r_c[1];
    let r_dist = r_dist2.sqrt();
    f[7] = r_dist / scale;
    f[8] = if r_dist2 > 0.0 { angle_from_dir(r_c[0] / r_dist, r_c[1] / r_dist) } else { r_c[2] };
    f[9] = 0.0;

    let dt_in = ev.t_contact - ev.t_in;
    let (mut vin_x, mut vin_y) = (r_c[0] - r_in[0], r_c[1] - r_in[1]);
    if dt_in > 0.0 { vin_x /= dt_in; vin_y /= dt_in; }
    let vin_spd = vin_x.hypot(vin_y);
    f[10] = (vin_spd / scale).sqrt();
    f[11] = if vin_spd > 0.0 { angle_from_dir(vin_x / vin_spd, vin_y / vin_spd) } else { 0.0 };
    let d_yaw_in = angle_diff(r_in[2], r_c[2]);
    f[12] = if dt_in > 0.0 { d_yaw_in / dt_in } else { d_yaw_in };

    let dt_out = ev.t_out - ev.t_contact;
    let (mut vout_x, mut vout_y) = (r_out[0] - r_c[0], r_out[1] - r_c[1]);
    if dt_out > 0.0 { vout_x /= dt_out; vout_y /= dt_out; }
    let vout_spd = vout_x.hypot(vout_y);
    f[13] = (vout_spd / scale).sqrt();
    f[14] = if vout_spd > 0.0 { angle_from_dir(vout_x / vout_spd, vout_y / vout_spd) } else { 0.0 };
    let d_yaw_out = angle_diff(r_c[2], r_out[2]);
    f[15] = if dt_out > 0.0 { d_yaw_out / dt_out } else { d_yaw_out };
    f
}

/// Mirrors a [`MotionEvent`] laterally across the player sagittal plane (`X -> -X`).
pub fn mirror_event(ev: &MotionEvent) -> MotionEvent {
    MotionEvent {
        t_contact: ev.t_contact, t_in: ev.t_in, t_out: ev.t_out,
        root_c: [-ev.root_c[0], ev.root_c[1], wrap_pi(-ev.root_c[2])],
        root_in: [-ev.root_in[0], ev.root_in[1], wrap_pi(-ev.root_in[2])],
        root_out: [-ev.root_out[0], ev.root_out[1], wrap_pi(-ev.root_out[2])],
        ball_pos: [-ev.ball_pos[0], ev.ball_pos[1], ev.ball_pos[2]],
        ball_vel_in: [-ev.ball_vel_in[0], ev.ball_vel_in[1], ev.ball_vel_in[2]],
        ball_vel_out: [-ev.ball_vel_out[0], ev.ball_vel_out[1], ev.ball_vel_out[2]],
        side_spin: -ev.side_spin, side: -ev.side,
    }
}

/// Builds a MAD-normalized [`ActionSet`] (`0x180847c10` + `0x180846f20`).
pub fn build_action_set(
    action_id: u32,
    entries: Vec<MatcherEntry>,
    schema: &SkillSchema,
    config: ActionSetConfig,
) -> ActionSet {
    let n = entries.len();
    let (mut means, mut mads, mut eff_w, mut raw_w, mut norm_w) =
        ([0.0; 16], [0.0; 16], [0.0; 16], [1.0; 16], [0.0; 16]);
    let (mut min_lead_in, mut min_follow_out) = (f64::INFINITY, f64::INFINITY);
    let mut flat_feats = vec![0.0_f64; n * 16];
    let mut flat_lead_in = vec![0.0_f64; n];
    let mut flat_follow_out = vec![0.0_f64; n];
    let mut flat_side = vec![0_i8; n];
    let mut flat_gender = vec![0_u8; n];

    for (idx, e) in entries.iter().enumerate() {
        let li = e.t_contact - e.t_blend_in;
        let fd = e.t_blend_out - e.t_contact;
        min_lead_in = min_lead_in.min(li);
        min_follow_out = min_follow_out.min(fd + 0.25);
        flat_lead_in[idx] = li;
        flat_follow_out[idx] = fd;
        flat_side[idx] = e.side;
        flat_gender[idx] = e.gender_byte;
        flat_feats[idx * 16..(idx + 1) * 16].copy_from_slice(&e.feats);
    }

    let mut w_sum = 0.0;
    for i in 0..16 {
        raw_w[i] = schema.features.get(i).map(|f| f.weight).unwrap_or(1.0);
        w_sum += raw_w[i];
    }

    if n > 0 {
        let nf = n as f64;
        for i in 0..16 {
            if i < 15 && ((ANG_MASK >> i) & 1) != 0 {
                let (mut sx, mut sy) = (0.0, 0.0);
                for idx in 0..n {
                    let v = flat_feats[idx * 16 + i];
                    sx += -v.sin();
                    sy += v.cos();
                }
                means[i] = angle_from_dir(sx, sy);
                mads[i] = (0..n).map(|idx| angle_diff(means[i], flat_feats[idx * 16 + i]).abs()).sum::<f64>() / nf;
            } else {
                means[i] = (0..n).map(|idx| flat_feats[idx * 16 + i]).sum::<f64>() / nf;
                mads[i] = (0..n).map(|idx| (means[i] - flat_feats[idx * 16 + i]).abs()).sum::<f64>() / nf;
            }
            let m = if mads[i] < 0.01 { 1.0 } else { mads[i] };
            let wn = if w_sum.abs() >= 1.192_092_9e-7 { raw_w[i] / w_sum } else { 0.0 };
            norm_w[i] = wn;
            eff_w[i] = wn / (m * m);
        }
    }

    let fallback_thresh_sq = if config.fallback_id != 0 && schema.fallback_cost_threshold.is_finite() {
        (schema.fallback_cost_threshold / 100.0).powi(2)
    } else {
        f64::INFINITY
    };

    ActionSet {
        action_id, entries, flat_feats, flat_lead_in, flat_follow_out, flat_side, flat_gender,
        means, mads, raw_w, norm_w, w_sum, eff_w, fallback_id: config.fallback_id,
        flag21: config.flag21, flag22: config.flag22, fallback_thresh_sq, min_lead_in, min_follow_out,
    }
}

pub(super) const CARRY_TO_ROOT_SPEED: f64 = 0.88;
pub(super) const EXIT_TO_ROOT_TURN: f64 = 0.36;

/// Synthesizes a realistic FM27 in-match 16-D query calibrated to `scenario`.
/// A walking-pace ground reception with a long setup can use two touch windows
/// and a driven release. Both pods use the same cadence roll, independent of patches.
pub fn generate_match_query(
    rng: &mut Pcg32,
    scenario: &SandboxScenarioConfig,
    gender_byte: u8,
    female_scale: f64,
) -> MatchQuery {
    let dt = 0.75;
    let d2 = |a: f64, s: f64| (-a.sin() * s, a.cos() * s);
    let carry = scenario.carry_speed.clamp(0.4, 9.0);
    // Stage / Radar / PodLayout define +exit_angle_deg as attacker-RIGHT (glTF -X = SI +X).
    // In sianim, `d2(a, s) = (-sin(a)*s, cos(a)*s)` maps negative angles to SI +X, so negate here.
    let exit_rad = -scenario.exit_angle_deg.to_radians();
    let ball_h = scenario.ball_height_m.clamp(BALL_RADIUS, 2.5);
    let ball_in = scenario.ball_in_speed.clamp(0.2, 18.0);
    let is_sprint = carry >= 5.2 || scenario.danger_zone == DangerZone::CounterBreak;
    let is_tight = scenario.exit_angle_deg.abs() >= 45.0 || scenario.danger_zone == DangerZone::TouchlineTrap;
    let is_pocket = scenario.danger_zone == DangerZone::BoxEdgePocket;

    let speed_factor = if is_sprint { 0.92 } else { CARRY_TO_ROOT_SPEED };
    let r_in = (carry * speed_factor + rng.next_normal() * 0.65).clamp(0.5, 8.2);
    let r_out = (r_in + (if is_sprint { 0.45 } else { 0.35 }) + rng.next_normal() * 0.7).clamp(0.6, 8.5);
    let r_in_d = wrap_pi(rng.next_normal() * if is_tight { 0.55 } else { 0.42 });
    let r_out_d = wrap_pi(exit_rad * EXIT_TO_ROOT_TURN + rng.next_normal() * if is_tight { 0.78 } else { 0.65 });
    let b_in = (ball_in * (0.78 + rng.next_float() * 0.4) + rng.next_normal() * 0.45).clamp(0.1, 14.0);
    let b_in_d = wrap_pi(r_in_d + rng.next_normal() * if is_pocket { 0.75 } else { 0.55 });
    let b_out = (r_out * (if is_sprint { 1.42 } else { 1.3 }) + 1.0 + rng.next_normal() * 1.0).clamp(1.2, 15.0);
    let b_out_d = wrap_pi(r_out_d + rng.next_normal() * 0.45);
    let b_out_el = if ball_h > 0.35 {
        (0.12 + rng.next_float() * 0.3).clamp(0.0, 0.8)
    } else if rng.next_float() < 0.84 {
        0.0
    } else {
        rng.next_float() * 0.25
    };

    let bx = rng.next_normal() * if is_tight { 0.34 } else { 0.24 };
    let by = if is_tight { 0.05 + rng.next_float() * 0.65 } else { (0.36 + rng.next_normal() * 0.15).max(0.05) };
    let bz = (ball_h + (rng.next_normal() * 0.03).max(0.0)).max(BALL_RADIUS);
    let r_in_ang = (rng.next_normal() * 1.25).clamp(-4.5, 4.5);
    let r_out_ang = (r_out_d * 1.15 + rng.next_normal() * 1.1).clamp(-4.5, 4.5);
    let p6 = if is_sprint {
        0.30 + rng.next_float() * 0.60
    } else if is_pocket {
        0.38 + rng.next_float() * 0.85
    } else {
        0.50 + rng.next_float() * 1.45
    };
    let p7 = if is_sprint && is_tight { 0.35 + rng.next_float() * 0.45 } else { 0.0 };

    let (p6, b_out) = if carry <= 2.0 && ball_h <= 0.35 && p6 >= 2.0 * dt {
        (2.0 * p6, (15.0 + b_out).min(24.0))
    } else {
        (p6, b_out)
    };
    let (vix, viy) = d2(r_in_d, r_in);
    let (vox, voy) = d2(r_out_d, r_out);
    let (bix, biy) = d2(b_in_d, b_in);
    let (box_, boy) = d2(b_out_d, b_out * b_out_el.cos());
    let ev = MotionEvent {
        t_contact: 1.0, t_in: 1.0 - dt, t_out: 1.0 + dt,
        root_c: [0.0, 0.0, 0.0],
        root_in: [-vix * dt, -viy * dt, wrap_pi(-r_in_ang * dt)],
        root_out: [vox * dt, voy * dt, wrap_pi(r_out_ang * dt)],
        ball_pos: [bx, by, bz],
        ball_vel_in: [bix, biy, 0.0],
        ball_vel_out: [box_, boy, b_out * b_out_el.sin()],
        side_spin: 0.0, side: 1,
    };
    let scale = if gender_byte == 1 { female_scale } else { 1.0 };
    MatchQuery {
        feats: extract_features(&ev, scale),
        meta: QueryMeta {
            gender: gender_byte,
            side: if rng.bound(2) == 0 { 1 } else { -1 },
            seed_byte: rng.bound(256) as u8,
        },
        param6: p6,
        param7: p7,
    }
}
