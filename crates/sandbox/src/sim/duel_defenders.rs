//! Defender reaction, single-victim ankle-breaker (`0x1848b2850`), rear-pursuit
//! foul (`0x180170a30`), clean tackle (`0x180164fe0`), and dispossession contest
//! (`0x18009c7a0`) evaluator for FM27 `27.2.0` 1vN duels.

use fm27_tuner_core::Lang;
use serde::{Deserialize, Serialize};

use super::pcg32::{Pcg32, pick_lang, round_a, shortest_angle_deg};
use super::player_eval::ResolvedPlayerState;
use super::pod_layout::PodLayout;
use super::presets::skill_beat_weight;
use super::pressure::{DangerZone, DefenderEffective, MultiDefenderPressure};

/// Resolved defender outcome classification for one defender slot.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DefenderOutcomeKind {
    BeatenSlip,
    BeatenDummy,
    TackleStanding,
    TackleSliding,
    TackleLunge,
    ShirtPull,
    ChasingClose,
    BlockedLane,
}

impl DefenderOutcomeKind {
    /// Localized defender outcome label in all five languages.
    pub const fn label(self, lang: Lang) -> &'static str {
        match self {
            Self::BeatenSlip => pick_lang(lang, "被晃倒滑倒 (34:DIVE)", "被晃倒滑倒 (34:DIVE)", "Beaten — Slipped (34)", "미끄러져 넘어짐 (34)", "尻餅スリップ (34)"),
            Self::BeatenDummy => pick_lang(lang, "上搶撲空 (28:DUMMY)", "上抢扑空 (28:DUMMY)", "Beaten by Dummy (28)", "페인트 헛발질 (28)", "フェイント空振り (28)"),
            Self::TackleStanding => pick_lang(lang, "正面站立搶斷 (28:STAND)", "正面站立抢断 (28:STAND)", "Standing Tackle (28)", "스탠딩 태클 (28)", "スタンディングタックル (28)"),
            Self::TackleSliding => pick_lang(lang, "飛身滑鏟攔截 (29:SLIDE)", "飞身滑铲拦截 (29:SLIDE)", "Sliding Tackle (29)", "슬라이딩 태클 (29)", "スライディング (29)"),
            Self::TackleLunge => pick_lang(lang, "雙腳危險飛鏟 (30:LUNGE)", "双脚危险飞铲 (30:LUNGE)", "Two-Footed Lunge (30)", "양발 위험 태클 (30)", "両足タックル (30)"),
            Self::ShirtPull => pick_lang(lang, "後方拉扯球衣 (31:PULL)", "后方拉扯球衣 (31:PULL)", "Rear Shirt Pull (31)", "후방 유니폼 잡아당김 (31)", "後方シャツ掴み (31)"),
            Self::ChasingClose => pick_lang(lang, "緊逼回追跟防", "紧逼回追跟防", "Close Pursuit", "밀착 추격", "密着チェイス"),
            Self::BlockedLane => pick_lang(lang, "卡位封鎖突破線", "卡位封锁突破线", "Lane Blocked", "돌파선 차단", "進路ブロック"),
        }
    }
}

/// Specific tackle/foul mechanism that dispossessed the attacker.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FoulKind {
    ShirtPull,
    Push,
    Slide,
    Lunge,
    Stand,
}

impl FoulKind {
    /// Localized outcome label for `FoulKind::Push` (disambiguated from `TackleStanding` 28:STAND).
    pub const fn push_label(lang: Lang) -> &'static str {
        pick_lang(
            lang,
            "側面推撞犯規 (32:PUSH)",
            "侧面推撞犯规 (32:PUSH)",
            "Shoulder Push Foul (32)",
            "어깨 밀치기 파울 (32)",
            "ショルダーチャージ反則 (32)",
        )
    }
}

/// Evaluated outcome for one defender slot before/after visual clip resolution.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DefenderOutcome {
    pub defender_id: String,
    pub label: String,
    pub outcome: DefenderOutcomeKind,
    pub foul_kind: Option<FoulKind>,
    pub clip_key: String,
    pub outcome_label: String,
    pub rva_tag: String,
}

pub(crate) fn defender_outcomes_diverge(
    van: &[DefenderOutcome], tun: &[DefenderOutcome], same_gender: bool,
) -> bool {
    van.len() != tun.len() || van.iter().zip(tun).any(|(v, t)| {
        v.outcome != t.outcome
            || v.foul_kind != t.foul_kind
            || if same_gender {
                v.clip_key != t.clip_key
            } else {
                (v.clip_key == "pack:5253") != (t.clip_key == "pack:5253")
            }
    })
}

/// Bundled attacker state passed into the defender contest loop.
pub struct DefenderContestCtx<'a> {
    pub player: &'a ResolvedPlayerState,
    pub defenders: &'a [DefenderEffective],
    pub pressure: &'a MultiDefenderPressure,
    pub pod_layout: &'a PodLayout,
    pub danger_zone: DangerZone,
    pub carry_speed: f64,
    pub exit_angle_deg: f64,
    pub is_aerial: bool,
    pub cached_rng: u32,
    pub drib_r: i32,
    pub skill_sim_code: u8,
    pub skill_target_idx: Option<usize>,
    pub attacker_released_ball: bool,
    pub is_hold_up: bool,
    pub skill_dodge_bonus: i32,
}

/// Aggregated result across all 1..=3 defenders on one trial.
#[derive(Debug, Clone)]
pub struct DefenderPhaseOutput {
    pub outcomes: Vec<DefenderOutcome>,
    pub any_slip: bool,
    pub any_dummy: bool,
    pub any_tackle: bool,
    pub had_tackle_lunge: bool,
    pub dispossessing_def_id: Option<String>,
    pub dispossessing_foul: Option<FoulKind>,
}

struct FoulEval {
    outcome: DefenderOutcomeKind,
    foul_kind: Option<FoulKind>,
    rva: String,
    score: i32,
    had_lunge: bool,
}

fn eval_tackle_or_foul(
    ctx: &DefenderContestCtx<'_>,
    di: usize,
    def: &DefenderEffective,
    rolls: (i32, i32, i32, i32),
    rng: &mut Pcg32,
) -> Option<FoulEval> {
    let (def_tack_r, def_dec_r, def_agg_r, def_str_r) = rolls;
    let mut tackle_flags: u32 = 0;
    let mut urgency: i32 = 0;
    if def_agg_r > def_dec_r { urgency += 1; } else if def_agg_r + 10 < def_dec_r { urgency -= 1; }
    if def.has_pm_dt { urgency += 1; }
    if def.has_pm_nd { urgency -= 1; }
    if ctx.danger_zone == DangerZone::CounterBreak { urgency += 2; }

    if ctx.danger_zone == DangerZone::TouchlineTrap
        && def.slot.dist_m <= 1.8
        && (ctx.carry_speed <= 3.6 || def.slot.angle_deg.abs() >= 91.0)
    {
        tackle_flags |= 0x20;
        urgency += 3;
    }

    let outpaced_rear = def.is_rear && ctx.carry_speed > def.slot.closing_speed * 0.85 + 0.35;
    if outpaced_rear {
        urgency += 2;
        tackle_flags |= 0x04 | 0x08;
    } else if def.has_pm_dt || urgency >= 1 || def.slot.dist_m > 1.35 {
        tackle_flags |= 0x08;
    }

    if !def.has_pm_dt && !def.is_rear && def_dec_r > def_agg_r / 2 && (ctx.cached_rng % 1000) as i32 > def.dirtiness_eff * 8 {
        tackle_flags &= !0x08;
    }
    if def.has_pm_nd && def_agg_r < 30 {
        tackle_flags &= !0x08;
    }

    let foul_score = def.dirtiness_eff
        + if (tackle_flags & 0x04) != 0 { 5 + def.dirtiness_eff / 3 } else { 0 }
        - if (tackle_flags & 0x08) != 0 { 0 } else { def_dec_r / 4 };
    let enter_foul = (def.is_rear && def.slot.dist_m < 1.5 && rng.bound_i32(64) < ((f64::from(foul_score) * 0.55).trunc() as i32).max(6))
        || (def.has_pm_dt && def.dirtiness_eff >= 40 && def.slot.dist_m < 2.2 && rng.bound(10) < 3)
        || ((tackle_flags & 0x20) != 0 && rng.bound(4) == 0);

    if enter_foul {
        let sev = def.dirtiness_eff
            + def_agg_r
            + if outpaced_rear && def.pace_eff + 2 + ((ctx.cached_rng % 10) as i32) < ctx.player.eff_pace { 10 } else { 0 }
            + if def.has_pm_dt { 18 } else { 0 };
        let lunge_cap = (750 - 30 - if def.has_pm_dt { 420 } else { 0 }).max(120);
        let lunge_thresh = (30 - def.dirtiness_eff) / 4 + rng.bound_i32(lunge_cap);
        let ang_face = if def.is_rear { (180.0 - def.slot.angle_deg.abs()).abs() } else { (def.slot.angle_deg.abs() * 0.5).min(45.0) };
        let pull_cone = 90 - 6 * round_a(10.0 * def.slot.dist_m);
        let pursuer_align = ctx.pod_layout.def_plans.get(di)
            .map(|p| shortest_angle_deg(p.incoming_heading_deg, p.bearing_to_attacker_deg))
            .unwrap_or_else(|| shortest_angle_deg(0.0, 180.0 - def.slot.angle_deg.abs()));

        if !ctx.is_aerial && def.slot.dist_m < 3.0 && ang_face <= 45.0 && sev > lunge_thresh && def_agg_r > 5 {
            let score = def_agg_r * def_str_r - (def.slot.dist_m * 200.0).trunc() as i32 + 500;
            return Some(FoulEval { outcome: DefenderOutcomeKind::TackleLunge, foul_kind: Some(FoulKind::Lunge), rva: "0x180170a30:L76 (0x79->30:LUNGE)".into(), score, had_lunge: true });
        }
        if def.is_rear && !ctx.is_aerial && ctx.carry_speed > 2.8 && def.slot.dist_m < 1.5
            && pursuer_align < f64::from(pull_cone)
            && rng.bound((def.slot.dist_m.trunc() as u32) + 3) != 0
            && rng.bound(2) == 1
        {
            let score = def_agg_r * def_str_r - (def.slot.dist_m * 200.0).trunc() as i32 + 500;
            return Some(FoulEval {
                outcome: DefenderOutcomeKind::ShirtPull, foul_kind: Some(FoulKind::ShirtPull),
                rva: format!("0x180170a30:L298 (0x77->31:SHIRT_PULL {}deg<{}deg)", pursuer_align.round() as i32, pull_cone),
                score, had_lunge: false,
            });
        }
        if (tackle_flags & 0x20) != 0 || (def.slot.angle_deg.abs() >= 91.0 && def.slot.dist_m <= 1.6) {
            let score = def_agg_r * def_str_r - (def.slot.dist_m * 200.0).trunc() as i32 + 460;
            return Some(FoulEval { outcome: DefenderOutcomeKind::TackleStanding, foul_kind: Some(FoulKind::Push), rva: "0x180170a30/0x180164420 (0x7B->32:PUSH)".into(), score, had_lunge: false });
        }
    }

    if def.slot.dist_m <= 2.35 {
        let can_chal = def.has_pm_dt || def_agg_r + 14 >= def_dec_r || def.slot.dist_m <= 1.55 || (tackle_flags & 0x08) != 0;
        let chal_bar = (if def.slot.dist_m <= 1.45 { 72 } else { 48 }) + urgency * 8;
        if can_chal && rng.bound_i32(100) < chal_bar {
            let reach = (def.slot.dist_m - 0.55).max(0.0);
            let aligned = def.slot.closing_speed >= 4.9 && def.slot.dist_m > 0.5
                && if def.is_rear { (180.0 - def.slot.angle_deg.abs()).abs() <= 20.0 } else { def.slot.angle_deg.abs() <= 20.0 };
            let slide = (tackle_flags & 0x08) != 0 && (reach > 0.75 || aligned || (outpaced_rear && def.slot.dist_m > 0.95));
            if slide {
                let d_term = ((def.slot.dist_m * 0.45 - 0.5).max(0.0) * 10.0).trunc() as i32;
                let score = (def_tack_r * def_tack_r) / 20 - d_term * d_term - 110;
                return Some(FoulEval { outcome: DefenderOutcomeKind::TackleSliding, foul_kind: Some(FoulKind::Slide), rva: "0x180164fe0 (0xA2->29:SLIDING)".into(), score, had_lunge: false });
            }
            let d_term = ((def.slot.dist_m * 0.32).max(0.0) * 10.0).trunc() as i32;
            let score = (def_tack_r * def_tack_r) / 20 - d_term * d_term - 110;
            return Some(FoulEval { outcome: DefenderOutcomeKind::TackleStanding, foul_kind: Some(FoulKind::Stand), rva: "0x180164fe0 (0xA3->28:STANDING)".into(), score, had_lunge: false });
        }
    }
    None
}

/// Evaluates all 1..=3 defenders against the attacker outcome on a single trial.
pub fn evaluate_defenders(ctx: &DefenderContestCtx<'_>, rng: &mut Pcg32, lang: Lang) -> DefenderPhaseOutput {
    let mut outcomes = Vec::with_capacity(ctx.defenders.len());
    let (mut any_slip, mut any_dummy, mut any_tackle, mut had_tackle_lunge) = (false, false, false, false);
    let mut best_tackle_score = i32::MIN / 2;
    let mut dispossessing: Option<(String, FoulKind)> = None;

    let hold_bonus = if ctx.is_hold_up { (f64::from(ctx.player.eff_bal + ctx.player.eff_str) * 2.4).trunc() as i32 } else { 0 };
    let press_pen = ((f64::from(ctx.pressure.crowd_pressure) * 1.15).trunc() as i32 - (ctx.player.eff_bal + ctx.player.eff_str) / 2).max(0);
    let att_contest = 25 + ctx.drib_r + hold_bonus - press_pen;

    for (di, def) in ctx.defenders.iter().enumerate() {
        let def_mark_r = rng.bound_i32(def.marking_eff + 2);
        let def_tack_r = rng.bound_i32(def.tackling_eff + 2);
        let def_dec_r = rng.bound_i32(def.decisions_eff + 2);
        let def_agg_r = rng.bound_i32(def.aggression_eff);
        let def_str_r = rng.bound_i32(def.strength_eff + 2);

        if ctx.skill_sim_code != 0 && ctx.skill_target_idx == Some(di) {
            let att_roll = rng.bound_i32(ctx.drib_r.max(1)) * skill_beat_weight(ctx.skill_sim_code);
            if att_roll > def_mark_r * 3 {
                let bal = rng.bound_i32((def.balance_eff + 2).max(1));
                let agi = rng.bound_i32(def.agility_eff.max(1));
                let agg = rng.bound_i32(def.aggression_eff.max(1));
                let dec = rng.bound_i32((def.decisions_eff + 2).max(1));
                let dist_ball = (def.slot.dist_m - 0.15).max(0.3);
                let (kind, rva) = if def.slot.dist_m < 1.25 && (bal == 0 || agi == 0) {
                    any_slip = true;
                    (DefenderOutcomeKind::BeatenSlip, "0x1848b2850:L6450 (0x32)")
                } else if dist_ball < 1.5 && agi + agg > dec + bal {
                    any_dummy = true;
                    (DefenderOutcomeKind::BeatenDummy, "0x1848b2850:L6460 (0x8A)")
                } else {
                    (DefenderOutcomeKind::ChasingClose, "0x1848b2850:L6474 (0x55)")
                };
                outcomes.push(DefenderOutcome {
                    defender_id: def.slot.id.clone(), label: def.slot.label.clone(), outcome: kind,
                    foul_kind: None, clip_key: String::new(), outcome_label: kind.label(lang).to_string(), rva_tag: rva.into(),
                });
                continue;
            }
        }

        let foul = if !ctx.attacker_released_ball && def.slot.dist_m <= 3.0 {
            eval_tackle_or_foul(ctx, di, def, (def_tack_r, def_dec_r, def_agg_r, def_str_r), rng)
        } else {
            None
        };

        if let Some(ev) = foul {
            any_tackle = true;
            if ev.had_lunge { had_tackle_lunge = true; }
            if let Some(fk) = ev.foul_kind {
                let is_foul_move = matches!(fk, FoulKind::ShirtPull | FoulKind::Lunge | FoulKind::Push);
                let shrug_roll = rng.bound(100);
                let shrugged = (is_foul_move && ctx.player.eff_bal + ctx.player.eff_str >= 80 && shrug_roll < 48)
                    || (ctx.is_hold_up && shrug_roll < 55);
                let eff_score = ev.score - if is_foul_move { 520 } else { 0 };
                if !shrugged && eff_score > att_contest + ctx.skill_dodge_bonus && eff_score > best_tackle_score {
                    best_tackle_score = eff_score;
                    dispossessing = Some((def.slot.id.clone(), fk));
                }
            }
            let outcome_label = if ev.foul_kind == Some(FoulKind::Push) {
                FoulKind::push_label(lang).to_string()
            } else {
                ev.outcome.label(lang).to_string()
            };
            outcomes.push(DefenderOutcome {
                defender_id: def.slot.id.clone(), label: def.slot.label.clone(), outcome: ev.outcome,
                foul_kind: ev.foul_kind, clip_key: String::new(),
                outcome_label, rva_tag: ev.rva,
            });
        } else {
            let blocks = shortest_angle_deg(def.slot.angle_deg, ctx.exit_angle_deg) <= 22.0 && def.slot.dist_m <= 3.5;
            let (kind, rva) = if blocks {
                (DefenderOutcomeKind::BlockedLane, "0x184782dd0 (15/20deg)")
            } else {
                (DefenderOutcomeKind::ChasingClose, "0x1848b2850 (0x55)")
            };
            outcomes.push(DefenderOutcome {
                defender_id: def.slot.id.clone(), label: def.slot.label.clone(), outcome: kind,
                foul_kind: None, clip_key: String::new(), outcome_label: kind.label(lang).to_string(), rva_tag: rva.into(),
            });
        }
    }

    DefenderPhaseOutput {
        outcomes, any_slip, any_dummy, any_tackle, had_tackle_lunge,
        dispossessing_def_id: dispossessing.as_ref().map(|x| x.0.clone()),
        dispossessing_foul: dispossessing.map(|x| x.1),
    }
}
