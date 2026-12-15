//! Attacker phase evaluator for FM27 `27.2.0` special kicks (`0x18000abb0`,
//! `0x1848e2ed0`, `0x1847aeb90`), 1vN pressure escape (`0x1847ede50`,
//! `0x184782dd0`), and active take-on / skill selection (`0x18000cf80`).

use std::collections::BTreeMap;

use fm27_tuner_core::Lang;

use super::duel_gates::DecisionBranch;
use super::motion_matcher::{
    ActionSet, FeatureCostItem, MatcherCandidate, generate_match_query, match_action_set_detailed,
    match_action_set_fast,
};
use super::pcg32::{Pcg32, shortest_angle_deg};
use super::player_eval::ResolvedPlayerState;
use super::pod_layout::PodLayout;
use super::presets::{SandboxScenarioConfig, ScenarioMode};
use super::pressure::{DangerZone, DefenderEffective, MultiDefenderPressure};

/// Immutable per-scenario evaluation environment shared across trials.
pub struct TrialEnv<'a> {
    pub player: &'a ResolvedPlayerState,
    pub scenario: &'a SandboxScenarioConfig,
    pub defenders: &'a [DefenderEffective],
    pub pressure: &'a MultiDefenderPressure,
    pub pod_layout: &'a PodLayout,
    pub action_sets: &'a BTreeMap<u32, ActionSet>,
    pub female_scale: f64,
    pub detailed: bool,
    pub lang: Lang,
}

pub(crate) struct PeriodicRolls {
    pub cached_rng: u32,
    pub drib_r: i32,
    pub flair_r: i32,
    pub tech_r: i32,
    pub dec_r: i32,
    pub tier_roll: i32,
    pub l707_passed: bool,
    pub l2815_passed: bool,
    pub lob_coeff_pct: f64,
    pub salt_lock_roll: f64,
    pub rab_roll: i32,
    pub pass_lane_roll: f64,
    pub pref_pass_compare_roll: f64,
}

/// Intermediate attacker decision before defender contest evaluation.
pub(crate) struct AttackerDecision {
    pub branch: DecisionBranch,
    pub req_action: u32,
    pub final_action: u32,
    pub demoted: bool,
    pub demotion_path: Vec<String>,
    pub best_cost: f64,
    pub cost_threshold: f64,
    pub is_hidden: bool,
    pub matched_clip_id: Option<u32>,
    pub clip_key: String,
    pub clip_label: String,
    pub mirror: bool,
    pub clip_dur: f64,
    pub contact_frame: u32,
    pub rva_tag: String,
    pub is_supplement: bool,
    pub top_candidates: Vec<MatcherCandidate>,
    pub feature_breakdown: Vec<FeatureCostItem>,
    pub skill_sim_code: u8,
    pub skill_target_idx: Option<usize>,
    pub prefer_pass: bool,
    pub pressure_escaped: bool,
    pub dribble_score: f64,
    pub pass_bias: f64,
    pub attempted_skill: bool,
    pub is_rear_evasion: bool,
    pub salt_locked: bool,
}

fn default_decision() -> AttackerDecision {
    AttackerDecision {
        branch: DecisionBranch::NormalDribble, req_action: 1, final_action: 1, demoted: false,
        demotion_path: Vec::new(), best_cost: 0.0, cost_threshold: f64::INFINITY, is_hidden: false,
        matched_clip_id: None, clip_key: String::new(), clip_label: String::new(), mirror: false,
        clip_dur: 2.4, contact_frame: 30, rva_tag: "0x18000cf80".into(), is_supplement: false,
        top_candidates: Vec::new(), feature_breakdown: Vec::new(), skill_sim_code: 0,
        skill_target_idx: None, prefer_pass: false, pressure_escaped: false, dribble_score: 0.0,
        pass_bias: 0.0, attempted_skill: false, is_rear_evasion: false, salt_locked: false,
    }
}

/// Evaluates Rabona, Overhead Kick, and Trivela Pass scenario modes.
pub(crate) fn eval_special_kick(env: &TrialEnv<'_>, r: &PeriodicRolls) -> AttackerDecision {
    let mut d = default_decision();
    let p = env.player;
    match env.scenario.mode {
        ScenarioMode::RabonaCross => {
            if r.flair_r > r.rab_roll {
                d.branch = DecisionBranch::Rabona; d.req_action = 2; d.final_action = 2;
                d.rva_tag = "0x18000abb0 (KICK_RABONA)".into();
            } else {
                d.branch = DecisionBranch::PassEscape;
                d.rva_tag = "0x18000abb0 (standard cross fallback)".into();
            }
        }
        ScenarioMode::OverheadShot => {
            let goal_dist = match env.scenario.danger_zone {
                DangerZone::BoxEdgePocket => 18.8, DangerZone::TouchlineTrap => 19.6, _ => 15.5,
            };
            let max_range = (16.0 + f64::from(r.flair_r) * 0.2).min(20.0);
            if env.scenario.ball_height_m > 1.1 && (p.has_ppm_bit(23) || r.flair_r > 5) && goal_dist < max_range {
                d.branch = DecisionBranch::Overhead; d.req_action = 3; d.final_action = 3;
                d.rva_tag = "0x1848e2ed0 (KICK_OVERHEAD)".into();
            } else {
                d.branch = DecisionBranch::PassEscape;
                d.rva_tag = "0x1848e2ed0 (overhead gate miss -> pass)".into();
            }
        }
        ScenarioMode::TrivelaPass => {
            let triv_th = (r.cached_rng % 20) as i32 + if p.has_ppm_bit(14) { 10 } else { 20 };
            if r.tech_r > triv_th && r.flair_r > triv_th {
                d.branch = DecisionBranch::Trivela; d.rva_tag = "0x1847aeb90 (Trivela outside-foot)".into();
            } else {
                d.branch = DecisionBranch::PassEscape; d.rva_tag = "0x1847aeb90 (standard pass fallback)".into();
            }
        }
        ScenarioMode::DribbleDuel => {}
    }
    d
}

fn compute_dribble_and_pass_bias(env: &TrialEnv<'_>, r: &PeriodicRolls) -> (bool, f64, f64) {
    let (p, pr, sc) = (env.player, env.pressure, env.scenario);
    let under_pressure = pr.crowd_pressure > 250 - p.eff_comp
        || f64::from(pr.crowd_pressure * 3) > f64::from(p.eff_comp + p.eff_vis) + pr.nearest_dist * 10.0
        || pr.crowd_pressure > p.eff_comp + 20;
    let high_danger = pr.crowd_pressure >= 110 || pr.close_tacklers >= 2;
    let prefer_pass = pr.close_tacklers >= 2 || pr.crowd_pressure >= p.press_cap || pr.all_lanes_blocked;

    let goal_progress = (sc.exit_angle_deg.to_radians().cos() * 6.0).round().max(0.0) as i32;
    let (mut pos, mut pen) = (0i32, 0i32);
    let c10 = pr.cone_opps_10m as i32;
    if r.flair_r < r.dec_r {
        if c10 > 0 || goal_progress <= 0 { pen += 2; }
    } else if c10 > (r.cached_rng % 20) as i32 + goal_progress || c10 > r.drib_r {
        pen += 2;
    }
    if c10 < goal_progress {
        if p.has_ppm_bit(27) || p.has_ppm_bit(51) { pos += 3; }
        else if p.has_ppm_bit(46) && c10 > 0 { pos += 2; }
        else { pos += 1; }
    }
    if under_pressure && r.dec_r > 0 && c10 > 0 { pen += 1; }
    if high_danger && r.dec_r > 0 { pen += 1; }

    let high_conf = pos - pen >= 3;
    let slashed90 = !high_conf && pos < (pen + i32::from(pr.cone_opps_20m > pr.cone_opps_10m)) / 5;
    let mut raw_score = 0.65_f64;
    if sc.danger_zone != DangerZone::CounterBreak && !p.has_ppm_bit(51) { raw_score *= 0.72; }
    if p.has_ppm_bit(51) { raw_score *= 1.25; }
    if p.has_ppm_bit(52) { raw_score *= 0.75; }
    if high_conf { raw_score *= 1.2; }
    if under_pressure { raw_score *= 0.9; }
    if high_danger { raw_score *= 0.75; }

    let l_len = (sc.carry_speed * 0.55).clamp(1.5, 6.0);
    let m_term = (42 - (pr.crowd_pressure / 10).min(20) - 2 * c10).max(10);
    raw_score *= 1.0 + (f64::from(m_term) * l_len.min(5.0) * l_len * 0.5) / 10_000.0;

    let base_risk = (pr.close_tacklers as i32 * 16 + if pr.narrow_veto_primary { 18 } else { 0 }).min(85);
    let risk = ((f64::from(base_risk) + f64::from(pr.crowd_pressure) * 0.2) * 0.01).clamp(0.0005, 0.9995);
    let safety = (1.0 - risk).max(0.0005);
    let clamped_raw = raw_score.clamp(0.01, 1.0);
    let mut combined = safety.powf(2.0 - clamped_raw);
    if combined < 0.5 { combined = 2.0 * combined * combined; }
    let risk_adj = if clamped_raw > 0.5 { risk / (2.0 * clamped_raw) } else { risk * (2.0 * (1.0 - clamped_raw)) };
    let alt = ((1.0 - risk) / 100.0).max((1.0 - risk_adj).max(0.0).powi(2));
    let mut dribble_score = combined.min(alt);
    if under_pressure && pr.close_tacklers > 0 { dribble_score /= (pr.close_tacklers + 1) as f64; }
    if slashed90 && dribble_score > 0.1 { dribble_score = 0.1 + (dribble_score - 0.1) * 0.1; }
    if pr.all_lanes_blocked { dribble_score *= 0.25; }

    let mut pass_bias = 0.0_f64;
    if prefer_pass {
        pass_bias = 0.30
            + ((f64::from(pr.crowd_pressure) - f64::from(p.press_cap) * 0.65) / 260.0).clamp(0.0, 0.45)
            + if pr.all_lanes_blocked { 0.22 } else { 0.0 };
        if p.has_ppm_bit(6) || p.has_ppm_bit(7) { pass_bias += 0.10; }
        if p.has_ppm_bit(51) { pass_bias -= 0.12; }
        if p.has_ppm_bit(52) { pass_bias += 0.15; }
        pass_bias = (pass_bias - dribble_score * 0.55).clamp(0.08, 0.84);
    } else if pr.crowd_pressure >= 51 && pr.nearest_dist < 6.0 && (p.has_ppm_bit(52) || p.has_ppm_bit(6)) {
        pass_bias = 0.16;
    }
    (prefer_pass, dribble_score, pass_bias)
}

fn eval_pressure_escape(env: &TrialEnv<'_>, r: &PeriodicRolls, d: &mut AttackerDecision) {
    let (p, pr, sc) = (env.player, env.pressure, env.scenario);
    d.pressure_escaped = true;
    let hold_tend = (if p.has_ppm_bit(26) || p.has_ppm_bit(30) || p.has_ppm_bit(18) { 0.18 } else { 0.0 })
        + match sc.danger_zone { DangerZone::BoxEdgePocket => 0.14, DangerZone::TouchlineTrap => 0.12, _ => 0.0 }
        + if sc.carry_speed < 3.8 { 0.10 } else { 0.0 };
    let open_lane_prob = match sc.danger_zone {
        DangerZone::Open => 0.72, DangerZone::CounterBreak => 0.70,
        DangerZone::BoxEdgePocket => 0.44, DangerZone::TouchlineTrap => 0.34,
    };
    if r.pass_lane_roll < open_lane_prob {
        d.is_supplement = true;
        if r.flair_r >= 30 && (sc.exit_angle_deg.abs() >= 120.0 || (p.has_ppm_bit(35) && r.cached_rng % 5 == 0)) {
            d.branch = DecisionBranch::BackheelEscape;
            d.rva_tag = "0x1847cca80 (BACKHEEL_ESCAPE)".into();
        } else if p.has_ppm_bit(14) && r.tech_r > 12 && r.flair_r > 16 && r.cached_rng % 3 == 0 {
            d.branch = DecisionBranch::Trivela;
            d.rva_tag = "0x1847aeb90 / 0x1847cca80 (Trivela)".into();
        } else {
            d.branch = DecisionBranch::PassEscape;
            d.rva_tag = "0x1847ede50 / 0x1847cca80 (PASS_ESCAPE)".into();
        }
    } else if pr.nearest_dist > 2.0 || hold_tend >= 0.12 || sc.carry_speed < 3.8 {
        d.branch = DecisionBranch::HoldUp; d.req_action = 8; d.final_action = 8;
        d.is_supplement = pr.nearest_dist <= 2.0;
        d.rva_tag = "0x184778350 (0x29->8:HOLD_UP_BALL)".into();
    } else {
        d.branch = DecisionBranch::EvasiveTurn;
        d.is_supplement = true;
        d.rva_tag = "sandbox:pressure_escape (0x2F EVASIVE_TURN supplement)".into();
    }
}

fn run_skill_motion_match(
    env: &TrialEnv<'_>,
    r: &PeriodicRolls,
    query_rng: &mut Pcg32,
    trial_idx: u32,
    is_turn: bool,
    scan_action1: bool,
    d: &mut AttackerDecision,
) {
    let (p, sc) = (env.player, env.scenario);
    let planned = (sc.carry_speed * 0.6).clamp(0.8, 6.0);
    let force_basic = planned <= 1.0
        || (planned <= 1.5 && sc.exit_angle_deg.abs() < 30.0)
        || (is_turn && (!r.l707_passed || planned < 2.5));
    let mut req_act = 4u32;
    d.skill_sim_code = 0x2c;
    if !force_basic && r.flair_r >= r.tier_roll {
        req_act = 5; d.skill_sim_code = 0x2d;
        d.salt_locked = p.hero_mode_applied && p.hero_salt_lock_prob > 0.0 && r.salt_lock_roll < p.hero_salt_lock_prob;
        let eff_salt = if d.salt_locked {
            r.cached_rng.wrapping_add((3 - (trial_idx.wrapping_add(r.cached_rng) % 3)) % 3)
        } else { r.cached_rng };
        if p.rare_eligible && p.rare_denom > 0 && trial_idx.wrapping_add(eff_salt) % p.rare_denom == 0 {
            req_act = 6; d.skill_sim_code = 0x2e;
        }
    }
    d.req_action = req_act;
    let query = generate_match_query(query_rng, sc, p.gender_byte, env.female_scale);
    let matched = if env.detailed {
        let m = match_action_set_detailed(env.action_sets, req_act, &query, env.lang);
        d.final_action = m.action_id; d.demoted = m.demoted; d.demotion_path = m.demotion_path;
        d.best_cost = m.cost; d.cost_threshold = m.threshold;
        d.top_candidates = m.top_candidates; d.feature_breakdown = m.feature_breakdown;
        if let Some(ref e) = m.entry {
            d.matched_clip_id = Some(e.clip_id); d.clip_key = format!("pack:{}", e.clip_id);
            d.clip_label = e.labels.get(env.lang).to_string(); d.mirror = e.mirror;
            d.is_hidden = e.is_hidden_unlock; d.clip_dur = e.duration_sec; d.contact_frame = e.frame;
        }
        m.entry.is_some()
    } else {
        let m = match_action_set_fast(env.action_sets, req_act, &query, !scan_action1);
        d.final_action = m.action_id; d.demoted = m.demoted;
        d.best_cost = m.start_cost; d.cost_threshold = m.start_threshold;
        if let Some(e) = m.entry {
            d.matched_clip_id = Some(e.clip_id); d.clip_key = format!("pack:{}", e.clip_id);
            d.mirror = e.mirror; d.is_hidden = e.is_hidden_unlock; d.contact_frame = e.frame;
        }
        m.entry.is_some()
    };
    match (d.final_action, matched) {
        (6, true) => { d.branch = DecisionBranch::Rare; d.rva_tag = "0x18000cf80 -> 0x180846f20 (6:RARE)".into(); }
        (5, true) => { d.branch = DecisionBranch::Flair; d.skill_sim_code = 0x2d; d.rva_tag = "0x180846f20 (5:FLAIR)".into(); }
        (4, true) => { d.branch = DecisionBranch::Basic; d.skill_sim_code = 0x2c; d.rva_tag = "0x180846f20 (4:BASIC)".into(); }
        _ => { d.final_action = 1; d.branch = DecisionBranch::NormalDribble; d.skill_sim_code = 0; d.rva_tag = "0x180846f20 (fallback 1:KICK)".into(); }
    }
}

/// Evaluates the 1vN dribble-duel decision tree (`0x1847ede50` + `0x18000cf80`).
pub(crate) fn eval_dribble_duel(
    env: &TrialEnv<'_>,
    r: &PeriodicRolls,
    query_rng: &mut Pcg32,
    trial_idx: u32,
    scan_action1: bool,
) -> AttackerDecision {
    let mut d = default_decision();
    let (p, pr, sc) = (env.player, env.pressure, env.scenario);
    let (prefer_pass, dribble_score, pass_bias) = compute_dribble_and_pass_bias(env, r);
    d.prefer_pass = prefer_pass; d.dribble_score = dribble_score; d.pass_bias = pass_bias;

    if pass_bias > 0.0 && r.pref_pass_compare_roll < pass_bias {
        eval_pressure_escape(env, r, &mut d);
        return d;
    }

    let mut primary_idx: Option<usize> = None;
    let mut primary_dist = f64::INFINITY;
    for (di, def) in env.defenders.iter().enumerate() {
        if !def.is_rear && def.slot.dist_m < 8.0 && def.slot.dist_m < primary_dist {
            primary_dist = def.slot.dist_m;
            primary_idx = Some(di);
        }
    }
    if primary_idx.is_none() {
        let mut best_rear = (None, f64::INFINITY);
        for (di, def) in env.defenders.iter().enumerate() {
            if def.is_rear && def.slot.dist_m <= 1.5 && def.slot.dist_m < best_rear.1 {
                best_rear = (Some(di), def.slot.dist_m);
            }
        }
        if best_rear.0.is_some() && (p.has_ppm_bit(35) || p.eff_flair >= 38) {
            primary_idx = best_rear.0;
            d.is_rear_evasion = true;
        }
    }

    if let Some(t_idx) = primary_idx {
        let target = &env.defenders[t_idx];
        if target.slot.dist_m < 3.0 && r.drib_r >= 6 {
            let is_turn = sc.exit_angle_deg.abs() >= 45.0 || target.slot.angle_deg.abs() > 35.0;
            let rear_bar = if p.has_ppm_bit(35) { 10 } else { 20 };
            let gate_ok = if d.is_rear_evasion {
                ((r.cached_rng % 28) as i32) < (r.flair_r - rear_bar).max(0)
            } else if is_turn {
                ((r.cached_rng % 30) as i32) < r.drib_r
            } else {
                ((r.cached_rng % 25) as i32) < r.drib_r
            };
            if gate_ok {
                d.attempted_skill = true; d.is_supplement = d.is_rear_evasion; d.skill_target_idx = Some(t_idx);
                run_skill_motion_match(env, r, query_rng, trial_idx, is_turn, scan_action1, &mut d);
                return d;
            }
        }
    }

    let threat38 = primary_idx.is_some() && !d.is_rear_evasion && sc.ball_height_m <= 0.25;
    let is_evasive = threat38 && pr.sorted.first().is_some_and(|n| n.dist_m <= 2.0 && shortest_angle_deg(n.angle_deg, sc.exit_angle_deg) < 30.0);
    if is_evasive {
        d.branch = DecisionBranch::EvasiveTurn;
        d.rva_tag = "0x18000cf80:L346 (0x2F EVASIVE_TURN)".into();
    } else {
        d.branch = DecisionBranch::NormalDribble;
        d.rva_tag = "0x18000cf80:L391 (0x2B NORMAL_DRIBBLE)".into();
    }
    d
}
