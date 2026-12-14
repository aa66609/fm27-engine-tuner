//! Native FM27 `27.2.0` 1vN cone counting (`0x1847ed920`), multi-defender
//! crowd/directional pressure (`0x1847ca480` + `0x1847ede50`), and defender
//! effective attribute profiles.

use fm27_tuner_core::Lang;
use serde::{Deserialize, Serialize};

use super::pcg32::{pick_lang, round_a, shortest_angle_deg};

/// Rear pursuit sector boundary in degrees (matches `0x1847ede50` and radar).
pub const REAR_SECTOR_MIN_DEG: f64 = 110.0;

/// Pitch danger zone controlling pressing radius, escape lanes, and stage lines.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum DangerZone {
    #[default]
    Open,
    TouchlineTrap,
    BoxEdgePocket,
    CounterBreak,
}

impl DangerZone {
    /// All four pitch danger zones in UI display order.
    pub const ALL: [DangerZone; 4] = [
        DangerZone::Open,
        DangerZone::TouchlineTrap,
        DangerZone::BoxEdgePocket,
        DangerZone::CounterBreak,
    ];

    /// Stable snake_case identifier.
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Open => "open",
            Self::TouchlineTrap => "touchline_trap",
            Self::BoxEdgePocket => "box_edge_pocket",
            Self::CounterBreak => "counter_break",
        }
    }

    /// Localized display label in all five supported languages.
    pub const fn label(self, lang: Lang) -> &'static str {
        match self {
            Self::Open => pick_lang(lang, "開闊區域", "开阔区域", "Open Pitch", "오픈 공간", "オープンエリア"),
            Self::TouchlineTrap => pick_lang(lang, "邊線死角", "边线死角", "Touchline Trap", "터치라인 압박", "タッチライン際"),
            Self::BoxEdgePocket => pick_lang(lang, "禁區肋部", "禁区肋部", "Box-Edge Pocket", "박스 모서리", "PA角ポケット"),
            Self::CounterBreak => pick_lang(lang, "反擊空檔", "反击空档", "Counter Break", "역습 공간", "カウンター局面"),
        }
    }
}

/// Tactical role assigned to one defender slot on the 360-degree radar.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum DefenderRole {
    #[default]
    Front,
    Flank,
    RearChase,
    PocketClose,
}

impl DefenderRole {
    /// Localized display label for the defender role.
    pub const fn label(self, lang: Lang) -> &'static str {
        match self {
            Self::Front => pick_lang(lang, "正面堵截", "正面堵截", "Front Block", "정면 차단", "正面ブロック"),
            Self::Flank => pick_lang(lang, "側翼協防", "侧翼协防", "Flank Cover", "측면 커버", "サイドカバー"),
            Self::RearChase => pick_lang(lang, "後方回追", "后方回追", "Rear Chase", "후방 추격", "後方チェイス"),
            Self::PocketClose => pick_lang(lang, "禁區貼防", "禁区贴防", "Pocket Close", "박스 밀착", "PA密着マーク"),
        }
    }
}

/// Defender attribute/aggression preset class.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum DefenderProfileKind {
    #[default]
    Average,
    Elite,
    AggressiveSlider,
}

impl DefenderProfileKind {
    /// Localized display label for the defender profile preset.
    pub const fn label(self, lang: Lang) -> &'static str {
        match self {
            Self::Average => pick_lang(lang, "普通防守者", "普通防守者", "Average Defender", "일반 수비수", "標準DF"),
            Self::Elite => pick_lang(lang, "頂級中衛", "顶级中卫", "Elite Stopper", "최정상 수비수", "トップDF"),
            Self::AggressiveSlider => pick_lang(lang, "飛身滑鏟型", "飞身滑铲型", "Aggressive Tackler", "과감한 슬라이딩형", "激しいスライダー"),
        }
    }
}

/// Configurable defender placement on the 360-degree radar.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DefenderSlot {
    pub id: String,
    pub label: String,
    pub angle_deg: f64,
    pub dist_m: f64,
    pub closing_speed: f64,
    pub role: DefenderRole,
    pub profile: DefenderProfileKind,
    pub approach_delay_sec: Option<f64>,
}

/// Resolved effective attributes and rear-sector state for one defender.
#[derive(Debug, Clone, PartialEq)]
pub struct DefenderEffective {
    pub slot: DefenderSlot,
    pub marking_eff: i32,
    pub tackling_eff: i32,
    pub decisions_eff: i32,
    pub aggression_eff: i32,
    pub balance_eff: i32,
    pub agility_eff: i32,
    pub pace_eff: i32,
    pub strength_eff: i32,
    pub dirtiness_eff: i32,
    pub has_pm_dt: bool,
    pub has_pm_nd: bool,
    pub is_rear: bool,
}

/// Output of `compute_multi_defender_pressure` (`0x1847ca480` + `0x1847ede50`).
#[derive(Debug, Clone, PartialEq)]
pub struct MultiDefenderPressure {
    pub sorted: Vec<DefenderSlot>,
    pub crowd_pressure: i32,
    pub raw_pressure_sum: i32,
    pub close_dir_pressure: i32,
    pub opps_within_radius: usize,
    pub opps_in_front_wedge: usize,
    pub rear_chasers: usize,
    pub close_tacklers: usize,
    pub nearest_dist: f64,
    pub narrow_veto_primary: bool,
    pub all_lanes_blocked: bool,
    pub open_lanes: usize,
    pub cone_opps_10m: usize,
    pub cone_opps_20m: usize,
}

fn defender_tech_eff(disp: i32) -> i32 {
    let raw = (disp * 5).clamp(1, 100);
    let comp = (raw * 60) / 100 + 40;
    ((comp + 1) / 2).max(1)
}

/// Builds effective match-engine attributes for one defender slot.
pub fn build_defender_effective(slot: &DefenderSlot) -> DefenderEffective {
    let (m, t, dec, agg, bal, agi, pace, strg, dirt, dt, nd) = match slot.profile {
        DefenderProfileKind::Average => (12, 12, 12, 11, 12, 12, 12, 12, 9, false, false),
        DefenderProfileKind::Elite => (17, 17, 16, 14, 16, 15, 16, 16, 10, false, true),
        DefenderProfileKind::AggressiveSlider => (13, 14, 10, 18, 13, 13, 13, 15, 17, true, false),
    };
    let is_rear = slot.angle_deg.abs() >= REAR_SECTOR_MIN_DEG || slot.role == DefenderRole::RearChase;
    DefenderEffective {
        slot: slot.clone(),
        marking_eff: defender_tech_eff(m),
        tackling_eff: defender_tech_eff(t),
        decisions_eff: defender_tech_eff(dec),
        aggression_eff: defender_tech_eff(agg),
        balance_eff: defender_tech_eff(bal),
        agility_eff: defender_tech_eff(agi),
        pace_eff: defender_tech_eff(pace),
        strength_eff: defender_tech_eff(strg),
        dirtiness_eff: defender_tech_eff(dirt),
        has_pm_dt: dt,
        has_pm_nd: nd,
        is_rear,
    }
}

/// Exact FM27 opponent cone counter (`0x1847ed920`), including `< 2.0m` angular widening.
pub fn count_opps_in_cone(
    opps_sorted: &[DefenderSlot],
    heading_deg: f64,
    range_m: f64,
    max_count: i32,
    exclude_id: Option<&str>,
    half_angle_deg: f64,
) -> usize {
    let half_angle = if half_angle_deg < 0.0 { 30.0 } else { half_angle_deg };
    let eff_range = range_m.max(2.0);
    let mut count = 0usize;

    for opp in opps_sorted {
        if opp.dist_m > eff_range {
            break;
        }
        if exclude_id == Some(opp.id.as_str()) {
            continue;
        }
        let ang = shortest_angle_deg(opp.angle_deg, heading_deg);
        let mut inside = ang <= half_angle;
        if !inside && opp.dist_m < 2.0 && ang <= 59.0 {
            let widened = half_angle + f64::from(round_a((2.0 - opp.dist_m) * (60.0 - half_angle) * 0.5));
            inside = ang < widened;
        }
        if inside {
            count += 1;
            if max_count >= 0 && count as i32 > max_count {
                break;
            }
        }
    }
    count
}

fn count_open_escape_lanes(sorted: &[DefenderSlot], exit_angle_deg: f64, r15: f64, r20: f64) -> usize {
    let mut open = 0usize;
    for off in [0.0, -30.0, 30.0, -55.0, 55.0] {
        let h = exit_angle_deg + off;
        let b15 = count_opps_in_cone(sorted, h, r15, 0, None, 15.0) > 0;
        let b20 = count_opps_in_cone(sorted, h, r20, 0, None, 20.0) > 0;
        if !b15 && !b20 {
            open += 1;
        }
    }
    open
}

/// Exact FM27 crowd pressure (`0x1847ca480`), `< 6m` directional pressure (`0x1847ede50`),
/// 15/20-degree narrow cone vetoes, and 45-degree cone opponent counts.
pub fn compute_multi_defender_pressure(
    defenders: &[DefenderSlot],
    exit_angle_deg: f64,
    danger_zone: DangerZone,
) -> MultiDefenderPressure {
    let mut sorted = defenders.to_vec();
    sorted.sort_by(|a, b| a.dist_m.total_cmp(&b.dist_m));
    let press_radius = match danger_zone {
        DangerZone::BoxEdgePocket => 7.5,
        DangerZone::TouchlineTrap => 8.5,
        DangerZone::Open | DangerZone::CounterBreak => 10.0,
    };

    let (mut sum, mut max_contrib, mut close_dir_pressure) = (0i32, 0i32, 0i32);
    let mut nearest_dist = f64::INFINITY;
    let (mut opps_within_radius, mut opps_in_front_wedge, mut rear_chasers, mut close_tacklers) =
        (0usize, 0usize, 0usize, 0usize);

    for d in &sorted {
        nearest_dist = nearest_dist.min(d.dist_m);
        if d.dist_m <= press_radius {
            opps_within_radius += 1;
            let ang_face = shortest_angle_deg(d.angle_deg, 0.0);
            if ang_face < 45.0 || (ang_face <= 89.0 && d.dist_m <= ((90.0 - ang_face) / 45.0) * press_radius) {
                opps_in_front_wedge += 1;
            }
        }
        let is_rear = d.angle_deg.abs() >= REAR_SECTOR_MIN_DEG || d.role == DefenderRole::RearChase;
        if is_rear {
            rear_chasers += 1;
        }
        if d.dist_m <= 3.2 {
            close_tacklers += 1;
        }
        if d.dist_m < 12.0 {
            let r = 12.0 - d.dist_m;
            let contrib = ((r * r * 10.0) / 12.0).trunc() as i32;
            sum += contrib;
            max_contrib = max_contrib.max(contrib);
        }
        if d.dist_m < 6.0 {
            let r6 = 6.0 - d.dist_m;
            let w = if is_rear { 5.0 } else { 8.0 };
            close_dir_pressure += (((r6 * r6) / 6.0) * w).trunc() as i32;
        }
    }

    let mut crowd_pressure = if nearest_dist > 1.0 && nearest_dist.is_finite() {
        ((f64::from(sum) / nearest_dist).trunc() as i32).max((sum + 1) / 2)
    } else {
        sum
    };
    if crowd_pressure > max_contrib {
        crowd_pressure -= (crowd_pressure - max_contrib) / 2;
    }

    let r15 = (2.5 * 1.1_f64).max(2.0);
    let r20 = (2.5 + 2.0_f64).min(6.0).max(2.0);
    let narrow_15 = count_opps_in_cone(&sorted, exit_angle_deg, r15, 0, None, 15.0) > 0;
    let narrow_20 = count_opps_in_cone(&sorted, exit_angle_deg, r20, 0, None, 20.0) > 0;
    let open_lanes = count_open_escape_lanes(&sorted, exit_angle_deg, r15, r20);

    MultiDefenderPressure {
        cone_opps_10m: count_opps_in_cone(&sorted, exit_angle_deg, 10.0, -1, None, 45.0),
        cone_opps_20m: count_opps_in_cone(&sorted, exit_angle_deg, 20.0, -1, None, 45.0),
        sorted,
        crowd_pressure,
        raw_pressure_sum: sum,
        close_dir_pressure,
        opps_within_radius,
        opps_in_front_wedge,
        rear_chasers,
        close_tacklers,
        nearest_dist,
        narrow_veto_primary: narrow_15 || narrow_20,
        all_lanes_blocked: open_lanes == 0,
        open_lanes,
    }
}
