//! Decided product vocabulary shared by the core messages and the desktop GUI.
//!
//! One place for every user-facing product name (Star Boost, its modes and tiers, Hero Mode
//! states and presets, player traits, mechanics, scope, deploy and plugin wording). Config
//! keywords (`plan_a`, `steady`, `PMtt`, ...) are identifiers and never come from here; this
//! module only names them for people.
//!
//! Game terms follow each language's own Football Manager 27 edition (string table of the
//! game's language data). FM has no Traditional Chinese edition, so `zh-TW` writes the
//! Simplified Chinese game terms in Traditional characters (才华 → 才華, 球员习惯 → 球員習慣).

use crate::hero_mode::{
    HERO_PPM_PMBM, HERO_PPM_PMOK, HERO_PPM_PMOO, HERO_PPM_PMPO, HERO_PPM_PMRO, HERO_PPM_PMTT,
    HERO_ZONE_CLUTCH75, HERO_ZONE_CROWD_1VN, HERO_ZONE_TRAILING, HeroMode, HeroPresetKind,
};
use crate::star_flair::{StarFlairMode, StarTier};
use crate::{Lang, MatchScope};

#[inline]
fn pick(
    lang: Lang,
    zh_tw: &'static str,
    zh_cn: &'static str,
    en: &'static str,
    ko: &'static str,
    ja: &'static str,
) -> &'static str {
    match lang {
        Lang::ZhTw => zh_tw,
        Lang::ZhCn => zh_cn,
        Lang::En => en,
        Lang::Ko => ko,
        Lang::Ja => ja,
    }
}

/// Feature name of the Star tiers, "Star Boost" (`star_flair_*` in `levers.cfg`). Not the
/// Flair attribute, which keeps its game name ([`GameTerm::Flair`]).
pub fn star_flair_feature_name(lang: Lang) -> &'static str {
    pick(lang, "明星加成", "明星加成", "Star Boost", "스타 부스트", "スターブースト")
}

/// The Star Boost modes the interface offers, in display order.
/// `plan_b2` and `plan_b1` are config-only (diagnostics) and never shown.
pub const STAR_FLAIR_UI_MODES: [StarFlairMode; 3] =
    [StarFlairMode::Off, StarFlairMode::PlanA, StarFlairMode::PlanBAuto];

/// Display name of a Star Boost mode; `None` for the config-only modes.
pub fn star_flair_mode_name(mode: StarFlairMode, lang: Lang) -> Option<&'static str> {
    match mode {
        StarFlairMode::Off => Some(pick(lang, "關閉", "关闭", "Off", "끄기", "オフ")),
        StarFlairMode::PlanA => Some(pick(lang, "原版上限", "原版上限", "Vanilla Cap", "기본 상한", "通常上限")),
        StarFlairMode::PlanBAuto => Some(pick(lang, "突破上限", "突破上限", "Beyond Cap", "상한 돌파", "上限突破")),
        StarFlairMode::PlanB2Pressing | StarFlairMode::PlanB1Commentary => None,
    }
}

/// Star tier name without the badge (`一星`, `1-Star`); `None` for [`StarTier::None`].
pub fn star_tier_name(tier: StarTier, lang: Lang) -> Option<&'static str> {
    match tier {
        StarTier::None => None,
        StarTier::T1 => Some(pick(lang, "一星", "一星", "1-Star", "1성", "星1")),
        StarTier::T2 => Some(pick(lang, "二星", "二星", "2-Star", "2성", "星2")),
        StarTier::T3 => Some(pick(lang, "三星", "三星", "3-Star", "3성", "星3")),
    }
}

/// Star tier label with its badge (`★ 一星`, `★★ 2-Star`); `None` for [`StarTier::None`].
pub fn star_tier_label(tier: StarTier, lang: Lang) -> Option<&'static str> {
    match tier {
        StarTier::None => None,
        StarTier::T1 => Some(pick(lang, "★ 一星", "★ 一星", "★ 1-Star", "★ 1성", "★ 星1")),
        StarTier::T2 => Some(pick(lang, "★★ 二星", "★★ 二星", "★★ 2-Star", "★★ 2성", "★★ 星2")),
        StarTier::T3 => Some(pick(lang, "★★★ 三星", "★★★ 三星", "★★★ 3-Star", "★★★ 3성", "★★★ 星3")),
    }
}

/// Display name of a Hero Mode state (`hero_mode off|observe|on`).
pub fn hero_mode_name(mode: HeroMode, lang: Lang) -> &'static str {
    match mode {
        HeroMode::Off => pick(lang, "關閉", "关闭", "Off", "끄기", "オフ"),
        HeroMode::Observe => pick(lang, "僅記日誌", "仅记日志", "Log Only", "로그만", "ログのみ"),
        HeroMode::On => pick(lang, "開啟", "开启", "On", "켜기", "オン"),
    }
}

/// Display name of a Hero preset (keywords `steady|showman|overload` stay unchanged).
pub fn hero_preset_name(preset: HeroPresetKind, lang: Lang) -> &'static str {
    match preset {
        HeroPresetKind::Steady => pick(lang, "輕度", "轻度", "Subtle", "절제", "控えめ"),
        HeroPresetKind::Showman => pick(lang, "炫技", "炫技", "Showman", "쇼맨", "ショーマン"),
        HeroPresetKind::Overload => pick(lang, "全開", "全开", "All-Out", "최대", "全開"),
    }
}

/// The six match-safe player traits the tuner can grant. User-facing text names them with
/// [`player_trait_name`]; the `PMxx` codes are config tokens only.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum PlayerTrait {
    /// `PMtt`
    TriesTricks,
    /// `PMoo`
    UsesOutsideOfFoot,
    /// `PMok`
    AttemptsOverheadKicks,
    /// `PMpo`
    KnocksBallPastOpponent,
    /// `PMBM`
    LikesToBeatOpponentRepeatedly,
    /// `PMro`
    RunsWithBallOften,
}

impl PlayerTrait {
    pub const ALL: [PlayerTrait; 6] = [
        PlayerTrait::TriesTricks,
        PlayerTrait::UsesOutsideOfFoot,
        PlayerTrait::AttemptsOverheadKicks,
        PlayerTrait::KnocksBallPastOpponent,
        PlayerTrait::LikesToBeatOpponentRepeatedly,
        PlayerTrait::RunsWithBallOften,
    ];

    /// Bit of this trait in the 64-bit player-trait mask (`playing_data + 0xE88`).
    pub fn bit(self) -> u64 {
        match self {
            Self::TriesTricks => HERO_PPM_PMTT,
            Self::UsesOutsideOfFoot => HERO_PPM_PMOO,
            Self::AttemptsOverheadKicks => HERO_PPM_PMOK,
            Self::KnocksBallPastOpponent => HERO_PPM_PMPO,
            Self::LikesToBeatOpponentRepeatedly => HERO_PPM_PMBM,
            Self::RunsWithBallOften => HERO_PPM_PMRO,
        }
    }
}

/// Player-trait name as the game shows it in each language.
pub fn player_trait_name(t: PlayerTrait, lang: Lang) -> &'static str {
    // zh-TW: the Simplified game term written in Traditional characters.
    match t {
        PlayerTrait::TriesTricks => pick(lang, "嘗試花哨動作", "尝试花哨动作", "Tries Tricks", "현란한 개인기를 자주 시도", "トリックプレイを試みる"),
        PlayerTrait::UsesOutsideOfFoot => pick(lang, "用外腳背", "用外脚背", "Uses Outside Of Foot", "아웃프론트킥 선호", "アウトサイドキックを使う"),
        PlayerTrait::AttemptsOverheadKicks => pick(lang, "嘗試倒勾球", "尝试倒勾球", "Attempts Overhead Kicks", "오버헤드킥을 시도", "オーバーヘッドキックを試みる"),
        PlayerTrait::KnocksBallPastOpponent => pick(lang, "趟球變向加速過人", "趟球变向加速过人", "Knocks Ball Past Opponent", "공을 차놓고 상대를 제치는 것을 선호", "ボールを相手裏に蹴り出して抜く"),
        PlayerTrait::LikesToBeatOpponentRepeatedly => pick(lang, "喜歡連續過多人", "喜欢连续过多人", "Likes To Beat Opponent Repeatedly", "상대를 여러 차례 속이는 것을 선호", "積極的に勝負を仕掛ける"),
        PlayerTrait::RunsWithBallOften => pick(lang, "經常帶球", "经常带球", "Runs With Ball Often", "공을 자주 드리블", "ドリブル多め"),
    }
}

/// Product names of the Star / Hero mechanics.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Mechanic {
    /// `Flair_rolled`, the per-match Flair value.
    LiveFlair,
    /// Raw Flair attribute.
    BaseFlair,
    /// Star `flair_floor` / Hero `raw_flair` (0–100).
    BaseFlairFloor,
    /// Star `plan_b_eff_flair` (0–100; vanilla cap 50 on this scale).
    LiveFlairTarget,
    /// Hero `salt_lock`.
    RareBoost,
    /// Hero `rare_prob_pct` (target upgrade rate shown to users).
    RareRate,
    /// Hero Zone.
    ClutchBoost,
}

impl Mechanic {
    pub const ALL: [Mechanic; 7] = [
        Mechanic::LiveFlair,
        Mechanic::BaseFlair,
        Mechanic::BaseFlairFloor,
        Mechanic::LiveFlairTarget,
        Mechanic::RareBoost,
        Mechanic::RareRate,
        Mechanic::ClutchBoost,
    ];
}

pub fn mechanic_name(m: Mechanic, lang: Lang) -> &'static str {
    match m {
        Mechanic::LiveFlair => pick(lang, "才華臨場值", "才华临场值", "Live Flair", "경기 중 천재성", "試合中直観力"),
        Mechanic::BaseFlair => pick(lang, "基礎才華", "基础才华", "Base Flair", "기본 천재성", "基礎直観力"),
        Mechanic::BaseFlairFloor => pick(lang, "基礎才華下限", "基础才华下限", "Base Flair Floor", "기본 천재성 하한", "基礎直観力下限"),
        Mechanic::LiveFlairTarget => pick(lang, "場上才華目標", "场上才华目标", "Live Flair Target", "경기 중 천재성 목표", "試合中直観力目標"),
        Mechanic::RareBoost => pick(lang, "稀有花式突破", "稀有花式突破", "Rare Boost", "희귀 기술 부스트", "レア技ブースト"),
        Mechanic::RareRate => pick(lang, "稀有升級率", "稀有升级率", "Rare Rate", "희귀 승격률", "レア技昇格率"),
        Mechanic::ClutchBoost => pick(lang, "關鍵爆發", "关键爆发", "Clutch Boost", "클러치 발동", "クラッチ発動"),
    }
}

/// The three Clutch Boost triggers (`zone=trailing,clutch75,crowd_1vn`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ClutchTrigger {
    Trailing,
    Clutch75,
    Crowd,
}

impl ClutchTrigger {
    pub const ALL: [ClutchTrigger; 3] =
        [ClutchTrigger::Trailing, ClutchTrigger::Clutch75, ClutchTrigger::Crowd];

    /// Bit of this trigger in the Hero `zone_mask`.
    pub fn bit(self) -> u8 {
        match self {
            Self::Trailing => HERO_ZONE_TRAILING,
            Self::Clutch75 => HERO_ZONE_CLUTCH75,
            Self::Crowd => HERO_ZONE_CROWD_1VN,
        }
    }
}

pub fn clutch_trigger_name(t: ClutchTrigger, lang: Lang) -> &'static str {
    match t {
        ClutchTrigger::Trailing => pick(lang, "比分落後", "比分落后", "Trailing", "지고 있을 때", "ビハインド時"),
        ClutchTrigger::Clutch75 => pick(lang, "75 分鐘起", "75 分钟起", "75'+", "75분 이후", "75分以降"),
        ClutchTrigger::Crowd => pick(lang, "持球被包夾", "持球被包夹", "On-Ball 1v2+", "볼 소유 시 포위", "保持時の包囲"),
    }
}

/// Label of the FM player UID in user-facing text (`球員 ID`, never "UID").
pub fn player_id_label(lang: Lang) -> &'static str {
    pick(lang, "球員 ID", "球员 ID", "Player ID", "선수 ID", "選手ID")
}

/// Label of the attribute-tuning scope setting (`scope` in `levers.cfg`).
pub fn scope_label(lang: Lang) -> &'static str {
    pick(lang, "屬性套用範圍", "属性应用范围", "Attribute Scope", "능력치 적용 범위", "能力適用範囲")
}

/// Display name of a [`MatchScope`] value.
pub fn match_scope_name(scope: MatchScope, lang: Lang) -> &'static str {
    match scope {
        MatchScope::All => pick(lang, "所有比賽", "所有比赛", "All Matches", "모든 경기", "すべての試合"),
        MatchScope::WatchedOnly => pick(lang, "僅觀看比賽", "仅观看比赛", "Watched Only", "관전 경기만", "観戦試合のみ"),
    }
}

/// Badge for features that act on every match whatever the attribute scope says.
pub fn scope_not_limited(lang: Lang) -> &'static str {
    pick(lang, "不受屬性範圍限制", "不受属性范围限制", "Not Scope-Limited", "적용 범위 무관", "適用範囲の対象外")
}

/// The action that writes the mod into the game folder.
pub fn deploy_action(lang: Lang) -> &'static str {
    pick(lang, "套用至 FM27", "应用至 FM27", "Apply to FM27", "FM27에 적용", "FM27へ反映")
}

/// The in-game DLL (`fm27_engine_hook.dll`) as users see it.
pub fn engine_plugin_name(lang: Lang) -> &'static str {
    pick(lang, "引擎外掛", "引擎插件", "Match Plugin", "매치 플러그인", "試合プラグイン")
}

/// Game terms the product text quotes; each matches the game's own language data.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum GameTerm {
    Flair,
    Dribbling,
    FirstTouch,
    Technique,
    Decisions,
    Composure,
    PlayerTraits,
    CurrentAbility,
    PotentialAbility,
    CurrentReputation,
}

impl GameTerm {
    pub const ALL: [GameTerm; 10] = [
        GameTerm::Flair,
        GameTerm::Dribbling,
        GameTerm::FirstTouch,
        GameTerm::Technique,
        GameTerm::Decisions,
        GameTerm::Composure,
        GameTerm::PlayerTraits,
        GameTerm::CurrentAbility,
        GameTerm::PotentialAbility,
        GameTerm::CurrentReputation,
    ];
}

pub fn game_term(t: GameTerm, lang: Lang) -> &'static str {
    let attr = |id: i32| {
        let m = crate::attr_meta(id).expect("known attribute");
        // zh-TW: the attribute list's Traditional name.
        pick(lang, m.zh_tw, m.zh_cn, m.en, m.ko, m.ja)
    };
    match t {
        GameTerm::Flair => attr(41),
        GameTerm::Dribbling => attr(16),
        GameTerm::FirstTouch => attr(37),
        GameTerm::Technique => attr(38),
        GameTerm::Decisions => attr(33),
        GameTerm::Composure => attr(67),
        GameTerm::PlayerTraits => pick(lang, "球員習慣", "球员习惯", "Player Traits", "선수 특성", "選手の特徴"),
        GameTerm::CurrentAbility => pick(lang, "當前能力", "当前能力", "Current Ability", "현재 능력", "現在の能力"),
        GameTerm::PotentialAbility => pick(lang, "潛在能力", "潜在能力", "Potential Ability", "잠재 능력", "潜在能力"),
        GameTerm::CurrentReputation => pick(lang, "當前聲望", "当前声望", "Current Reputation", "현재 명성", "現在の評価"),
    }
}

/// Simplified spellings of game terms that `zh-TW` text never uses: zh-TW writes them in
/// Traditional characters (才華, 盤帶, 技術, 決斷, 鎮定, 球員習慣, 當前, 聲望, 嘗試, 腳背,
/// 變向, 過人, 經常, 帶球). The tests of the core and the GUI check zh-TW text against it.
pub const ZH_TW_FORBIDDEN_SIMPLIFIED: [&str; 21] = [
    "才华", "盘带", "技术", "决断", "镇定", "球员习惯", "当前", "声望", "尝试", "脚背", "变向", "过人", "经常", "带球",
    "罚点球", "拦截传中", "制空范围", "出击", "击球", "肮脏动作", "稳定",
];

#[cfg(test)]
mod tests {
    use super::*;
    use crate::lang::test_support::{assert_localized, assert_traditional_zh_tw};

    /// CJK ideographs, kana, CJK punctuation or fullwidth forms: none may appear in En / Ko.
    fn has_cjk_or_fullwidth(s: &str) -> bool {
        s.chars().any(|c| {
            ('\u{4E00}'..='\u{9FFF}').contains(&c)
                || ('\u{3400}'..='\u{4DBF}').contains(&c)
                || ('\u{3040}'..='\u{30FF}').contains(&c)
                || ('\u{3000}'..='\u{303F}').contains(&c)
                || ('\u{FF00}'..='\u{FFEF}').contains(&c)
        })
    }

    /// Five languages, translated, no CJK in En / Ko, and never a config code.
    fn check_term(label: &str, f: impl Fn(Lang) -> &'static str) {
        assert_localized(label, |lang| f(lang).to_string());
        for lang in Lang::ALL {
            let s = f(lang);
            if matches!(lang, Lang::En | Lang::Ko) {
                assert!(!has_cjk_or_fullwidth(s), "[{label}] CJK/fullwidth in {lang:?}: {s}");
            }
            for code in ["PMtt", "PMoo", "PMok", "PMpo", "PMBM", "PMro", "plan_", "UID", "T1", "T2", "T3"] {
                assert!(!s.contains(code), "[{label}] config code {code} in {lang:?}: {s}");
            }
        }
    }

    fn distinct(label: &str, names: &[&str]) {
        for (i, a) in names.iter().enumerate() {
            for b in &names[i + 1..] {
                assert_ne!(a, b, "[{label}] two keys share a name");
            }
        }
    }

    #[test]
    fn every_star_flair_mode_shown_in_the_ui_has_a_name_and_the_hidden_modes_have_none() {
        for mode in STAR_FLAIR_UI_MODES {
            check_term(mode.as_str(), |lang| {
                star_flair_mode_name(mode, lang).expect("UI mode without a display name")
            });
        }
        for lang in Lang::ALL {
            let names: Vec<&str> =
                STAR_FLAIR_UI_MODES.iter().map(|&m| star_flair_mode_name(m, lang).unwrap()).collect();
            distinct("star_flair_mode", &names);
            for hidden in [StarFlairMode::PlanB2Pressing, StarFlairMode::PlanB1Commentary] {
                assert_eq!(star_flair_mode_name(hidden, lang), None, "{hidden:?} must stay config-only");
                assert!(!STAR_FLAIR_UI_MODES.contains(&hidden));
            }
        }
    }

    #[test]
    fn all_six_player_traits_have_names_in_five_languages() {
        let mut mask = 0u64;
        for t in PlayerTrait::ALL {
            check_term(&format!("{t:?}"), |lang| player_trait_name(t, lang));
            assert_eq!(mask & t.bit(), 0, "{t:?} shares a bit");
            mask |= t.bit();
        }
        assert_eq!(mask, crate::hero_mode::ALLOWED_HERO_PPM_MASK, "every Hero trait bit is named");
        assert_eq!(
            mask & crate::star_flair::ALLOWED_STAR_PPM_MASK,
            crate::star_flair::ALLOWED_STAR_PPM_MASK,
            "every Star trait bit is named"
        );
        for lang in Lang::ALL {
            let names: Vec<&str> = PlayerTrait::ALL.iter().map(|&t| player_trait_name(t, lang)).collect();
            distinct("player_trait", &names);
        }
    }

    #[test]
    fn every_vocabulary_key_is_localized_without_cjk_in_english_or_korean() {
        check_term("star_flair", star_flair_feature_name);
        for tier in [StarTier::T1, StarTier::T2, StarTier::T3] {
            check_term("star_tier_name", |l| star_tier_name(tier, l).expect("tier name"));
            check_term("star_tier_label", |l| star_tier_label(tier, l).expect("tier label"));
            for lang in Lang::ALL {
                let label = star_tier_label(tier, lang).unwrap();
                let stars = "★".repeat(tier as usize);
                assert!(label.starts_with(&format!("{stars} ")), "{label}");
                assert!(!label.contains(&format!("{stars}★")), "{label}");
                assert!(label.ends_with(star_tier_name(tier, lang).unwrap()), "{label}");
            }
        }
        for lang in Lang::ALL {
            assert_eq!(star_tier_name(StarTier::None, lang), None);
            assert_eq!(star_tier_label(StarTier::None, lang), None);
        }
        for mode in [HeroMode::Off, HeroMode::Observe, HeroMode::On] {
            check_term(mode.as_str(), |l| hero_mode_name(mode, l));
        }
        for preset in [HeroPresetKind::Steady, HeroPresetKind::Showman, HeroPresetKind::Overload] {
            check_term(preset.as_str(), |l| hero_preset_name(preset, l));
        }
        for m in Mechanic::ALL {
            check_term(&format!("{m:?}"), |l| mechanic_name(m, l));
        }
        for t in ClutchTrigger::ALL {
            check_term(&format!("{t:?}"), |l| clutch_trigger_name(t, l));
        }
        check_term("player_id", player_id_label);
        check_term("scope_label", scope_label);
        for scope in [MatchScope::All, MatchScope::WatchedOnly] {
            check_term(scope.as_str(), |l| match_scope_name(scope, l));
        }
        check_term("scope_not_limited", scope_not_limited);
        check_term("deploy_action", deploy_action);
        check_term("engine_plugin", engine_plugin_name);
        for t in GameTerm::ALL {
            check_term(&format!("{t:?}"), |l| game_term(t, l));
        }
        for lang in Lang::ALL {
            let modes: Vec<&str> =
                [HeroMode::Off, HeroMode::Observe, HeroMode::On].iter().map(|&m| hero_mode_name(m, lang)).collect();
            distinct("hero_mode", &modes);
            let presets: Vec<&str> = [HeroPresetKind::Steady, HeroPresetKind::Showman, HeroPresetKind::Overload]
                .iter()
                .map(|&p| hero_preset_name(p, lang))
                .collect();
            distinct("hero_preset", &presets);
            let mechs: Vec<&str> = Mechanic::ALL.iter().map(|&m| mechanic_name(m, lang)).collect();
            distinct("mechanic", &mechs);
            let triggers: Vec<&str> = ClutchTrigger::ALL.iter().map(|&t| clutch_trigger_name(t, lang)).collect();
            distinct("clutch_trigger", &triggers);
            let terms: Vec<&str> = GameTerm::ALL.iter().map(|&t| game_term(t, lang)).collect();
            distinct("game_term", &terms);
        }
    }

    #[test]
    fn the_feature_is_named_star_boost_in_five_languages() {
        for (lang, name) in [
            (Lang::ZhTw, "明星加成"),
            (Lang::ZhCn, "明星加成"),
            (Lang::En, "Star Boost"),
            (Lang::Ja, "スターブースト"),
            (Lang::Ko, "스타 부스트"),
        ] {
            assert_eq!(star_flair_feature_name(lang), name, "{lang:?}");
        }
    }

    /// Every user-facing text of this module in one language, labelled by key.
    fn every_vocabulary_text(lang: Lang) -> Vec<(String, &'static str)> {
        let mut out = vec![("star_flair".to_string(), star_flair_feature_name(lang))];
        for mode in STAR_FLAIR_UI_MODES {
            out.push((mode.as_str().to_string(), star_flair_mode_name(mode, lang).expect("UI mode name")));
        }
        for tier in [StarTier::T1, StarTier::T2, StarTier::T3] {
            out.push((format!("{tier:?} name"), star_tier_name(tier, lang).expect("tier name")));
            out.push((format!("{tier:?} label"), star_tier_label(tier, lang).expect("tier label")));
        }
        for mode in [HeroMode::Off, HeroMode::Observe, HeroMode::On] {
            out.push((mode.as_str().to_string(), hero_mode_name(mode, lang)));
        }
        for preset in [HeroPresetKind::Steady, HeroPresetKind::Showman, HeroPresetKind::Overload] {
            out.push((preset.as_str().to_string(), hero_preset_name(preset, lang)));
        }
        for t in PlayerTrait::ALL {
            out.push((format!("{t:?}"), player_trait_name(t, lang)));
        }
        for m in Mechanic::ALL {
            out.push((format!("{m:?}"), mechanic_name(m, lang)));
        }
        for t in ClutchTrigger::ALL {
            out.push((format!("{t:?}"), clutch_trigger_name(t, lang)));
        }
        out.push(("player_id".to_string(), player_id_label(lang)));
        out.push(("scope_label".to_string(), scope_label(lang)));
        for scope in [MatchScope::All, MatchScope::WatchedOnly] {
            out.push((scope.as_str().to_string(), match_scope_name(scope, lang)));
        }
        out.push(("scope_not_limited".to_string(), scope_not_limited(lang)));
        out.push(("deploy_action".to_string(), deploy_action(lang)));
        out.push(("engine_plugin".to_string(), engine_plugin_name(lang)));
        for t in GameTerm::ALL {
            out.push((format!("{t:?}"), game_term(t, lang)));
        }
        out
    }

    #[test]
    fn zh_tw_vocabulary_writes_every_game_term_in_traditional_characters() {
        let texts = every_vocabulary_text(Lang::ZhTw);
        assert!(texts.len() > 40, "the walk covers the whole vocabulary");
        for (label, text) in texts {
            assert_traditional_zh_tw(&label, text);
        }
    }

    /// The game terms as they appear in FM27's own language data (string IDs in the comments
    /// are the keys of the game's English / Simplified Chinese / Japanese / Korean tables).
    #[test]
    fn game_terms_match_the_game_language_data() {
        #[rustfmt::skip]
        // zh-TW: the Simplified game term written in Traditional characters.
        let expected: [(GameTerm, &str, &str, &str, &str, &str); 10] = [
            (GameTerm::Flair,             "才華",     "才华",     "Flair",              "천재성",     "直観力"),       // 0x100379e4
            (GameTerm::Dribbling,         "盤帶",     "盘带",     "Dribbling",          "드리블",     "ドリブル"),     // 0x100379dd
            (GameTerm::FirstTouch,        "停球",     "停球",     "First Touch",        "퍼스트 터치", "ファーストタッチ"), // 0x10037a36
            (GameTerm::Technique,         "技術",     "技术",     "Technique",          "개인기",     "テクニック"),   // 0x10037a40
            (GameTerm::Decisions,         "決斷",     "决断",     "Decisions",          "판단력",     "判断力"),       // 0x100379d9
            (GameTerm::Composure,         "鎮定",     "镇定",     "Composure",          "침착성",     "冷静さ"),       // 0x10037a4a
            (GameTerm::PlayerTraits,      "球員習慣", "球员习惯", "Player Traits",      "선수 특성",   "選手の特徴"),   // 0x100a7eb1
            (GameTerm::CurrentAbility,    "當前能力", "当前能力", "Current Ability",    "현재 능력",   "現在の能力"),   // 0x100479ab
            (GameTerm::PotentialAbility,  "潛在能力", "潜在能力", "Potential Ability",  "잠재 능력",   "潜在能力"),     // 0x100479ac
            (GameTerm::CurrentReputation, "當前聲望", "当前声望", "Current Reputation", "현재 명성",   "現在の評価"),   // 0x100479ad
        ];
        for (t, tw, cn, en, ko, ja) in expected {
            assert_eq!(game_term(t, Lang::ZhCn), cn, "{t:?}");
            assert_eq!(game_term(t, Lang::ZhTw), tw, "{t:?}: zh-TW writes the game term in Traditional");
            assert_eq!(game_term(t, Lang::En), en, "{t:?}");
            assert_eq!(game_term(t, Lang::Ko), ko, "{t:?}");
            assert_eq!(game_term(t, Lang::Ja), ja, "{t:?}");
        }
        #[rustfmt::skip]
        let traits: [(PlayerTrait, &str, &str, &str, &str, &str); 6] = [
            (PlayerTrait::TriesTricks,                   "嘗試花哨動作",     "尝试花哨动作",     "Tries Tricks",                      "현란한 개인기를 자주 시도",          "トリックプレイを試みる"),         // 0x10037b1c
            (PlayerTrait::UsesOutsideOfFoot,             "用外腳背",         "用外脚背",         "Uses Outside Of Foot",              "아웃프론트킥 선호",                 "アウトサイドキックを使う"),       // 0x10037b07
            (PlayerTrait::AttemptsOverheadKicks,         "嘗試倒勾球",       "尝试倒勾球",       "Attempts Overhead Kicks",           "오버헤드킥을 시도",                 "オーバーヘッドキックを試みる"),   // 0x10037b10
            (PlayerTrait::KnocksBallPastOpponent,        "趟球變向加速過人", "趟球变向加速过人", "Knocks Ball Past Opponent",         "공을 차놓고 상대를 제치는 것을 선호", "ボールを相手裏に蹴り出して抜く"), // 0x10037b14
            (PlayerTrait::LikesToBeatOpponentRepeatedly, "喜歡連續過多人",   "喜欢连续过多人",   "Likes To Beat Opponent Repeatedly", "상대를 여러 차례 속이는 것을 선호",   "積極的に勝負を仕掛ける"),         // 0x10083d9c
            (PlayerTrait::RunsWithBallOften,             "經常帶球",         "经常带球",         "Runs With Ball Often",              "공을 자주 드리블",                  "ドリブル多め"),                   // 0x10048659
        ];
        for (t, tw, cn, en, ko, ja) in traits {
            assert_eq!(player_trait_name(t, Lang::ZhCn), cn, "{t:?}");
            assert_eq!(player_trait_name(t, Lang::ZhTw), tw, "{t:?}: zh-TW writes the game term in Traditional");
            assert_eq!(player_trait_name(t, Lang::En), en, "{t:?}");
            assert_eq!(player_trait_name(t, Lang::Ko), ko, "{t:?}");
            assert_eq!(player_trait_name(t, Lang::Ja), ja, "{t:?}");
        }
        // The attribute list and the vocabulary agree on every attribute they both name.
        for (t, id) in [
            (GameTerm::Flair, 41),
            (GameTerm::Dribbling, 16),
            (GameTerm::FirstTouch, 37),
            (GameTerm::Technique, 38),
            (GameTerm::Decisions, 33),
            (GameTerm::Composure, 67),
        ] {
            for lang in Lang::ALL {
                assert_eq!(game_term(t, lang), crate::attr_name(id, lang), "{t:?} {lang:?}");
            }
        }
    }

    /// Attribute names fixed to the game's wording (zh-CN: eight names; ja: Flair).
    #[test]
    fn attribute_names_match_the_game_language_data() {
        #[rustfmt::skip]
        let zh_cn = [
            (27, "制空范围"),
            (66, "意志力"),
            (23, "罚点球"),
            (28, "拦截传中"),
            (46, "意外性"),
            (47, "出击"),
            (48, "击球"),
            (56, "肮脏动作"),
            (59, "稳定"),
        ];
        for (id, name) in zh_cn {
            assert_eq!(crate::attr_name(id, Lang::ZhCn), name, "zh-CN attr #{id}");
        }
        let zh_tw = [
            (23, "罰點球"),
            (50, "任意球"),
            (66, "意志力"),
            (27, "制空範圍"),
            (28, "攔截傳中"),
            (46, "意外性"),
            (47, "出擊"),
            (48, "擊球"),
            (56, "骯髒動作"),
            (59, "穩定"),
        ];
        for (id, name) in zh_tw {
            assert_eq!(crate::attr_name(id, Lang::ZhTw), name, "zh-TW attr #{id}");
        }
        assert_eq!(crate::attr_name(23, Lang::En), "Penalty Taking", "en attr #23");
        let ko = [
            (45, "장거리 스로인"),
            (35, "수비 위치 선정"),
            (49, "가속도"),
            (28, "페널티 박스 장악력"),
            (47, "돌진"),
            (62, "중요 경기"),
            (64, "다재다능"),
        ];
        for (id, name) in ko {
            assert_eq!(crate::attr_name(id, Lang::Ko), name, "ko attr #{id}");
        }
        let ja = [
            (20, "マーキング"),
            (23, "ペナルティーキック"),
            (21, "オフザボール"),
            (41, "直観力"),
            (58, "度胸"),
            (66, "意志の強さ"),
            (54, "ジャンプ力"),
            (61, "俊敏性"),
            (65, "基礎体力"),
            (27, "空中戦での高さ"),
            (28, "支配力"),
            (29, "コミュニケーション力"),
            (30, "キック"),
            (36, "反射神経"),
            (48, "パンチング"),
            (56, "狡猾さ"),
            (59, "継続性"),
            (62, "重要な試合"),
            (63, "故障頻発性"),
            (64, "万能性"),
        ];
        for (id, name) in ja {
            assert_eq!(crate::attr_name(id, Lang::Ja), name, "ja attr #{id}");
        }
        assert_eq!(crate::attr_name(999, Lang::Ko), "사용자 지정 능력치 #999");
        assert_eq!(crate::attr_name(999, Lang::Ja), "カスタム能力値 #999");
    }
}
