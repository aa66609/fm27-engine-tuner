//! Real-PCG32 Divergent-Seed Scanner, Quality Scorer, and 10-Seed Divergent Reel Generator.

use std::collections::{BTreeMap, BTreeSet};

use fm27_tuner_core::hero_mode::HeroConfig;
use fm27_tuner_core::{BuiltinPreset, Lang, LeverConfig};
use serde::{Deserialize, Serialize};

use crate::patch::{PassSkillTarget, SianimPatchConfig};

pub use super::choreography::is_pod_pair_divergent;

use super::choreography::{
    ChoreographyPools, DuelMode, DuelPayload, PayloadMeta, PodBuildInput, PodLayout, PodVariant,
    assemble_duel_payload, build_pod_choreography, compute_pod_layout,
};
use super::duel::{
    DecisionBranch, TrialEnv, TrialEvalResult, build_divergence_gate_chain,
    evaluate_trial_with_kick1, is_eval_pair_divergent, paired_seed_rngs,
};
use super::motion_matcher::{ActionSet, MotionMatcherBank};
use super::pcg32::pick_lang;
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
) -> PreparedDuel<'a> {
    let van_levers = LeverConfig::from_preset(BuiltinPreset::VanillaOff);
    let no_hero = SandboxHeroEvalTarget::default();
    let van_p = resolve_player_state(&PlayerEvalInput {
        profile: req.profile, levers: &van_levers, hero: None, hero_target: &no_hero, is_watched_match: req.is_watched_match,
    });
    let tun_p = resolve_player_state(&PlayerEvalInput {
        profile: req.profile, levers: req.tuned_levers, hero: req.tuned_hero,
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
        bank, pools, req, van_p, tun_p, defenders, pressure, pod_layout, tun_sets,
        allow_hidden_5253, scan_action1,
    }
}

fn eval_pair_on_seed(prep: &PreparedDuel<'_>, seed: u32, detailed: bool) -> (TrialEvalResult, TrialEvalResult) {
    let (mut rv, mut qv, _) = paired_seed_rngs(seed);
    let (mut rt, mut qt, _) = paired_seed_rngs(seed);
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
    let tid = seed % 100_000;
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
    let (mut van_res, mut tun_res) = eval_pair_on_seed(prep, seed, true);
    let (_, _, mut vr_v) = paired_seed_rngs(seed);
    let (_, _, mut vr_t) = paired_seed_rngs(seed);

    let van_pod = build_pod_choreography(
        prep.pools,
        &PodBuildInput {
            variant: PodVariant::Vanilla, seed, profile: prep.req.profile, scenario: prep.req.scenario,
            player_state: &prep.van_p, defenders: &prep.defenders, pressure: &prep.pressure,
            pod_layout: &prep.pod_layout, allow_hidden_5253: false, lang: prep.req.lang,
        },
        &mut van_res,
        &mut vr_v,
    );
    let tun_pod = build_pod_choreography(
        prep.pools,
        &PodBuildInput {
            variant: PodVariant::Tuned, seed, profile: prep.req.profile, scenario: prep.req.scenario,
            player_state: &prep.tun_p, defenders: &prep.defenders, pressure: &prep.pressure,
            pod_layout: &prep.pod_layout, allow_hidden_5253: prep.allow_hidden_5253, lang: prep.req.lang,
        },
        &mut tun_res,
        &mut vr_t,
    );

    van_res.telemetry.defender_outcomes = van_res.defender_outcomes.clone();
    tun_res.telemetry.defender_outcomes = tun_res.defender_outcomes.clone();
    let gate_chain = build_divergence_gate_chain(
        &prep.van_p, &prep.tun_p, &van_res.telemetry, &tun_res.telemetry, prep.req.lang,
    );
    let mut payload = assemble_duel_payload(
        prep.pools,
        van_pod,
        tun_pod,
        gate_chain,
        &PayloadMeta {
            scenario: prep.req.scenario, gender: prep.van_p.gender, seed, mode, scanned_trials, lang: prep.req.lang,
        },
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
    let prep = prepare_duel(bank, pools, req);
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
    let prep = prepare_duel(bank, pools, req);
    find_divergent_with_prep(&prep, base_seed, max_trials)
}

fn find_divergent_with_prep(prep: &PreparedDuel<'_>, base_seed: u32, max_trials: u32) -> DuelPayload {
    let limit = max_trials.clamp(1, 1024);
    let mut best: Option<(u32, u32, i32)> = None;
    let mut stop_at = limit;
    let mut k = 0u32;

    while k < stop_at {
        let cand_seed = base_seed.wrapping_add(k);
        let (van_res, tun_res) = eval_pair_on_seed(prep, cand_seed, false);
        let mut is_div = is_eval_pair_divergent(&van_res, &tun_res);
        if (!is_div && prep.allow_hidden_5253 && tun_res.had_tackle_lunge)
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
    let n = count.clamp(1, 20);
    let prep = prepare_duel(bank, pools, req);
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
