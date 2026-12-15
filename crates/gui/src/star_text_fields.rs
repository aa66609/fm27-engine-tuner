use crate::star_desk::StarField;
use fm27_tuner_core::StarTier;
use fm27_tuner_core::{
    Lang,
    vocab::{self, GameTerm, Mechanic},
};

/// Tier names, guidance, comparison fields and values.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FieldText {
    MinCa,
    MinRep,
    CaRepRule,
    MinFlair,
    MinTech,
    Traits,
    HintMinCa,
    HintMinRep,
    HintCaRepRule,
    HintMinFlair,
    HintMinTech,
    HintFlairFloor,
    HintLiveTarget,
    HintTraits,
    ZeroOff,
    PreviewTechnique,
    PreviewFlairBand,
    PreviewClutchBand,
    PreviewAttrTuning,
    PreviewClutchRate,
    StarOr,
    StarAnd,
    PreviewBefore,
    PreviewAfter,
    PreviewRegular,
    PreviewRemapApplied,
    PreviewRemapSkipped,
    PreviewAllZero,
    PreviewFreshCap,
    FlairFloor,
    LiveTarget,
    PreviewBaseFlair,
    PreviewTraits,
    PreviewRareRate,
    PreviewCa,
    PreviewPa,
    PreviewRep,
    PreviewBaseTech,
    PreviewUid,
    StarTierOne,
    StarTierTwo,
    StarTierThree,
}

/// All labels and templates in declaration order.
#[cfg(test)]
pub const ALL: [FieldText; 42] = [
    FieldText::MinCa,
    FieldText::MinRep,
    FieldText::CaRepRule,
    FieldText::MinFlair,
    FieldText::MinTech,
    FieldText::Traits,
    FieldText::HintMinCa,
    FieldText::HintMinRep,
    FieldText::HintCaRepRule,
    FieldText::HintMinFlair,
    FieldText::HintMinTech,
    FieldText::HintFlairFloor,
    FieldText::HintLiveTarget,
    FieldText::HintTraits,
    FieldText::ZeroOff,
    FieldText::PreviewTechnique,
    FieldText::PreviewFlairBand,
    FieldText::PreviewClutchBand,
    FieldText::PreviewAttrTuning,
    FieldText::PreviewClutchRate,
    FieldText::StarOr,
    FieldText::StarAnd,
    FieldText::PreviewBefore,
    FieldText::PreviewAfter,
    FieldText::PreviewRegular,
    FieldText::PreviewRemapApplied,
    FieldText::PreviewRemapSkipped,
    FieldText::PreviewAllZero,
    FieldText::PreviewFreshCap,
    FieldText::FlairFloor,
    FieldText::LiveTarget,
    FieldText::PreviewBaseFlair,
    FieldText::PreviewTraits,
    FieldText::PreviewRareRate,
    FieldText::PreviewCa,
    FieldText::PreviewPa,
    FieldText::PreviewRep,
    FieldText::PreviewBaseTech,
    FieldText::PreviewUid,
    FieldText::StarTierOne,
    FieldText::StarTierTwo,
    FieldText::StarTierThree,
];

const TABLE: [[&str; 5]; 29] = [
    [
        "最低當前能力",
        "最低当前能力",
        "Min CA",
        "최소 현재 능력",
        "最低現在能力",
    ],
    [
        "最低當前聲望",
        "最低当前声望",
        "Min Reputation",
        "최소 현재 명성",
        "最低現在評価",
    ],
    [
        "能力／聲望條件",
        "能力／声望条件",
        "CA / Rep Rule",
        "능력 / 명성 조건",
        "能力／評価の条件",
    ],
    ["最低才華", "最低才华", "Min Flair", "최소 천재성", "直観力の最低値"],
    ["最低技術", "最低技术", "Min Technique", "최소 개인기", "テクニックの最低値"],
    [
        "給予球員習慣",
        "赋予球员习惯",
        "Grant Player Traits",
        "선수 특성 부여",
        "選手の特徴を付与",
    ],
    [
        "低：更多人入選；高：只剩頂級",
        "低：更多人入选；高：只剩顶级",
        "Low: more players qualify. High: top players only.",
        "낮게: 더 많은 선수. 높게: 최정상급 선수만.",
        "低：対象が増えます。高：トップ選手のみ。",
    ],
    [
        "低：更多人入選；高：只剩名將",
        "低：更多人入选；高：只剩名将",
        "Low: more players qualify. High: high-reputation players only.",
        "낮게: 더 많은 선수. 높게: 유명 선수만.",
        "低：対象が増えます。高：有名選手のみ。",
    ],
    [
        "達成一項即可，或兩項都要",
        "达到一项即可，或两项都要",
        "Require either threshold or both.",
        "둘 중 하나만 충족하거나 둘 다 충족하도록 설정합니다.",
        "どちらか一方、または両方を満たす必要があります。",
    ],
    [
        "低：才華普通也算；高：只收花式球員",
        "低：才华普通也算；高：只收花式球员",
        "Low: average Flair qualifies. High: flair players only.",
        "낮게: 보통 천재성도 포함. 높게: 창의적인 선수만.",
        "低：直観力が平均的でも対象。高：華麗なプレイをする選手のみ。",
    ],
    [
        "低：技術普通也算；高：只收技術型",
        "低：技术普通也算；高：只收技术型",
        "Low: average Technique qualifies. High: technical players only.",
        "낮게: 보통 개인기도 포함. 높게: 기술적인 선수만.",
        "低：テクニックが平均的でも対象。高：技巧派のみ。",
    ],
    [
        "低：幾乎不補；高：開賽前把才華補到這個值",
        "低：几乎不提升；高：赛前把才华提升到这个值",
        "Low: little change. High: raises Flair to this minimum before kick-off.",
        "낮게: 변화가 적음. 높게: 경기 전 천재성을 이 값까지 올림.",
        "低：ほぼ変化しません。高：試合前に直観力をこの値まで引き上げます。",
    ],
    [
        "原版上限 50；越高，場上越常做花式動作",
        "原版上限 50；越高，场上越常做花哨动作",
        "Vanilla cap 50. Higher targets encourage more tricks during play.",
        "기본 상한은 50입니다. 높을수록 경기 중 현란한 개인기를 자주 시도합니다.",
        "通常上限は50。高いほど試合中にトリックプレイを頻繁に試みます。",
    ],
    [
        "勾選越多，球員越常嘗試對應動作",
        "勾选越多，球员越常尝试相应动作",
        "Players try the selected moves more often.",
        "선택한 동작을 더 자주 시도합니다.",
        "選んだ動きをより頻繁に試みます。",
    ],
    ["0＝關", "0＝关", "0 = Off", "0 = 끄기", "0＝オフ"],
    [
        "技術（引擎實得）",
        "技术（引擎实得）",
        "Technique (engine)",
        "개인기 (엔진 적용값)",
        "テクニック（エンジン値）",
    ],
    [
        "才華臨場區間",
        "才华临场区间",
        "Live Flair Band",
        "경기 중 천재성 구간",
        "試合中直観力の範囲",
    ],
    [
        "爆發時區間",
        "爆发时区间",
        "Clutch Band",
        "클러치 발동 시 구간",
        "クラッチ発動時の範囲",
    ],
    ["屬性調校", "属性调校", "Attribute Tuning", "능력치 조정", "能力調整"],
    [
        "爆發時稀有升級率",
        "爆发时稀有升级率",
        "Clutch Rare Rate",
        "클러치 발동 시 희귀 승격률",
        "クラッチ発動時のレア技昇格率",
    ],
    ["任一達標", "任一达标", "Either", "하나만 충족", "どちらか"],
    ["兩者皆須", "两者都要", "Both", "둘 다 충족", "両方"],
    ["原版", "原版", "Vanilla", "기본", "通常"],
    ["套用後", "应用后", "After", "적용 후", "適用後"],
    ["一般", "普通", "Regular", "일반", "一般"],
    ["套用", "应用", "Applied", "적용", "適用"],
    [
        "略過（僅觀看比賽）",
        "跳过（仅观看比赛）",
        "Skipped (Watched Only)",
        "건너뜀 (관전 경기만)",
        "スキップ（観戦試合のみ）",
    ],
    [
        "這組數值全為 0，引擎外掛不會處理。",
        "这组数值全为 0，引擎插件不会处理。",
        "All values are zero. The Match Plugin skips this player.",
        "모든 값이 0이라 매치 플러그인이 이 선수를 건너뜁니다.",
        "すべての値が0のため試合プラグインの処理対象外です。",
    ],
    [
        "滿血時引擎會截斷在 100（超出僅在疲勞時緩衝）",
        "满血时引擎会截断在 100（超出部分仅作疲劳缓冲）",
        "Capped at 100 when fresh (excess only buffers fatigue)",
        "최상 컨디션에서는 100으로 제한됨 (초과분은 피로 완충용)",
        "万全時は100で頭打ち（超過分は疲労時の緩衝用）",
    ],
];

/// Looks up a localized label or template. Shared names come from the core vocabulary.
pub fn text(key: FieldText, lang: Lang) -> &'static str {
    match key {
        FieldText::FlairFloor => vocab::mechanic_name(Mechanic::BaseFlairFloor, lang),
        FieldText::LiveTarget => vocab::mechanic_name(Mechanic::LiveFlairTarget, lang),
        FieldText::PreviewBaseFlair => vocab::mechanic_name(Mechanic::BaseFlair, lang),
        FieldText::PreviewTraits => vocab::game_term(GameTerm::PlayerTraits, lang),
        FieldText::PreviewRareRate => vocab::mechanic_name(Mechanic::RareRate, lang),
        FieldText::PreviewCa => vocab::game_term(GameTerm::CurrentAbility, lang),
        FieldText::PreviewPa => vocab::game_term(GameTerm::PotentialAbility, lang),
        FieldText::PreviewRep => vocab::game_term(GameTerm::CurrentReputation, lang),
        FieldText::PreviewBaseTech => vocab::game_term(GameTerm::Technique, lang),
        FieldText::PreviewUid => vocab::player_id_label(lang),
        FieldText::StarTierOne => vocab::star_tier_label(StarTier::T1, lang).unwrap(),
        FieldText::StarTierTwo => vocab::star_tier_label(StarTier::T2, lang).unwrap(),
        FieldText::StarTierThree => vocab::star_tier_label(StarTier::T3, lang).unwrap(),
        _ => TABLE[key as usize][lang as usize],
    }
}

/// Localized row name for the table and draft diagnostics.
pub fn field_label(field: StarField, lang: Lang) -> &'static str {
    let key = match field {
        StarField::MinCa => FieldText::MinCa,
        StarField::MinRep => FieldText::MinRep,
        StarField::CaRepRule => FieldText::CaRepRule,
        StarField::MinFlair => FieldText::MinFlair,
        StarField::MinTech => FieldText::MinTech,
        StarField::FlairFloor => FieldText::FlairFloor,
        StarField::LiveTarget => FieldText::LiveTarget,
        StarField::Traits => FieldText::Traits,
    };
    text(key, lang)
}

/// Localized guidance on the effect of changing a field.
pub fn field_hint(field: StarField, lang: Lang) -> &'static str {
    let key = match field {
        StarField::MinCa => FieldText::HintMinCa,
        StarField::MinRep => FieldText::HintMinRep,
        StarField::CaRepRule => FieldText::HintCaRepRule,
        StarField::MinFlair => FieldText::HintMinFlair,
        StarField::MinTech => FieldText::HintMinTech,
        StarField::FlairFloor => FieldText::HintFlairFloor,
        StarField::LiveTarget => FieldText::HintLiveTarget,
        StarField::Traits => FieldText::HintTraits,
    };
    text(key, lang)
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use fm27_tuner_core::vocab::ZH_TW_FORBIDDEN_SIMPLIFIED;
    use std::collections::BTreeSet;

    pub(crate) fn has_cjk_or_fullwidth(s: &str) -> bool {
        s.chars().any(|c| {
            ('\u{4E00}'..='\u{9FFF}').contains(&c)
                || ('\u{3400}'..='\u{4DBF}').contains(&c)
                || ('\u{3040}'..='\u{30FF}').contains(&c)
                || ('\u{3000}'..='\u{303F}').contains(&c)
                || ('\u{FF00}'..='\u{FFEF}').contains(&c)
        })
    }

    fn placeholders(s: &str) -> BTreeSet<&str> {
        s.split('{')
            .skip(1)
            .map(|part| part.split_once('}').unwrap().0)
            .collect()
    }

    pub(crate) fn assert_localized(get: impl Fn(Lang) -> &'static str) {
        let expected = placeholders(get(Lang::En));
        for lang in Lang::ALL {
            let s = get(lang);
            assert!(!s.trim().is_empty(), "{lang:?} missing translation");
            assert_eq!(placeholders(s), expected, "{lang:?} {s}");
            for word in [
                "plan_",
                "Plan A",
                "Plan B",
                "B-1",
                "B-2",
                "T1",
                "T2",
                "T3",
                "PPM",
                "PM",
                "bit ",
                "位元",
                "비트",
                "ビット",
            ] {
                assert!(!s.contains(word), "{lang:?} {s}");
            }
            if matches!(lang, Lang::En | Lang::Ko) {
                assert!(!has_cjk_or_fullwidth(s), "{lang:?}: {s}");
            }
            if lang == Lang::ZhTw {
                for form in ZH_TW_FORBIDDEN_SIMPLIFIED {
                    assert!(!s.contains(form), "{form} in {s}");
                }
            }
        }
    }

    #[test]
    fn every_field_and_hint_in_five_languages() {
        for (index, key) in ALL.into_iter().enumerate() {
            assert_eq!(key as usize, index);
            assert_localized(|lang| text(key, lang));
        }
        for (field, name) in crate::star_desk::STAR_FIELDS.into_iter().zip([
            "最低當前能力",
            "最低當前聲望",
            "能力／聲望條件",
            "最低才華",
            "最低技術",
            "基礎才華下限",
            "場上才華目標",
            "給予球員習慣",
        ]) {
            assert_eq!(field_label(field, Lang::ZhTw), name);
            assert_localized(|lang| field_hint(field, lang));
        }
    }
}
