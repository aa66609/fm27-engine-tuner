//! Pod-local contact relaxation and Segment 0 lead-in geometry shared by
//! trial evaluation and dual-pod choreography.

use super::pcg32::round_dec;
use super::pressure::DefenderEffective;

/// Per-defender Segment 0 approach kinematics inside a local pod.
#[derive(Debug, Clone, PartialEq)]
pub struct DefenderApproachPlan {
    pub contact_x: f64,
    pub contact_z: f64,
    pub contact_r: f64,
    pub start_x: f64,
    pub start_z: f64,
    pub vx: f64,
    pub vz: f64,
    pub spd: f64,
    pub delay_sec: f64,
    pub move_dur: f64,
    pub move_yaw: f64,
    pub face_attacker_yaw: f64,
    pub incoming_heading_deg: f64,
    pub bearing_to_attacker_deg: f64,
}

/// Pod-local contact separation and Segment 0 lead-in plan.
#[derive(Debug, Clone, PartialEq)]
pub struct PodLayout {
    pub has_approach: bool,
    pub eff_approach: f64,
    pub att_approach_dist: f64,
    pub att_start_z: f64,
    pub att_seg0_spd: f64,
    pub def_plans: Vec<DefenderApproachPlan>,
}

fn relax_defender_contacts(defenders: &[DefenderEffective], min_att_clearance: f64) -> Vec<(f64, f64, f64, bool)> {
    let count = defenders.len().min(3);
    let mut contacts = Vec::with_capacity(count);
    for def in defenders.iter().take(count) {
        let rad = def.slot.angle_deg.to_radians();
        let r = def.slot.dist_m.clamp(min_att_clearance, 2.55);
        contacts.push((-rad.sin() * r, rad.cos() * r, rad, def.is_rear));
    }

    let min_def_sep = 0.9;
    if count >= 2 {
        for _ in 0..5 {
            for i in 0..count {
                for j in (i + 1)..count {
                    let dx = contacts[j].0 - contacts[i].0;
                    let dz = contacts[j].1 - contacts[i].1;
                    let dist = dx.hypot(dz);
                    if dist < min_def_sep {
                        let push = (min_def_sep - dist) * 0.52;
                        let (nx, nz) = if dist > 1e-4 {
                            (dx / dist, dz / dist)
                        } else {
                            (contacts[i].2.cos(), contacts[i].2.sin())
                        };
                        contacts[i].0 -= nx * push;
                        contacts[i].1 -= nz * push;
                        contacts[j].0 += nx * push;
                        contacts[j].1 += nz * push;
                    }
                }
            }
            for c in &mut contacts {
                let r = c.0.hypot(c.1);
                let clamped = r.clamp(min_att_clearance, 2.65);
                if r > 1e-4 && (clamped - r).abs() > 1e-5 {
                    c.0 = (c.0 / r) * clamped;
                    c.1 = (c.1 / r) * clamped;
                }
            }
        }
    }
    contacts
}

fn plan_single_defender(
    def: &DefenderEffective,
    contact: (f64, f64),
    rear_gain: f64,
    eff_approach: f64,
    att_start_z: f64,
) -> DefenderApproachPlan {
    let max_pod_start_r = 4.25_f64;
    let has_approach = eff_approach > 0.0;
    let (cx, cz) = contact;
    let c_r = cx.hypot(cz).max(0.01);
    let (ux, uz) = (cx / c_r, cz / c_r);
    let face_yaw = round_dec((-cx).atan2(-cz).to_degrees(), 1);
    let delay_sec = if has_approach {
        def.slot.approach_delay_sec.unwrap_or(0.0).clamp(0.0, (eff_approach - 0.15).max(0.0))
    } else {
        0.0
    };
    let move_dur = if has_approach { (eff_approach - delay_sec).max(0.15) } else { 0.0 };
    let (mut start_x, mut start_z, mut vx, mut vz, mut move_yaw) = (cx, cz, 0.0, 0.0, face_yaw);

    if has_approach {
        if def.is_rear {
            let gain = if rear_gain > 0.0 { rear_gain } else { 0.42 };
            start_x = cx;
            start_z = att_start_z + cz - gain;
            if start_x.hypot(start_z) > max_pod_start_r {
                let max_z = (max_pod_start_r * max_pod_start_r - start_x * start_x).max(0.01).sqrt();
                start_z = -(start_z.abs().min(max_z));
            }
        } else {
            let extra = (def.slot.closing_speed * move_dur * 0.65).max(0.65).clamp(0.65, 2.15);
            let start_r = (c_r + extra).min(max_pod_start_r);
            start_x = ux * start_r;
            start_z = uz * start_r;
        }
        vx = (cx - start_x) / move_dur;
        vz = (cz - start_z) / move_dur;
        let spd = vx.hypot(vz);
        move_yaw = if spd > 0.05 { round_dec(vx.atan2(vz).to_degrees(), 1) } else { face_yaw };
    }

    DefenderApproachPlan {
        contact_x: cx,
        contact_z: cz,
        contact_r: c_r,
        start_x,
        start_z,
        vx,
        vz,
        spd: vx.hypot(vz),
        delay_sec,
        move_dur,
        move_yaw,
        face_attacker_yaw: face_yaw,
        incoming_heading_deg: if has_approach { move_yaw } else { 0.0 },
        bearing_to_attacker_deg: face_yaw,
    }
}

/// Computes anatomically aligned pod-local defender contact positions and Segment 0 trajectories.
pub fn compute_pod_layout(
    approach_sec: f64,
    carry_speed: f64,
    is_overhead: bool,
    defenders: &[DefenderEffective],
) -> PodLayout {
    let raw_approach = approach_sec.clamp(0.0, 2.0);
    let has_approach = raw_approach >= 0.08;
    let eff_approach = if has_approach { raw_approach } else { 0.0 };
    let min_att_clearance = if is_overhead { 1.55 } else { 1.05 };
    let contacts = relax_defender_contacts(defenders, min_att_clearance);
    let count = contacts.len();

    let max_pod_start_r = 4.25_f64;
    let mut rear_gains = vec![0.0_f64; count];
    let mut att_approach_dist = if has_approach {
        (carry_speed * eff_approach * 0.78).clamp(0.7, 3.15)
    } else {
        0.0
    };
    if has_approach {
        for i in 0..count {
            if !contacts[i].3 {
                continue;
            }
            let (cx, cz) = (contacts[i].0, contacts[i].1);
            let max_z_mag = (max_pod_start_r * max_pod_start_r - cx * cx).max(0.01).sqrt();
            let runway = (max_z_mag + cz).max(0.85);
            let max_gain = (runway * 0.32).min(0.85).max(0.4);
            let desired = (0.42 + (defenders[i].slot.closing_speed - carry_speed * 0.6).max(0.0) * eff_approach * 0.14)
                .clamp(0.4, max_gain);
            rear_gains[i] = desired;
            att_approach_dist = att_approach_dist.min((runway - desired).max(0.45));
        }
    }

    let att_start_z = -att_approach_dist;
    let att_seg0_spd = if has_approach { att_approach_dist / eff_approach } else { 0.0 };
    let def_plans = (0..count)
        .map(|i| plan_single_defender(&defenders[i], (contacts[i].0, contacts[i].1), rear_gains[i], eff_approach, att_start_z))
        .collect();

    PodLayout { has_approach, eff_approach, att_approach_dist, att_start_z, att_seg0_spd, def_plans }
}
