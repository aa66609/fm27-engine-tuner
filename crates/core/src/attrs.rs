use crate::lang::Lang;

pub const MIN_ATTR_ID: i32 = 15;
pub const MAX_ATTR_ID: i32 = 68;
pub const MAX_MIX_RULES: usize = 256;
pub const PIVOT_RAW: f64 = 60.0; // UI attribute 12 on FM's 1-100 internal scale (compressing / foot pivot)
pub const PIVOT_TOP_RAW: f64 = 100.0; // UI attribute 20 on FM's 1-100 internal scale (FM 27.2.0 expanding pivot)
pub const ENGINE_MAX_RAW: i32 = 100; // FM 27.2.0 hard upper clamp before Stage-1/Stage-2 (non-foot attrs)

/// FM 27.2.0 verified 54-slot classification for raw upper bounds above `100` (`101..=127`).
///
/// Partitions all 54 modifiable attributes (`15..=68`) with zero gaps and zero overlaps:
/// - [`Cap127Tier::FreshSafeOver100`] (1): `#41 Flair` — halved before adding tactical Creative
///   Freedom, giving a real fresh boost whenever `CF <= 15` while staying safely below the danger ceiling.
/// - [`Cap127Tier::HeadroomRecommended`] (9): `#20, #21, #25, #32, #33, #35, #44, #67, #68` — capped at
///   `100` when fresh, where `101..=127` buffers heavy fatigue and out-of-position penalties.
/// - [`Cap127Tier::AvoidOver100`] (13): `#39, #40, #49, #51, #53, #54, #55, #56, #57, #61, #63, #65, #66` —
///   values over `100` trigger angle/turn/OOP inversions (`#39/#40`), Born Leader loss & shout swings
///   (`#55/#66 >= 102`), 4x quadratic tactical scaling (`#53`), or AI injury/sub threshold shifts (`#63/#65/#66`).
/// - [`Cap127Tier::FlatTopLowBenefit`] (31): remaining modifiable attributes (`15..=68`) that flat-top
///   at `100` on fresh players with little fatigue/OOP headroom payoff.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Cap127Tier {
    FreshSafeOver100,
    HeadroomRecommended,
    FlatTopLowBenefit,
    AvoidOver100,
}

/// Returns the FM 27.2.0 `> 100` cap classification for attribute `id`.
pub fn cap127_tier(id: i32) -> Cap127Tier {
    match id {
        41 => Cap127Tier::FreshSafeOver100,
        20 | 21 | 25 | 32 | 33 | 35 | 44 | 67 | 68 => Cap127Tier::HeadroomRecommended,
        39 | 40 | 49 | 51 | 53 | 54 | 55 | 56 | 57 | 61 | 63 | 65 | 66 => Cap127Tier::AvoidOver100,
        _ => Cap127Tier::FlatTopLowBenefit,
    }
}

/// Returns `true` for the 10 attributes (`#41` + 9 headroom shields) where enabling `hi = 127`
/// is supported and safe in FM 27.2.0.
pub fn supports_headroom_127(id: i32) -> bool {
    matches!(
        cap127_tier(id),
        Cap127Tier::FreshSafeOver100 | Cap127Tier::HeadroomRecommended
    )
}

/// FM 27.2.0 `#41 Flair` inline evaluation at balanced tactical creative freedom (`CF = 10`):
/// `v = min(100, raw / 2 + 25)`, `eff = max(1, (v + 1) / 2)`.
/// Yields `raw=100 => (75, 38)`, `raw=127 => (88, 44)` (`+15.8%`) even at 100% fresh.
pub const fn eval_flair_inline_cf10(raw: i32) -> (i32, i32) {
    let v = raw / 2 + 25;
    let clamped_v = if v > ENGINE_MAX_RAW {
        ENGINE_MAX_RAW
    } else {
        v
    };
    let eff = (clamped_v + 1) / 2;
    (clamped_v, if eff < 1 { 1 } else { eff })
}

/// Number of verified Tier-1b AI tactical direct-read sites for attribute `id` (12 attrs, 22 sites total).
pub fn tier1b_ai_tactical_reads(id: i32) -> u8 {
    match id {
        15 => 1,
        20 => 1,
        22 => 2,
        25 => 4,
        30 => 1,
        37 => 5,
        38 => 1,
        44 => 1,
        53 => 3,
        54 => 1,
        61 => 1,
        67 => 1,
        _ => 0,
    }
}

/// Returns `true` for the 5 attributes read directly by kick-velocity calculations without the
/// standard `<= 100` fresh clamp (`#19, #30, #39, #40, #51`).
pub fn tier1b_kick_velocity_bypass(id: i32) -> bool {
    matches!(id, 19 | 30 | 39 | 40 | 51)
}

/// Returns `true` for the 10 attributes involved in the 11 inlined no-Stage-1 decision gates
/// (dribbling / passing / panic-clear checks).
pub fn has_inlined_no_stage1_gea(id: i32) -> bool {
    matches!(id, 16 | 18 | 22 | 25 | 31 | 38 | 49 | 53 | 61 | 67)
}

/// Returns `true` for the exact 12 AI role-suitability "Avoid" slots where `lo <= -28`
/// (`lo <= -37` even for maxed stars with `hi > 100`) can trigger `u8` wraparound if unisolated.
pub fn is_role_avoid_slot(id: i32) -> bool {
    matches!(
        id,
        16 | 22 | 25 | 35 | 38 | 41 | 44 | 46 | 47 | 52 | 53 | 67
    )
}

/// Returns `true` for the exact 39 slots weighted by FM27's in-match AI role-suitability evaluator.
pub fn is_role_weighted_slot(id: i32) -> bool {
    (MIN_ATTR_ID..=MAX_ATTR_ID).contains(&id)
        && !matches!(
            id,
            23 | 39 | 40 | 42 | 45 | 48 | 50 | 55 | 56 | 59 | 62..=66
        )
}

/// Returns `true` for `#59 Consistency` and `#62 Important Matches`, where negative values (`lo < 0`)
/// corrupt the signed pre-match consistency roll into near-100% severe off-day penalties.
pub fn is_pcg32_negative_hazard(id: i32) -> bool {
    matches!(id, 59 | 62)
}

/// Returns `true` for `#55 Leadership` and `#66 Determination`, which feed the `[97..=101]`
/// Born Leader archetype and touchline shout reaction window (`>= 102` strips Born Leader).
pub fn is_born_leader_window(id: i32) -> bool {
    matches!(id, 55 | 66)
}

/// Returns `true` for attributes that can receive a pre-clamp `+20` match modifier (`#30, #44, #60`).
pub fn has_preclamp_plus20(id: i32) -> bool {
    matches!(id, 30 | 44 | 60)
}

/// Returns `true` for Left Foot (`#39`) and Right Foot (`#40`), the only modifiable slots
/// that bypass FM 27.2.0's `min(val, 100)` upper clamp in both `get_effective_attribute`
/// and `cache_updater`.
pub fn is_foot_attr(id: i32) -> bool {
    id == 39 || id == 40
}

/// Bounds-aware pivot on FM's `1..=100` raw scale:
/// - Expanding non-foot rules (`a > 1.0`) capped at `hi <= 100` anchor at FM 20 (`raw 100`) so
///   they stretch downward without flat-topping FM 16..20.
/// - Expanding rules with `hi > 100` (headroom / Flair over-100), compressing rules (`a <= 1.0`),
///   and foot attributes (`#39/#40`) anchor at FM 12 (`raw 60`) so FM 18/19/20 stay distinct.
pub fn pivot_raw_for_bounds(id: i32, a: f64, hi: i32) -> f64 {
    if a > 1.0 && !is_foot_attr(id) && hi <= ENGINE_MAX_RAW {
        PIVOT_TOP_RAW
    } else {
        PIVOT_RAW
    }
}

/// Display-scale (`1..=20`) anchor corresponding to [`pivot_raw_for_bounds`].
pub fn pivot_fm_for_bounds(id: i32, a: f64, hi: i32) -> i32 {
    if a > 1.0 && !is_foot_attr(id) && hi <= ENGINE_MAX_RAW {
        20
    } else {
        12
    }
}

/// Dual-anchor pivot on FM's `1..=100` raw scale (assumes standard `hi <= 100` cap):
/// - Expanding non-foot rules (`a > 1.0`) anchor at FM 20 (`raw 100`) so they stretch
///   downward into unclamped negative raw values without flat-topping FM 16..20 under
///   FM 27.2.0's `<= 100` match-engine cap.
/// - Compressing rules (`a <= 1.0`) and foot attributes (`#39/#40`) anchor at FM 12 (`raw 60`).
///
/// Continuous at `a == 1.0` (`b = pivot * (1.0 - a) = 0.0` on both branches).
pub fn pivot_raw_for(id: i32, a: f64) -> f64 {
    pivot_raw_for_bounds(id, a, ENGINE_MAX_RAW)
}

/// Display-scale (`1..=20`) anchor corresponding to `pivot_raw_for(id, a)`.
pub fn pivot_fm_for(id: i32, a: f64) -> i32 {
    pivot_fm_for_bounds(id, a, ENGINE_MAX_RAW)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AttrCategory {
    Technical,
    Mental,
    Physical,
    Goalkeeping,
    HiddenFoot,
    Custom,
}

#[derive(Debug, Clone, Copy)]
pub struct AttrMeta {
    pub id: i32,
    pub en: &'static str,
    pub zh_tw: &'static str,
    pub zh_cn: &'static str,
    pub ko: &'static str,
    pub ja: &'static str,
    pub category: AttrCategory,
}

/// All 54 modifiable FM27 attribute IDs (`15..=68`).
/// Slots `0..=14` are locked positional ratings and must never be remapped.
pub const KNOWN_ATTRS: &[AttrMeta] = &[
    // Technical (14)
    AttrMeta { id: 15, en: "Crossing",         zh_tw: "傳中",     zh_cn: "传中",     ko: "크로스",       ja: "クロス",           category: AttrCategory::Technical },
    AttrMeta { id: 16, en: "Dribbling",        zh_tw: "盤帶",     zh_cn: "盘带",     ko: "드리블",       ja: "ドリブル",         category: AttrCategory::Technical },
    AttrMeta { id: 17, en: "Finishing",        zh_tw: "射門",     zh_cn: "射门",     ko: "골 결정력",    ja: "決定力",           category: AttrCategory::Technical },
    AttrMeta { id: 18, en: "Heading",          zh_tw: "頭球",     zh_cn: "头球",     ko: "헤더",         ja: "ヘディング",       category: AttrCategory::Technical },
    AttrMeta { id: 19, en: "Long Shots",       zh_tw: "遠射",     zh_cn: "远射",     ko: "중거리 슛",    ja: "ロングシュート",   category: AttrCategory::Technical },
    AttrMeta { id: 20, en: "Marking",          zh_tw: "盯人",     zh_cn: "盯人",     ko: "일대일 마크",  ja: "マーキング",       category: AttrCategory::Technical },
    AttrMeta { id: 22, en: "Passing",          zh_tw: "傳球",     zh_cn: "传球",     ko: "패스",         ja: "パス",             category: AttrCategory::Technical },
    AttrMeta { id: 23, en: "Penalty Taking",   zh_tw: "罰點球",   zh_cn: "罚点球",   ko: "페널티킥",     ja: "ペナルティーキック", category: AttrCategory::Technical },
    AttrMeta { id: 24, en: "Tackling",         zh_tw: "搶斷",     zh_cn: "抢断",     ko: "태클",         ja: "タックル",         category: AttrCategory::Technical },
    AttrMeta { id: 37, en: "First Touch",      zh_tw: "停球",     zh_cn: "停球",     ko: "퍼스트 터치",  ja: "ファーストタッチ", category: AttrCategory::Technical },
    AttrMeta { id: 38, en: "Technique",        zh_tw: "技術",     zh_cn: "技术",     ko: "개인기",       ja: "テクニック",       category: AttrCategory::Technical },
    AttrMeta { id: 42, en: "Corners",          zh_tw: "角球",     zh_cn: "角球",     ko: "코너킥",       ja: "コーナーキック",   category: AttrCategory::Technical },
    AttrMeta { id: 45, en: "Long Throws",      zh_tw: "界外球",   zh_cn: "界外球",   ko: "장거리 스로인", ja: "ロングスロー",    category: AttrCategory::Technical },
    AttrMeta { id: 50, en: "Free Kick Taking", zh_tw: "任意球",   zh_cn: "任意球",   ko: "프리킥",       ja: "フリーキック",     category: AttrCategory::Technical },
    // Mental (14)
    AttrMeta { id: 21, en: "Off The Ball",     zh_tw: "無球跑動", zh_cn: "无球跑动", ko: "오프 더 볼",   ja: "オフザボール",     category: AttrCategory::Mental },
    AttrMeta { id: 25, en: "Vision",           zh_tw: "視野",     zh_cn: "视野",     ko: "시야",         ja: "視野",             category: AttrCategory::Mental },
    AttrMeta { id: 32, en: "Anticipation",     zh_tw: "預判",     zh_cn: "预判",     ko: "예측력",       ja: "予測力",           category: AttrCategory::Mental },
    AttrMeta { id: 33, en: "Decisions",        zh_tw: "決斷",     zh_cn: "决断",     ko: "판단력",       ja: "判断力",           category: AttrCategory::Mental },
    AttrMeta { id: 35, en: "Positioning",      zh_tw: "防守站位", zh_cn: "防守站位", ko: "수비 위치 선정", ja: "ポジショニング", category: AttrCategory::Mental },
    AttrMeta { id: 41, en: "Flair",            zh_tw: "才華",     zh_cn: "才华",     ko: "천재성",       ja: "直観力",           category: AttrCategory::Mental },
    AttrMeta { id: 43, en: "Teamwork",         zh_tw: "團隊合作", zh_cn: "团队合作", ko: "팀워크",       ja: "チームワーク",     category: AttrCategory::Mental },
    AttrMeta { id: 44, en: "Work Rate",        zh_tw: "工作投入", zh_cn: "工作投入", ko: "활동량",       ja: "運動量",           category: AttrCategory::Mental },
    AttrMeta { id: 55, en: "Leadership",       zh_tw: "領導力",   zh_cn: "领导力",   ko: "리더십",       ja: "リーダーシップ",   category: AttrCategory::Mental },
    AttrMeta { id: 58, en: "Bravery",          zh_tw: "勇敢",     zh_cn: "勇敢",     ko: "대담성",       ja: "度胸",             category: AttrCategory::Mental },
    AttrMeta { id: 60, en: "Aggression",       zh_tw: "侵略性",   zh_cn: "侵略性",   ko: "적극성",       ja: "積極性",           category: AttrCategory::Mental },
    AttrMeta { id: 66, en: "Determination",    zh_tw: "意志力",   zh_cn: "意志力",   ko: "승부욕",       ja: "意志の強さ",       category: AttrCategory::Mental },
    AttrMeta { id: 67, en: "Composure",        zh_tw: "鎮定",     zh_cn: "镇定",     ko: "침착성",       ja: "冷静さ",           category: AttrCategory::Mental },
    AttrMeta { id: 68, en: "Concentration",    zh_tw: "集中",     zh_cn: "集中",     ko: "집중력",       ja: "集中力",           category: AttrCategory::Mental },
    // Physical (8)
    AttrMeta { id: 49, en: "Acceleration",     zh_tw: "爆發力",   zh_cn: "爆发力",   ko: "가속도",       ja: "加速力",           category: AttrCategory::Physical },
    AttrMeta { id: 51, en: "Strength",         zh_tw: "強壯",     zh_cn: "强壮",     ko: "몸싸움",       ja: "強靭さ",           category: AttrCategory::Physical },
    AttrMeta { id: 52, en: "Stamina",          zh_tw: "耐力",     zh_cn: "耐力",     ko: "지구력",       ja: "スタミナ",         category: AttrCategory::Physical },
    AttrMeta { id: 53, en: "Pace",             zh_tw: "速度",     zh_cn: "速度",     ko: "주력",         ja: "スピード",         category: AttrCategory::Physical },
    AttrMeta { id: 54, en: "Jumping Reach",    zh_tw: "彈跳",     zh_cn: "弹跳",     ko: "점프 거리",    ja: "ジャンプ力",       category: AttrCategory::Physical },
    AttrMeta { id: 57, en: "Balance",          zh_tw: "平衡",     zh_cn: "平衡",     ko: "균형 감각",    ja: "バランス",         category: AttrCategory::Physical },
    AttrMeta { id: 61, en: "Agility",          zh_tw: "靈活",     zh_cn: "灵活",     ko: "민첩성",       ja: "俊敏性",           category: AttrCategory::Physical },
    AttrMeta { id: 65, en: "Natural Fitness",  zh_tw: "體質",     zh_cn: "体质",     ko: "타고난 체력",  ja: "基礎体力",         category: AttrCategory::Physical },
    // Goalkeeping (11)
    AttrMeta { id: 26, en: "Handling",         zh_tw: "手控球",   zh_cn: "手控球",   ko: "볼 핸들링",    ja: "ハンドリング",     category: AttrCategory::Goalkeeping },
    AttrMeta { id: 27, en: "Aerial Reach",     zh_tw: "制空範圍", zh_cn: "制空范围", ko: "공중 장악력",  ja: "空中戦での高さ",   category: AttrCategory::Goalkeeping },
    AttrMeta { id: 28, en: "Command Of Area",  zh_tw: "攔截傳中", zh_cn: "拦截传中", ko: "페널티 박스 장악력", ja: "支配力",     category: AttrCategory::Goalkeeping },
    AttrMeta { id: 29, en: "Communication",    zh_tw: "指揮防守", zh_cn: "指挥防守", ko: "수비 조율",    ja: "コミュニケーション力", category: AttrCategory::Goalkeeping },
    AttrMeta { id: 30, en: "Kicking",          zh_tw: "大腳開球", zh_cn: "大脚开球", ko: "골킥",         ja: "キック",           category: AttrCategory::Goalkeeping },
    AttrMeta { id: 31, en: "Throwing",         zh_tw: "手拋球",   zh_cn: "手抛球",   ko: "스로잉",       ja: "スローイング",     category: AttrCategory::Goalkeeping },
    AttrMeta { id: 34, en: "One On Ones",      zh_tw: "一對一",   zh_cn: "一对一",   ko: "일대일 방어",  ja: "1対1",             category: AttrCategory::Goalkeeping },
    AttrMeta { id: 36, en: "Reflexes",         zh_tw: "反應",     zh_cn: "反应",     ko: "반사 신경",    ja: "反射神経",         category: AttrCategory::Goalkeeping },
    AttrMeta { id: 46, en: "Eccentricity",     zh_tw: "意外性",   zh_cn: "意外性",   ko: "기행",         ja: "奇抜さ",           category: AttrCategory::Goalkeeping },
    AttrMeta { id: 47, en: "Rushing Out",      zh_tw: "出擊",     zh_cn: "出击",     ko: "돌진",         ja: "飛び出し",         category: AttrCategory::Goalkeeping },
    AttrMeta { id: 48, en: "Punching",         zh_tw: "擊球",     zh_cn: "击球",     ko: "펀칭 빈도",    ja: "パンチング",       category: AttrCategory::Goalkeeping },
    // Hidden & Feet (7)
    AttrMeta { id: 39, en: "Left Foot",        zh_tw: "左腳",     zh_cn: "左脚",     ko: "왼발",         ja: "左足",             category: AttrCategory::HiddenFoot },
    AttrMeta { id: 40, en: "Right Foot",       zh_tw: "右腳",     zh_cn: "右脚",     ko: "오른발",       ja: "右足",             category: AttrCategory::HiddenFoot },
    AttrMeta { id: 56, en: "Dirtiness",        zh_tw: "骯髒動作", zh_cn: "肮脏动作", ko: "더티 플레이",  ja: "狡猾さ",           category: AttrCategory::HiddenFoot },
    AttrMeta { id: 59, en: "Consistency",      zh_tw: "穩定",     zh_cn: "稳定",     ko: "꾸준함",       ja: "継続性",           category: AttrCategory::HiddenFoot },
    AttrMeta { id: 62, en: "Important Matches",zh_tw: "大賽發揮", zh_cn: "大赛发挥", ko: "중요 경기",    ja: "重要な試合",       category: AttrCategory::HiddenFoot },
    AttrMeta { id: 63, en: "Injury Proneness", zh_tw: "受傷傾向", zh_cn: "受伤倾向", ko: "부상 빈도",    ja: "故障頻発性",       category: AttrCategory::HiddenFoot },
    AttrMeta { id: 64, en: "Versatility",      zh_tw: "多面性",   zh_cn: "多面性",   ko: "다재다능",     ja: "万能性",           category: AttrCategory::HiddenFoot },
];

pub fn attr_meta(id: i32) -> Option<&'static AttrMeta> {
    KNOWN_ATTRS.iter().find(|a| a.id == id)
}

pub fn attr_en(id: i32) -> String {
    attr_meta(id)
        .map(|m| m.en.to_string())
        .unwrap_or_else(|| format!("Attr #{id}"))
}

pub fn attr_name(id: i32, lang: Lang) -> String {
    if let Some(m) = attr_meta(id) {
        match lang {
            Lang::ZhTw => m.zh_tw.to_string(),
            Lang::ZhCn => m.zh_cn.to_string(),
            Lang::En => m.en.to_string(),
            Lang::Ko => m.ko.to_string(),
            Lang::Ja => m.ja.to_string(),
        }
    } else {
        match lang {
            Lang::ZhTw => format!("自訂屬性 #{id}"),
            Lang::ZhCn => format!("自定义属性 #{id}"),
            Lang::En => format!("Attr #{id}"),
            Lang::Ko => format!("사용자 지정 능력치 #{id}"),
            Lang::Ja => format!("カスタム能力値 #{id}"),
        }
    }
}

pub fn attr_matches_query(id: i32, query_lower: &str) -> bool {
    if query_lower.is_empty() || id.to_string().contains(query_lower) {
        return true;
    }
    if let Some(m) = attr_meta(id) {
        m.en.to_lowercase().contains(query_lower)
            || m.zh_tw.to_lowercase().contains(query_lower)
            || m.zh_cn.to_lowercase().contains(query_lower)
            || m.ko.to_lowercase().contains(query_lower)
            || m.ja.to_lowercase().contains(query_lower)
    } else {
        false
    }
}

pub fn attr_category(id: i32) -> AttrCategory {
    attr_meta(id)
        .map(|m| m.category)
        .unwrap_or(AttrCategory::Custom)
}
