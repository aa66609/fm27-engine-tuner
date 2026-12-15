//! Single-trial FM27 `27.2.0` 1vN evaluator (`0x18003dd80`) and paired
//! `(Vanilla, Tuned)` seed evaluation with 5-gate causal attribution.

pub use super::duel_attack::TrialEnv;
pub use super::duel_defenders::{DefenderOutcome, DefenderOutcomeKind, FoulKind};
pub use super::duel_gates::{
    DecisionBranch, DecisionTrace, DivergenceGateChain, DuelGate, GateStatus, GateTelemetry,
    build_divergence_gate_chain,
};

use super::duel_attack::{PeriodicRolls, eval_dribble_duel, eval_special_kick};
use super::duel_defenders::{DefenderContestCtx, evaluate_defenders};
use super::motion_matcher::{FeatureCostItem, MatcherCandidate};
use super::pcg32::{Pcg32, round_dec};
use super::player_eval::ResolvedPlayerState;
use super::presets::ScenarioMode;

/// Complete output of one simulated trial (used by both Monte Carlo and paired duels).
#[derive(Debug, Clone)]
pub struct TrialEvalResult {
    pub chosen_branch: DecisionBranch,
    pub requested_action_id: u32,
    pub final_action_id: u32,
    pub demoted: bool,
    pub demotion_path: Vec<String>,
    pub best_cost: f64,
    pub cost_threshold: f64,
    pub is_hidden_clip: bool,
    pub matched_clip_id: Option<u32>,
    pub chosen_clip_key: String,
    pub chosen_clip_label: String,
    pub chosen_mirror: bool,
    pub chosen_clip_duration: f64,
    pub chosen_contact_frame: u32,
    pub rva_tag: String,
    pub is_sandbox_supplement: bool,
    pub top_candidates: Vec<MatcherCandidate>,
    pub feature_breakdown: Vec<FeatureCostItem>,
    pub defender_outcomes: Vec<DefenderOutcome>,
    pub any_slip: bool,
    pub any_dummy: bool,
    pub any_tackle: bool,
    pub had_tackle_lunge: bool,
    pub dispossessing_def_id: Option<String>,
    pub dispossessing_foul: Option<FoulKind>,
    pub flair_rolled: i32,
    pub l707_passed: bool,
    pub l2815_passed: bool,
    pub lob_coeff_pct: f64,
    pub telemetry: GateTelemetry,
}

fn draw_periodic_rolls(rng: &mut Pcg32, p: &ResolvedPlayerState) -> PeriodicRolls {
    let cached_rng = rng.bound(100_000);
    let mut drib_r = rng.bound_i32(p.eff_drib + 2);
    let mut ft_r = rng.bound_i32(p.eff_ft + 2);
    if p.eff_ft >= (cached_rng % 15) as i32 + 35 && ft_r < 1 { ft_r = 1; }
    let mut flair_r = rng.bound_i32(p.eff_flair + 2).min(105);
    if p.hero_mode_applied {
        let span = (p.hero_flair_max - p.hero_flair_min + 1).max(1);
        let hero_roll = (p.hero_flair_min + rng.bound_i32(span)).min(105);
        if flair_r < p.hero_flair_min || flair_r > p.hero_flair_max { flair_r = hero_roll; }
        drib_r = drib_r.max(p.hero_drib_floor);
        let _ = ft_r.max(p.hero_ft_floor);
    } else {
        rng.bound(1);
    }
    let tech_r = rng.bound_i32(p.eff_tech + 5);
    let mut dec_r = rng.bound_i32(p.eff_dec + 2);
    if p.eff_dec >= (cached_rng % 15) as i32 + 35 && dec_r < 1 { dec_r = 1; }
    let tier_roll = rng.bound_i32(50) + 15;
    let l707_roll = rng.bound_i32(90) + 10;
    let salt_lock_roll = rng.next_float();
    let has_tt = p.has_ppm_bit(35);
    let rab_roll = rng.bound_i32(if has_tt { 65 } else { 85 }) + if has_tt { 10 } else { 15 };
    let pass_lane_roll = rng.next_float();
    let pref_pass_compare_roll = rng.next_float();
    PeriodicRolls {
        cached_rng, drib_r, flair_r, tech_r, dec_r, tier_roll,
        l707_passed: flair_r >= l707_roll,
        l2815_passed: dec_r <= flair_r - 30,
        lob_coeff_pct: (40.0 - f64::from(flair_r) / 3.0).max(0.0),
        salt_lock_roll, rab_roll, pass_lane_roll, pref_pass_compare_roll,
    }
}

/// Evaluates one complete FM27 `27.2.0` trial with explicit Action-1 (`1:KICK`) fast-scan flag.
pub(crate) fn evaluate_trial_with_kick1(
    env: &TrialEnv<'_>,
    rng: &mut Pcg32,
    query_rng: &mut Pcg32,
    trial_idx: u32,
    scan_action1: bool,
) -> TrialEvalResult {
    let r = draw_periodic_rolls(rng, env.player);
    let mut d = if env.scenario.mode == ScenarioMode::DribbleDuel {
        eval_dribble_duel(env, &r, query_rng, trial_idx, scan_action1)
    } else {
        eval_special_kick(env, &r)
    };
    let pre_disp_branch = d.branch;
    let pre_disp_action_id = d.final_action;
    let pre_disp_clip_id = d.matched_clip_id;
    let pre_disp_mirror = d.mirror;
    let pre_disp_is_hidden = d.is_hidden;

    let dodge_bonus = match d.branch {
        DecisionBranch::Rare => 160, DecisionBranch::Flair => 110, DecisionBranch::Basic => 60, _ => 0,
    };
    let def_ctx = DefenderContestCtx {
        player: env.player, defenders: env.defenders, pressure: env.pressure, pod_layout: env.pod_layout,
        danger_zone: env.scenario.danger_zone, carry_speed: env.scenario.carry_speed,
        exit_angle_deg: env.scenario.exit_angle_deg, is_aerial: env.scenario.ball_height_m > 1.1,
        cached_rng: r.cached_rng, drib_r: r.drib_r, skill_sim_code: d.skill_sim_code,
        skill_target_idx: d.skill_target_idx, attacker_released_ball: d.branch.releases_ball(),
        is_hold_up: d.branch == DecisionBranch::HoldUp, skill_dodge_bonus: dodge_bonus,
    };
    let def_out = evaluate_defenders(&def_ctx, rng, env.lang);

    if let Some(fk) = def_out.dispossessing_foul {
        d.branch = DecisionBranch::Dispossessed;
        d.is_hidden = false;
        d.matched_clip_id = None;
        d.clip_key.clear();
        d.clip_label.clear();
        d.mirror = false;
        d.final_action = match fk {
            FoulKind::ShirtPull => 35, FoulKind::Slide | FoulKind::Lunge => 34, _ => 33,
        };
        d.rva_tag = match fk {
            FoulKind::ShirtPull => "0x1807f7220 (35:GET_TACKLED_SHIRT_PULL)".into(),
            FoulKind::Push => "0x1807f7220 (33:GET_TACKLED/PUSHED)".into(),
            FoulKind::Slide | FoulKind::Lunge => "0x1807f7220 (34:GET_TACKLED_DIVE)".into(),
            FoulKind::Stand => "0x1807f7220 (33:GET_TACKLED)".into(),
        };
    }

    let best_cost = if d.best_cost.is_finite() { round_dec(d.best_cost, 4) } else { 0.0 };
    let cost_threshold = if d.cost_threshold.is_finite() { round_dec(d.cost_threshold, 4) } else { 9999.0 };
    let telemetry = GateTelemetry {
        flair_rolled: r.flair_r, drib_rolled: r.drib_r, prefer_pass: d.prefer_pass,
        pressure_escaped: d.pressure_escaped, dribble_score: d.dribble_score, pass_bias: d.pass_bias,
        attempted_skill: d.attempted_skill, is_rear_chase_evasion: d.is_rear_evasion,
        salt_locked: d.salt_locked, requested_action_id: d.req_action, pre_disp_action_id,
        pre_disp_branch, final_branch: d.branch, demoted: d.demoted, is_hidden_clip: pre_disp_is_hidden,
        matched_clip_id: pre_disp_clip_id, chosen_mirror: pre_disp_mirror, best_cost, cost_threshold,
        dispossessing_def_id: def_out.dispossessing_def_id.clone(),
        defender_outcomes: def_out.outcomes.clone(),
    };

    TrialEvalResult {
        chosen_branch: d.branch, requested_action_id: d.req_action, final_action_id: d.final_action,
        demoted: d.demoted, demotion_path: d.demotion_path, best_cost, cost_threshold,
        is_hidden_clip: d.is_hidden, matched_clip_id: d.matched_clip_id,
        chosen_clip_key: d.clip_key, chosen_clip_label: d.clip_label, chosen_mirror: d.mirror,
        chosen_clip_duration: d.clip_dur, chosen_contact_frame: d.contact_frame,
        rva_tag: d.rva_tag, is_sandbox_supplement: d.is_supplement,
        top_candidates: d.top_candidates, feature_breakdown: d.feature_breakdown,
        defender_outcomes: def_out.outcomes, any_slip: def_out.any_slip, any_dummy: def_out.any_dummy,
        any_tackle: def_out.any_tackle, had_tackle_lunge: def_out.had_tackle_lunge,
        dispossessing_def_id: def_out.dispossessing_def_id, dispossessing_foul: def_out.dispossessing_foul,
        flair_rolled: r.flair_r, l707_passed: r.l707_passed, l2815_passed: r.l2815_passed,
        lob_coeff_pct: r.lob_coeff_pct, telemetry,
    }
}

fn has_kick1_unlock(env: &TrialEnv<'_>) -> bool {
    env.action_sets
        .get(&1)
        .is_some_and(|a| a.entries.iter().any(|e| e.is_hidden_unlock))
}

/// Evaluates one complete FM27 `27.2.0` trial using paired `(rng, query_rng)`.
pub fn evaluate_trial(
    env: &TrialEnv<'_>,
    rng: &mut Pcg32,
    query_rng: &mut Pcg32,
    trial_idx: u32,
) -> TrialEvalResult {
    evaluate_trial_with_kick1(env, rng, query_rng, trial_idx, has_kick1_unlock(env))
}

/// Derives the three decoupled PCG32 streams `(sim, query, visual)` for a single duel `seed`.
pub fn paired_seed_rngs(seed: u32) -> (Pcg32, Pcg32, Pcg32) {
    let big_seed = if seed == 0 {
        0x853c_49e6_748f_ea9b_u64
    } else {
        u64::from(seed).wrapping_mul(0x9e37_79b9_7f4a_7c15)
    };
    (
        Pcg32::new(big_seed, 0xda3e_39cb_94b9_5bdb),
        Pcg32::new(big_seed ^ 0x51a4_1001, 0x2545_f491_4f6c_dd1d),
        Pcg32::new(big_seed ^ 0x93c4_67e3_7db0_c7a4, 0x1405_7b7e_f767_814f),
    )
}

/// Evaluates paired `(Vanilla, Tuned)` trials on the exact same PCG32 seed.
pub fn evaluate_paired_seed(
    seed: u32,
    van_env: &TrialEnv<'_>,
    tun_env: &TrialEnv<'_>,
) -> (TrialEvalResult, TrialEvalResult, DivergenceGateChain) {
    let (mut rng_v, mut q_rng_v, _) = paired_seed_rngs(seed);
    let (mut rng_t, mut q_rng_t, _) = paired_seed_rngs(seed);

    let trial_idx = seed % 100_000;
    let scan_action1 = has_kick1_unlock(van_env) || has_kick1_unlock(tun_env);
    let mut van_res = evaluate_trial_with_kick1(van_env, &mut rng_v, &mut q_rng_v, trial_idx, scan_action1);
    let mut tun_res = evaluate_trial_with_kick1(tun_env, &mut rng_t, &mut q_rng_t, trial_idx, scan_action1);
    let same_gender = van_env.player.gender == tun_env.player.gender;
    let (skip_v, skip_t) = (
        super::monte_carlo::skipped_kick(&van_res),
        super::monte_carlo::skipped_kick(&tun_res),
    );
    if !scan_action1
        && same_gender
        && (skip_v != skip_t
            || (skip_v
                && skip_t
                && super::motion_matcher::action1_propagated_mins(van_env.action_sets, van_res.requested_action_id)
                    != super::motion_matcher::action1_propagated_mins(tun_env.action_sets, tun_res.requested_action_id)))
    {
        if skip_v {
            let (mut rv2, mut qv2, _) = paired_seed_rngs(seed);
            van_res = evaluate_trial_with_kick1(van_env, &mut rv2, &mut qv2, trial_idx, true);
        }
        if skip_t {
            let (mut rt2, mut qt2, _) = paired_seed_rngs(seed);
            tun_res = evaluate_trial_with_kick1(tun_env, &mut rt2, &mut qt2, trial_idx, true);
        }
    }
    let chain = build_divergence_gate_chain(van_env.player, tun_env.player, &van_res.telemetry, &tun_res.telemetry, tun_env.lang);
    (van_res, tun_res, chain)
}

/// Returns `true` when paired `(Vanilla, Tuned)` trial results visibly diverge.
pub fn is_eval_pair_divergent(van: &TrialEvalResult, tun: &TrialEvalResult) -> bool {
    is_eval_pair_divergent_for_genders(van, tun, true)
}

/// Compares paired trial outcomes while ignoring ordinary rig differences across genders.
pub fn is_eval_pair_divergent_for_genders(
    van: &TrialEvalResult, tun: &TrialEvalResult, same_gender: bool,
) -> bool {
    if van.chosen_branch != tun.chosen_branch
        || van.is_hidden_clip != tun.is_hidden_clip
        || van.demoted != tun.demoted
        || (same_gender && van.chosen_mirror != tun.chosen_mirror)
        || van.dispossessing_def_id != tun.dispossessing_def_id
        || van.dispossessing_foul != tun.dispossessing_foul
    {
        return true;
    }
    if same_gender && !van.chosen_clip_key.is_empty()
        && !tun.chosen_clip_key.is_empty()
        && van.chosen_clip_key != tun.chosen_clip_key
    {
        return true;
    }
    super::duel_defenders::defender_outcomes_diverge(&van.defender_outcomes, &tun.defender_outcomes, same_gender)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::patch::{PassSkillTarget, SianimPatchConfig};
    use crate::sim::motion_matcher::MotionMatcherBank;
    use crate::sim::player_eval::{PlayerEvalInput, SandboxHeroEvalTarget, resolve_player_state};
    use crate::sim::pod_layout::compute_pod_layout;
    use crate::sim::presets::{player_preset_by_id, scenario_preset_by_id};
    use crate::sim::pressure::{build_defender_effective, compute_multi_defender_pressure};
    use fm27_tuner_core::{BuiltinPreset, Lang, LeverConfig};

    #[test]
    fn evaluate_paired_seed_scans_action1_symmetrically_for_clip_4716_kick() {
        let bank = MotionMatcherBank::from_catalog(None);
        let mut patch = SianimPatchConfig { pass_skill_target: PassSkillTarget::Kick, ..Default::default() };
        patch.enabled_hidden_ids.push(4716);
        let tun_sets = bank.build_tuned_sets(&patch);
        let profile = player_preset_by_id("superstar", Lang::En).profile;
        let scenario = scenario_preset_by_id("1v1_wing_cut", Lang::En).scenario;
        let van_levers = LeverConfig::from_preset(BuiltinPreset::VanillaOff);
        let p = resolve_player_state(&PlayerEvalInput {
            profile: &profile, levers: &van_levers, hero: None,
            hero_target: &SandboxHeroEvalTarget::default(), is_watched_match: true,
        });
        let defs: Vec<_> = scenario.defenders.iter().map(build_defender_effective).collect();
        let pr = compute_multi_defender_pressure(&scenario.defenders, scenario.exit_angle_deg, scenario.danger_zone);
        let layout = compute_pod_layout(scenario.approach_sec, scenario.carry_speed, false, &defs);
        let van_env = TrialEnv {
            player: &p, scenario: &scenario, defenders: &defs, pressure: &pr, pod_layout: &layout,
            action_sets: bank.vanilla_sets(), female_scale: bank.female_scale(), detailed: false, lang: Lang::En,
        };
        let tun_env = TrialEnv { action_sets: &tun_sets, ..van_env };
        let (v, t, chain) = evaluate_paired_seed(2, &van_env, &tun_env);
        assert_eq!(v.matched_clip_id, t.matched_clip_id);
        assert_eq!(chain.first_divergent_gate, None);
    }
}
