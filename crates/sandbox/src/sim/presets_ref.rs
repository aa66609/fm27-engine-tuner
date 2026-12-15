//! Verified 18 FM27 `27.2.0` Player Traits (PPMs), 13 RVA provenance notes,
//! and native cooldown / skill beat weight tables in all 5 languages.

use fm27_tuner_core::Lang;
use serde::{Deserialize, Serialize};

use super::pcg32::LocText;

/// Fidelity tag distinguishing native `game_plugin.dll` formulas from sandbox supplements.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RvaFidelity {
    Native,
    Supplement,
}

/// Verified 64-bit Player Preferred Move (PPM) metadata entry.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SandboxPpmDef {
    pub code: &'static str,
    pub bit: u32,
    pub tier: u8,
    pub label: LocText,
    pub effect: LocText,
    pub rva: &'static str,
}

impl SandboxPpmDef {
    /// Bitmask `1u64 << self.bit`.
    #[inline]
    pub const fn mask(&self) -> u64 {
        1u64 << self.bit
    }

    /// Localized trait name in `lang`.
    #[inline]
    pub const fn label_for(&self, lang: Lang) -> &'static str {
        self.label.get(lang)
    }

    /// Localized gameplay effect description in `lang`.
    #[inline]
    pub const fn effect_for(&self, lang: Lang) -> &'static str {
        self.effect.get(lang)
    }
}

/// Reverse-engineering provenance note displayed in the sandbox dossier.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RvaReferenceNote {
    pub topic: LocText,
    pub rva: &'static str,
    pub fidelity: RvaFidelity,
}

impl RvaReferenceNote {
    /// Localized topic summary in `lang`.
    #[inline]
    pub const fn topic_for(&self, lang: Lang) -> &'static str {
        self.topic.get(lang)
    }
}

/// Skill beat weight for action simulation codes (`0x26..=0x2E`).
#[inline]
pub const fn skill_beat_weight(sim_code: u8) -> i32 {
    match sim_code {
        0x26 | 0x2c => 1,
        0x2d => 3,
        0x2e => 5,
        0x28 => 6,
        _ => 1,
    }
}

/// Verified `.sxdata 0x18530c0c0` cooldown ticks (4Hz) for action codes `0x26..=0x2E`.
#[inline]
pub const fn skill_cooldown_ticks(sim_code: u8) -> u32 {
    match sim_code {
        0x26 | 0x28 | 0x2c | 0x2d | 0x2e => 4,
        0x27 | 0x29 | 0x2a | 0x2b => 2,
        _ => 0,
    }
}

const fn ppm(
    code: &'static str,
    bit: u32,
    tier: u8,
    label: LocText,
    effect: LocText,
    rva: &'static str,
) -> SandboxPpmDef {
    SandboxPpmDef { code, bit, tier, label, effect, rva }
}

const fn note(topic: LocText, rva: &'static str, fidelity: RvaFidelity) -> RvaReferenceNote {
    RvaReferenceNote { topic, rva, fidelity }
}

/// All 18 verified FM27 `27.2.0` PPM definitions (9 Tier-1 + 9 Tier-2).
pub const SANDBOX_PPM_DEFS: [SandboxPpmDef; 18] = [
    ppm("PMtt", 35, 1,
        LocText::new("嘗試花哨動作", "尝试花哨动作", "Tries Tricks", "현란한 개인기를 자주 시도", "トリックプレイを試みる"),
        LocText::new("eff_flair 直接 +15（25..50），解鎖 RARE 進階分母 1/6 並大幅降低插花腳門檻",
            "eff_flair 直接 +15（25..50），解锁 RARE 升级分母 1/6 并大幅降低插花脚门槛",
            "Adds +15 eff_flair (25..50), unlocks 1/6 RARE denominator, and lowers Rabona threshold",
            "eff_flair +15(25..50), RARE 1/6 분모 해금, 라보나 임계값 대폭 완화",
            "eff_flair +15（25..50）、RARE分母1/6解放、ラボーナ閾値を大幅に緩和"),
        "0x1800351b0 / 0x18000cf80"),
    ppm("PMok", 23, 1,
        LocText::new("嘗試倒勾球", "尝试倒勾球", "Attempts Overhead Kicks", "오버헤드킥을 시도", "オーバーヘッドキックを試みる"),
        LocText::new("16m 內直接繞過 Flair>5 檢查，100% 通過基礎倒掛金鉤閘門",
            "16m 内直接绕过 Flair>5 检查，100% 通过基础倒挂金钩闸门",
            "Bypasses the Flair>5 gate inside 16m for overhead kick attempts",
            "16m 이내에서 천재성>5 조건을 우회하여 오버헤드킥 기본 게이트 통과",
            "16m以内で直観力>5判定を回避し、オーバーヘッド基本ゲートを通過"),
        "0x1848e2ed0"),
    ppm("PMoo", 14, 1,
        LocText::new("用外腳背", "用外脚背", "Uses Outside Of Foot", "아웃프론트킥 선호", "アウトサイドキックを使う"),
        LocText::new("外腳背長傳門檻由 20+r 降至 10+r，弧線射門門檻由 25 降至 10",
            "外脚背长传门槛由 20+r 降至 10+r，弧线射门门槛由 25 降至 10",
            "Lowers Trivela long-pass threshold from 20+r to 10+r and curler threshold from 25 to 10",
            "아웃프론트 롱패스 임계값을 20+r에서 10+r로, 감아차기 임계값을 25에서 10으로 완화",
            "アウトサイド長距離パスの閾値を20+rから10+rへ、カーブシュートを25から10へ緩和"),
        "0x1847aeb90 / 0x18000abb0"),
    ppm("PMpo", 27, 1,
        LocText::new("趟球變向加速過人", "趟球变向加速过人", "Knocks Ball Past Opponent", "공을 차놓고 상대를 제치는 것을 선호", "ボールを相手裏に蹴り出して抜く"),
        LocText::new("1vN 盤帶突破評分直接 +3，提升抗壓推進意願",
            "1vN 盘带突破评分直接 +3，提升抗压推进意愿",
            "Adds +3 to 1vN dribble candidate score for aggressive take-ons",
            "1vN 드리블 돌파 점수 +3 가산으로 압박 돌파 의지 상승",
            "1vNドリブル突破スコアに+3加算し、プレッシャー下での仕掛けを強化"),
        "0x184782dd0:L1740"),
    ppm("PMro", 51, 1,
        LocText::new("經常帶球", "经常带球", "Runs With Ball Often", "공을 자주 드리블", "ドリブル多め"),
        LocText::new("盤帶評分 +3 並享 1.25× 乘數加成，顯著壓低被迫出球傾向",
            "盘带评分 +3 并享 1.25× 乘数加成，显著压低被迫出球倾向",
            "Adds +3 score and 1.25x dribble multiplier while lowering forced pass bias",
            "드리블 점수 +3 및 1.25배 배율 보너스, 압박 시 패스 회피 성향 감소",
            "ドリブル評価+3と1.25倍乗数を付与し、強制パス傾向を大幅に低減"),
        "0x184782dd0 / 0x1847876d9"),
    ppm("PMbr", 52, 1,
        LocText::new("很少帶球", "很少带球", "Runs With Ball Rarely", "드리블을 자제", "ドリブル控えめ"),
        LocText::new("盤帶效用強制 0.75× 懲罰，遇壓優先選擇出球",
            "盘带效用强制 0.75× 惩罚，遇压优先选择出球",
            "Applies 0.75x dribble penalty and prioritizes escape passes under pressure",
            "드리블 효용 0.75배 페널티 적용, 압박 시 패스 탈출 우선",
            "ドリブル効用に0.75倍ペナルティ、プレッシャー下ではパス回避を優先"),
        "0x184787060:L329"),
    ppm("PMBM", 46, 1,
        LocText::new("喜歡連續過多人", "喜欢连续过多人", "Likes To Beat Opponent Repeatedly", "상대를 여러 차례 속이는 것을 선호", "積極的に勝負を仕掛ける"),
        LocText::new("10m 錐形內鎖定對手時追加 +2 突破意願加成",
            "10m 锥形内锁定对手时追加 +2 突破意愿加成",
            "Adds +2 take-on willingness when opponents enter the 10m forward cone",
            "10m 전방 콘 내 상대 포착 시 돌파 의지 +2 추가",
            "10m前方コーン内に相手がいる際の突破意欲に+2加算"),
        "0x184782dd0:L1746"),
    ppm("PMdt", 37, 1,
        LocText::new("經常飛身滑鏟", "经常飞身滑铲", "Dives Into Tackles", "태클을 과감히 시도", "スライディング多め"),
        LocText::new("防守方鏟斷緊迫度 +1 並跳過冷靜收腳抑制，滑鏟頻率大增",
            "防守方铲断紧迫度 +1 并跳过冷静收脚抑制，滑铲频率大增",
            "Adds +1 tackle urgency and bypasses cautious dive suppression",
            "수비 태클 긴박도 +1 및 신중한 자제 억제 우회로 슬라이딩 급증",
            "守備タックル緊急度+1、慎重抑制を回避してスライディング頻度が急増"),
        "0x18495dbc0 / 0x1801645fc"),
    ppm("PMnd", 38, 1,
        LocText::new("不輕易放鏟", "不轻易放铲", "Does Not Dive Into Tackles", "태클을 자제", "スライディング控えめ"),
        LocText::new("防守方緊迫度 -1，侵略性不足時強制取消放鏟位元",
            "防守方紧迫度 -1，侵略性不足时强制取消放铲标志位",
            "Reduces tackle urgency by -1 and clears slide bit when aggression is low",
            "수비 긴박도 -1, 적극성 부족 시 슬라이딩 비트 강제 해제",
            "守備緊急度-1、積極性不足時はスライディング許可ビットを強制解除"),
        "0x18495dbc0 / 0x1848e64d4"),
    ppm("PMst", 26, 2,
        LocText::new("放慢比賽節奏", "放慢比赛节奏", "Stops Play", "경기 템포를 늦춤", "プレイを止めて間を作る"),
        LocText::new("包夾下提升 0x29 護球定點停球傾向，降低冒險直衝",
            "包夹下提升 0x29 护球定点停球倾向，降低冒险直冲",
            "Raises 0x29 hold-up ball tendency when surrounded instead of forcing carries",
            "포위 시 0x29 볼 키핑 성향을 높여 무리한 돌파를 줄임",
            "包囲時に0x29ボールキープ傾向を高め、無理な突進を抑制"),
        "0x184778350"),
    ppm("PMdb", 30, 2,
        LocText::new("長時間控球", "长时间控球", "Dwells On Ball", "공을 오래 소유", "ボールを長く持つ"),
        LocText::new("高壓下持續護球控球，顯著提高 HOLD_UP (8) 護球傾向",
            "高压下持续护球控球，显著提高 HOLD_UP (8) 护球倾向",
            "Dwells on the ball under pressure and raises HOLD_UP (8) shielding tendency",
            "고압박 상황에서 공을 오래 소유하며 HOLD_UP(8) 볼 키핑 성향 상승",
            "高圧下でボールを長く保持し、HOLD_UP(8)キープ傾向を上昇"),
        "0x184778350"),
    ppm("PMbg", 18, 2,
        LocText::new("背身拿球", "背身拿球", "Plays With Back To Goal", "골대를 등지고 플레이", "ゴールに背を向けてプレイ"),
        LocText::new("禁區死角與多人夾擊時顯著提高 HOLD_UP (8) 護球機率",
            "禁区死角与多人夹击时显著提高 HOLD_UP (8) 护球概率",
            "Significantly increases HOLD_UP (8) shielding probability in tight pockets",
            "박스 모서리 및 다중 포위 시 HOLD_UP(8) 등지기 키핑 확률 대폭 상승",
            "PA際や複数包囲時にHOLD_UP(8)の背負いキープ確率を大幅に上昇"),
        "0x184778350"),
    ppm("PMaw", 34, 2,
        LocText::new("避免使用逆足", "避免使用逆足", "Avoids Using Weaker Foot", "약발 사용을 기피", "逆足の使用を避ける"),
        LocText::new("側翼逆足傳中與外腳背轉移時增加插花腳與外腳背觸發條件",
            "侧翼逆足传中与外脚背转移时增加插花脚与外脚背触发条件",
            "Encourages Rabona crosses and outside-foot switches from weak-foot angles",
            "측면 약발 각도에서 라보나 크로스 및 아웃프론트 전환 빈도 증가",
            "サイドの逆足角度でラボーナクロスやアウトサイド展開の条件を促進"),
        "0x18000abb0"),
    ppm("PMcb", 11, 2,
        LocText::new("善用弧線球", "善用弧线球", "Curls Ball", "공을 감아 참", "カーブをかけて蹴る"),
        LocText::new("與用外腳背協同強化弧線外腳背與精巧轉移傾向",
            "与用外脚背协同强化弧线外脚背与精巧转移倾向",
            "Synergizes with outside-foot trait to reinforce curved passes and shots",
            "아웃프론트 특성과 시너지를 이루어 감아차기·커브 패스 성향 강화",
            "アウトサイド特性と連動し、カーブパスやシュート傾向を強化"),
        "0x18000abb0"),
    ppm("PMlk", 21, 2,
        LocText::new("喜歡挑射門將", "喜欢挑射门将", "Likes To Lob Keeper", "골키퍼 키를 넘기는 슛 선호", "ループシュートを好む"),
        LocText::new("單刀推進遇逼近時偏向精巧挑球處理",
            "单刀推进遇逼近时偏向精巧挑球处理",
            "Biases one-on-one finishing decisions toward delicate lobs",
            "일대일 돌파 상황에서 정교한 로빙 처리 선호",
            "1対1の局面で繊細なループ処理を好む"),
        "0x18000abb0"),
    ppm("PMft", 42, 2,
        LocText::new("嘗試一腳觸球射門", "尝试一脚触球射门", "Tries First Time Shots", "논스톱 슛을 시도", "ダイレクトシュートを試みる"),
        LocText::new("高空球與快攻接應時提高第一時間凌空與倒鉤出腳意願",
            "高空球与快攻接应时提高第一时间凌空与倒钩出脚意愿",
            "Increases first-time volley and acrobatic overhead attempt eagerness",
            "공중볼 및 역습 연결 시 논스톱 발리·오버헤드 시도 의지 상승",
            "浮き球や速攻時にダイレクトボレー・オーバーヘッドの意欲が上昇"),
        "0x1848e2ed0"),
    ppm("PMss", 6, 2,
        LocText::new("喜歡短傳配合", "喜欢短传配合", "Plays Short Simple Passes", "짧고 간결한 패스 선호", "シンプルにショートパス"),
        LocText::new("遭遇 1v2/1v3 高壓時加速觸發安全短傳擺脫 (PASS_ESCAPE)",
            "遭遇 1v2/1v3 高压时加速触发安全短传摆脱 (PASS_ESCAPE)",
            "Accelerates safe PASS_ESCAPE release under 1v2/1v3 crowd pressure",
            "1v2/1v3 압박 시 안전한 짧은 탈출 패스(PASS_ESCAPE) 발동 가속",
            "1v2/1v3の包囲下で安全なショートパス回避（PASS_ESCAPE）を加速"),
        "0x1847cca80"),
    ppm("PMkb", 7, 2,
        LocText::new("嘗試致命直塞球", "尝试致命直塞球", "Tries Killer Balls Often", "킬패스를 자주 시도", "キラーパスを頻繁に狙う"),
        LocText::new("高壓逼搶時提高出球偏置，優先尋找穿透直塞擺脫",
            "高压逼抢时提高出球偏置，优先寻找穿透直塞摆脱",
            "Raises pass-release bias under pressure to seek incisive through-balls",
            "압박 시 패스 탈출 성향을 높여 침투 킬패스를 우선 탐색",
            "プレス時にパス回避傾向を高め、スルーパスでの打開を優先"),
        "0x1847cca80"),
];

/// Verified reverse-engineering reference notes for the sandbox dossier.
pub const RVA_REFERENCE_NOTES: [RvaReferenceNote; 13] = [
    note(LocText::new("對手錐形計數與 <2m 近距寬化", "对手锥形计数与 <2m 近距宽化", "Opponent cone counter & <2m close widening", "상대 콘 카운터 및 <2m 근거리 확장", "相手コーン計測と<2m近距離拡張"),
        "0x1847ed920", RvaFidelity::Native),
    note(LocText::new("12m 二次人群壓力與 d0>1 阻尼", "12m 二次人群压力与 d0>1 阻尼", "12m quadratic crowd pressure & d0>1 damping", "12m 이차 밀집 압박 및 d0>1 감쇠", "12m二次密集プレッシャーとd0>1減衰"),
        "0x1847ca480", RvaFidelity::Native),
    note(LocText::new("15°/20° 通道否決、45° 計數 -2N 與 /(K+1)", "15°/20° 通道否决、45° 计数 -2N 与 /(K+1)", "15/20-deg lane veto, 45-deg -2N, and /(K+1) divisor", "15°/20° 경로 거부, 45° -2N 및 /(K+1) 분모", "15°/20°レーン拒否・45°-2N・/(K+1)除算"),
        "0x184782dd0 / 0x184788200 / 0x184786c3e", RvaFidelity::Native),
    note(LocText::new("逼搶被迫傳球三次壓力上限 PREFER_PASS", "逼抢被迫传球三次压力上限 PREFER_PASS", "Cubic press ceiling & forced PREFER_PASS release", "3차 압박 상한 및 강제 PREFER_PASS 전환", "3次プレッシャー上限と強制PREFER_PASS"),
        "0x1847ede50 / 0x1847cca80", RvaFidelity::Native),
    note(LocText::new("花式觸發、分層 (BASIC/FLAIR/RARE) 與 0x2F 轉身", "花式触发、分层 (BASIC/FLAIR/RARE) 与 0x2F 转身", "Skill trigger, BASIC/FLAIR/RARE ladder & 0x2F turn", "개인기 발동, BASIC/FLAIR/RARE 계층 및 0x2F 턴", "スキル発動・BASIC/FLAIR/RARE階層と0x2Fターン"),
        "0x18000cf80 / 0x1800351b0", RvaFidelity::Native),
    note(LocText::new("插花腳、倒掛金鉤與外腳背特技檢定", "插花脚、倒挂金钩与外脚背特技检定", "Rabona, overhead kick & Trivela special kick gates", "라보나·오버헤드킥·아웃프론트 특수 킥 판정", "ラボーナ・オーバーヘッド・アウトサイド特殊キック判定"),
        "0x18000abb0 / 0x1848e2ed0 / 0x1847aeb90", RvaFidelity::Native),
    note(LocText::new("16-D Motion-Matcher (MAD、1/sum(w)、flag22=0x40)", "16-D Motion-Matcher (MAD、1/sum(w)、flag22=0x40)", "16-D Motion-Matcher (MAD, 1/sum(w), flag22=0x40)", "16-D 모션 매처 (MAD, 1/sum(w), flag22=0x40)", "16次元モーションマッチャー（MAD・1/sum(w)・flag22=0x40）"),
        "0x180847c10 / 0x180846f20 / 0x1808455b0 / 0x180846670", RvaFidelity::Native),
    note(LocText::new("單一受害者晃倒 (0x32) 與撲空 (0x8A)", "单一受害者晃倒 (0x32) 与扑空 (0x8A)", "Single-victim ankle-breaker (0x32) & dummy (0x8A)", "단일 수비수 미끄러짐(0x32) 및 헛발질(0x8A)", "単一対象スリップ（0x32）とフェイント空振り（0x8A）"),
        "0x1848b2850 (+0x18530be10)", RvaFidelity::Native),
    note(LocText::new("後方回追拉衣錐形 (90-60d)、滑鏟/站搶與雙腳飛鏟", "后方回追拉衣锥形 (90-60d)、滑铲/站抢与双脚飞铲", "Rear shirt-pull cone (90-60d), slide/stand & lunge tackles", "후방 유니폼 잡아당김 콘(90-60d), 슬라이딩·스탠딩·양발 태클", "後方シャツ掴みコーン（90-60d）・スライディング・両足タックル"),
        "0x180170a30 / 0x180164fe0 / 0x180164420 / 0x1848e35e0", RvaFidelity::Native),
    note(LocText::new("原版上限明星三檔開賽前閘門 (+0xF68 CA / +0xF4C PA / +0xF66 聲望)", "原版上限明星三档开赛前闸门 (+0xF68 CA / +0xF4C PA / +0xF66 声望)", "Vanilla Cap pre-match star gate (+0xF68 CA / +0xF4C PA / +0xF66 Rep)", "기본 상한 스타 3단계 경기 전 게이트 (+0xF68 CA / +0xF4C PA / +0xF66 명성)", "通常上限スター3段階試合前ゲート（+0xF68 CA / +0xF4C PA / +0xF66 評価）"),
        "0x184596750 (GAME_MATCH_BUILDER::vt[20])", RvaFidelity::Native),
    note(LocText::new("突破上限無狀態 eff_flair (+0x2280) 與 Flair_rolled (+0x1E68 ≤105)", "突破上限无状态 eff_flair (+0x2280) 与 Flair_rolled (+0x1E68 ≤105)", "Beyond Cap stateless eff_flair (+0x2280) & Flair_rolled (+0x1E68 <=105)", "상한 돌파 무상태 eff_flair (+0x2280) 및 Flair_rolled (+0x1E68 <=105)", "上限突破ステートレス eff_flair (+0x2280) と Flair_rolled (+0x1E68 <=105)"),
        "0x184838fc0 (PRESSING::vt[1]) + 0x1845cbaf0 (COMMENTARY::vt[4])", RvaFidelity::Native),
    note(LocText::new("外場球員 0x29 護球與隊友傳球通道空檔機率", "外场球员 0x29 护球与队友传球通道空档概率", "Outfield 0x29 hold-up & open pass-lane probability", "필드 플레이어 0x29 볼 키핑 및 패스 레인 개방 확률", "フィールド選手0x29キープとパスコース開放確率"),
        "0x184778350 / 0x18478a550", RvaFidelity::Supplement),
    note(LocText::new("防守者屬性預設與進攻方向進度映射", "防守者属性预设与进攻方向进度映射", "Defender profile presets & goal-progress heading map", "수비수 프로필 프리셋 및 전진 방향 가중치", "DFプロフィールと前進方向プログレス係数"),
        "1vN pocket boundary", RvaFidelity::Supplement),
];
