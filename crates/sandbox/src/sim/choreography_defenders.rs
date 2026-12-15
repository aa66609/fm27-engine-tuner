//! Defender approach, duel aiming, and synchronized dispossession-steal intercept planner.

use super::choreography_pools::{ChoreographyPools, ClipKinematics};
use super::choreography_types::{ActorSegment, DispossessionKind};
use super::duel::{DefenderOutcome, DefenderOutcomeKind};
use super::pcg32::{round_dec, wrap_pi};
use super::player_eval::PlayerGender;
use super::pod_layout::DefenderApproachPlan;
use super::pressure::DefenderEffective;

pub(crate) struct DefSegCtx<'a> {
    pub plan: &'a DefenderApproachPlan,
    pub def: &'a DefenderEffective,
    pub def_out: &'a DefenderOutcome,
    pub att_kin: Option<&'a ClipKinematics>,
    pub eff_approach: f64,
    pub duel_sec: f64,
    pub contact_offset: f64,
    pub gender: PlayerGender,
    pub is_dispossesser: bool,
    pub disp_kind: Option<DispossessionKind>,
}

struct ApproachLegSpec {
    start_xz: [f64; 2],
    end_xz: [f64; 2],
    hold_dur: f64,
    close_dur: f64,
    fallback_yaw_deg: f64,
    gender: PlayerGender,
}

fn push_idle_hold(
    pools: &ChoreographyPools,
    segs: &mut Vec<ActorSegment>,
    start_pos: [f64; 2],
    yaw: f64,
    dur: f64,
    gender: PlayerGender,
) {
    let idle = pools.pick_loco(gender, 0.0, true);
    segs.push(ActorSegment {
        clip_key: idle.key, start_sec: 0.0, duration_sec: dur, mirror: false,
        root_motion: false, start_pos, start_yaw_deg: yaw, velocity_xz: Some([0.0, 0.0]),
        hide_ball: true, role_tag: "delay_hold".into(), playback_rate: 1.0,
        clip_speed_mps: Some(round_dec(idle.speed, 3)), align_yaw: true,
        dynamic_track_attacker: false, stop_radius_m: None, loop_crossfade_sec: Some(0.1),
    });
}

fn push_approach_segments(
    pools: &ChoreographyPools,
    segs: &mut Vec<ActorSegment>,
    spec: &ApproachLegSpec,
) {
    let (vx, vz) = (
        (spec.end_xz[0] - spec.start_xz[0]) / spec.close_dur,
        (spec.end_xz[1] - spec.start_xz[1]) / spec.close_dur,
    );
    let spd = vx.hypot(vz);
    let yaw = if spd > 0.05 {
        round_dec(vx.atan2(vz).to_degrees(), 1)
    } else {
        spec.fallback_yaw_deg
    };
    let start_pos = [round_dec(spec.start_xz[0], 3), round_dec(spec.start_xz[1], 3)];
    if spec.hold_dur > 0.0 {
        push_idle_hold(pools, segs, start_pos, yaw, spec.hold_dur, spec.gender);
    }
    let loco = pools.pick_loco(spec.gender, spd, false);
    segs.push(ActorSegment {
        clip_key: loco.key, start_sec: spec.hold_dur, duration_sec: spec.close_dur, mirror: false,
        root_motion: false, start_pos, start_yaw_deg: yaw,
        velocity_xz: Some([round_dec(vx, 3), round_dec(vz, 3)]), hide_ball: true,
        role_tag: "approach".into(),
        playback_rate: round_dec((spd / loco.speed.max(0.4)).clamp(0.65, 1.35), 3),
        clip_speed_mps: Some(round_dec(loco.speed, 3)), align_yaw: true,
        dynamic_track_attacker: false, stop_radius_m: None, loop_crossfade_sec: Some(0.1),
    });
}

fn build_steal_intercept_segments(
    pools: &ChoreographyPools,
    ctx: &DefSegCtx<'_>,
    def_kin: &ClipKinematics,
) -> (Vec<ActorSegment>, f64) {
    let mut att_hit_off = ctx.contact_offset.clamp(0.24, 0.72);
    if let Some(ak) = ctx.att_kin {
        while att_hit_off > 0.26 {
            let p = ak.sample_pos_xz(att_hit_off);
            if p[0].hypot(p[1]) <= 3.55 { break; }
            att_hit_off = (att_hit_off - 0.04).max(0.26);
        }
    }
    let def_peak = def_kin.peak_sec.clamp(0.18, 1.80);
    let min_steal = ctx.eff_approach + 0.18;
    let max_steal = (ctx.eff_approach + ctx.duel_sec - 0.30).max(ctx.eff_approach + 0.22);
    let mut t_steal = (ctx.eff_approach + att_hit_off).max(def_peak).clamp(min_steal, max_steal);
    if let Some(ak) = ctx.att_kin {
        while t_steal > min_steal {
            let p = ak.sample_pos_xz((t_steal - ctx.eff_approach).max(0.0));
            if p[0].hypot(p[1]) <= 3.80 { break; }
            t_steal = (t_steal - 0.04).max(min_steal);
        }
    }
    let raw_tac = round_dec((t_steal - def_peak).clamp(0.0, (t_steal - 0.18).max(0.0)), 3);
    let tac_start = if raw_tac >= 0.12 { raw_tac } else { 0.0 };
    let clip_hit_t = (t_steal - tac_start).max(0.18);
    let tac_rate = if (clip_hit_t - def_peak).abs() > 0.015 {
        round_dec((def_peak / clip_hit_t).clamp(0.65, 1.45), 3)
    } else {
        1.0
    };
    let eval_clip_t = (clip_hit_t * tac_rate).min(def_kin.duration_sec);

    let att_t = (t_steal - ctx.eff_approach).max(0.0);
    let att_hit = ctx.att_kin.map(|k| k.sample_pos_xz(att_t)).unwrap_or([0.0, 0.0]);
    let (afx, afz) = ctx.att_kin.map_or((0.0, 1.0), |ak| {
        let prev = ak.sample_pos_xz((att_t - 0.10).max(0.0));
        let (dx, dz) = (att_hit[0] - prev[0], att_hit[1] - prev[1]);
        let l = dx.hypot(dz);
        if l > 0.03 { (dx / l, dz / l) } else { (0.0, 1.0) }
    });
    let ball_t = [att_hit[0] + afx * 0.36, att_hit[1] + afz * 0.36];
    let (rx, rz) = (ball_t[0] - ctx.plan.start_x, ball_t[1] - ctx.plan.start_z);
    let rl = rx.hypot(rz);
    let (ux, uz) = if rl > 1e-4 { (rx / rl, rz / rl) } else { (0.0, 1.0) };
    let lat = if ctx.plan.start_x >= ball_t[0] { 1.0 } else { -1.0 };
    let (lx, lz) = (-uz * lat, ux * lat);
    let (mut tx, mut tz) = (ball_t[0] - ux * 0.64 + lx * 0.18, ball_t[1] - uz * 0.64 + lz * 0.18);
    let (adx, adz) = (tx - att_hit[0], tz - att_hit[1]);
    let ad = adx.hypot(adz);
    if ad < 0.58 {
        let (nx, nz) = if ad > 1e-4 { (adx / ad, adz / ad) } else { (-ux, -uz) };
        (tx, tz) = (att_hit[0] + nx * 0.58, att_hit[1] + nz * 0.58);
    }

    let def_local = def_kin.sample_pos_xz(eval_clip_t);
    let raw_aim = (ball_t[0] - tx).atan2(ball_t[1] - tz);
    let local_dir = if def_local[0].hypot(def_local[1]) > 0.08 { def_local[0].atan2(def_local[1]) } else { 0.0 };
    let aim = wrap_pi(raw_aim - local_dir);
    let (sa, ca) = aim.sin_cos();
    let adj_x = tx - (def_local[0] * ca + def_local[1] * sa);
    let adj_z = tz - (-def_local[0] * sa + def_local[1] * ca);
    let duel_yaw = round_dec(aim.to_degrees(), 1);

    let mut segs = Vec::new();
    if tac_start >= 0.12 {
        let (hold_dur, close_dur) = if ctx.plan.delay_sec >= 0.05 && ctx.plan.delay_sec <= tac_start - 0.12 {
            let h = round_dec(ctx.plan.delay_sec, 2);
            (h, round_dec((tac_start - h).max(0.1), 3))
        } else {
            (0.0, tac_start)
        };
        let (mut sx, mut sz) = (ctx.plan.start_x, ctx.plan.start_z);
        let sr = sx.hypot(sz);
        if sr > 4.25 { (sx, sz) = ((sx / sr) * 4.25, (sz / sr) * 4.25); }
        let (cdx, cdz) = (adj_x - sx, adj_z - sz);
        let dist = cdx.hypot(cdz);
        let fwd_dot = cdx * sa + cdz * ca;
        let atk_dot = cdx * (ball_t[0] - tx) + cdz * (ball_t[1] - tz);
        if dist > 0.08 && fwd_dot > 0.35 * dist && atk_dot > 0.0 {
            let max_spd = (ctx.def.slot.closing_speed.max(3.6) * 1.15).min(5.6);
            let max_d = (max_spd - 1e-3).max(0.1) * close_dur;
            if dist > max_d {
                (sx, sz) = (adj_x - (cdx / dist) * max_d, adj_z - (cdz / dist) * max_d);
            }
            push_approach_segments(pools, &mut segs, &ApproachLegSpec {
                start_xz: [sx, sz], end_xz: [adj_x, adj_z], hold_dur, close_dur,
                fallback_yaw_deg: duel_yaw, gender: ctx.gender,
            });
        } else {
            push_idle_hold(pools, &mut segs, [round_dec(adj_x, 3), round_dec(adj_z, 3)], duel_yaw, tac_start, ctx.gender);
        }
    }

    segs.push(ActorSegment {
        clip_key: ctx.def_out.clip_key.clone(), start_sec: tac_start,
        duration_sec: round_dec((ctx.eff_approach + ctx.duel_sec - tac_start).max(0.4), 3),
        mirror: false, root_motion: true, start_pos: [round_dec(adj_x, 3), round_dec(adj_z, 3)],
        start_yaw_deg: duel_yaw, velocity_xz: None, hide_ball: false,
        role_tag: format!("{:?}", ctx.def_out.outcome), playback_rate: tac_rate, clip_speed_mps: None,
        align_yaw: true, dynamic_track_attacker: false, stop_radius_m: None, loop_crossfade_sec: None,
    });
    (segs, round_dec(t_steal, 3))
}

fn aim_defender_duel(pools: &ChoreographyPools, ctx: &DefSegCtx<'_>) -> (f64, f64, f64, f64) {
    let (mut adj_x, mut adj_z) = (ctx.plan.contact_x, ctx.plan.contact_z);
    let mut duel_yaw = ctx.plan.face_attacker_yaw;
    let mut def_hit_sec = (ctx.duel_sec * 0.4).min(0.45);
    if ctx.def_out.clip_key.starts_with("loco_") {
        return (adj_x, adj_z, duel_yaw, def_hit_sec);
    }

    let def_kin = pools.kinematics_for(&ctx.def_out.clip_key, false);
    let max_win = if ctx.def.is_rear { (ctx.duel_sec * 0.7).min(1.15) } else { (ctx.duel_sec * 0.55).min(0.42) };
    def_hit_sec = def_kin.map(|k| k.peak_sec).unwrap_or(0.42).min(ctx.contact_offset + 0.15).clamp(0.18, max_win.max(0.18));
    let att_hit = ctx.att_kin.map(|k| k.sample_pos_xz(def_hit_sec)).unwrap_or([0.0, 0.0]);
    let (dx_r, dz_r) = (att_hit[0] - adj_x, att_hit[1] - adj_z);
    let d_hit = dx_r.hypot(dz_r);
    let (ux, uz) = if d_hit > 1e-4 {
        (dx_r / d_hit, dz_r / d_hit)
    } else {
        (-adj_x / ctx.plan.contact_r.max(0.01), -adj_z / ctx.plan.contact_r.max(0.01))
    };
    let lat = if adj_x >= 0.0 { 1.0 } else { -1.0 };
    let (lx, lz) = (-uz * lat, ux * lat);
    let (mut tx, mut tz) = (att_hit[0], att_hit[1]);
    if matches!(ctx.def_out.outcome, DefenderOutcomeKind::BeatenDummy | DefenderOutcomeKind::BeatenSlip) {
        tx += lx * 0.68;
        tz += lz * 0.68;
    } else {
        let so = if ctx.def_out.outcome == DefenderOutcomeKind::ShirtPull { 0.62 } else { 0.56 };
        tx -= ux * so - lx * 0.36;
        tz -= uz * so - lz * 0.36;
        if let Some(dk) = def_kin
            && !ctx.def.is_rear
            && dk.peak_disp > (d_hit - 0.45).max(0.4)
        {
            let over = (dk.peak_disp - (d_hit - 0.5).max(0.4)).min(0.85);
            let cur_r = adj_x.hypot(adj_z).max(0.01);
            let next_r = (cur_r + over).min(2.65_f64.min(ctx.plan.start_x.hypot(ctx.plan.start_z) - 0.35));
            if next_r > cur_r + 0.02 {
                adj_x = (adj_x / cur_r) * next_r;
                adj_z = (adj_z / cur_r) * next_r;
            }
        }
    }
    let (adx, adz) = (tx - adj_x, tz - adj_z);
    let face_rad = ctx.plan.face_attacker_yaw.to_radians();
    let raw_aim = if adx.hypot(adz) > 0.08 { adx.atan2(adz) } else { face_rad };
    let peak_dir = def_kin
        .filter(|k| k.peak_disp > 0.18)
        .map(|k| k.peak_local_xz[0].atan2(k.peak_local_xz[1]).clamp(-0.45, 0.45))
        .unwrap_or(0.0);
    let mut aim = wrap_pi(raw_aim - peak_dir);
    if !ctx.def.is_rear {
        aim = wrap_pi(face_rad + wrap_pi(aim - face_rad).clamp(-1.1, 1.1));
    }
    duel_yaw = round_dec(aim.to_degrees(), 1);
    (adj_x, adj_z, duel_yaw, def_hit_sec)
}

pub(crate) fn build_defender_segments(pools: &ChoreographyPools, ctx: &DefSegCtx<'_>) -> (Vec<ActorSegment>, f64) {
    let is_loco = ctx.def_out.clip_key.starts_with("loco_");
    if !is_loco
        && ctx.is_dispossesser
        && ctx.disp_kind == Some(DispossessionKind::Steal)
        && let Some(def_kin) = pools.kinematics_for(&ctx.def_out.clip_key, false)
    {
        return build_steal_intercept_segments(pools, ctx, def_kin);
    }

    let (adj_x, adj_z, duel_yaw, def_hit_sec) = aim_defender_duel(pools, ctx);
    let mut segs = Vec::new();
    if ctx.eff_approach > 0.0 {
        let (hold_dur, close_dur) = if ctx.plan.delay_sec >= 0.05 {
            let h = round_dec(ctx.plan.delay_sec, 2);
            (h, round_dec((ctx.eff_approach - h).max(0.1), 2))
        } else {
            (0.0, ctx.eff_approach)
        };
        push_approach_segments(pools, &mut segs, &ApproachLegSpec {
            start_xz: [ctx.plan.start_x, ctx.plan.start_z], end_xz: [adj_x, adj_z],
            hold_dur, close_dur, fallback_yaw_deg: ctx.plan.move_yaw, gender: ctx.gender,
        });
    }

    let mut dseg = ActorSegment {
        clip_key: ctx.def_out.clip_key.clone(), start_sec: ctx.eff_approach, duration_sec: ctx.duel_sec,
        mirror: false, root_motion: !is_loco, start_pos: [round_dec(adj_x, 3), round_dec(adj_z, 3)],
        start_yaw_deg: duel_yaw, velocity_xz: None,
        hide_ball: !ctx.is_dispossesser || ctx.disp_kind == Some(DispossessionKind::FoulLoose),
        role_tag: format!("{:?}", ctx.def_out.outcome), playback_rate: 1.0, clip_speed_mps: None,
        align_yaw: true, dynamic_track_attacker: false, stop_radius_m: None, loop_crossfade_sec: None,
    };
    if is_loco {
        let j_spd = if ctx.def_out.outcome == DefenderOutcomeKind::BlockedLane {
            (ctx.def.slot.closing_speed * 0.45).clamp(1.35, 2.2)
        } else {
            (ctx.def.slot.closing_speed * 0.62).clamp(1.8, 3.2)
        };
        let chase = pools.pick_loco(ctx.gender, j_spd, false);
        let att_mid = ctx.att_kin.map(|k| k.sample_pos_xz(ctx.duel_sec.min(0.75))).unwrap_or([0.0, 0.6]);
        let (cdx, cdz) = (att_mid[0] - adj_x, att_mid[1] - adj_z);
        let cl = cdx.hypot(cdz).max(0.05);
        dseg.clip_key = chase.key;
        dseg.playback_rate = round_dec((j_spd / chase.speed.max(0.4)).clamp(0.65, 1.35), 3);
        dseg.clip_speed_mps = Some(round_dec(chase.speed, 3));
        dseg.loop_crossfade_sec = Some(0.1);
        dseg.dynamic_track_attacker = true;
        dseg.stop_radius_m = Some(if ctx.def_out.outcome == DefenderOutcomeKind::BlockedLane { 1.15 } else { 1.0 });
        dseg.start_yaw_deg = round_dec(cdx.atan2(cdz).to_degrees(), 1);
        dseg.velocity_xz = Some([round_dec((cdx / cl) * j_spd, 3), round_dec((cdz / cl) * j_spd, 3)]);
    }
    segs.push(dseg);
    (segs, round_dec(ctx.eff_approach + def_hit_sec, 3))
}
