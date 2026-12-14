//! Built-in 7 player presets and 8 1vN / special-kick scenario presets
//! covering all 4 `DangerZone` values and 5-language localization.

use fm27_tuner_core::Lang;
use serde::{Deserialize, Serialize};

use super::pcg32::{LocText, pick_lang};
use super::player_eval::{PlayerGender, SandboxPlayerProfile};
use super::pressure::{DangerZone, DefenderProfileKind, DefenderRole, DefenderSlot};

pub use super::presets_ref::{
    RVA_REFERENCE_NOTES, RvaFidelity, RvaReferenceNote, SANDBOX_PPM_DEFS, SandboxPpmDef,
    skill_beat_weight, skill_cooldown_ticks,
};

/// Active duel scenario mode.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum ScenarioMode {
    #[default]
    DribbleDuel,
    RabonaCross,
    OverheadShot,
    TrivelaPass,
}

/// Complete configurable 1vN / special-kick scenario passed into simulation and choreography.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SandboxScenarioConfig {
    pub preset_id: String,
    pub mode: ScenarioMode,
    pub carry_speed: f64,
    pub exit_angle_deg: f64,
    pub ball_height_m: f64,
    pub ball_in_speed: f64,
    pub danger_zone: DangerZone,
    pub approach_sec: f64,
    pub defenders: Vec<DefenderSlot>,
}

/// Localized built-in player preset descriptor.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SandboxPlayerPreset {
    pub id: &'static str,
    pub label: LocText,
    pub subtitle: LocText,
    pub profile: SandboxPlayerProfile,
}

impl SandboxPlayerPreset {
    /// Localized preset title.
    pub const fn label_for(&self, lang: Lang) -> &'static str {
        self.label.get(lang)
    }

    /// Localized preset subtitle.
    pub const fn subtitle_for(&self, lang: Lang) -> &'static str {
        self.subtitle.get(lang)
    }
}

/// Localized built-in scenario preset descriptor.
#[derive(Debug, Clone, PartialEq)]
pub struct SandboxScenarioPreset {
    pub id: &'static str,
    pub label: LocText,
    pub subtitle: LocText,
    pub badge: LocText,
    pub scenario: SandboxScenarioConfig,
}

impl SandboxScenarioPreset {
    /// Localized scenario title.
    pub const fn label_for(&self, lang: Lang) -> &'static str {
        self.label.get(lang)
    }

    /// Localized scenario subtitle.
    pub const fn subtitle_for(&self, lang: Lang) -> &'static str {
        self.subtitle.get(lang)
    }

    /// Localized compact scenario badge.
    pub const fn badge_for(&self, lang: Lang) -> &'static str {
        self.badge.get(lang)
    }
}

fn bit(b: u32) -> u64 {
    1u64 << b
}

fn make_profile(
    name: &str,
    is_gk: bool,
    attrs: [u8; 12],
    ca: u16,
    rep: u16,
    cf: u8,
    ppm_mask: u64,
) -> SandboxPlayerProfile {
    SandboxPlayerProfile {
        name: name.to_string(),
        gender: PlayerGender::Male,
        is_goalkeeper: is_gk,
        uid: None,
        flair: attrs[0],
        dribbling: attrs[1],
        technique: attrs[2],
        first_touch: attrs[3],
        decisions: attrs[4],
        vision: attrs[5],
        passing: attrs[6],
        composure: attrs[7],
        balance: attrs[8],
        agility: attrs[9],
        pace: attrs[10],
        strength: attrs[11],
        baseline_attr: 12,
        ca,
        pa: ca,
        reputation: rep,
        creative_freedom: cf,
        ppm_mask,
    }
}

fn make_def(
    id: &str,
    label: &str,
    angle_deg: f64,
    dist_m: f64,
    closing_speed: f64,
    role: DefenderRole,
    profile: DefenderProfileKind,
) -> DefenderSlot {
    DefenderSlot {
        id: id.to_string(),
        label: label.to_string(),
        angle_deg,
        dist_m,
        closing_speed,
        role,
        profile,
        approach_delay_sec: None,
    }
}

/// Returns all 7 verified built-in player presets with localized display names.
pub fn player_presets(lang: Lang) -> Vec<SandboxPlayerPreset> {
    vec![
        SandboxPlayerPreset {
            id: "low_ability_hero",
            label: LocText::new("低能力英雄測試 (CA 70 / F4 / D4)", "低能力英雄测试 (CA 70 / F4 / D4)", "Low-CA Hero Test (CA 70 / F4 / D4)", "저CA 히어로 테스트 (CA 70 / F4 / D4)", "低CAヒーロー検証 (CA 70 / F4 / D4)"),
            subtitle: LocText::new("CA 70 · 才華 4 / 盤帶 4 / 技術 4 · 驗證英雄模式無視能力超越三星超巨", "CA 70 · 才华 4 / 盘带 4 / 技术 4 · 验证英雄模式无视能力超越三星超巨", "CA 70 · Flair 4 / Dribbling 4 / Technique 4 · verifies Hero Mode bypasses ability gates", "CA 70 · 천재성 4 / 드리블 4 / 개인기 4 · 히어로 모드의 능력치 무시 검증", "CA 70・直観力4/ドリブル4/テクニック4・ヒーローモードの能力無視を検証"),
            profile: make_profile(pick_lang(lang, "低能力英雄測試員 (CA70)", "低能力英雄测试员 (CA70)", "Low-CA Hero Test (CA70)", "저CA 히어로 (CA70)", "低CAヒーロー (CA70)"), false, [4, 4, 4, 4, 8, 7, 7, 7, 8, 8, 9, 0], 70, 2000, 10, 0),
        },
        SandboxPlayerPreset {
            id: "avg",
            label: LocText::new("普通球員 (非明星 0%)", "普通球员 (非明星 0%)", "Average Player (Non-Star 0%)", "일반 선수 (비스타 0%)", "標準選手 (非スター 0%)"),
            subtitle: LocText::new("F10/D10/T10 · CA 110 · 不觸發任何檔位（零干擾對照）", "F10/D10/T10 · CA 110 · 不触发任何档位（零干扰对照）", "F10/D10/T10 · CA 110 · triggers no star tier (zero-interference control)", "F10/D10/T10 · CA 110 · 스타 등급 미적용 (무간섭 대조군)", "F10/D10/T10・CA 110・スター段階対象外（無干渉対照）"),
            profile: make_profile(pick_lang(lang, "普通球員 (F10/D10/T10)", "普通球员 (F10/D10/T10)", "Average Player (F10/D10/T10)", "일반 선수 (F10/D10/T10)", "標準選手 (F10/D10/T10)"), false, [10, 10, 10, 10, 11, 10, 11, 11, 11, 11, 12, 0], 110, 4500, 11, 0),
        },
        SandboxPlayerPreset {
            id: "winger",
            label: LocText::new("一星達標邊鋒 (F16/T15)", "一星达标边锋 (F16/T15)", "1-Star Winger (F16/T15)", "1성 윙어 (F16/T15)", "星1ウィンガー (F16/T15)"),
            subtitle: LocText::new("CA 148 / 聲望 6800 · 命中一星檔（不賦 PMtt，突破上限 eff 45）", "CA 148 / 声望 6800 · 命中一星档（不赋 PMtt，突破上限 eff 45）", "CA 148 / Rep 6800 · hits 1-Star tier (no Tries Tricks, Beyond Cap eff 45)", "CA 148 / 명성 6800 · 1성 등급 해당 (PMtt 미부여, 상한 돌파 eff 45)", "CA 148 / 評価6800・星1対象（PMttなし・上限突破 eff 45）"),
            profile: make_profile(pick_lang(lang, "一星達標邊鋒 (F16/D16/T15)", "一星达标边锋 (F16/D16/T15)", "1-Star Winger (F16/D16/T15)", "1성 윙어 (F16/D16/T15)", "星1ウィンガー (F16/D16/T15)"), false, [16, 16, 15, 15, 13, 14, 14, 14, 15, 16, 16, 0], 148, 6800, 14, bit(51) | bit(27)),
        },
        SandboxPlayerPreset {
            id: "elite_dribbler",
            label: LocText::new("二星頂級盤帶 (F17/T16)", "二星顶级盘带 (F17/T16)", "2-Star Elite Dribbler (F17/T16)", "2성 최정상 드리블러 (F17/T16)", "星2トップドリブラー (F17/T16)"),
            subtitle: LocText::new("CA 164 / 聲望 7600 · 命中二星檔（PMtt+PMoo，突破上限 eff 65）", "CA 164 / 声望 7600 · 命中二星档（PMtt+PMoo，突破上限 eff 65）", "CA 164 / Rep 7600 · hits 2-Star tier (Tries Tricks + Uses Outside Of Foot, Beyond Cap eff 65)", "CA 164 / 명성 7600 · 2성 등급 해당 (PMtt+PMoo, 상한 돌파 eff 65)", "CA 164 / 評価7600・星2対象（PMtt+PMoo・上限突破 eff 65）"),
            profile: make_profile(pick_lang(lang, "二星頂級盤帶手 (F17/D18/T16)", "二星顶级盘带手 (F17/D18/T16)", "2-Star Dribbler (F17/D18/T16)", "2성 드리블러 (F17/D18/T16)", "星2ドリブラー (F17/D18/T16)"), false, [17, 18, 16, 17, 15, 16, 16, 16, 16, 17, 17, 0], 164, 7600, 15, bit(27)),
        },
        SandboxPlayerPreset {
            id: "fenomeno",
            label: LocText::new("三星超巨爆點 (F19/CA192)", "三星超巨爆点 (F19/CA192)", "3-Star Explosive Striker (F19/CA192)", "3성 폭발형 슈퍼스타 (F19/CA192)", "星3爆発型スーパースター (F19/CA192)"),
            subtitle: LocText::new("原版無 PMtt 的爆發型前鋒 · 三星檔（原版上限與突破上限皆顯著爆發）", "原版无 PMtt 的爆发型前锋 · 三星档（原版上限与突破上限皆显著爆发）", "No vanilla Tries Tricks striker · 3-Star tier (strong gains in Vanilla Cap & Beyond Cap)", "기본 PMtt 미보유 공격수 · 3성 등급 (기본 상한·상한 돌파 모두 대폭 상승)", "標準PMttなしの怪物FW・星3対象（通常上限・上限突破とも大きく上昇）"),
            profile: make_profile(pick_lang(lang, "三星超巨爆點 (F19/D20/T19)", "三星超巨爆点 (F19/D20/T19)", "3-Star Fenomeno (F19/D20/T19)", "3성 페노메노 (F19/D20/T19)", "星3フェノーメノ (F19/D20/T19)"), false, [19, 20, 19, 18, 16, 16, 15, 18, 18, 19, 20, 19], 192, 9500, 16, bit(27) | bit(46) | bit(51)),
        },
        SandboxPlayerPreset {
            id: "superstar",
            label: LocText::new("三星滿配巨星 (F20+PMtt)", "三星满配巨星 (F20+PMtt)", "3-Star Maxed Superstar (F20+Tricks)", "3성 풀스펙 슈퍼스타 (F20+PMtt)", "星3完全体スーパースター (F20+PMtt)"),
            subtitle: LocText::new("滿配花式超巨 · 原版上限受 50 截斷，突破上限直達 eff 90", "满配花式超巨 · 原版上限受 50 截断，突破上限直达 eff 90", "Maxed flair superstar · Vanilla Cap hits 50 ceiling, Beyond Cap lifts to eff 90", "풀스펙 개인기 슈퍼스타 · 기본 상한 50 제한, 상한 돌파로 eff 90 도달", "最大構成のスター・通常上限50の壁を上限突破でeff 90へ解放"),
            profile: make_profile(pick_lang(lang, "三星滿配超巨 (F20/D19/T19)", "三星满配超巨 (F20/D19/T19)", "3-Star Superstar (F20/D19/T19)", "3성 슈퍼스타 (F20/D19/T19)", "星3スーパースター (F20/D19/T19)"), false, [20, 19, 19, 19, 16, 18, 18, 18, 17, 19, 17, 17], 188, 9200, 18, bit(35) | bit(23) | bit(14)),
        },
        SandboxPlayerPreset {
            id: "gk_sweeper",
            label: LocText::new("門將排除對照 (GK F18)", "门将排除对照 (GK F18)", "GK Exclusion Control (GK F18)", "골키퍼 제외 대조군 (GK F18)", "GK除外対照 (GK F18)"),
            subtitle: LocText::new("CA 175 / 才華 18 門將 · buf[0]≥15 硬性排除（0% 觸發驗證）", "CA 175 / 才华 18 门将 · buf[0]≥15 硬性排除（0% 触发验证）", "CA 175 / Flair 18 GK · hard-excluded by buf[0]>=15 (0% trigger check)", "CA 175 / 천재성 18 GK · buf[0]>=15 하드 제외 (0% 발동 검증)", "CA 175 / 直観力18 GK・buf[0]>=15で厳格除外（0%検証）"),
            profile: make_profile(pick_lang(lang, "門將對照組 (GK F18/CA175)", "门将对照组 (GK F18/CA175)", "GK Control (GK F18/CA175)", "GK 대조군 (GK F18/CA175)", "GK対照群 (GK F18/CA175)"), true, [18, 14, 18, 17, 16, 16, 17, 17, 16, 16, 13, 0], 175, 8500, 15, 0),
        },
    ]
}

/// Finds a built-in player preset by ID, falling back to `superstar`.
pub fn player_preset_by_id(id: &str, lang: Lang) -> SandboxPlayerPreset {
    let all = player_presets(lang);
    all.iter().find(|p| p.id == id).cloned().unwrap_or_else(|| all[5].clone())
}

/// Returns all 8 verified scenario presets covering all 4 `DangerZone` values.
pub fn scenario_presets(lang: Lang) -> Vec<SandboxScenarioPreset> {
    let d_front_cb = pick_lang(lang, "正面中衛", "正面中卫", "Front CB", "정면 센터백", "正面CB");
    let d_rear_fb = pick_lang(lang, "回追後衛", "回追后卫", "Chasing FB", "추격 수비수", "追走DF");
    let d_flank_fb = pick_lang(lang, "邊衛封堵", "边卫封堵", "Flank FB", "측면 풀백", "サイドバック");
    let d_front_blk = pick_lang(lang, "正面堵截", "正面堵截", "Front Block", "정면 차단", "正面ブロック");
    let d_left_cov = pick_lang(lang, "左翼協防", "左翼协防", "Left Cover", "좌측 커버", "左カバー");
    let d_rear_prs = pick_lang(lang, "後方追搶", "后方追抢", "Rear Press", "후방 압박", "後方プレス");
    let d_tight_cb = pick_lang(lang, "貼身中衛", "贴身中卫", "Tight CB", "밀착 센터백", "密着CB");
    let d_mid_prs = pick_lang(lang, "中場壓迫", "中场压迫", "Midfield Press", "미드필더 압박", "中盤プレス");

    vec![
        SandboxScenarioPreset {
            id: "1v1_front",
            label: LocText::new("1v1 正面突破", "1v1 正面突破", "1v1 Frontal Take-On", "1v1 정면 돌파", "1v1 正面突破"),
            subtitle: LocText::new("中路帶球正面遭遇單一防守者，經典 0x18000cf80 過人對決（1.20m 可晃倒）", "中路带球正面遭遇单一防守者，经典 0x18000cf80 过人对决（1.20m 可晃倒）", "Central carry into a single marker; classic 0x18000cf80 take-on (1.20m ankle-breaker range)", "중앙 드리블 정면 1v1 대결 (0x18000cf80, 1.20m 미끄러짐 구간)", "中央ドリブルでの1対1正面対決（0x18000cf80・1.20mスリップ圏内）"),
            badge: LocText::new("1v1", "1v1", "1v1", "1v1", "1v1"),
            scenario: SandboxScenarioConfig {
                preset_id: "1v1_front".into(), mode: ScenarioMode::DribbleDuel,
                carry_speed: 4.2, exit_angle_deg: 25.0, ball_height_m: 0.12, ball_in_speed: 3.8,
                danger_zone: DangerZone::Open, approach_sec: 0.85,
                defenders: vec![make_def("def1", d_front_cb, 0.0, 1.2, 3.4, DefenderRole::Front, DefenderProfileKind::Average)],
            },
        },
        SandboxScenarioPreset {
            id: "1v1_rear_chase",
            label: LocText::new("1v1 後追單刀逼近", "1v1 后追单刀逼近", "1v1 Rear-Chase Break", "1v1 후방 추격 역습", "1v1 後方チェイス速攻"),
            subtitle: LocText::new("反擊高速單刀被後方回追逼近，高才華急扣擺脫對抗拉衣與滑鏟", "反击高速单刀被后方回追逼近，高才华急扣摆脱对抗拉衣与滑铲", "High-speed breakaway chased from behind; sharp chop evasion vs shirt-pull & slide tackle", "고속 역습 후방 추격 대결: 급제동 회피 vs 유니폼 잡아당김·슬라이딩", "高速カウンターの後方追走：急切り返し回避 vs シャツ掴み・スライディング"),
            badge: LocText::new("後追", "后追", "Chase", "추격", "追走"),
            scenario: SandboxScenarioConfig {
                preset_id: "1v1_rear_chase".into(), mode: ScenarioMode::DribbleDuel,
                carry_speed: 6.4, exit_angle_deg: 8.0, ball_height_m: 0.12, ball_in_speed: 5.8,
                danger_zone: DangerZone::CounterBreak, approach_sec: 0.85,
                defenders: vec![make_def("def1", d_rear_fb, 170.0, 1.05, 5.9, DefenderRole::RearChase, DefenderProfileKind::AggressiveSlider)],
            },
        },
        SandboxScenarioPreset {
            id: "1v1_wing_cut",
            label: LocText::new("1v1 邊路高速急停", "1v1 边路高速急停", "1v1 Wing Cut-In", "1v1 측면 급정지 컷인", "1v1 サイド急停止"),
            subtitle: LocText::new("高速邊路內切急變向（高 RootPosDir 成本，原版 RARE 極易降級）", "高速边路内切急变向（高 RootPosDir 成本，原版 RARE 极易降级）", "High-speed flank cut-in with sharp turn (high RootPosDir cost, heavy vanilla RARE demotion)", "측면 고속 컷인 급선회 (RootPosDir 비용 상승으로 기본 RARE 강등 빈발)", "サイド高速カットイン急旋回（RootPosDir高負荷・標準RARE降格多発）"),
            badge: LocText::new("邊路", "边路", "Wing", "측면", "サイド"),
            scenario: SandboxScenarioConfig {
                preset_id: "1v1_wing_cut".into(), mode: ScenarioMode::DribbleDuel,
                carry_speed: 5.8, exit_angle_deg: -65.0, ball_height_m: 0.14, ball_in_speed: 5.2,
                danger_zone: DangerZone::TouchlineTrap, approach_sec: 0.85,
                defenders: vec![make_def("def1", d_flank_fb, 26.0, 1.4, 4.8, DefenderRole::Flank, DefenderProfileKind::Elite)],
            },
        },
        SandboxScenarioPreset {
            id: "1v2_front_rear",
            label: LocText::new("1v2 正面＋後追包夾", "1v2 正面+后追包夹", "1v2 Front Block + Rear Chase", "1v2 정면+후방 협공", "1v2 正面＋後方包囲"),
            subtitle: LocText::new("雙人前後夾擊（K=2 除 3、人群壓力飆升、拉衣／出球／過人角力）", "双人前后夹击（K=2 除 3、人群压力飙升、拉衣/出球/过人角力）", "Front-and-rear double team (/(K+1)=/3 divisor, rising crowd pressure, pass vs take-on)", "전후방 이중 압박 (K=2 분모 3, 밀집 압박 급증, 탈출 패스 vs 돌파)", "前後2人挟み撃ち（K=2除算3・密集圧急増・パス回避と突破のせめぎ合い）"),
            badge: LocText::new("1v2", "1v2", "1v2", "1v2", "1v2"),
            scenario: SandboxScenarioConfig {
                preset_id: "1v2_front_rear".into(), mode: ScenarioMode::DribbleDuel,
                carry_speed: 4.8, exit_angle_deg: 35.0, ball_height_m: 0.12, ball_in_speed: 4.4,
                danger_zone: DangerZone::Open, approach_sec: 0.85,
                defenders: vec![
                    make_def("def1", d_front_blk, -10.0, 1.22, 3.6, DefenderRole::Front, DefenderProfileKind::Elite),
                    make_def("def2", d_rear_fb, 165.0, 1.1, 5.4, DefenderRole::RearChase, DefenderProfileKind::AggressiveSlider),
                ],
            },
        },
        SandboxScenarioPreset {
            id: "1v3_danger_pocket",
            label: LocText::new("1v3 禁區三人合圍", "1v3 禁区三人合围", "1v3 Box-Edge Triple Surround", "1v3 박스 3인 포위", "1v3 PA角3人包囲"),
            subtitle: LocText::new("三人貼身鎖死通道（K=3 除 4、逼搶過載觸發護球與擺脫出球）", "三人贴身锁死通道（K=3 除 4、逼抢过载触发护球与摆脱出球）", "Three tight markers sealing lanes (/(K+1)=/4, high pressure triggers HOLD_UP / PASS_ESCAPE)", "3인 밀착 포위로 경로 봉쇄 (K=3 분모 4, 볼 키핑·탈출 패스 발동)", "3人密着で進路封鎖（K=3除算4・プレッシャー過負荷でキープ・回避パス）"),
            badge: LocText::new("1v3", "1v3", "1v3", "1v3", "1v3"),
            scenario: SandboxScenarioConfig {
                preset_id: "1v3_danger_pocket".into(), mode: ScenarioMode::DribbleDuel,
                carry_speed: 3.0, exit_angle_deg: 15.0, ball_height_m: 0.12, ball_in_speed: 2.8,
                danger_zone: DangerZone::BoxEdgePocket, approach_sec: 0.85,
                defenders: vec![
                    make_def("def1", d_front_cb, 0.0, 1.3, 3.2, DefenderRole::PocketClose, DefenderProfileKind::Elite),
                    make_def("def2", d_left_cov, -52.0, 1.35, 3.8, DefenderRole::Flank, DefenderProfileKind::Average),
                    make_def("def3", d_rear_prs, 145.0, 1.15, 4.8, DefenderRole::RearChase, DefenderProfileKind::AggressiveSlider),
                ],
            },
        },
        SandboxScenarioPreset {
            id: "rabona_cross",
            label: LocText::new("逆足插花腳傳中", "逆足插花脚传中", "Weak-Foot Rabona Cross", "약발 라보나 크로스", "逆足ラボーナクロス"),
            subtitle: LocText::new("0x18000abb0 逆足邊線傳中檢定（PMtt 大幅拉低 65+10 vs 85+15 門檻）", "0x18000abb0 逆足边线传中检定（PMtt 大幅拉低 65+10 vs 85+15 门槛）", "0x18000abb0 touchline Rabona check (Tries Tricks lowers roll from 85+15 to 65+10)", "0x18000abb0 측면 라보나 크로스 판정 (PMtt로 임계값 85+15 -> 65+10 완화)", "0x18000abb0 サイド際ラボーナ判定（PMttで閾値85+15から65+10へ低下）"),
            badge: LocText::new("插花腳", "插花脚", "Rabona", "라보나", "ラボーナ"),
            scenario: SandboxScenarioConfig {
                preset_id: "rabona_cross".into(), mode: ScenarioMode::RabonaCross,
                carry_speed: 3.6, exit_angle_deg: 75.0, ball_height_m: 0.12, ball_in_speed: 4.2,
                danger_zone: DangerZone::TouchlineTrap, approach_sec: 0.85,
                defenders: vec![make_def("def1", d_flank_fb, 34.0, 1.9, 3.5, DefenderRole::Flank, DefenderProfileKind::Average)],
            },
        },
        SandboxScenarioPreset {
            id: "overhead_shot",
            label: LocText::new("背門高空倒掛", "背门高空倒挂", "Aerial Overhead Kick", "등진 오버헤드 킥", "浮き球オーバーヘッド"),
            subtitle: LocText::new("0x1848e2ed0 背門高空來球（1.75m）檢定（PMok + 才華距離門檻）", "0x1848e2ed0 背门高空来球（1.75m）检定（PMok + 才华距离门槛）", "0x1848e2ed0 1.75m aerial delivery check (Attempts Overhead Kicks + Flair distance gate)", "0x1848e2ed0 1.75m 고공볼 오버헤드 판정 (PMok + 천재성 거리 임계값)", "0x1848e2ed0 1.75m浮き球オーバーヘッド判定（PMok＋直観力距離ゲート）"),
            badge: LocText::new("倒鉤", "倒钩", "Overhead", "오버헤드", "オーバーヘッド"),
            scenario: SandboxScenarioConfig {
                preset_id: "overhead_shot".into(), mode: ScenarioMode::OverheadShot,
                carry_speed: 1.4, exit_angle_deg: 180.0, ball_height_m: 1.75, ball_in_speed: 9.5,
                danger_zone: DangerZone::BoxEdgePocket, approach_sec: 0.8,
                defenders: vec![make_def("def1", d_tight_cb, 18.0, 1.7, 2.4, DefenderRole::PocketClose, DefenderProfileKind::Elite)],
            },
        },
        SandboxScenarioPreset {
            id: "trivela_pass",
            label: LocText::new("25m 外腳背斜傳", "25m 外脚背斜传", "25m Trivela Diagonal Pass", "25m 아웃프론트 패스", "25m アウトサイドパス"),
            subtitle: LocText::new("0x1847aeb90 長距離外腳背直塞（PMoo 將門檻由 20+r 降至 10+r）", "0x1847aeb90 长距离外脚背直塞（PMoo 将门槛由 20+r 降至 10+r）", "0x1847aeb90 long outside-foot pass check (Uses Outside Of Foot lowers gate from 20+r to 10+r)", "0x1847aeb90 장거리 아웃프론트 패스 판정 (PMoo로 20+r -> 10+r 완화)", "0x1847aeb90 長距離アウトサイドパス判定（PMooで20+rから10+rへ低下）"),
            badge: LocText::new("外腳背", "外脚背", "Trivela", "아웃프론트", "アウトサイド"),
            scenario: SandboxScenarioConfig {
                preset_id: "trivela_pass".into(), mode: ScenarioMode::TrivelaPass,
                carry_speed: 3.8, exit_angle_deg: 40.0, ball_height_m: 0.12, ball_in_speed: 4.5,
                danger_zone: DangerZone::Open, approach_sec: 0.85,
                defenders: vec![make_def("def1", d_mid_prs, -22.0, 2.2, 3.2, DefenderRole::Front, DefenderProfileKind::Average)],
            },
        },
    ]
}

/// Finds a built-in scenario preset by ID, falling back to `1v1_front`.
pub fn scenario_preset_by_id(id: &str, lang: Lang) -> SandboxScenarioPreset {
    let all = scenario_presets(lang);
    all.iter().find(|s| s.id == id).cloned().unwrap_or_else(|| all[0].clone())
}
