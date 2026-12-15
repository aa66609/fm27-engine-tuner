//! Real-PCG32 Divergent-Seed Scanner, Quality Scorer, and 10-Seed Divergent Reel Generator.

use std::collections::{BTreeMap, BTreeSet};

use fm27_tuner_core::hero_mode::HeroConfig;
use fm27_tuner_core::{BuiltinPreset, Lang, LeverConfig};
use serde::{Deserialize, Serialize};

use crate::patch::{PassSkillTarget, SianimPatchConfig};

pub use super::choreography::is_pod_pair_divergent;

use super::choreography::{
    ChoreographyPools, DuelMode, DuelPayload, PayloadMeta, PodBuildInput, PodLayout, PodVariant,
    assemble_duel_payload_with_genders, build_pod_choreography_with_sync, compute_pod_layout,
};
use super::clip_hunt::{ClipHunt, ClipHuntTarget};
use super::duel::{
    DecisionBranch, TrialEnv, TrialEvalResult, build_divergence_gate_chain,
    evaluate_trial_with_kick1, is_eval_pair_divergent_for_genders, paired_seed_rngs,
};
use super::motion_matcher::{ActionSet, MotionMatcherBank};
use super::pcg32::{Pcg32, pick_lang};
use super::player_eval::{
    PlayerEvalInput, ResolvedPlayerState, SandboxHeroEvalTarget, SandboxPlayerProfile,
    resolve_player_state,
};
use super::presets::{SandboxScenarioConfig, ScenarioMode};
use super::pressure::{
    DefenderEffective, MultiDefenderPressure, build_defender_effective,
    compute_multi_defender_pressure,
};

/// Input parameters bundled for single-duel, divergent-seed, and reel generation.
pub struct DuelRequest<'a> {
    pub profile: &'a SandboxPlayerProfile,
    pub scenario: &'a SandboxScenarioConfig,
    pub tuned_levers: &'a LeverConfig,
    pub tuned_hero: Option<&'a HeroConfig>,
    pub hero_target: &'a SandboxHeroEvalTarget,
    pub patch_cfg: &'a SianimPatchConfig,
    pub is_watched_match: bool,
    pub lang: Lang,
}

impl DuelRequest<'_> {
    pub(super) fn clip_hunt_target<'a>(
        &'a self, tuned_profile: Option<&'a SandboxPlayerProfile>, side: PodVariant, clip_id: u32,
    ) -> ClipHuntTarget<'a> {
        let profile = match side {
            PodVariant::Vanilla => self.profile,
            PodVariant::Tuned => tuned_profile.unwrap_or(self.profile),
        };
        ClipHuntTarget { scenario: self.scenario, patch_cfg: self.patch_cfg, profile, side, clip_id }
    }
}

/// Collection of sequential divergent (or random) duels with deduplicated clip keys.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DivergentReelPayload {
    pub count: usize,
    pub duels: Vec<DuelPayload>,
    pub clip_keys_needed: Vec<String>,
}

struct PreparedDuel<'a> {
    bank: &'a MotionMatcherBank,
    pools: &'a ChoreographyPools,
    req: &'a DuelRequest<'a>,
    tuned_profile: &'a SandboxPlayerProfile,
    van_p: ResolvedPlayerState,
    tun_p: ResolvedPlayerState,
    defenders: Vec<DefenderEffective>,
    pressure: MultiDefenderPressure,
    pod_layout: PodLayout,
    tun_sets: BTreeMap<u32, ActionSet>,
    allow_hidden_5253: bool,
    scan_action1: bool,
}

fn prepare_duel<'a>(
    bank: &'a MotionMatcherBank,
    pools: &'a ChoreographyPools,
    req: &'a DuelRequest<'a>,
    tuned_profile_override: Option<&'a SandboxPlayerProfile>,
) -> PreparedDuel<'a> {
    let tuned_profile = tuned_profile_override.unwrap_or(req.profile);
    let van_levers = LeverConfig::from_preset(BuiltinPreset::VanillaOff);
    let no_hero = SandboxHeroEvalTarget::default();
    let van_p = resolve_player_state(&PlayerEvalInput {
        profile: req.profile, levers: &van_levers, hero: None, hero_target: &no_hero, is_watched_match: req.is_watched_match,
    });
    let tun_p = resolve_player_state(&PlayerEvalInput {
        profile: tuned_profile, levers: req.tuned_levers, hero: req.tuned_hero,
        hero_target: req.hero_target, is_watched_match: req.is_watched_match,
    });
    let defenders: Vec<DefenderEffective> = req.scenario.defenders.iter().map(build_defender_effective).collect();
    let pressure = compute_multi_defender_pressure(&req.scenario.defenders, req.scenario.exit_angle_deg, req.scenario.danger_zone);
    let pod_layout = compute_pod_layout(
        req.scenario.approach_sec, req.scenario.carry_speed, req.scenario.mode == ScenarioMode::OverheadShot, &defenders,
    );
    let tun_sets = bank.build_tuned_sets(req.patch_cfg);
    let allow_hidden_5253 = req.patch_cfg.is_hidden_enabled(5253);
    let scan_action1 = req.patch_cfg.is_hidden_enabled(4716)
        && req.patch_cfg.pass_skill_target == PassSkillTarget::Kick;
    PreparedDuel {
        bank, pools, req, tuned_profile, van_p, tun_p, defenders, pressure, pod_layout, tun_sets,
        allow_hidden_5253, scan_action1,
    }
}

fn eval_pair_on_seed(prep: &PreparedDuel<'_>, seed: u32, detailed: bool) -> (TrialEvalResult, TrialEvalResult) {
    let (rng, query, _) = paired_seed_rngs(seed);
    eval_pair(prep, seed % 100_000, detailed, (rng, query))
}

fn eval_pair(
    prep: &PreparedDuel<'_>, tid: u32, detailed: bool, streams: (Pcg32, Pcg32),
) -> (TrialEvalResult, TrialEvalResult) {
    let (mut rv, mut qv) = streams;
    let (mut rt, mut qt) = streams;
    let env_v = TrialEnv {
        player: &prep.van_p, scenario: prep.req.scenario, defenders: &prep.defenders, pressure: &prep.pressure,
        pod_layout: &prep.pod_layout, action_sets: prep.bank.vanilla_sets(),
        female_scale: prep.bank.female_scale(), detailed, lang: prep.req.lang,
    };
    let env_t = TrialEnv {
        player: &prep.tun_p, scenario: prep.req.scenario, defenders: &prep.defenders, pressure: &prep.pressure,
        pod_layout: &prep.pod_layout, action_sets: &prep.tun_sets,
        female_scale: prep.bank.female_scale(), detailed, lang: prep.req.lang,
    };
    (
        evaluate_trial_with_kick1(&env_v, &mut rv, &mut qv, tid, prep.scan_action1),
        evaluate_trial_with_kick1(&env_t, &mut rt, &mut qt, tid, prep.scan_action1),
    )
}

fn decorate_summary(base: &str, divergent: bool, mode: DuelMode, scanned: u32, seed: u32, lang: Lang) -> String {
    if !divergent {
        if mode == DuelMode::Divergent && scanned >= 512 {
            return pick_lang(
                lang,
                "512 次真實 PCG32 抽樣雙側完全一致（此球員與情境未觸發調參差異）",
                "512 次真实 PCG32 抽样双侧完全一致（此球员与场景未触发调参差异）",
                "All 512 real PCG32 trials matched identically (no divergence triggered for this setup).",
                "512회 실제 PCG32 표본에서 양측이 완전히 일치했습니다(분기 미발생).",
                "512回の実PCG32試行で両側が完全一致しました（分岐なし）。",
            )
            .to_string();
        }
        return format!("#{seed} · {base}");
    }
    match mode {
        DuelMode::Divergent => match lang {
            Lang::ZhTw => format!("真實 PCG32 第 {scanned} 抽命中分歧：{base}"),
            Lang::ZhCn => format!("真实 PCG32 第 {scanned} 抽命中分歧：{base}"),
            Lang::En => format!("Real PCG32 trial #{scanned} diverged: {base}"),
            Lang::Ko => format!("실제 PCG32 {scanned}회차 분기 포착: {base}"),
            Lang::Ja => format!("実PCG32 {scanned}回目で分岐検出: {base}"),
        },
        DuelMode::Random => format!("#{seed} · {base}"),
    }
}

/// Refreshes `duel.divergence_summary` after updating chunked `scanned_trials`.
pub fn decorate_duel_summary(duel: &mut DuelPayload, lang: Lang) {
    duel.divergence_summary = decorate_summary(
        &duel.gate_chain.summary, duel.divergent, duel.mode, duel.scanned_trials, duel.seed, lang,
    );
}

fn build_duel_for_seed(prep: &PreparedDuel<'_>, seed: u32, mode: DuelMode, scanned_trials: u32) -> DuelPayload {
    build_duel_from_pair(prep, seed, mode, scanned_trials, eval_pair_on_seed(prep, seed, true))
}

fn build_duel_from_pair(
    prep: &PreparedDuel<'_>, seed: u32, mode: DuelMode, scanned_trials: u32,
    (mut van_res, mut tun_res): (TrialEvalResult, TrialEvalResult),
) -> DuelPayload {
    let (_, _, mut vr_v) = paired_seed_rngs(seed);
    let (_, _, mut vr_t) = paired_seed_rngs(seed);

    let sync_telemetry = van_res.chosen_branch != DecisionBranch::Dispossessed
        && tun_res.chosen_branch != DecisionBranch::Dispossessed;
    let van_pod = build_pod_choreography_with_sync(
        prep.pools,
        &PodBuildInput {
            variant: PodVariant::Vanilla, seed, profile: prep.req.profile, scenario: prep.req.scenario,
            player_state: &prep.van_p, defenders: &prep.defenders, pressure: &prep.pressure,
            pod_layout: &prep.pod_layout, allow_hidden_5253: false, lang: prep.req.lang,
        },
        &mut van_res,
        &mut vr_v,
        sync_telemetry,
    );
    let tun_pod = build_pod_choreography_with_sync(
        prep.pools,
        &PodBuildInput {
            variant: PodVariant::Tuned, seed, profile: prep.tuned_profile, scenario: prep.req.scenario,
            player_state: &prep.tun_p, defenders: &prep.defenders, pressure: &prep.pressure,
            pod_layout: &prep.pod_layout, allow_hidden_5253: prep.allow_hidden_5253, lang: prep.req.lang,
        },
        &mut tun_res,
        &mut vr_t,
        sync_telemetry,
    );

    let gate_chain = build_divergence_gate_chain(
        &prep.van_p, &prep.tun_p, &van_pod.telemetry, &tun_pod.telemetry, prep.req.lang,
    );
    let mut payload = assemble_duel_payload_with_genders(
        prep.pools,
        van_pod,
        tun_pod,
        gate_chain,
        &PayloadMeta {
            scenario: prep.req.scenario, gender: prep.van_p.gender, seed, mode, scanned_trials, lang: prep.req.lang,
        },
        prep.tun_p.gender,
    );
    payload.divergence_summary = decorate_summary(
        &payload.gate_chain.summary, payload.divergent, mode, scanned_trials, seed, prep.req.lang,
    );
    payload
}

/// Scores visual divergence clarity of a genuine paired PCG32 roll (exact JS parity).
pub fn score_divergence_quality(van: &TrialEvalResult, tun: &TrialEvalResult) -> i32 {
    let mut score = 1i32;
    let vr = van.chosen_branch.visual_rank();
    let tr = tun.chosen_branch.visual_rank();
    if tun.is_hidden_clip && !van.is_hidden_clip { score += 12; }
    if tr > vr { score += 4 + (tr - vr); }
    if van.chosen_branch == DecisionBranch::Dispossessed && tun.chosen_branch != DecisionBranch::Dispossessed { score += 6; }
    if tun.chosen_branch == DecisionBranch::Dispossessed && van.chosen_branch != DecisionBranch::Dispossessed { score -= 8; }
    if van.demoted && !tun.demoted { score += 5; }
    if (tun.any_slip || tun.any_dummy) && !(van.any_slip || van.any_dummy) { score += 5; }
    if tun.chosen_branch != van.chosen_branch { score += 3; }
    score
}

/// Generates one synchronized `(Vanilla, Tuned)` duel choreography on an exact PCG32 `seed`.
pub fn generate_duel_choreography(
    bank: &MotionMatcherBank,
    pools: &ChoreographyPools,
    req: &DuelRequest<'_>,
    seed: u32,
    mode: DuelMode,
    scanned_trials: u32,
) -> DuelPayload {
    generate_duel_choreography_paired(bank, pools, req, None, seed, mode, scanned_trials)
}

/// Generates one synchronized `(Vanilla, Tuned)` duel supporting an independent Tuned player profile.
pub fn generate_duel_choreography_paired(
    bank: &MotionMatcherBank,
    pools: &ChoreographyPools,
    req: &DuelRequest<'_>,
    tuned_profile: Option<&SandboxPlayerProfile>,
    seed: u32,
    mode: DuelMode,
    scanned_trials: u32,
) -> DuelPayload {
    let prep = prepare_duel(bank, pools, req, tuned_profile);
    build_duel_for_seed(&prep, seed, mode, scanned_trials.max(1))
}

/// Scans sequential real PCG32 seeds (`base_seed + k`, up to `max_trials` in `1..=1024`)
/// with a 36-trial lookahead window for the clearest genuine `(Vanilla, Tuned)` divergence.
pub fn find_divergent_duel(
    bank: &MotionMatcherBank,
    pools: &ChoreographyPools,
    req: &DuelRequest<'_>,
    base_seed: u32,
    max_trials: u32,
) -> DuelPayload {
    find_divergent_duel_paired(bank, pools, req, None, base_seed, max_trials)
}

/// Scans sequential PCG32 seeds supporting an independent Tuned player profile (Dual-Player PK).
pub fn find_divergent_duel_paired(
    bank: &MotionMatcherBank,
    pools: &ChoreographyPools,
    req: &DuelRequest<'_>,
    tuned_profile: Option<&SandboxPlayerProfile>,
    base_seed: u32,
    max_trials: u32,
) -> DuelPayload {
    let prep = prepare_duel(bank, pools, req, tuned_profile);
    find_divergent_with_prep(&prep, base_seed, max_trials)
}

pub(super) fn find_duel_for_clip_paired(
    bank: &MotionMatcherBank,
    pools: &ChoreographyPools,
    req: &DuelRequest<'_>,
    tuned_profile: Option<&SandboxPlayerProfile>,
    base_seed: u32,
    target_side: PodVariant,
    target_clip_id: u32,
    max_trials: u32,
) -> (DuelPayload, bool) {
    let mut prep = prepare_duel(bank, pools, req, tuned_profile);
    let target = req.clip_hunt_target(tuned_profile, target_side, target_clip_id);
    let hunt = ClipHunt::resolve(bank, pools, target, Some(&prep.tun_sets));
    let usual_scan = prep.scan_action1;
    prep.scan_action1 |= matches!(hunt, ClipHunt::Matcher { kick: true });
    let key = format!("pack:{target_clip_id}");
    let mut fallback_exact = None;
    let limit = if hunt.is_eligible() { max_trials.min(4096) } else { 0 };
    let mut stop_at = limit;
    for k in 0..limit {
        if k >= stop_at { break; }
        let seed = base_seed.wrapping_add(k);
        if let ClipHunt::Special(branch, gender) = hunt {
            let (_, _, mut vr) = paired_seed_rngs(seed);
            if pools.pick_attacker_clip(branch, None, gender, &mut vr).id != target_clip_id { continue; }
        }
        let (van, tun) = eval_pair_on_seed(&prep, seed, false);
        let target = match target_side {
            PodVariant::Vanilla => &van,
            PodVariant::Tuned => &tun,
        };
        if !hunt.is_candidate(target, target_clip_id) { continue; }
        let duel = build_duel_for_seed(&prep, seed, DuelMode::Divergent, k + 1);
        let pod = match target_side {
            PodVariant::Vanilla => &duel.vanilla,
            PodVariant::Tuned => &duel.tuned,
        };
        if !hunt.is_visible(pod, target_clip_id, &key) { continue; }
        if duel.divergent { return (duel, true); }
        if fallback_exact.is_none() {
            fallback_exact = Some(duel);
            stop_at = k + 1 + 128;
        }
    }
    if let Some(duel) = fallback_exact { return (duel, true); }
    prep.scan_action1 = usual_scan;
    (find_divergent_with_prep(&prep, base_seed, 512), false)
}

fn find_divergent_with_prep(prep: &PreparedDuel<'_>, base_seed: u32, max_trials: u32) -> DuelPayload {
    let limit = max_trials.clamp(1, 1024);
    let mut best: Option<(u32, u32, i32)> = None;
    let same_gender = prep.van_p.gender == prep.tun_p.gender;
    let mut stop_at = limit;
    let mut k = 0u32;

    while k < stop_at {
        let cand_seed = base_seed.wrapping_add(k);
        let (van_res, tun_res) = eval_pair_on_seed(prep, cand_seed, false);
        let mut is_div = is_eval_pair_divergent_for_genders(&van_res, &tun_res, same_gender);
        let both_skipped_bounds = !is_div
            && !prep.scan_action1
            && same_gender
            && super::monte_carlo::skipped_kick(&van_res)
            && super::monte_carlo::skipped_kick(&tun_res)
            && super::motion_matcher::action1_propagated_mins(prep.bank.vanilla_sets(), van_res.requested_action_id)
                != super::motion_matcher::action1_propagated_mins(&prep.tun_sets, tun_res.requested_action_id);
        if (!is_div && prep.allow_hidden_5253 && tun_res.had_tackle_lunge)
            || both_skipped_bounds
            || ((is_div || van_res.chosen_contact_frame != tun_res.chosen_contact_frame)
                && van_res.final_action_id == 1
                && tun_res.final_action_id == 1
                && !van_res.is_hidden_clip
                && !tun_res.is_hidden_clip
                && van_res.chosen_branch == tun_res.chosen_branch
                && van_res.demoted == tun_res.demoted)
        {
            is_div = build_duel_for_seed(prep, cand_seed, DuelMode::Divergent, k + 1).divergent;
        }
        if is_div {
            let score = score_divergence_quality(&van_res, &tun_res);
            match best {
                None => {
                    best = Some((cand_seed, k + 1, score));
                    if score >= 10 { break; }
                    stop_at = limit.min(k + 36);
                }
                Some((_, _, best_score)) if score > best_score => {
                    best = Some((cand_seed, k + 1, score));
                    if score >= 12 { break; }
                }
                _ => {}
            }
        }
        k += 1;
    }

    if let Some((seed, scanned, _)) = best {
        let duel = build_duel_for_seed(prep, seed, DuelMode::Divergent, scanned);
        if duel.divergent { return duel; }
    }
    let first_duel = build_duel_for_seed(prep, base_seed, DuelMode::Divergent, 1);
    if first_duel.divergent {
        return first_duel;
    }
    build_duel_for_seed(prep, base_seed, DuelMode::Divergent, limit)
}

/// Generates a reel of `count` (`1..=20`, default `10`) paired duels with stride `+10_007`.
pub fn generate_divergent_reel(
    bank: &MotionMatcherBank,
    pools: &ChoreographyPools,
    req: &DuelRequest<'_>,
    base_seed: u32,
    count: usize,
    mode: DuelMode,
) -> DivergentReelPayload {
    generate_divergent_reel_paired(bank, pools, req, None, base_seed, count, mode)
}

/// Generates a multi-seed duel reel supporting an independent Tuned player profile (Dual-Player PK).
pub fn generate_divergent_reel_paired(
    bank: &MotionMatcherBank,
    pools: &ChoreographyPools,
    req: &DuelRequest<'_>,
    tuned_profile: Option<&SandboxPlayerProfile>,
    base_seed: u32,
    count: usize,
    mode: DuelMode,
) -> DivergentReelPayload {
    let n = count.clamp(1, 20);
    let prep = prepare_duel(bank, pools, req, tuned_profile);
    let mut duels = Vec::with_capacity(n);
    let mut union_keys = BTreeSet::new();
    let mut cursor = base_seed;

    for i in 0..n {
        let duel = if mode == DuelMode::Divergent {
            let d = find_divergent_with_prep(&prep, cursor, 512);
            cursor = d.seed.wrapping_add(10_007);
            d
        } else {
            let duel_seed = base_seed.wrapping_add((i as u32).wrapping_mul(10_007));
            build_duel_for_seed(&prep, duel_seed, mode, 1)
        };
        for k in &duel.clip_keys_needed { union_keys.insert(k.clone()); }
        duels.push(duel);
    }

    DivergentReelPayload { count: duels.len(), duels, clip_keys_needed: union_keys.into_iter().collect() }
}

#[cfg(test)]
pub(super) fn stage_divergence_pct_for_trials(
    engine: &super::SandboxEngine, req: &DuelRequest<'_>, tuned: &SandboxPlayerProfile, trials: u32,
) -> f64 {
    use rayon::prelude::*;
    let prep = prepare_duel(engine.bank(), engine.pools(), req, Some(tuned));
    let count = (0..trials).into_par_iter().filter(|&t| {
        let streams = super::monte_carlo_tables::trial_rngs(t);
        let pair = eval_pair(&prep, t, true, streams);
        build_duel_from_pair(&prep, t, DuelMode::Random, 1, pair).divergent
    }).count();
    super::pcg32::round_dec(count as f64 / f64::from(trials) * 100.0, 2)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sim::monte_carlo_tables::trial_rngs;
    use crate::sim::{GateStatus, SandboxEngine, SimRequest, player_preset_by_id, scenario_preset_by_id};
    use fm27_tuner_core::hero_mode::HeroMode;

    #[test]
    fn monte_carlo_counts_match_detailed_stage_gates_and_hidden_outcomes() {
        let syn = SandboxEngine::new_synthetic();
        check_stage_counts(&syn, "1v2_front_rear");
        check_stage_counts(&syn, "1v1_wing_cut");
        if let Some(dir) = std::env::var_os("FM27_SIANIM_DIR") {
            let cat = crate::sianim::AnimCatalog::load_from_sianim_dir(std::path::Path::new(&dir));
            let live = SandboxEngine::from_catalog(Some(&cat));
            check_stage_counts(&live, "1v2_front_rear");
            check_stage_counts(&live, "1v1_wing_cut");
            check_avg_balanced_one_side_dispossessed_parity(&live);
        }
    }

    fn check_avg_balanced_one_side_dispossessed_parity(eng: &SandboxEngine) {
        let avg = player_preset_by_id("avg", Lang::En).profile;
        let bal = LeverConfig::from_preset(BuiltinPreset::Balanced);
        let target = SandboxHeroEvalTarget::default();
        let patch = SianimPatchConfig::default();

        // 1v1_wing_cut seed 249: both sides demote to offstage Action 1 with identical matcher clip,
        // only Tuned is dispossessed -> Gate 4 must stay Match (not false Downstream).
        let wing = scenario_preset_by_id("1v1_wing_cut", Lang::En).scenario;
        let d249 = eng.generate_duel(&DuelRequest {
            profile: &avg, scenario: &wing, tuned_levers: &bal, tuned_hero: None,
            hero_target: &target, patch_cfg: &patch, is_watched_match: true, lang: Lang::En,
        }, 249);
        assert_eq!(d249.gate_chain.gates[3].status, GateStatus::Match, "seed=249 G4 must stay Match");

        // 1v2_front_rear 10,000 trials: MC gate_diff_counts[3] must match detailed Stage exactly.
        let fr = scenario_preset_by_id("1v2_front_rear", Lang::En).scenario;
        let req = DuelRequest {
            profile: &avg, scenario: &fr, tuned_levers: &bal, tuned_hero: None,
            hero_target: &target, patch_cfg: &patch, is_watched_match: true, lang: Lang::En,
        };
        let prep = prepare_duel(eng.bank(), eng.pools(), &req, None);
        let sim = eng.run_simulation(&SimRequest {
            profile: &avg, scenario: &fr, tuned_levers: &bal, tuned_hero: None,
            hero_target: &target, patch_cfg: &patch, is_watched_match: true, trials: 10_000, lang: Lang::En,
        });
        let (mut gates, mut first) = ([0; 5], [0; 5]);
        for t in 0..sim.trials {
            let pair = eval_pair(&prep, t, true, trial_rngs(t));
            let duel = build_duel_from_pair(&prep, t, DuelMode::Random, 1, pair);
            for (i, gate) in duel.gate_chain.gates.iter().enumerate() {
                gates[i] += u32::from(gate.status != GateStatus::Match);
                first[i] += u32::from(gate.status == GateStatus::FirstDivergence);
            }
        }
        assert_eq!(sim.first_gate_counts, first);
        assert_eq!(sim.gate_diff_counts, gates);
    }

    fn check_stage_counts(eng: &SandboxEngine, scenario_id: &str) {
        let hero = HeroConfig { mode: HeroMode::On, ..Default::default() };
        let target = SandboxHeroEvalTarget { apply_to_sandbox_player: true, ..Default::default() };
        let mut patch = SianimPatchConfig::default();
        patch.enabled_hidden_ids.extend([5098, 5253]);
        let req = DuelRequest {
            profile: &player_preset_by_id("avg", Lang::En).profile,
            scenario: &scenario_preset_by_id(scenario_id, Lang::En).scenario,
            tuned_levers: &LeverConfig::from_preset(BuiltinPreset::Balanced), tuned_hero: Some(&hero),
            hero_target: &target, patch_cfg: &patch, is_watched_match: true, lang: Lang::En,
        };
        let tuned = player_preset_by_id("superstar", Lang::En).profile;
        let prep = prepare_duel(eng.bank(), eng.pools(), &req, Some(&tuned));
        let sim = eng.run_simulation_paired(&SimRequest {
            profile: req.profile, scenario: req.scenario, tuned_levers: req.tuned_levers,
            tuned_hero: req.tuned_hero, hero_target: &target, patch_cfg: &patch,
            is_watched_match: true, trials: 10_000, lang: Lang::En,
        }, Some(&tuned));
        let (mut gates, mut first) = ([0; 5], [0; 5]);
        let (mut rare, mut clip) = (0, 0);
        for t in 0..sim.trials {
            let pair = eval_pair(&prep, t, true, trial_rngs(t));
            let duel = build_duel_from_pair(&prep, t, DuelMode::Random, 1, pair);
            let trace = duel.tuned.trace;
            rare += u32::from(trace.chosen_branch == DecisionBranch::Rare);
            clip += u32::from(trace.chosen_clip_key == "pack:5098");
            for (i, gate) in duel.gate_chain.gates.iter().enumerate() {
                gates[i] += u32::from(gate.status != GateStatus::Match);
                first[i] += u32::from(gate.status == GateStatus::FirstDivergence);
            }
        }
        assert!(clip > 0 && rare >= clip);
        assert_eq!((sim.tuned_rare_count, sim.tuned_5098_count), (rare, clip));
        assert_eq!(sim.first_gate_counts, first);
        assert_eq!(sim.gate_diff_counts, gates);
    }
}
