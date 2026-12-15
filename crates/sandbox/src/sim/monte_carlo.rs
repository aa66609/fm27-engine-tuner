//! `rayon`-parallel 10,000-trial FM27 `27.2.0` Monte Carlo simulator comparing
//! true Vanilla FM27 against live `LeverConfig` + `StarFlairConfig` + `HeroConfig` + `SianimPatchConfig`.

use std::collections::BTreeMap;
use std::time::Instant;

use fm27_tuner_core::hero_mode::{HeroConfig, HeroMode};
use fm27_tuner_core::{BuiltinPreset, Lang, LeverConfig};
use rayon::prelude::*;
use serde::{Deserialize, Serialize};

use crate::patch::{PassSkillTarget, SianimPatchConfig, detect_renorm_paradox, hidden_patch_spec};

pub use super::monte_carlo_tables::{HeroArenaComparison, HeroArenaRow, TierComparisonRow};

use super::choreography::{ChoreographyPools, apply_attacker_clip, has_offstage_action1_clip};
use super::duel_gates::{attrs_differ, first_gate, gate_differences};
use super::duel::{
    DecisionBranch, TrialEnv, TrialEvalResult, evaluate_trial_with_kick1, is_eval_pair_divergent_for_genders,
    paired_seed_rngs,
};
use super::monte_carlo_tables::{
    SharedSimEnv, build_scenario_note, ratio_mult, run_hero_arena, run_tier_ladder, trial_rngs,
};
use super::motion_matcher::MotionMatcherBank;
use super::pcg32::{Pcg32, round_dec};
use super::player_eval::{
    EffectiveStarPlan, PlayerEvalInput, SandboxHeroEvalTarget, SandboxPlayerProfile,
    resolve_player_state,
};
use super::pod_layout::compute_pod_layout;
use super::presets::{RVA_REFERENCE_NOTES, SandboxScenarioConfig, ScenarioMode};
use super::pressure::{
    DefenderEffective, build_defender_effective, compute_multi_defender_pressure,
};

/// Aggregated percentage outcomes across all Monte Carlo trials for one side.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct SimBucketStats {
    pub rare_pct: f64,
    pub flair_pct: f64,
    pub basic_pct: f64,
    pub special_kick_pct: f64,
    pub hold_up_pct: f64,
    pub pass_escape_pct: f64,
    pub dispossessed_pct: f64,
    pub normal_dribble_pct: f64,
    pub demoted_pct: f64,
    pub rare_demoted_pct: f64,
    pub defender_slip_pct: f64,
    pub defender_dummy_pct: f64,
    pub defender_tackle_pct: f64,
    pub hidden_share_of_rare_pct: f64,
    pub hidden_by_clip: BTreeMap<String, f64>,
    pub flair_rolled_mean: f64,
    pub l707_survival_pct: f64,
    pub l2815_shot_gate_pct: f64,
    pub lob_coeff_avg_pct: f64,
}

/// Tuned-over-vanilla multipliers across key outcome buckets (`None` when vanilla is `0%` and tuned is `> 0%`).
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct SimMultipliers {
    pub rare: Option<f64>,
    pub flair_plus: Option<f64>,
    pub special_kick: Option<f64>,
    pub defender_beaten: Option<f64>,
}

/// Complete output of [`run_simulation`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SimResult {
    pub trials: u32,
    pub elapsed_ms: u64,
    pub star_gate_matched: bool,
    pub hero_mode_applied: bool,
    pub hero_preset: Option<String>,
    pub matched_tier: String,
    pub effective_plan: EffectiveStarPlan,
    pub vanilla_eff_flair: i32,
    pub tuned_eff_flair: i32,
    pub tier_comparison: Vec<TierComparisonRow>,
    pub hero_arena_comparison: HeroArenaComparison,
    pub renorm_paradox_warning: Option<String>,
    pub vanilla: SimBucketStats,
    pub tuned: SimBucketStats,
    pub multipliers: SimMultipliers,
    pub single_duel_divergence_pct: f64,
    /// Divergent trials with a difference at each gate, G1 through G5, including downstream differences.
    #[serde(default)]
    pub gate_diff_counts: [u32; 5],
    /// Divergent trials grouped by their earliest differing gate, G1 through G5.
    #[serde(default)]
    pub first_gate_counts: [u32; 5],
    /// Tuned trials ending on [`DecisionBranch::Rare`], the numerator of `tuned.rare_pct`.
    #[serde(default)]
    pub tuned_rare_count: u32,
    /// Tuned attacker outcomes matching pack:5098.
    #[serde(default)]
    pub tuned_5098_count: u32,
    pub star_gate_effective_delta: bool,
    pub no_op_reason: Option<String>,
    pub scenario_divergence_note: Option<String>,
    pub rva_note_count: usize,
}

/// Input parameters bundled for [`run_simulation`].
pub struct SimRequest<'a> {
    pub profile: &'a SandboxPlayerProfile,
    pub scenario: &'a SandboxScenarioConfig,
    pub tuned_levers: &'a LeverConfig,
    pub tuned_hero: Option<&'a HeroConfig>,
    pub hero_target: &'a SandboxHeroEvalTarget,
    pub patch_cfg: &'a SianimPatchConfig,
    pub is_watched_match: bool,
    pub trials: u32,
    pub lang: Lang,
}

#[derive(Default)]
struct BucketAcc {
    c_rare: u64, c_flair: u64, c_basic: u64, c_spec: u64, c_hold: u64, c_pass: u64, c_disp: u64, c_norm: u64,
    c_demoted: u64, c_skill_att: u64, c_rare_dem: u64, c_rare_att: u64,
    c_slip: u64, c_dummy: u64, c_tackle: u64, c_hidden_rare: u64,
    c_l707: u64, c_l2815: u64, sum_flair: u64, sum_lob: f64,
    hidden_counts: BTreeMap<u32, u64>,
}

impl BucketAcc {
    fn record(&mut self, res: &TrialEvalResult) {
        match res.chosen_branch {
            DecisionBranch::Rare => self.c_rare += 1,
            DecisionBranch::Flair => self.c_flair += 1,
            DecisionBranch::Basic => self.c_basic += 1,
            DecisionBranch::Rabona | DecisionBranch::Overhead | DecisionBranch::Trivela => self.c_spec += 1,
            DecisionBranch::HoldUp => self.c_hold += 1,
            DecisionBranch::PassEscape | DecisionBranch::BackheelEscape => self.c_pass += 1,
            DecisionBranch::Dispossessed => self.c_disp += 1,
            DecisionBranch::EvasiveTurn | DecisionBranch::NormalDribble => self.c_norm += 1,
        }
        if matches!(res.requested_action_id, 4..=6) {
            self.c_skill_att += 1;
            if res.demoted { self.c_demoted += 1; }
            if res.requested_action_id == 6 {
                self.c_rare_att += 1;
                if res.demoted { self.c_rare_dem += 1; }
            }
        }
        if res.any_slip { self.c_slip += 1; }
        if res.any_dummy { self.c_dummy += 1; }
        if res.any_tackle { self.c_tackle += 1; }
        if res.l707_passed { self.c_l707 += 1; }
        if res.l2815_passed { self.c_l2815 += 1; }
        self.sum_flair += res.flair_rolled.max(0) as u64;
        self.sum_lob += res.lob_coeff_pct;
        if res.chosen_branch == DecisionBranch::Rare && res.is_hidden_clip {
            if let Some(cid) = res.matched_clip_id {
                self.c_hidden_rare += 1;
                *self.hidden_counts.entry(cid).or_default() += 1;
            }
        }
    }

    fn merge(&mut self, o: Self) {
        self.c_rare += o.c_rare; self.c_flair += o.c_flair; self.c_basic += o.c_basic;
        self.c_spec += o.c_spec; self.c_hold += o.c_hold; self.c_pass += o.c_pass;
        self.c_disp += o.c_disp; self.c_norm += o.c_norm; self.c_demoted += o.c_demoted;
        self.c_skill_att += o.c_skill_att; self.c_rare_dem += o.c_rare_dem; self.c_rare_att += o.c_rare_att;
        self.c_slip += o.c_slip; self.c_dummy += o.c_dummy; self.c_tackle += o.c_tackle;
        self.c_hidden_rare += o.c_hidden_rare; self.c_l707 += o.c_l707; self.c_l2815 += o.c_l2815;
        self.sum_flair += o.sum_flair; self.sum_lob += o.sum_lob;
        for (k, v) in o.hidden_counts { *self.hidden_counts.entry(k).or_default() += v; }
    }

    fn finalize(self, trials: u32) -> SimBucketStats {
        let tf = f64::from(trials.max(1));
        let pct = |n: u64| round_dec((n as f64 / tf) * 100.0, 2);
        let ratio_pct = |n: u64, d: u64| if d > 0 { round_dec((n as f64 / d as f64) * 100.0, 2) } else { 0.0 };
        let hidden_by_clip = self.hidden_counts.into_iter().map(|(id, c)| {
            let key = hidden_patch_spec(id).map(|sp| format!("#{id} {}", sp.name)).unwrap_or_else(|| format!("#{id}"));
            (key, ratio_pct(c, self.c_rare))
        }).collect();
        SimBucketStats {
            rare_pct: pct(self.c_rare), flair_pct: pct(self.c_flair), basic_pct: pct(self.c_basic),
            special_kick_pct: pct(self.c_spec), hold_up_pct: pct(self.c_hold), pass_escape_pct: pct(self.c_pass),
            dispossessed_pct: pct(self.c_disp), normal_dribble_pct: pct(self.c_norm),
            demoted_pct: ratio_pct(self.c_demoted, self.c_skill_att),
            rare_demoted_pct: ratio_pct(self.c_rare_dem, self.c_rare_att),
            defender_slip_pct: pct(self.c_slip), defender_dummy_pct: pct(self.c_dummy),
            defender_tackle_pct: pct(self.c_tackle),
            hidden_share_of_rare_pct: ratio_pct(self.c_hidden_rare, self.c_rare),
            hidden_by_clip,
            flair_rolled_mean: round_dec(self.sum_flair as f64 / tf, 1),
            l707_survival_pct: pct(self.c_l707), l2815_shot_gate_pct: pct(self.c_l2815),
            lob_coeff_avg_pct: round_dec(self.sum_lob / tf, 1),
        }
    }
}

#[derive(Default)]
struct PairCounts {
    gates: [u32; 5],
    first: [u32; 5],
    rare: u32,
    clip_5098: u32,
}

impl PairCounts {
    fn record(&mut self, tuned: &TrialEvalResult, diffs: [bool; 5]) {
        self.rare += u32::from(tuned.chosen_branch == DecisionBranch::Rare);
        self.clip_5098 += u32::from(tuned.matched_clip_id == Some(5098));
        if let Some(gate) = first_gate(&diffs) {
            self.first[usize::from(gate - 1)] += 1;
            for (count, diff) in self.gates.iter_mut().zip(diffs) {
                *count += u32::from(diff);
            }
        }
    }

    fn merge(&mut self, other: Self) {
        self.rare += other.rare;
        self.clip_5098 += other.clip_5098;
        for i in 0..5 {
            self.gates[i] += other.gates[i];
            self.first[i] += other.first[i];
        }
    }
}

pub(crate) fn skipped_kick(res: &TrialEvalResult) -> bool {
    res.telemetry.pre_disp_action_id == 1
        && res.telemetry.attempted_skill
        && res.telemetry.matched_clip_id.is_none()
}

pub(crate) fn resolve_defender_clips(
    pools: &ChoreographyPools,
    envs: (&TrialEnv<'_>, &TrialEnv<'_>),
    results: (&mut TrialEvalResult, &mut TrialEvalResult),
    seed: u32,
    tid: u32,
    streams: (Pcg32, Pcg32),
    scan_action1: bool,
    allow_5253: bool,
) {
    for (env, res) in [(envs.0, &mut *results.0), (envs.1, &mut *results.1)] {
        if !scan_action1 && skipped_kick(res) {
            let (mut rng, mut query) = streams;
            *res = evaluate_trial_with_kick1(env, &mut rng, &mut query, tid, true);
        }
    }
    let sync_telemetry = results.0.chosen_branch != DecisionBranch::Dispossessed
        && results.1.chosen_branch != DecisionBranch::Dispossessed;
    for (env, res, allow_5253) in [(envs.0, results.0, false), (envs.1, results.1, allow_5253)] {
        let (_, _, mut visual) = paired_seed_rngs(seed);
        let gender = env.player.gender;
        if res.chosen_clip_key.is_empty() || has_offstage_action1_clip(pools, res) {
            let picked = pools.pick_attacker_clip(res.chosen_branch, res.dispossessing_foul, gender, &mut visual);
            if !res.chosen_clip_key.is_empty() {
                apply_attacker_clip(res, picked, sync_telemetry);
            }
        }
        for (outcome, plan) in res.defender_outcomes.iter_mut().zip(&env.pod_layout.def_plans) {
            (outcome.clip_key, _) = pools.pick_defender_clip(
                outcome.outcome, outcome.foul_kind, gender, plan.spd, allow_5253, &mut visual,
            );
        }
    }
}

pub(super) fn evaluate_fast_pair(
    pools: Option<&ChoreographyPools>,
    envs: (&TrialEnv<'_>, &TrialEnv<'_>),
    seed: u32,
    tid: u32,
    streams: (Pcg32, Pcg32),
    scan_action1: bool,
    allow_5253: bool,
    attrs_diff: bool,
) -> (TrialEvalResult, TrialEvalResult, [bool; 5]) {
    let (mut rv, mut qv) = streams;
    let (mut rt, mut qt) = streams;
    let mut van = evaluate_trial_with_kick1(envs.0, &mut rv, &mut qv, tid, scan_action1);
    let mut tun = evaluate_trial_with_kick1(envs.1, &mut rt, &mut qt, tid, scan_action1);
    let same_gender = envs.0.player.gender == envs.1.player.gender;
    let mut div = is_eval_pair_divergent_for_genders(&van, &tun, same_gender);
    let same_branch = van.chosen_branch == tun.chosen_branch;
    let (skip_v, skip_t) = (skipped_kick(&van), skipped_kick(&tun));
    let asymmetric_skip = !scan_action1 && skip_v != skip_t;
    let both_skipped_bounds = !scan_action1
        && same_gender
        && skip_v
        && skip_t
        && super::motion_matcher::action1_propagated_mins(envs.0.action_sets, van.requested_action_id)
            != super::motion_matcher::action1_propagated_mins(envs.1.action_sets, tun.requested_action_id);
    let downstream_match = div && same_gender && asymmetric_skip && van.demoted == tun.demoted;
    let shifted_visual_rng = div && same_gender && same_branch
        && (asymmetric_skip || van.chosen_clip_key.is_empty() != tun.chosen_clip_key.is_empty());
    if let Some(p) = pools
        && ((scan_action1 && (has_offstage_action1_clip(p, &van) || has_offstage_action1_clip(p, &tun)))
            || (allow_5253 && tun.had_tackle_lunge && (!div || same_branch))
            || downstream_match || shifted_visual_rng || both_skipped_bounds)
    {
        resolve_defender_clips(p, envs, (&mut van, &mut tun), seed, tid, streams, scan_action1, allow_5253);
        div = is_eval_pair_divergent_for_genders(&van, &tun, same_gender);
        van.telemetry.defender_outcomes = std::mem::take(&mut van.defender_outcomes);
        tun.telemetry.defender_outcomes = std::mem::take(&mut tun.defender_outcomes);
    } else if pools.is_none() && same_gender && (asymmetric_skip || both_skipped_bounds) {
        if skip_v {
            let (mut rv2, mut qv2) = streams;
            van = evaluate_trial_with_kick1(envs.0, &mut rv2, &mut qv2, tid, true);
        }
        if skip_t {
            let (mut rt2, mut qt2) = streams;
            tun = evaluate_trial_with_kick1(envs.1, &mut rt2, &mut qt2, tid, true);
        }
        div = is_eval_pair_divergent_for_genders(&van, &tun, same_gender);
    }
    let diffs = if div {
        gate_differences(attrs_diff, same_gender, &van.telemetry, &tun.telemetry)
    } else {
        [false; 5]
    };
    (van, tun, diffs)
}

/// Runs `rayon`-parallel paired Monte Carlo trials (`default 10,000`) plus 4-tier and Hero Arena tables.
pub fn run_simulation(bank: &MotionMatcherBank, req: &SimRequest<'_>) -> SimResult {
    run_simulation_with_pools(bank, None, req)
}

/// Runs paired Monte Carlo simulation including `#5253` defender-lunge split detection when `pools` is provided.
pub fn run_simulation_with_pools(
    bank: &MotionMatcherBank,
    pools: Option<&ChoreographyPools>,
    req: &SimRequest<'_>,
) -> SimResult {
    run_simulation_paired(bank, pools, req, None)
}

/// Runs paired Monte Carlo simulation supporting an independent Tuned player profile (Dual-Player PK).
pub fn run_simulation_paired(
    bank: &MotionMatcherBank,
    pools: Option<&ChoreographyPools>,
    req: &SimRequest<'_>,
    tuned_profile_override: Option<&SandboxPlayerProfile>,
) -> SimResult {
    let t0 = Instant::now();
    let trials = req.trials.clamp(200, 200_000);
    let van_levers = LeverConfig::from_preset(BuiltinPreset::VanillaOff);
    let no_hero = SandboxHeroEvalTarget::default();
    let tuned_profile = tuned_profile_override.unwrap_or(req.profile);

    let van_p = resolve_player_state(&PlayerEvalInput { profile: req.profile, levers: &van_levers, hero: None, hero_target: &no_hero, is_watched_match: req.is_watched_match });
    let tun_p = resolve_player_state(&PlayerEvalInput { profile: tuned_profile, levers: req.tuned_levers, hero: req.tuned_hero, hero_target: req.hero_target, is_watched_match: req.is_watched_match });
    let defenders: Vec<DefenderEffective> = req.scenario.defenders.iter().map(build_defender_effective).collect();
    let pressure = compute_multi_defender_pressure(&req.scenario.defenders, req.scenario.exit_angle_deg, req.scenario.danger_zone);
    let pod_layout = compute_pod_layout(req.scenario.approach_sec, req.scenario.carry_speed, req.scenario.mode == ScenarioMode::OverheadShot, &defenders);

    let van_sets = bank.vanilla_sets();
    let tun_sets = bank.build_tuned_sets(req.patch_cfg);
    let scan_action1 = req.patch_cfg.is_hidden_enabled(4716)
        && req.patch_cfg.pass_skill_target == PassSkillTarget::Kick;
    let allow_5253 = req.patch_cfg.is_hidden_enabled(5253);
    let env_v = TrialEnv { player: &van_p, scenario: req.scenario, defenders: &defenders, pressure: &pressure, pod_layout: &pod_layout, action_sets: van_sets, female_scale: bank.female_scale(), detailed: false, lang: req.lang };
    let env_t = TrialEnv { player: &tun_p, scenario: req.scenario, defenders: &defenders, pressure: &pressure, pod_layout: &pod_layout, action_sets: &tun_sets, female_scale: bank.female_scale(), detailed: false, lang: req.lang };

    let attrs_diff = attrs_differ(&van_p, &tun_p);
    let empty = || (BucketAcc::default(), BucketAcc::default(), PairCounts::default());
    let (acc_v, acc_t, counts) = (0..trials).into_par_iter()
        .fold(empty, |mut st, t| {
            let (van, tun, diffs) = evaluate_fast_pair(
                pools, (&env_v, &env_t), t, t, trial_rngs(t), scan_action1, allow_5253, attrs_diff,
            );
            st.0.record(&van);
            st.1.record(&tun);
            st.2.record(&tun, diffs);
            st
        })
        .reduce(empty, |mut a, b| {
            a.0.merge(b.0); a.1.merge(b.1); a.2.merge(b.2); a
        });

    let vanilla = acc_v.finalize(trials);
    let tuned = acc_t.finalize(trials);
    let div_cnt: u32 = counts.first.iter().sum();
    let div_pct = round_dec((f64::from(div_cnt) / f64::from(trials)) * 100.0, 2);
    let multipliers = SimMultipliers {
        rare: ratio_mult(vanilla.rare_pct, tuned.rare_pct),
        flair_plus: ratio_mult(vanilla.rare_pct + vanilla.flair_pct, tuned.rare_pct + tuned.flair_pct),
        special_kick: ratio_mult(vanilla.special_kick_pct, tuned.special_kick_pct),
        defender_beaten: ratio_mult(vanilla.defender_slip_pct + vanilla.defender_dummy_pct, tuned.defender_slip_pct + tuned.defender_dummy_pct),
    };

    let sh = SharedSimEnv {
        profile: tuned_profile, scenario: req.scenario, tuned_levers: req.tuned_levers,
        tuned_hero: req.tuned_hero, hero_target: req.hero_target, is_watched_match: req.is_watched_match,
        defenders: &defenders, pressure: &pressure, pod_layout: &pod_layout,
        van_sets, tun_sets: &tun_sets, female_scale: bank.female_scale(), lang: req.lang,
    };
    let tier_comparison = run_tier_ladder(&sh, trials);
    let hero_arena_comparison = run_hero_arena(&sh, trials);
    let renorm_paradox_warning = detect_renorm_paradox(req.patch_cfg).map(|w| w.message(req.lang));
    let hero_mode = req.tuned_hero.map(|h| h.mode).unwrap_or(HeroMode::Off);

    SimResult {
        trials, elapsed_ms: t0.elapsed().as_millis() as u64,
        star_gate_matched: tun_p.star_gate_applied, hero_mode_applied: tun_p.hero_mode_applied,
        hero_preset: tun_p.hero_preset.map(|k| k.as_str().into()),
        matched_tier: tun_p.matched_tier_tag().into(), effective_plan: tun_p.effective_plan,
        vanilla_eff_flair: van_p.eff_flair, tuned_eff_flair: tun_p.eff_flair,
        tier_comparison, hero_arena_comparison, renorm_paradox_warning, vanilla, tuned, multipliers,
        single_duel_divergence_pct: div_pct, star_gate_effective_delta: tun_p.star_gate_effective_delta,
        gate_diff_counts: counts.gates, first_gate_counts: counts.first,
        tuned_rare_count: counts.rare, tuned_5098_count: counts.clip_5098,
        no_op_reason: tun_p.no_op_reason.map(|r| r.describe(req.lang)),
        scenario_divergence_note: build_scenario_note(&van_p, &tun_p, hero_mode, div_pct, req.patch_cfg.has_any_changes(), req.lang),
        rva_note_count: RVA_REFERENCE_NOTES.len(),
    }
}
