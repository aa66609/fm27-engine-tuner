#[path = "star_text_more.rs"]
mod more;

use crate::star_desk::{DraftError, StarField};
use crate::star_text_fields::field_label;
use fm27_tuner_core::vocab::Mechanic;
use fm27_tuner_core::{Lang, MatchScope, StarFlairConfig, StarFlairMode, StarTier, vocab};

/// Workspace, star mode, validation and preview copy.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StarText {
    WsAttr,
    WsStar,
    WsHero,
    AppliesAllNote,
    StarSub,
    StarModeLabel,
    StarModeOffDesc,
    StarModeVanillaDesc,
    StarModeBeyondDesc,
    StarTierTip,
    StarReset,
    StarErrorsHead,
    StarDraftErrHead,
    StarDraftErr,
    FieldMax,
    PreviewPaused,
    StarActiveCard,
    StarCurveNote,
    StarLiveOnly,
    StarOpponents,
    StarTiming,
    PreviewTab,
    ExplainTab,
    PreviewSrcTarget,
    PreviewSrcLive,
    PreviewSamples,
    PreviewMatchWatched,
    PreviewMatchNot,
    PreviewHeroTakesOver,
    PreviewStaticNote,
    PreviewLiveUnavailable,
    PreviewRejected,
    ModeVariant,
    InactiveTiers,
    TierChanges,
    Separator,
    FeatureValue,
    StaysOn,
    ModeVariantNote,
    FieldColumn,
    PreviewSample,
    PreviewResult,
    PreviewItem,
    PreviewSource,
    GuideWhat,
    GuideLower,
    GuideHigher,
    PreviewNoTier,
    PreviewLiveDetail,
    PreviewLiveNeeds,
    PreviewLiveStates,
    PreviewNoMatch,
    PreviewPlayerAbsent,
    PreviewPluginPaused,
    PreviewRosterKept,
    PreviewScopeSkipped,
    StarExclusions,
    OpenStars,
    FieldRange,
    FieldDefault,
    PreviewSub,
    StarMatchChangeNote,
    AppliesAllMatches,
    AppliesAllNarrow,
    StarTitle,
    StarModeOff,
    StarModeVanilla,
    StarModeBeyond,
}

/// All labels and templates in declaration order.
#[cfg(test)]
pub const ALL: [StarText; 68] = [
    StarText::WsAttr,
    StarText::WsStar,
    StarText::WsHero,
    StarText::AppliesAllNote,
    StarText::StarSub,
    StarText::StarModeLabel,
    StarText::StarModeOffDesc,
    StarText::StarModeVanillaDesc,
    StarText::StarModeBeyondDesc,
    StarText::StarTierTip,
    StarText::StarReset,
    StarText::StarErrorsHead,
    StarText::StarDraftErrHead,
    StarText::StarDraftErr,
    StarText::FieldMax,
    StarText::PreviewPaused,
    StarText::StarActiveCard,
    StarText::StarCurveNote,
    StarText::StarLiveOnly,
    StarText::StarOpponents,
    StarText::StarTiming,
    StarText::PreviewTab,
    StarText::ExplainTab,
    StarText::PreviewSrcTarget,
    StarText::PreviewSrcLive,
    StarText::PreviewSamples,
    StarText::PreviewMatchWatched,
    StarText::PreviewMatchNot,
    StarText::PreviewHeroTakesOver,
    StarText::PreviewStaticNote,
    StarText::PreviewLiveUnavailable,
    StarText::PreviewRejected,
    StarText::ModeVariant,
    StarText::InactiveTiers,
    StarText::TierChanges,
    StarText::Separator,
    StarText::FeatureValue,
    StarText::StaysOn,
    StarText::ModeVariantNote,
    StarText::FieldColumn,
    StarText::PreviewSample,
    StarText::PreviewResult,
    StarText::PreviewItem,
    StarText::PreviewSource,
    StarText::GuideWhat,
    StarText::GuideLower,
    StarText::GuideHigher,
    StarText::PreviewNoTier,
    StarText::PreviewLiveDetail,
    StarText::PreviewLiveNeeds,
    StarText::PreviewLiveStates,
    StarText::PreviewNoMatch,
    StarText::PreviewPlayerAbsent,
    StarText::PreviewPluginPaused,
    StarText::PreviewRosterKept,
    StarText::PreviewScopeSkipped,
    StarText::StarExclusions,
    StarText::OpenStars,
    StarText::FieldRange,
    StarText::FieldDefault,
    StarText::PreviewSub,
    StarText::StarMatchChangeNote,
    StarText::AppliesAllMatches,
    StarText::AppliesAllNarrow,
    StarText::StarTitle,
    StarText::StarModeOff,
    StarText::StarModeVanilla,
    StarText::StarModeBeyond,
];

const TABLE: [[&str; 5]; 38] = [
    ["屬性", "属性", "Attributes", "능력치", "能力値"],
    ["明星", "明星", "Stars", "스타", "スター"],
    ["英雄", "英雄", "Heroes", "히어로", "ヒーロー"],
    [
        "不受屬性「僅觀看比賽」限制。",
        "不受属性“仅观看比赛”限制。",
        "Not limited by the Watched Only attribute scope.",
        "능력치의 '관전 경기만' 설정과 무관합니다.",
        "能力値の「観戦試合のみ」の制限を受けません。",
    ],
    [
        "由高到低依序比對：{three} → {two} → {one}，套用第一個符合的檔次。",
        "由高到低依次比对：{three} → {two} → {one}，应用第一个符合的档次。",
        "Checked in order: {three} → {two} → {one}. The first matching tier applies.",
        "{three} → {two} → {one} 순으로 확인해 처음 충족한 등급을 적용합니다.",
        "{three} → {two} → {one}の順に判定し、最初に一致したランクを適用します。",
    ],
    ["明星模式", "明星模式", "Star Mode", "스타 모드", "スターモード"],
    [
        "不啟用，完全維持原版的才華表現。",
        "不启用，完全保留原版的才华表现。",
        "Keeps vanilla Flair behavior.",
        "기본 천재성 동작을 그대로 유지합니다.",
        "直観力の挙動を通常のままにします。",
    ],
    [
        "開賽前補足才華與球員習慣，仍受原版上限限制。",
        "开赛前补足才华和球员习惯，仍受原版上限限制。",
        "Adds base Flair and player traits pre-match, within vanilla limits.",
        "경기 전 기본 상한 내에서 천재성을 높이고 선수 특성을 추가합니다.",
        "試合前に通常上限内で直観力を補い、選手の特徴を追加します。",
    ],
    [
        "含上一項，比賽中再把才華推過原版上限。",
        "含上一项，比赛中再把才华提升到原版上限以上。",
        "Includes the pre-match boost and pushes live Flair beyond vanilla limits.",
        "경기 전 효과에 더해 경기 중 천재성을 기본 상한 이상으로 높입니다.",
        "試合前の効果に加え、試合中の直観力を通常上限より高くします。",
    ],
    [
        "設定檔：star_flair_tier {n}",
        "配置文件：star_flair_tier {n}",
        "Config: star_flair_tier {n}",
        "설정 파일: star_flair_tier {n}",
        "設定ファイル：star_flair_tier {n}",
    ],
    [
        "還原預設值",
        "恢复默认值",
        "Reset to defaults",
        "기본값 복원",
        "初期値に戻す",
    ],
    [
        "{n} 個錯誤：修正前不能匯出 levers.cfg、套用至 FM27 或輸出 ZIP",
        "{n} 个错误：修正前无法导出 levers.cfg、应用至 FM27 或导出 ZIP",
        "Errors ({n}): fix before exporting levers.cfg, applying to FM27, or exporting a ZIP",
        "오류 {n}개. 수정해야 levers.cfg 내보내기, 'FM27에 적용' 또는 ZIP 내보내기가 가능합니다.",
        "エラー{n}件。修正するまで levers.cfg の出力、「FM27へ反映」、ZIP の出力はできません。",
    ],
    [
        "{n} 個欄位超出範圍：修正前不能匯出 levers.cfg、套用至 FM27 或輸出 ZIP",
        "{n} 个字段超出范围：修正前无法导出 levers.cfg、应用至 FM27 或导出 ZIP",
        "Out-of-range fields ({n}): fix before exporting levers.cfg, applying to FM27, or exporting a ZIP",
        "범위를 벗어난 항목 {n}개. 수정해야 levers.cfg 내보내기, 'FM27에 적용' 또는 ZIP 내보내기가 가능합니다.",
        "範囲外の項目が{n}件あります。修正するまで levers.cfg の出力、「FM27へ反映」、ZIP の出力はできません。",
    ],
    [
        "{tier} {field}：輸入 {value}，上限 {max}。這個輸入還沒有寫進設定，設定仍是 {kept}。",
        "{tier} {field}：输入 {value}，上限 {max}。这个输入还没有写入设置，设置仍是 {kept}。",
        "{tier} {field}: you entered {value}; the maximum is {max}. It is not saved yet; the setting is still {kept}.",
        "{tier} {field}: 입력값 {value}, 최댓값 {max}. 아직 저장되지 않아 설정값은 {kept}입니다.",
        "{tier} {field}：入力値は{value}、上限は{max}です。まだ設定に反映されていないため、設定値は{kept}のままです。",
    ],
    ["上限 {max}", "上限 {max}", "Max {max}", "최댓값 {max}", "上限 {max}"],
    [
        "設定有錯誤，樣本結果與前後對照暫停更新。",
        "设置有错误，样本结果与前后对照暂停更新。",
        "Settings have errors. Sample results and the comparison are paused.",
        "설정 오류로 샘플 결과와 비교 업데이트가 일시 중지되었습니다.",
        "設定にエラーがあるため、サンプル結果と前後比較の更新を一時停止しています。",
    ],
    [
        "明星加成正在生效",
        "明星加成正在生效",
        "Star Boost is active",
        "스타 부스트 적용 중",
        "スターブースト適用中",
    ],
    [
        "這裡的曲線不含明星加成與英雄模式的效果。",
        "这里的曲线不含明星加成和英雄模式的效果。",
        "This curve excludes Star Boost and Hero Mode effects.",
        "이 곡선에는 스타 부스트와 히어로 모드 효과가 포함되지 않습니다.",
        "この曲線にはスターブーストとヒーローモードの効果は含まれません。",
    ],
    [
        "場上才華目標只在「{mode}」生效。",
        "场上才华目标只在“{mode}”生效。",
        "Live Flair Target only applies in {mode}.",
        "경기 중 천재성 목표는 '{mode}'에서만 적용됩니다.",
        "試合中直観力目標は「{mode}」でのみ有効です。",
    ],
    [
        "對手球星也會套用。",
        "对手球星也会应用。",
        "Opposing stars get the boost too.",
        "상대 팀 스타에게도 적용됩니다.",
        "相手チームのスター選手にも適用されます。",
    ],
    [
        "比賽中修改{floor}或{target}，可能在這場比賽中途就改變球員的數值，之後也不一定回到修改前的狀態。建議賽後再改。",
        "比赛中修改{floor}或{target}，可能在本场比赛中途就改变球员的数值，之后也不一定回到修改前的状态。建议赛后再改。",
        "Changing {floor} or {target} during a match can alter players' values in the current match, and they may not return to how they were before the change. It is safer to change them after the match.",
        "경기 중에 {floor}이나 {target}를 변경하면 진행 중인 경기에서 선수의 수치가 바뀔 수 있으며, 이후에도 변경 전 상태로 돌아가지 않을 수 있습니다. 경기 후에 변경하는 것이 좋습니다.",
        "試合中に{floor}や{target}を変更すると、進行中の試合で選手の数値が変わることがあり、その後も変更前の状態に戻らない場合があります。変更は試合後をおすすめします。",
    ],
    ["前後對照", "前后对照", "Compare", "비교", "前後比較"],
    ["欄位說明", "字段说明", "Field Guide", "항목 설명", "項目の説明"],
    ["設定試算", "设置试算", "Projected", "설정 예상값", "設定の試算"],
    ["場上即時", "场上实时", "Live Match", "실시간 경기", "試合中の実測値"],
    ["樣本球員", "样本球员", "Sample Players", "샘플 선수", "サンプル選手"],
    ["觀看", "观看", "Watched", "관전", "観戦"],
    ["未觀看", "未观看", "Not Watched", "미관전", "非観戦"],
    [
        "由英雄接手",
        "由英雄接管",
        "Hero takes over",
        "히어로가 대신 적용",
        "ヒーローが優先",
    ],
    [
        "此為依目前設定推算的結果（檔次、區間與機率目標），並非比賽中實際數值。",
        "这是根据当前设置推算的结果（档次、区间与概率目标），并非比赛中的实际数值。",
        "These are projected from the current settings (tiers, bands and target chances), not live match values.",
        "현재 설정으로 계산한 등급, 범위 및 목표 확률입니다. 실제 경기 수치와 다를 수 있습니다.",
        "現在の設定から算出したランク、範囲、目標確率です。試合中の実測値とは異なります。",
    ],
    [
        "目前版本的引擎外掛尚未支援場上即時數據",
        "当前版本的引擎插件尚不支持场上实时数据",
        "This Match Plugin version has no live match data yet",
        "현재 매치 플러그인 버전은 실시간 경기 데이터를 지원하지 않습니다",
        "現在の試合プラグインは試合中のリアルタイムデータに未対応です",
    ],
    [
        "這組數值引擎外掛不會處理：第 {slot} 格 = {value}，超過 {max}。",
        "引擎插件不会处理这组数值：第 {slot} 格 = {value}，超过 {max}。",
        "The Match Plugin skips this player. Slot {slot} = {value} exceeds {max}.",
        "매치 플러그인이 이 선수를 건너뜁니다. 슬롯 {slot}의 값({value})이 상한({max})을 초과했습니다.",
        "試合プラグインの処理対象外です。スロット{slot}の値{value}が上限{max}を超えています。",
    ],
    [
        "{mode}（設定檔變體）",
        "{mode}（配置文件变体）",
        "{mode} (config variant)",
        "{mode} (설정 파일 변형)",
        "{mode}（設定ファイルの派生モード）",
    ],
    [
        "{mode}（分檔已自訂，開啟後才生效）",
        "{mode}（分档已自定义，开启后才生效）",
        "{mode} (custom tiers apply when enabled)",
        "{mode} (사용자 지정 등급은 켜면 적용됨)",
        "{mode}（カスタムランクは有効にすると適用されます）",
    ],
    [
        "{tiers}數值",
        "{tiers}数值",
        "{tiers} values",
        "{tiers} 값",
        "{tiers}の値",
    ],
    ["、", "、", ", ", ", ", "、"],
    [
        "{feature}：{value}",
        "{feature}：{value}",
        "{feature}: {value}",
        "{feature}: {value}",
        "{feature}：{value}",
    ],
    [
        "（{feature}仍開啟：{mode}）",
        "（{feature}仍开启：{mode}）",
        " ({feature} stays on: {mode})",
        " ({feature} 유지: {mode})",
        "（{feature}は有効のまま：{mode}）",
    ],
];

/// Looks up a localized label or template. Shared names come from the core vocabulary.
pub fn text(key: StarText, lang: Lang) -> &'static str {
    match key {
        StarText::AppliesAllMatches => vocab::scope_not_limited(lang),
        StarText::AppliesAllNarrow => vocab::match_scope_name(MatchScope::All, lang),
        StarText::StarTitle => vocab::star_flair_feature_name(lang),
        StarText::StarModeOff => vocab::star_flair_mode_name(StarFlairMode::Off, lang).unwrap(),
        StarText::StarModeVanilla => vocab::star_flair_mode_name(StarFlairMode::VanillaCap, lang).unwrap(),
        StarText::StarModeBeyond => vocab::star_flair_mode_name(StarFlairMode::BeyondCap, lang).unwrap(),
        _ if (key as usize) < TABLE.len() => TABLE[key as usize][lang as usize],
        _ => more::TABLE[key as usize - TABLE.len()][lang as usize],
    }
}

pub fn field_guide(field: StarField, lang: Lang) -> [&'static str; 3] {
    more::GUIDE[field as usize].map(|part| part[lang as usize])
}

pub fn star_timing(lang: Lang) -> String {
    fill(
        StarText::StarTiming,
        lang,
        &[
            ("floor", vocab::mechanic_name(Mechanic::BaseFlairFloor, lang)),
            ("target", vocab::mechanic_name(Mechanic::LiveFlairTarget, lang)),
        ],
    )
}

/// Substitutes each named placeholder once, keeping braces in user input literal.
pub fn fill(key: StarText, lang: Lang, args: &[(&str, &str)]) -> String {
    let mut template = text(key, lang);
    let mut result = String::new();
    while let Some((prefix, tail)) = template.split_once('{') {
        let (name, suffix) = tail.split_once('}').expect("closed placeholder");
        result.push_str(prefix);
        let (_, value) = args
            .iter()
            .find(|(k, _)| *k == name)
            .expect("missing template argument");
        result.push_str(value);
        template = suffix;
    }
    result.push_str(template);
    result
}

const TIERS: [StarTier; 3] = [StarTier::T1, StarTier::T2, StarTier::T3];

/// Formats the same tier, input and retained value for the summary and the export toast.
pub fn star_draft_err(error: &DraftError, lang: Lang) -> String {
    let tier = error.cell.tier.select(TIERS);
    fill(
        StarText::StarDraftErr,
        lang,
        &[
            ("tier", vocab::star_tier_name(tier, lang).unwrap()),
            ("field", field_label(error.cell.field, lang)),
            ("value", &error.entered),
            ("max", &error.max.to_string()),
            ("kept", &error.kept.to_string()),
        ],
    )
}

/// Displays configuration-only variants without implying that the ordinary mode was selected.
pub fn star_mode_chip(mode: StarFlairMode, lang: Lang) -> String {
    match vocab::star_flair_mode_name(mode, lang) {
        Some(name) => name.to_owned(),
        None => fill(
            StarText::ModeVariant,
            lang,
            &[("mode", text(StarText::StarModeBeyond, lang))],
        ),
    }
}

/// Star Boost and its display mode for change summaries.
pub fn star_flair_with_mode(mode: StarFlairMode, lang: Lang) -> String {
    format!(
        "{} {}",
        vocab::star_flair_feature_name(lang),
        star_mode_chip(mode, lang)
    )
}

/// Toast suffix when a preset leaves Star Boost enabled.
pub fn star_flair_stays_on_note(mode: StarFlairMode, lang: Lang) -> String {
    fill(
        StarText::StaysOn,
        lang,
        &[
            ("feature", vocab::star_flair_feature_name(lang)),
            ("mode", &star_mode_chip(mode, lang)),
        ],
    )
}

fn changed_tiers(a: &StarFlairConfig, b: &StarFlairConfig) -> impl Iterator<Item = StarTier> {
    TIERS
        .into_iter()
        .zip([a.t1 != b.t1, a.t2 != b.t2, a.t3 != b.t3])
        .filter_map(|(tier, changed)| changed.then_some(tier))
}

/// Counts the mode once and each modified tier once, regardless of the cell count.
pub fn star_change_count(a: &StarFlairConfig, b: &StarFlairConfig) -> usize {
    usize::from(a.mode != b.mode) + changed_tiers(a, b).count()
}

fn feature_value(value: &str, lang: Lang) -> String {
    fill(
        StarText::FeatureValue,
        lang,
        &[("feature", vocab::star_flair_feature_name(lang)), ("value", value)],
    )
}

/// Shows the imported mode or, if unchanged, the names of the altered tiers.
pub fn star_diff_label(from: &StarFlairConfig, to: &StarFlairConfig, lang: Lang) -> Option<String> {
    if from.mode != to.mode {
        return Some(star_flair_with_mode(to.mode, lang));
    }
    let names = changed_tiers(from, to)
        .map(|t| vocab::star_tier_name(t, lang).unwrap())
        .collect::<Vec<_>>();
    if names.is_empty() {
        return None;
    }
    let tiers = names.join(text(StarText::Separator, lang));
    Some(feature_value(
        &fill(StarText::TierChanges, lang, &[("tiers", &tiers)]),
        lang,
    ))
}

/// Omits default-off settings and explains when customized tiers are dormant.
pub fn star_status_fragment(sf: &StarFlairConfig, lang: Lang) -> Option<String> {
    if sf.is_default_off() {
        return None;
    }
    let chip = star_mode_chip(sf.mode, lang);
    let value = if sf.is_enabled() {
        chip
    } else {
        fill(StarText::InactiveTiers, lang, &[("mode", &chip)])
    };
    Some(feature_value(&value, lang))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::star_text_fields::tests::has_cjk_or_fullwidth;

    #[test]
    fn star_flair_mode_text_shows_display_names_never_config_keywords() {
        use fm27_tuner_core::StarFlairMode;
        use fm27_tuner_core::vocab;
        let all = [
            StarFlairMode::Off,
            StarFlairMode::VanillaCap,
            StarFlairMode::BeyondCap,
            StarFlairMode::PressingOnly,
            StarFlairMode::CommentaryOnly,
        ];
        for lang in Lang::ALL {
            for mode in all {
                let with_mode = star_flair_with_mode(mode, lang);
                let note = star_flair_stays_on_note(mode, lang);
                for text in [&with_mode, &note] {
                    assert!(
                        text.contains(vocab::star_flair_feature_name(lang)),
                        "{lang:?} {mode:?}: {text}"
                    );
                    assert!(
                        !text.contains(mode.as_str()),
                        "{lang:?} {mode:?} shows the keyword: {text}"
                    );
                    assert!(!text.contains("plan_"), "{lang:?} {mode:?}: {text}");
                    for old in [
                        "球星 Flair",
                        "스타 Flair",
                        "スター Flair",
                        "明星才华",
                        "明星才華",
                        "Star Flair",
                        "스타 천재성",
                        "スター直観力",
                    ] {
                        assert!(!text.contains(old), "{lang:?} {mode:?} still says {old}: {text}");
                    }
                    if let Some(name) = vocab::star_flair_mode_name(mode, lang) {
                        assert!(text.contains(name), "{lang:?} {mode:?}: {text}");
                    }
                    if matches!(lang, Lang::En | Lang::Ko) {
                        assert!(!has_cjk_or_fullwidth(text), "{lang:?} {mode:?}: {text}");
                    }
                }
            }
        }
    }

    #[test]
    fn zh_tw_modes_use_traditional_game_terms() {
        let lang = Lang::ZhTw;
        let add = |label: String, text: &str| {
            for form in vocab::ZH_TW_FORBIDDEN_SIMPLIFIED {
                assert!(
                    !text.contains(form),
                    "[{label}] zh-TW text contains Simplified {form}: {text}"
                );
            }
        };
        for mode in [
            StarFlairMode::Off,
            StarFlairMode::VanillaCap,
            StarFlairMode::BeyondCap,
            StarFlairMode::PressingOnly,
            StarFlairMode::CommentaryOnly,
        ] {
            add(format!("{mode:?} with_mode"), &star_flair_with_mode(mode, lang));
            add(format!("{mode:?} note"), &star_flair_stays_on_note(mode, lang));
        }
    }

    #[test]
    fn every_star_and_preview_template_in_five_languages() {
        use crate::star_text_fields::{field_hint, tests::assert_localized};
        use std::collections::BTreeSet;

        for (index, key) in ALL.into_iter().enumerate() {
            assert_eq!(key as usize, index);
            assert_localized(|lang| text(key, lang));
        }
        for (field, phrase) in [
            (StarField::MinCa, "潛在能力"),
            (StarField::MinRep, "當前聲望與這一檔"),
            (StarField::CaRepRule, "合併"),
            (StarField::MinFlair, "調校前的才華"),
            (StarField::MinTech, "調校前的技術"),
            (StarField::FlairFloor, "低於下限"),
            (StarField::LiveTarget, "目標值"),
            (StarField::Traits, "勾選的球員習慣"),
        ] {
            assert!(field_guide(field, Lang::ZhTw)[0].contains(phrase));
            for part in 0..3 {
                assert_localized(|lang| field_guide(field, lang)[part]);
            }
            for lang in Lang::ALL {
                let guide = field_guide(field, lang);
                assert!(!guide.contains(&field_hint(field, lang)));
                assert_eq!(guide.into_iter().collect::<BTreeSet<_>>().len(), 3);
            }
        }
        assert_eq!(text(StarText::WsAttr, Lang::ZhTw), "屬性");
        assert_eq!(text(StarText::StarTitle, Lang::En), "Star Boost");
        assert_eq!(text(StarText::PreviewTab, Lang::Ja), "前後比較");
        assert_eq!(text(StarText::FieldColumn, Lang::ZhTw), "欄位");
        assert_eq!(text(StarText::PreviewNoTier, Lang::ZhTw), "不入選");
        assert_eq!(text(StarText::OpenStars, Lang::ZhTw), "到明星工作區查看");
        assert_eq!(
            text(StarText::PreviewStaticNote, Lang::ZhTw),
            "此為依目前設定推算的結果（檔次、區間與機率目標），並非比賽中實際數值。"
        );
        assert_eq!(
            crate::star_text_fields::text(crate::star_text_fields::FieldText::StarTierThree, Lang::ZhTw),
            "★★★ 三星"
        );
        assert_eq!(
            fill(StarText::StarTierTip, Lang::ZhTw, &[("n", "2")]),
            "設定檔：star_flair_tier 2"
        );
        assert_eq!(fill(StarText::FieldMax, Lang::En, &[("max", "100")]), "Max 100");
        let lang = Lang::ZhTw;
        let [one, two, three] = TIERS.map(|tier| vocab::star_tier_name(tier, lang).unwrap());
        assert_eq!(
            fill(StarText::StarSub, lang, &[("one", one), ("two", two), ("three", three)]),
            "由高到低依序比對：三星 → 二星 → 一星，套用第一個符合的檔次。"
        );
        let mode = text(StarText::StarModeBeyond, lang);
        assert_eq!(
            fill(StarText::StarLiveOnly, lang, &[("mode", mode)]),
            "場上才華目標只在「突破上限」生效。"
        );
    }

    #[test]
    fn each_editable_tier_targets_its_own_rule_and_diagnostic() {
        use crate::star_desk::{CellRef, CellTier, StarDesk, StarField::MinCa, cell_value, set_cell};
        let mut sf = StarFlairConfig::default();
        for (tier, ca, name) in [
            (CellTier::One, 145, "一星"),
            (CellTier::Two, 158, "二星"),
            (CellTier::Three, 170, "三星"),
        ] {
            let cell = CellRef { tier, field: MinCa };
            assert_eq!(cell_value(&sf, cell), ca);
            assert!(set_cell(&mut sf, cell, ca + 1));
            let mut desk = StarDesk::default();
            desk.edit_draft(cell, "210");
            let error = &desk.draft_errors(&sf)[0];
            assert_eq!(error.kept, ca + 1);
            assert!(star_draft_err(error, Lang::ZhTw).starts_with(name));
        }
        assert_eq!((sf.t1.min_ca, sf.t2.min_ca, sf.t3.min_ca), (146, 159, 171));
    }

    #[test]
    fn tier_only_import_names_changed_tiers_instead_of_the_unchanged_mode() {
        let before = StarFlairConfig::with_mode(StarFlairMode::VanillaCap);
        let mut after = before.clone();
        let label = |to: &StarFlairConfig| star_diff_label(&before, to, Lang::ZhTw);
        assert_eq!(label(&after), None);
        after.t2.min_ca += 1;
        assert_eq!(label(&after).as_deref(), Some("明星加成：二星數值"));
        after.t3.min_reputation += 1;
        after.t3.flair_floor += 1;
        assert_eq!(label(&after).as_deref(), Some("明星加成：二星、三星數值"));
        assert_eq!(star_change_count(&before, &after), 2);
        after.mode = StarFlairMode::BeyondCap;
        assert_eq!(star_change_count(&before, &after), 3);
        assert!(label(&after).unwrap().contains("突破上限"));
        after = StarFlairConfig::with_mode(StarFlairMode::Off);
        assert!(label(&after).unwrap().contains("關閉"));
        assert_eq!(star_change_count(&before, &after), 1);
    }

    #[test]
    fn config_variants_have_a_chip_and_never_expose_keywords() {
        for mode in [StarFlairMode::CommentaryOnly, StarFlairMode::PressingOnly] {
            for lang in Lang::ALL {
                let chip = star_mode_chip(mode, lang);
                assert!(!chip.is_empty(), "{mode:?} has an empty chip");
                assert!(chip.contains(vocab::star_flair_mode_name(StarFlairMode::BeyondCap, lang).unwrap()));
                for internal in ["plan", "B1", "B2"] {
                    assert!(!chip.contains(internal), "{chip}");
                }
                assert!(star_flair_with_mode(mode, lang).contains(&chip));
                assert!(star_flair_stays_on_note(mode, lang).contains(&chip));
            }
            assert_eq!(star_mode_chip(mode, Lang::ZhTw), "突破上限（設定檔變體）");
            assert_eq!(star_mode_chip(mode, Lang::En), "Beyond Cap (config variant)");
        }
    }

    #[test]
    fn status_distinguishes_custom_inactive_tiers_and_enabled_mode() {
        let mut sf = StarFlairConfig::default();
        assert_eq!(star_status_fragment(&sf, Lang::ZhTw), None);
        sf.t1.min_ca += 1;
        assert_eq!(
            star_status_fragment(&sf, Lang::ZhTw).as_deref(),
            Some("明星加成：關閉（分檔已自訂，開啟後才生效）")
        );
        sf.mode = StarFlairMode::BeyondCap;
        assert_eq!(
            star_status_fragment(&sf, Lang::ZhTw).as_deref(),
            Some("明星加成：突破上限")
        );
        for lang in Lang::ALL {
            let status = star_status_fragment(&sf, lang).unwrap();
            assert!(status.contains(vocab::star_flair_feature_name(lang)));
            assert!(status.contains(&star_mode_chip(sf.mode, lang)));
        }
    }

    #[test]
    fn in_match_notes_only_say_values_may_change_and_may_not_return() {
        let not_yet = ["可能在這場比賽中途就改變", "可能在本场比赛中途就改变", "can alter players' values in the current match", "선수의 수치가 바뀔 수 있으며", "選手の数値が変わることがあり"];
        let promised = ["原版值", "重新計算", "重新计算", "recalculat", "立刻", "right away", "game's own value", "다시 계산", "再計算", "元の値"];
        let next = ["不一定回到修改前", "不一定回到修改前", "may not return to how they were", "돌아가지 않을 수 있습니다", "戻らない場合があります"];
        for lang in Lang::ALL {
            let star = vocab::star_flair_feature_name(lang);
            let note = fill(StarText::StarMatchChangeNote, lang, &[("star", star)]);
            assert!(note.contains(star), "{lang:?} {note}");
            let timing = star_timing(lang);
            assert!(timing.contains(not_yet[lang as usize]), "{lang:?} {timing}");
            assert!(timing.contains(next[lang as usize]), "{lang:?} {timing}");
            assert!(!promised.iter().any(|p| timing.contains(p)), "{lang:?} {timing}");
            assert!(timing.contains(vocab::mechanic_name(Mechanic::BaseFlairFloor, lang)), "{timing}");
            assert!(timing.contains(vocab::mechanic_name(Mechanic::LiveFlairTarget, lang)), "{timing}");
            assert!(!timing.contains(['{', '}']), "{timing}");
        }
        assert!(text(StarText::StarTiming, Lang::En).contains("{floor}"));
        assert!(text(StarText::StarTiming, Lang::En).contains("{target}"));
    }

    #[test]
    fn v23_star_strings_keep_five_lang_terminology_and_grammar_consistent() {
        assert!(!text(StarText::StarModeOffDesc, Lang::En).contains("behaviour"));
        assert!(text(StarText::StarModeOffDesc, Lang::En).contains("behavior"));
        assert!(text(StarText::StarMatchChangeNote, Lang::ZhTw).contains("重放"));
        assert!(text(StarText::StarMatchChangeNote, Lang::Ko).contains("다시 보기"));
        assert!(!text(StarText::PreviewRosterKept, Lang::Ja).contains("リスト"));
        assert!(!text(StarText::PreviewSub, Lang::Ja).contains("リスト"));
        assert!(!text(StarText::PreviewRejected, Lang::Ko).contains("{value}이"));
        assert!(!text(StarText::StarErrorsHead, Lang::En).starts_with("{n} errors"));
        assert!(!text(StarText::StarDraftErrHead, Lang::En).starts_with("{n} fields"));
        assert_eq!(
            crate::star_text_fields::text(crate::star_text_fields::FieldText::PreviewAttrTuning, Lang::ZhCn),
            "属性调校"
        );
        assert_eq!(
            crate::star_text_fields::text(crate::star_text_fields::FieldText::PreviewAttrTuning, Lang::Ja),
            "能力調整"
        );
        for field in crate::star_desk::STAR_FIELDS {
            for part in field_guide(field, Lang::Ko) {
                assert!(!part.contains("선발"), "{field:?}: {part}");
            }
        }
    }
}
