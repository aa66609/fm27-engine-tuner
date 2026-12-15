//! 5-Gate Causal Divergence Chain (`DivergenceGateChain`), `DecisionBranch`,
//! and 5-language causal summaries comparing paired `(Vanilla, Tuned)` duels.

use fm27_tuner_core::Lang;
use serde::{Deserialize, Serialize};

use super::duel_defenders::{DefenderOutcome, DefenderOutcomeKind, FoulKind, defender_outcomes_diverge};
use super::motion_matcher::{FeatureCostItem, MatcherCandidate};
use super::pcg32::pick_lang;
use super::player_eval::{EffectiveStarPlan, ResolvedPlayerState};

/// Primary attacker decision branch resolved on one simulated duel.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum DecisionBranch {
    Rare,
    Flair,
    Basic,
    Rabona,
    Overhead,
    Trivela,
    HoldUp,
    EvasiveTurn,
    PassEscape,
    BackheelEscape,
    Dispossessed,
    NormalDribble,
}

impl DecisionBranch {
    /// Short localized branch label in all five supported languages.
    pub const fn short_label(self, lang: Lang) -> &'static str {
        match self {
            Self::Rare => "RARE",
            Self::Flair => "FLAIR",
            Self::Basic => "BASIC",
            Self::Rabona => pick_lang(lang, "插花腳", "插花脚", "Rabona", "라보나", "ラボーナ"),
            Self::Overhead => pick_lang(lang, "倒掛金鉤", "倒挂金钩", "Overhead", "오버헤드", "オーバーヘッド"),
            Self::Trivela => pick_lang(lang, "外腳背", "外脚背", "Trivela", "아웃프론트", "アウトサイド"),
            Self::HoldUp => pick_lang(lang, "背身護球", "背身护球", "Hold Up", "볼 키핑", "キープ"),
            Self::EvasiveTurn => pick_lang(lang, "急停轉身", "急停转身", "Evasive Turn", "회피 턴", "回避ターン"),
            Self::PassEscape => pick_lang(lang, "逼搶出球", "逼抢出球", "Pass Escape", "탈출 패스", "回避パス"),
            Self::BackheelEscape => pick_lang(lang, "腳後跟擺脫", "脚后跟摆脱", "Backheel", "백힐 탈출", "ヒール回避"),
            Self::Dispossessed => pick_lang(lang, "被搶斷", "被抢断", "Dispossessed", "볼 탈취당함", "ボールロスト"),
            Self::NormalDribble => pick_lang(lang, "常規盤帶", "常规盘带", "Normal Dribble", "일반 드리블", "通常ドリブル"),
        }
    }

    /// Rank score used when ranking divergent seeds for visual clarity.
    pub const fn visual_rank(self) -> i32 {
        match self {
            Self::Dispossessed => 0,
            Self::NormalDribble => 1,
            Self::EvasiveTurn | Self::HoldUp | Self::PassEscape => 2,
            Self::Basic => 3,
            Self::BackheelEscape | Self::Flair => 4,
            Self::Trivela => 5,
            Self::Rabona | Self::Overhead => 6,
            Self::Rare => 7,
        }
    }

    /// True when the attacker releases the ball cleanly rather than carrying into a tackle.
    pub const fn releases_ball(self) -> bool {
        matches!(self, Self::PassEscape | Self::BackheelEscape | Self::Rabona | Self::Overhead | Self::Trivela)
    }
}

/// Visual status of one gate inside [`DivergenceGateChain`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum GateStatus {
    Match,
    FirstDivergence,
    Downstream,
}

/// One node in the 5-gate causal chain (`gate_index` in `1..=5`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DuelGate {
    pub gate_index: u8,
    pub title: String,
    pub status: GateStatus,
    pub vanilla_value: String,
    pub tuned_value: String,
    pub detail: String,
    pub rva: String,
}

/// Structured 5-gate causal comparison across a paired `(Vanilla, Tuned)` duel.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DivergenceGateChain {
    pub gates: [DuelGate; 5],
    pub first_divergent_gate: Option<u8>,
    pub summary: String,
}

/// Full diagnostic decision trace attached to each pod of a single duel.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DecisionTrace {
    pub seed: u32,
    pub phase: String,
    pub star_gate_applied: bool,
    pub matched_tier: String,
    pub effective_plan: EffectiveStarPlan,
    pub eff_flair: i32,
    pub eff_drib: i32,
    pub eff_tech: i32,
    pub cone_opponents: usize,
    pub rear_chasers: usize,
    pub chosen_branch: DecisionBranch,
    pub requested_action_id: u32,
    pub final_action_id: u32,
    pub demoted: bool,
    pub demotion_path: Vec<String>,
    pub best_cost: f64,
    pub cost_threshold: f64,
    pub is_hidden_clip: bool,
    pub chosen_clip_key: String,
    pub chosen_clip_label: String,
    pub chosen_mirror: bool,
    pub rva_tag: String,
    pub is_sandbox_supplement: bool,
    pub top_candidates: Vec<MatcherCandidate>,
    pub feature_breakdown: Vec<FeatureCostItem>,
    pub defender_outcomes: Vec<DefenderOutcome>,
}

/// Intermediate decision telemetry captured on one trial for 5-gate attribution.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct GateTelemetry {
    pub flair_rolled: i32,
    pub drib_rolled: i32,
    pub prefer_pass: bool,
    pub pressure_escaped: bool,
    pub dribble_score: f64,
    pub pass_bias: f64,
    pub attempted_skill: bool,
    pub is_rear_chase_evasion: bool,
    pub salt_locked: bool,
    pub requested_action_id: u32,
    pub pre_disp_action_id: u32,
    pub pre_disp_branch: DecisionBranch,
    pub final_branch: DecisionBranch,
    pub demoted: bool,
    pub is_hidden_clip: bool,
    pub matched_clip_id: Option<u32>,
    pub chosen_mirror: bool,
    pub best_cost: f64,
    pub cost_threshold: f64,
    pub dispossessing_def_id: Option<String>,
    pub defender_outcomes: Vec<DefenderOutcome>,
}

fn gate_title(idx: u8, lang: Lang) -> &'static str {
    match idx {
        1 => pick_lang(lang, "屬性與才華入口", "属性与才华入口", "Attributes & Flair Entry", "능력치·천재성 진입", "能力値・直観力入口"),
        2 => pick_lang(lang, "1vN 抗壓與突破意願", "1vN 抗压与突破意愿", "1vN Pressure & Attempt", "1vN 압박·돌파 의지", "1vNプレス・突破意欲"),
        3 => pick_lang(lang, "動作等級觸發", "动作等级触发", "Action Tier Trigger", "동작 등급 발동", "アクション階層発動"),
        4 => pick_lang(lang, "16-D 匹配與降級", "16-D 匹配与降级", "16-D Matcher & Demotion", "16-D 매칭·강등", "16次元照合・降格"),
        _ => pick_lang(lang, "防守結果與對抗", "防守结果与对抗", "Defender Outcome", "수비 결과·경합", "守備結果・デュエル"),
    }
}

fn format_gate_summary(
    first_gate: Option<u8>,
    van_branch: DecisionBranch,
    tun_branch: DecisionBranch,
    tun_hidden: bool,
    lang: Lang,
) -> String {
    let vb = van_branch.short_label(lang);
    let tb = tun_branch.short_label(lang);
    let Some(g) = first_gate else {
        return match lang {
            Lang::ZhTw => format!("本局 5 關判定完全同軌（雙側皆為 {vb}）"),
            Lang::ZhCn => format!("本局 5 关判定完全同轨（双侧皆为 {vb}）"),
            Lang::En => format!("All 5 engine gates matched identically (both {vb})"),
            Lang::Ko => format!("5개 판정 게이트 모두 동일 (양측 {vb})"),
            Lang::Ja => format!("全5ゲートが完全一致（両側とも {vb}）"),
        };
    };
    let hidden_tag = if tun_hidden {
        pick_lang(lang, " [隱藏解封]", " [隐藏解封]", " [Hidden]", " [숨김 해금]", " [隠し解放]")
    } else {
        ""
    };
    let g_name = gate_title(g, lang);
    match lang {
        Lang::ZhTw => format!("第 {g} 關「{g_name}」首次分歧：原版 {vb} -> 調參 {tb}{hidden_tag}"),
        Lang::ZhCn => format!("第 {g} 关“{g_name}”首次分歧：原版 {vb} -> 调参 {tb}{hidden_tag}"),
        Lang::En => format!("First divergence at Gate {g} ({g_name}): Vanilla {vb} -> Tuned {tb}{hidden_tag}"),
        Lang::Ko => format!("게이트 {g}({g_name}) 첫 분기: 기본 {vb} -> 튜닝 {tb}{hidden_tag}"),
        Lang::Ja => format!("第{g}ゲート「{g_name}」で初回分岐：標準 {vb} -> 調整 {tb}{hidden_tag}"),
    }
}

fn summarize_def_outcomes(outcomes: &[DefenderOutcome], branch: DecisionBranch, lang: Lang) -> String {
    if branch == DecisionBranch::Dispossessed {
        return DecisionBranch::Dispossessed.short_label(lang).to_string();
    }
    if let Some(first) = outcomes.iter().find(|o| {
        o.foul_kind == Some(FoulKind::Push)
            || matches!(
                o.outcome,
                DefenderOutcomeKind::BeatenSlip
                    | DefenderOutcomeKind::BeatenDummy
                    | DefenderOutcomeKind::TackleLunge
                    | DefenderOutcomeKind::ShirtPull
                    | DefenderOutcomeKind::TackleSliding
            )
    }) {
        return first.outcome_label.clone();
    }
    outcomes
        .first()
        .map(|o| o.outcome_label.clone())
        .unwrap_or_else(|| pick_lang(lang, "無防守干擾", "无防守干扰", "Uncontested", "수비 개입 없음", "守備介入なし").to_string())
}

pub(super) fn attrs_differ(van_p: &ResolvedPlayerState, tun_p: &ResolvedPlayerState) -> bool {
    let vp = [
        van_p.eff_flair, van_p.eff_drib, van_p.eff_tech, van_p.eff_ft, van_p.eff_dec,
        van_p.eff_vis, van_p.eff_pass, van_p.eff_comp, van_p.eff_bal, van_p.eff_agi,
        van_p.eff_pace, van_p.eff_str, van_p.press_cap,
    ];
    let tp = [
        tun_p.eff_flair, tun_p.eff_drib, tun_p.eff_tech, tun_p.eff_ft, tun_p.eff_dec,
        tun_p.eff_vis, tun_p.eff_pass, tun_p.eff_comp, tun_p.eff_bal, tun_p.eff_agi,
        tun_p.eff_pace, tun_p.eff_str, tun_p.press_cap,
    ];
    vp != tp || van_p.ppm != tun_p.ppm || van_p.rare_denom != tun_p.rare_denom
}

fn format_gate3_value(t: &GateTelemetry, lang: Lang) -> String {
    if t.attempted_skill {
        match t.requested_action_id {
            6 => "6->RARE".into(),
            5 => "5->FLAIR".into(),
            4 => "4->BASIC".into(),
            other => format!("{other}"),
        }
    } else {
        t.pre_disp_branch.short_label(lang).into()
    }
}

pub(super) fn gate_differences(
    attrs_diff: bool, same_gender: bool, van: &GateTelemetry, tun: &GateTelemetry,
) -> [bool; 5] {
    let g1_diff = attrs_diff || van.flair_rolled != tun.flair_rolled || van.drib_rolled != tun.drib_rolled;
    let g2_diff = van.prefer_pass != tun.prefer_pass
        || van.pressure_escaped != tun.pressure_escaped
        || van.attempted_skill != tun.attempted_skill
        || van.is_rear_chase_evasion != tun.is_rear_chase_evasion
        || (van.dribble_score - tun.dribble_score).abs() > 1e-4
        || (van.pass_bias - tun.pass_bias).abs() > 1e-4;
    let g3_diff = van.requested_action_id != tun.requested_action_id
        || van.salt_locked != tun.salt_locked
        || ((!van.attempted_skill || !tun.attempted_skill) && van.pre_disp_branch != tun.pre_disp_branch);
    let matched_clip_diff = same_gender
        && (van.matched_clip_id != tun.matched_clip_id || van.chosen_mirror != tun.chosen_mirror);
    let g4_diff = van.pre_disp_action_id != tun.pre_disp_action_id
        || van.demoted != tun.demoted
        || van.is_hidden_clip != tun.is_hidden_clip
        || matched_clip_diff
        || (same_gender && ((van.best_cost - tun.best_cost).abs() > 1e-3
            || (van.cost_threshold - tun.cost_threshold).abs() > 1e-2));
    let g5_diff = van.final_branch != tun.final_branch
        || van.dispossessing_def_id != tun.dispossessing_def_id
        || defender_outcomes_diverge(&van.defender_outcomes, &tun.defender_outcomes, same_gender);
    let both_dispossessed = van.final_branch == DecisionBranch::Dispossessed
        && tun.final_branch == DecisionBranch::Dispossessed;
    let visible_clip_div = !both_dispossessed
        && (van.is_hidden_clip != tun.is_hidden_clip || matched_clip_diff);
    if van.demoted != tun.demoted || visible_clip_div || g5_diff {
        [g1_diff, g2_diff, g3_diff, g4_diff, g5_diff]
    } else {
        [false; 5]
    }
}

pub(super) fn first_gate(diffs: &[bool; 5]) -> Option<u8> {
    diffs.iter().position(|&d| d).map(|idx| (idx + 1) as u8)
}

/// Builds the structured 5-gate causal divergence chain for paired `(Vanilla, Tuned)`.
pub fn build_divergence_gate_chain(
    van_p: &ResolvedPlayerState,
    tun_p: &ResolvedPlayerState,
    van: &GateTelemetry,
    tun: &GateTelemetry,
    lang: Lang,
) -> DivergenceGateChain {
    let diffs = gate_differences(attrs_differ(van_p, tun_p), van_p.gender == tun_p.gender, van, tun);
    let [g1_diff, g2_diff, g3_diff, g4_diff, g5_diff] = diffs;
    let first_divergent_gate = first_gate(&diffs);
    let status_for = |idx: u8, diff: bool| match first_divergent_gate {
        Some(f) if f == idx => GateStatus::FirstDivergence,
        Some(f) if idx > f && diff => GateStatus::Downstream,
        _ => GateStatus::Match,
    };

    let fmt_cost = |t: &GateTelemetry| -> String {
        if t.attempted_skill {
            let thr = if t.cost_threshold < 9000.0 { format!("{:.2}", t.cost_threshold) } else { "∞".into() };
            format!("{:.2}/{thr}{}", t.best_cost, if t.demoted { " !" } else { "" })
        } else {
            "-".into()
        }
    };

    let gates = [
        DuelGate {
            gate_index: 1, title: gate_title(1, lang).into(), status: status_for(1, g1_diff),
            vanilla_value: format!("eff {} / r{}", van_p.eff_flair, van.flair_rolled),
            tuned_value: format!("eff {} / r{}", tun_p.eff_flair, tun.flair_rolled),
            detail: format!(
                "{} {}→{}, {} {}→{}",
                fm27_tuner_core::attrs::attr_name(16, lang), van_p.eff_drib, tun_p.eff_drib,
                fm27_tuner_core::attrs::attr_name(38, lang), van_p.eff_tech, tun_p.eff_tech,
            ),
            rva: "0x1800351b0 / 0x184755770".into(),
        },
        DuelGate {
            gate_index: 2, title: gate_title(2, lang).into(), status: status_for(2, g2_diff),
            vanilla_value: format!("{:.2}", van.dribble_score),
            tuned_value: format!("{:.2}", tun.dribble_score),
            detail: format!(
                "{} {:.2}→{:.2}",
                pick_lang(lang, "傳球傾向", "传球倾向", "Pass bias", "패스 성향", "パス傾向"),
                van.pass_bias, tun.pass_bias,
            ),
            rva: "0x1847ca480 / 0x1847ede50 / 0x184782dd0".into(),
        },
        DuelGate {
            gate_index: 3, title: gate_title(3, lang).into(), status: status_for(3, g3_diff),
            vanilla_value: format_gate3_value(van, lang),
            tuned_value: format_gate3_value(tun, lang),
            detail: format!("req {} -> {}", van.requested_action_id, tun.requested_action_id),
            rva: "0x18000cf80 / 0x18000abb0".into(),
        },
        DuelGate {
            gate_index: 4, title: gate_title(4, lang).into(), status: status_for(4, g4_diff),
            vanilla_value: fmt_cost(van),
            tuned_value: fmt_cost(tun),
            detail: format!("act {} -> {}", van.pre_disp_action_id, tun.pre_disp_action_id),
            rva: "0x180846f20 / 0x1808455b0".into(),
        },
        DuelGate {
            gate_index: 5, title: gate_title(5, lang).into(), status: status_for(5, g5_diff),
            vanilla_value: summarize_def_outcomes(&van.defender_outcomes, van.final_branch, lang),
            tuned_value: summarize_def_outcomes(&tun.defender_outcomes, tun.final_branch, lang),
            detail: format!("{} -> {}", van.final_branch.short_label(lang), tun.final_branch.short_label(lang)),
            rva: "0x1848b2850 / 0x180170a30 / 0x18009c7a0".into(),
        },
    ];

    let tun_visible_hidden = tun.is_hidden_clip && tun.final_branch != DecisionBranch::Dispossessed;
    let summary = format_gate_summary(first_divergent_gate, van.final_branch, tun.final_branch, tun_visible_hidden, lang);
    DivergenceGateChain { gates, first_divergent_gate, summary }
}
