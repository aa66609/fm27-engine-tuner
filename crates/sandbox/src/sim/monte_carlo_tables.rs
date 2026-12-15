//! 4-tier Star ladder comparison, 4-way Hero Arena comparison, and localized
//! simulation divergence summary notes for [`super::monte_carlo`].

use std::collections::BTreeMap;

use fm27_tuner_core::hero_mode::{HeroConfig, HeroMode, HeroPresetKind};
use fm27_tuner_core::star_flair::StarFlairMode;
use fm27_tuner_core::vocab::hero_preset_name;
use fm27_tuner_core::{BuiltinPreset, Lang, LeverConfig};
use rayon::prelude::*;
use serde::{Deserialize, Serialize};

use super::duel::{DecisionBranch, TrialEnv, evaluate_trial};
use super::motion_matcher::ActionSet;
use super::pcg32::{Pcg32, pick_lang, round_dec};
use super::player_eval::{
    EffectiveStarPlan, PlayerEvalInput, ResolvedPlayerState, SandboxHeroEvalTarget,
    SandboxPlayerProfile, resolve_player_state,
};
use super::pod_layout::PodLayout;
use super::presets::{SandboxScenarioConfig, player_preset_by_id};
use super::pressure::{DefenderEffective, MultiDefenderPressure};

pub(crate) const COMMON_SEED: u64 = 0x2027_0517_a5a5_1337;
pub(crate) const STEP_MULT: u64 = 0x9e37_79b9_7f4a_7c15;
pub(crate) const QUERY_XOR: u64 = 0x51a4_1001;

/// One row of the 4-way Hero Arena comparison (`vanilla`, `star`, `t3`, `hero`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct HeroArenaRow {
    pub id: String,
    pub label: String,
    pub flair_rolled_mean: f64,
    pub entry_pct: f64,
    pub flair_plus_pct: f64,
    pub rare_pct: f64,
    pub l707_survival_pct: f64,
    pub l2815_shot_gate_pct: f64,
    pub lob_coeff_avg_pct: f64,
    pub dispossessed_pct: f64,
}

/// 4-way Hero Arena summary comparing vanilla, star, 3-star BeyondCap, and Hero Mode.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct HeroArenaComparison {
    pub hero_preset: String,
    pub hero_mode_live: String,
    pub rows: Vec<HeroArenaRow>,
    pub hero_vs_t3_rare_mult: Option<f64>,
    pub hero_vs_t3_flair_plus_mult: Option<f64>,
}

/// One row of the 4-tier ladder comparison (`avg`, `t1`, `t2`, `t3`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TierComparisonRow {
    pub id: String,
    pub label: String,
    pub matched_tier: String,
    pub vanilla_eff_flair: i32,
    pub vanilla_cap_eff_flair: i32,
    pub beyond_cap_eff_flair: i32,
    pub vanilla_rare_pct: f64,
    pub vanilla_cap_rare_pct: f64,
    pub beyond_cap_rare_pct: f64,
    pub vanilla_flair_plus_pct: f64,
    pub vanilla_cap_flair_plus_pct: f64,
    pub beyond_cap_flair_plus_pct: f64,
}

pub(crate) struct SharedSimEnv<'a> {
    pub profile: &'a SandboxPlayerProfile,
    pub scenario: &'a SandboxScenarioConfig,
    pub tuned_levers: &'a LeverConfig,
    pub tuned_hero: Option<&'a HeroConfig>,
    pub hero_target: &'a SandboxHeroEvalTarget,
    pub is_watched_match: bool,
    pub defenders: &'a [DefenderEffective],
    pub pressure: &'a MultiDefenderPressure,
    pub pod_layout: &'a PodLayout,
    pub van_sets: &'a BTreeMap<u32, ActionSet>,
    pub tun_sets: &'a BTreeMap<u32, ActionSet>,
    pub female_scale: f64,
    pub lang: Lang,
}

pub(crate) fn trial_rngs(t: u32) -> (Pcg32, Pcg32) {
    let step = u64::from(t + 1).wrapping_mul(STEP_MULT);
    let mut r = Pcg32::new(COMMON_SEED.wrapping_add(step), STEP_MULT);
    let mut q = Pcg32::new((COMMON_SEED ^ QUERY_XOR).wrapping_add(step), 0x2545_f491_4f6c_dd1d);
    r.next_u32();
    q.next_u32();
    (r, q)
}

pub(crate) fn ratio_mult(a: f64, b: f64) -> Option<f64> {
    if a <= 0.0001 {
        if b <= 0.0001 { Some(1.0) } else { None }
    } else {
        Some(round_dec(b / a, 2))
    }
}

pub(crate) fn run_tier_ladder(sh: &SharedSimEnv<'_>, trials: u32) -> Vec<TierComparisonRow> {
    let n = trials.min(2500);
    let van_levers = LeverConfig::from_preset(BuiltinPreset::VanillaOff);
    let mut vc_levers = sh.tuned_levers.clone();
    vc_levers.star_flair.mode = StarFlairMode::VanillaCap;
    let mut bc_levers = sh.tuned_levers.clone();
    bc_levers.star_flair.mode = StarFlairMode::BeyondCap;
    let no_hero = SandboxHeroEvalTarget::default();

    let rows: [(&str, &str); 4] = [
        ("avg", pick_lang(sh.lang, "普通", "普通", "Average", "일반", "標準")),
        ("winger", pick_lang(sh.lang, "一星", "一星", "1-Star", "1성", "星1")),
        ("elite_dribbler", pick_lang(sh.lang, "二星", "二星", "2-Star", "2성", "星2")),
        ("superstar", pick_lang(sh.lang, "三星", "三星", "3-Star", "3성", "星3")),
    ];
    rows.iter().map(|&(pid, label)| {
        let prof = player_preset_by_id(pid, sh.lang).profile;
        let pv = resolve_player_state(&PlayerEvalInput { profile: &prof, levers: &van_levers, hero: None, hero_target: &no_hero, is_watched_match: sh.is_watched_match });
        let pa = resolve_player_state(&PlayerEvalInput { profile: &prof, levers: &vc_levers, hero: None, hero_target: &no_hero, is_watched_match: sh.is_watched_match });
        let pb = resolve_player_state(&PlayerEvalInput { profile: &prof, levers: &bc_levers, hero: None, hero_target: &no_hero, is_watched_match: sh.is_watched_match });
        let env_v = TrialEnv { player: &pv, scenario: sh.scenario, defenders: sh.defenders, pressure: sh.pressure, pod_layout: sh.pod_layout, action_sets: sh.van_sets, female_scale: sh.female_scale, detailed: false, lang: sh.lang };
        let env_a = TrialEnv { player: &pa, scenario: sh.scenario, defenders: sh.defenders, pressure: sh.pressure, pod_layout: sh.pod_layout, action_sets: sh.tun_sets, female_scale: sh.female_scale, detailed: false, lang: sh.lang };
        let env_b = TrialEnv { player: &pb, scenario: sh.scenario, defenders: sh.defenders, pressure: sh.pressure, pod_layout: sh.pod_layout, action_sets: sh.tun_sets, female_scale: sh.female_scale, detailed: false, lang: sh.lang };

        let (vr, vf, ar, af, br, bf) = (0..n).into_par_iter()
            .fold(|| (0u64, 0u64, 0u64, 0u64, 0u64, 0u64), |mut acc, t| {
                let (mut rv, mut qv) = trial_rngs(t);
                let (mut ra, mut qa) = trial_rngs(t);
                let (mut rb, mut qb) = trial_rngs(t);
                let ev = evaluate_trial(&env_v, &mut rv, &mut qv, t);
                let ea = evaluate_trial(&env_a, &mut ra, &mut qa, t);
                let eb = evaluate_trial(&env_b, &mut rb, &mut qb, t);
                if ev.chosen_branch == DecisionBranch::Rare { acc.0 += 1; acc.1 += 1; } else if ev.chosen_branch == DecisionBranch::Flair { acc.1 += 1; }
                if ea.chosen_branch == DecisionBranch::Rare { acc.2 += 1; acc.3 += 1; } else if ea.chosen_branch == DecisionBranch::Flair { acc.3 += 1; }
                if eb.chosen_branch == DecisionBranch::Rare { acc.4 += 1; acc.5 += 1; } else if eb.chosen_branch == DecisionBranch::Flair { acc.5 += 1; }
                acc
            })
            .reduce(|| (0, 0, 0, 0, 0, 0), |a, b| (a.0 + b.0, a.1 + b.1, a.2 + b.2, a.3 + b.3, a.4 + b.4, a.5 + b.5));
        let lp = |c: u64| round_dec((c as f64 / f64::from(n.max(1))) * 100.0, 2);
        TierComparisonRow {
            id: pid.into(), label: label.into(), matched_tier: pb.matched_tier_tag().into(),
            vanilla_eff_flair: pv.eff_flair, vanilla_cap_eff_flair: pa.eff_flair, beyond_cap_eff_flair: pb.eff_flair,
            vanilla_rare_pct: lp(vr), vanilla_cap_rare_pct: lp(ar), beyond_cap_rare_pct: lp(br),
            vanilla_flair_plus_pct: lp(vf), vanilla_cap_flair_plus_pct: lp(af), beyond_cap_flair_plus_pct: lp(bf),
        }
    }).collect()
}

pub(crate) fn run_hero_arena(sh: &SharedSimEnv<'_>, trials: u32) -> HeroArenaComparison {
    let n = trials.min(2000);
    let van_levers = LeverConfig::from_preset(BuiltinPreset::VanillaOff);
    let mut bc_levers = sh.tuned_levers.clone();
    bc_levers.star_flair.mode = StarFlairMode::BeyondCap;
    let no_hero = SandboxHeroEvalTarget::default();
    let star_prof = player_preset_by_id("superstar", sh.lang).profile;
    let mut active_hero = sh.tuned_hero.cloned().unwrap_or_default();
    active_hero.mode = HeroMode::On;
    let mut active_target = sh.hero_target.clone();
    active_target.apply_to_sandbox_player = true;
    let hero_state = resolve_player_state(&PlayerEvalInput {
        profile: sh.profile,
        levers: sh.tuned_levers,
        hero: Some(&active_hero),
        hero_target: &active_target,
        is_watched_match: sh.is_watched_match,
    });
    let preset_kind = hero_state.hero_preset.unwrap_or(active_target.fallback_preset);
    let preset_label = hero_preset_name(preset_kind, sh.lang);
    let live_mode = sh.tuned_hero.map(|h| h.mode).unwrap_or(HeroMode::Off);

    let specs = [
        ("vanilla", pick_lang(sh.lang, "當前球員原版", "当前球员原版", "Current (Vanilla)", "현재 선수 (기본)", "現在の選手（標準）").to_string(),
         resolve_player_state(&PlayerEvalInput { profile: sh.profile, levers: &van_levers, hero: None, hero_target: &no_hero, is_watched_match: sh.is_watched_match }), false),
        ("star", pick_lang(sh.lang, "原版頂級球星", "原版顶级球星", "Vanilla Superstar", "기본 슈퍼스타", "標準スーパースター").to_string(),
         resolve_player_state(&PlayerEvalInput { profile: &star_prof, levers: &van_levers, hero: None, hero_target: &no_hero, is_watched_match: sh.is_watched_match }), false),
        ("t3", pick_lang(sh.lang, "超巨三星 (突破上限)", "超巨三星 (突破上限)", "3-Star (Beyond Cap)", "3성 (상한 돌파)", "星3（上限突破）").to_string(),
         resolve_player_state(&PlayerEvalInput { profile: &star_prof, levers: &bc_levers, hero: None, hero_target: &no_hero, is_watched_match: sh.is_watched_match }), true),
        ("hero", format!("{} ({preset_label})", pick_lang(sh.lang, "英雄", "英雄", "Hero", "히어로", "ヒーロー")), hero_state, true),
    ];

    let rows: Vec<HeroArenaRow> = specs.iter().map(|(id, label, p_state, tuned)| {
        let sets = if *tuned { sh.tun_sets } else { sh.van_sets };
        let env = TrialEnv { player: p_state, scenario: sh.scenario, defenders: sh.defenders, pressure: sh.pressure, pod_layout: sh.pod_layout, action_sets: sets, female_scale: sh.female_scale, detailed: false, lang: sh.lang };
        let (entry, fp, rare, l707, l2815, disp, sum_f, sum_lob) = (0..n).into_par_iter()
            .fold(|| (0u64, 0u64, 0u64, 0u64, 0u64, 0u64, 0u64, 0.0f64), |mut a, t| {
                let (mut r, mut q) = trial_rngs(t);
                let ev = evaluate_trial(&env, &mut r, &mut q, t);
                if matches!(ev.requested_action_id, 4..=6) { a.0 += 1; }
                if ev.chosen_branch == DecisionBranch::Rare { a.2 += 1; a.1 += 1; } else if ev.chosen_branch == DecisionBranch::Flair { a.1 += 1; }
                if ev.l707_passed { a.3 += 1; }
                if ev.l2815_passed { a.4 += 1; }
                if ev.chosen_branch == DecisionBranch::Dispossessed { a.5 += 1; }
                a.6 += ev.flair_rolled.max(0) as u64;
                a.7 += ev.lob_coeff_pct;
                a
            })
            .reduce(|| (0, 0, 0, 0, 0, 0, 0, 0.0), |a, b| (a.0 + b.0, a.1 + b.1, a.2 + b.2, a.3 + b.3, a.4 + b.4, a.5 + b.5, a.6 + b.6, a.7 + b.7));
        let nf = f64::from(n.max(1));
        let ap = |c: u64| round_dec((c as f64 / nf) * 100.0, 2);
        HeroArenaRow {
            id: (*id).into(), label: label.clone(), flair_rolled_mean: round_dec(sum_f as f64 / nf, 1),
            entry_pct: ap(entry), flair_plus_pct: ap(fp), rare_pct: ap(rare),
            l707_survival_pct: ap(l707), l2815_shot_gate_pct: ap(l2815),
            lob_coeff_avg_pct: round_dec(sum_lob / nf, 1), dispossessed_pct: ap(disp),
        }
    }).collect();

    let (t3, hero) = (&rows[2], &rows[3]);
    HeroArenaComparison {
        hero_preset: preset_kind.as_str().into(),
        hero_mode_live: live_mode.as_str().into(),
        hero_vs_t3_rare_mult: ratio_mult(t3.rare_pct, hero.rare_pct),
        hero_vs_t3_flair_plus_mult: ratio_mult(t3.flair_plus_pct, hero.flair_plus_pct),
        rows,
    }
}

pub(crate) fn build_scenario_note(
    van_p: &ResolvedPlayerState,
    tun_p: &ResolvedPlayerState,
    hero_mode: HeroMode,
    div_pct: f64,
    has_patch_override: bool,
    lang: Lang,
) -> Option<String> {
    if tun_p.hero_mode_applied {
        let preset = hero_preset_name(tun_p.hero_preset.unwrap_or(HeroPresetKind::Showman), lang);
        return Some(match lang {
            Lang::ZhTw => format!("英雄模式 ({preset}) 生效：才華臨場值區間 [{}..{}]（上限 ≤105）", tun_p.hero_flair_min, tun_p.hero_flair_max),
            Lang::ZhCn => format!("英雄模式 ({preset}) 生效：才华临场值区间 [{}..{}]（上限 ≤105）", tun_p.hero_flair_min, tun_p.hero_flair_max),
            Lang::En => format!("Hero Mode ({preset}) active: Flair_rolled band [{}..{}] (ceiling <=105)", tun_p.hero_flair_min, tun_p.hero_flair_max),
            Lang::Ko => format!("히어로 모드 ({preset}) 적용: Flair_rolled 구간 [{}..{}] (상한 <=105)", tun_p.hero_flair_min, tun_p.hero_flair_max),
            Lang::Ja => format!("ヒーローモード（{preset}）有効：Flair_rolled 範囲 [{}..{}]（上限<=105）", tun_p.hero_flair_min, tun_p.hero_flair_max),
        });
    }
    if hero_mode == HeroMode::Observe {
        return Some(pick_lang(
            lang,
            "英雄模式處於僅記日誌觀測狀態（0 位元組寫入）",
            "英雄模式处于仅记日志观测状态（0 字节写入）",
            "Hero Mode is set to Log Only (zero runtime writes)",
            "히어로 모드가 '로그만' 관측 상태입니다 (런타임 쓰기 0)",
            "ヒーローモードはログのみ観測状態です（書き込み0）",
        ).to_string());
    }
    if tun_p.effective_plan == EffectiveStarPlan::BeyondCap && tun_p.eff_flair > 50 {
        return Some(match lang {
            Lang::ZhTw => format!("突破上限生效：eff_flair {} -> {}（Flair_rolled ≤105）", van_p.eff_flair, tun_p.eff_flair),
            Lang::ZhCn => format!("突破上限生效：eff_flair {} -> {}（Flair_rolled ≤105）", van_p.eff_flair, tun_p.eff_flair),
            Lang::En => format!("Beyond Cap active: eff_flair {} -> {} (Flair_rolled <=105)", van_p.eff_flair, tun_p.eff_flair),
            Lang::Ko => format!("상한 돌파 적용: eff_flair {} -> {} (Flair_rolled <=105)", van_p.eff_flair, tun_p.eff_flair),
            Lang::Ja => format!("上限突破有効：eff_flair {} -> {}（Flair_rolled <=105）", van_p.eff_flair, tun_p.eff_flair),
        });
    }
    if div_pct == 0.0 && !has_patch_override && !tun_p.levers_mutated_any && !tun_p.star_gate_applied {
        return Some(pick_lang(
            lang,
            "原版與調參設定目前完全同軌（0% 干擾對照）",
            "原版与调参设置当前完全同轨（0% 干扰对照）",
            "Vanilla and Tuned are currently identical (0% divergence control)",
            "기본과 튜닝 설정이 현재 동일합니다 (0% 분기 대조)",
            "標準と調整設定は現在完全に同一です（0%分岐対照）",
        ).to_string());
    }
    None
}
