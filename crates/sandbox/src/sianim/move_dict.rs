//! Clip classification and 5-language move display label builder.

use super::move_rules::{SKILL_NAME_RULES, match_featured_index};
use super::pack_cat::action_enum_name;
use super::ppm_hints::PpmHintKind;
use super::types::{AnimCategoryId, AnimTier};
use fm27_tuner_core::Lang;

/// Classification output for one `pack.cat` clip.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ClipClassification {
    pub category: AnimCategoryId,
    pub sub_category: String,
    pub tier: AnimTier,
    pub tier_label: String,
    pub is_hidden: bool,
    pub ppm_hint_kind: PpmHintKind,
    pub ppm_hint: String,
    pub ppm_hint_zh_cn: String,
    pub ppm_hint_en: String,
    pub ppm_hint_ko: String,
    pub ppm_hint_ja: String,
}

/// 5-language formatted display labels and search aliases for a clip.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MoveLabels {
    pub label_zh_tw: String,
    pub label_zh_cn: String,
    pub label_en: String,
    pub label_ko: String,
    pub label_ja: String,
    pub extra_aliases: String,
}

fn contains_word_ascii(low: &str, word: &str) -> bool {
    let bytes = low.as_bytes();
    let wlen = word.len();
    let mut start = 0usize;
    while let Some(pos) = low[start..].find(word) {
        let abs = start + pos;
        let left_ok = abs == 0 || !(bytes[abs - 1].is_ascii_alphanumeric() || bytes[abs - 1] == b'_');
        let right = abs + wlen;
        let right_ok = right >= bytes.len() || !(bytes[right].is_ascii_alphanumeric() || bytes[right] == b'_');
        if left_ok && right_ok {
            return true;
        }
        start = abs + wlen;
    }
    false
}

fn extract_variant_suffix(base_name: &str) -> String {
    let Some(pos) = base_name.rfind('_') else {
        return String::new();
    };
    let tail = &base_name[pos + 1..];
    let low_tail = tail.to_ascii_lowercase();
    if low_tail == "osa" || low_tail == "hed" {
        return tail.to_ascii_uppercase();
    }
    let bytes = tail.as_bytes();
    if bytes.len() >= 2
        && bytes[..bytes.len() - 1].iter().all(u8::is_ascii_digit)
        && bytes[bytes.len() - 1].is_ascii_alphabetic()
    {
        return tail.to_ascii_uppercase();
    }
    String::new()
}

fn clean_fallback_name(base_name: &str) -> String {
    let stripped = base_name
        .strip_prefix("f_")
        .or_else(|| base_name.strip_prefix("m_"))
        .unwrap_or(base_name);
    let trimmed = if let Some(pos) = stripped.rfind('_') {
        let tail = &stripped[pos + 1..];
        let b = tail.as_bytes();
        let is_num_var = !b.is_empty()
            && (b.iter().all(u8::is_ascii_digit)
                || (b.len() >= 2
                    && b[..b.len() - 1].iter().all(u8::is_ascii_digit)
                    && b[b.len() - 1].is_ascii_alphabetic()));
        if is_num_var { &stripped[..pos] } else { stripped }
    } else {
        stripped
    };
    let spaced = trimmed.replace('_', " ");
    let s = spaced.trim();
    let mut chars = s.chars();
    match chars.next() {
        Some(first) => first.to_uppercase().collect::<String>() + chars.as_str(),
        None => base_name.to_string(),
    }
}

struct ModifierTag {
    zh_tw: &'static str,
    zh_cn: &'static str,
    en: &'static str,
    ko: &'static str,
    ja: &'static str,
}

fn collect_modifiers(low: &str) -> Vec<ModifierTag> {
    let mut tags = Vec::new();
    if contains_word_ascii(low, "run") || low.contains("_run_") {
        tags.push(ModifierTag { zh_tw: "奔跑", zh_cn: "奔跑", en: "Run", ko: "주행", ja: "ラン" });
    } else if contains_word_ascii(low, "jog") || low.contains("_jog_") {
        tags.push(ModifierTag { zh_tw: "慢跑", zh_cn: "慢跑", en: "Jog", ko: "조깅", ja: "ジョグ" });
    } else if contains_word_ascii(low, "sprint") {
        tags.push(ModifierTag { zh_tw: "衝刺", zh_cn: "冲刺", en: "Sprint", ko: "스프린트", ja: "スプリント" });
    } else if contains_word_ascii(low, "stand") {
        tags.push(ModifierTag { zh_tw: "定點", zh_cn: "定点", en: "Stand", ko: "정지", ja: "静止" });
    }

    let has_left = low.contains("_left") || low.contains("left_");
    let has_right = low.contains("_right") || low.contains("right_");
    if has_left && !has_right {
        tags.push(ModifierTag { zh_tw: "左向", zh_cn: "左向", en: "Left", ko: "좌측", ja: "左" });
    } else if has_right && !has_left {
        tags.push(ModifierTag { zh_tw: "右向", zh_cn: "右向", en: "Right", ko: "우측", ja: "右" });
    }

    if contains_word_ascii(low, "hard") {
        tags.push(ModifierTag { zh_tw: "大力", zh_cn: "大力", en: "Hard", ko: "강하게", ja: "強" });
    } else if contains_word_ascii(low, "soft") || contains_word_ascii(low, "light") {
        tags.push(ModifierTag { zh_tw: "輕巧", zh_cn: "轻巧", en: "Soft", ko: "가볍게", ja: "弱" });
    }
    tags
}

fn append_suffix(base: &str, tags: &[&str], variant: &str) -> String {
    let joined_tags = tags.iter().take(2).copied().collect::<Vec<_>>().join("·");
    let suffix = match (joined_tags.is_empty(), variant.is_empty()) {
        (true, true) => String::new(),
        (false, true) => joined_tags,
        (true, false) => variant.to_string(),
        (false, false) => format!("{joined_tags} {variant}"),
    };
    if !suffix.is_empty() && !base.contains(&suffix) {
        format!("{base} ({suffix})")
    } else {
        base.to_string()
    }
}

/// Builds 5-language display labels and cross-script search aliases for a `pack.cat` clip.
pub fn build_multilang_labels(
    rel_path: &str,
    base_name: &str,
    action_ids: &[u32],
    is_hidden: bool,
) -> MoveLabels {
    let low = format!("{rel_path} {base_name}").to_ascii_lowercase();
    let matched = SKILL_NAME_RULES.iter().find(|r| r.pat.matches(&low));
    let fallback = clean_fallback_name(base_name);
    let (tw, cn, en, ko, ja, mut aliases) = match matched {
        Some(r) => (r.zh_tw, r.zh_cn, r.en, r.ko, r.ja, r.aliases.to_string()),
        None => (fallback.as_str(), fallback.as_str(), fallback.as_str(), fallback.as_str(), fallback.as_str(), String::new()),
    };

    let mods = collect_modifiers(&low);
    let variant = extract_variant_suffix(base_name);
    let tw_tags: Vec<&str> = mods.iter().map(|m| m.zh_tw).collect();
    let cn_tags: Vec<&str> = mods.iter().map(|m| m.zh_cn).collect();
    let en_tags: Vec<&str> = mods.iter().map(|m| m.en).collect();
    let ko_tags: Vec<&str> = mods.iter().map(|m| m.ko).collect();
    let ja_tags: Vec<&str> = mods.iter().map(|m| m.ja).collect();

    if is_hidden {
        aliases.push_str(" 隱藏 隐藏 封存 未啟用 未启用 hidden disabled none 隠し 封印");
    }
    for &aid in action_ids {
        aliases.push(' ');
        aliases.push_str(&action_enum_name(aid));
    }
    MoveLabels {
        label_zh_tw: append_suffix(tw, &tw_tags, &variant),
        label_zh_cn: append_suffix(cn, &cn_tags, &variant),
        label_en: append_suffix(en, &en_tags, &variant),
        label_ko: append_suffix(ko, &ko_tags, &variant),
        label_ja: append_suffix(ja, &ja_tags, &variant),
        extra_aliases: aliases,
    }
}

/// Evaluates whether a `pack.cat` clip claims one of the 33 curated showcase featured slots.
pub fn match_featured_pattern(rel_path: &str, claimed: &mut [bool; 33]) -> bool {
    match_featured_index(&rel_path.to_ascii_lowercase(), claimed)
}

fn classify_skills(action_ids: &[u32], only_none: bool) -> (AnimTier, &'static str, bool, PpmHintKind) {
    if action_ids.contains(&6) {
        (AnimTier::Rare, "RARE 罕見花式", false, PpmHintKind::SkillRare)
    } else if action_ids.contains(&5) {
        (AnimTier::Flair, "FLAIR 華麗花式", false, PpmHintKind::SkillFlair)
    } else if action_ids.contains(&4) {
        (AnimTier::Basic, "BASIC 基礎花式", false, PpmHintKind::SkillBasic)
    } else if only_none {
        let hint = if action_ids.contains(&0) { PpmHintKind::SkillHiddenNone } else { PpmHintKind::SkillHiddenUntagged };
        (AnimTier::Hidden, "隱藏封存", true, hint)
    } else {
        (AnimTier::Basic, "KICK 花式", false, PpmHintKind::SkillKickInline)
    }
}

fn classify_special_kicks(low: &str, action_ids: &[u32]) -> (AnimTier, &'static str, PpmHintKind) {
    if action_ids.contains(&2) || low.contains("rabona") {
        (AnimTier::Rabona, "RABONA 插花腳", PpmHintKind::KickRabona)
    } else if action_ids.contains(&3) || low.contains("overhead") || low.contains("bicycle") {
        (AnimTier::Overhead, "OVERHEAD 倒鉤", PpmHintKind::KickOverhead)
    } else if action_ids.contains(&10) {
        (AnimTier::Flair, "魚躍衝頂", PpmHintKind::HeaderDive)
    } else if low.contains("trivela") || low.contains("outside") {
        (AnimTier::Flair, "外腳背", PpmHintKind::KickOutsideFoot)
    } else if low.contains("backheel") || low.contains("_heel_") {
        (AnimTier::Flair, "腳後跟", PpmHintKind::KickBackheel)
    } else if low.contains("volley") || low.contains("chip") || low.contains("panenka") {
        (AnimTier::Flair, "特技射傳", PpmHintKind::KickVolleyChip)
    } else {
        (AnimTier::Standard, "射門/傳中", PpmHintKind::KickShootCross)
    }
}

fn classify_goalkeeper(action_ids: &[u32]) -> (&'static str, PpmHintKind) {
    if action_ids.contains(&20) {
        ("魚躍抱球", PpmHintKind::GkCatchDive)
    } else if action_ids.contains(&22) {
        ("魚躍托出", PpmHintKind::GkParryDive)
    } else if action_ids.contains(&24) {
        ("K-Block", PpmHintKind::GkKblock)
    } else if action_ids.contains(&23) {
        ("張臂封堵", PpmHintKind::GkSpread)
    } else if action_ids.contains(&45) {
        ("極限伸展", PpmHintKind::GkStretch)
    } else if action_ids.contains(&19) {
        ("抱球撲救", PpmHintKind::GkCatch)
    } else if action_ids.contains(&21) {
        ("擋出撲救", PpmHintKind::GkParry)
    } else if action_ids.contains(&17) || action_ids.contains(&18) || action_ids.contains(&7) {
        ("門將發球", PpmHintKind::GkDistribution)
    } else {
        ("門將動作", PpmHintKind::GkAction)
    }
}

fn classify_defending(action_ids: &[u32], is_action_folder: bool, only_none: bool) -> (AnimTier, &'static str, bool, PpmHintKind) {
    if is_action_folder && only_none {
        (AnimTier::Hidden, "隱藏封存", true, PpmHintKind::DefendHiddenNone)
    } else if action_ids.contains(&30) {
        (AnimTier::Defend, "雙腳飛鏟", false, PpmHintKind::TackleTwoFooted)
    } else if action_ids.contains(&29) {
        (AnimTier::Defend, "滑鏟搶斷", false, PpmHintKind::TackleSliding)
    } else if action_ids.contains(&28) {
        (AnimTier::Defend, "站立搶斷", false, PpmHintKind::TackleStanding)
    } else if action_ids.contains(&31) || action_ids.contains(&32) || action_ids.contains(&26) {
        (AnimTier::Defend, "戰術犯規", false, PpmHintKind::DefendFoul)
    } else if action_ids.iter().any(|id| matches!(id, 33..=36)) {
        (AnimTier::Defend, "被鏟反應", false, PpmHintKind::GetTackled)
    } else {
        (AnimTier::Defend, "防守對抗", false, PpmHintKind::DefendDuel)
    }
}

fn is_special_kick_clip(low: &str, action_ids: &[u32]) -> bool {
    if low.contains("/tackle") {
        return false;
    }
    action_ids.iter().any(|&id| matches!(id, 2 | 3 | 10))
        || ["rabona", "overhead", "bicycle", "volley", "trivela", "backheel", "chip", "panenka", "scissor", "/kick/shoot", "/kick/cross"]
            .iter()
            .any(|kw| low.contains(kw))
        || (low.contains("/kick/") && low.contains("_heel_"))
}

fn classify_other(low: &str, action_ids: &[u32]) -> (&'static str, PpmHintKind) {
    if low.contains("referee") || low.contains("linesman") || action_ids.iter().any(|&id| matches!(id, 42..=44)) {
        ("裁判執法", PpmHintKind::MatchOfficial)
    } else if low.contains("cutscene") || low.contains("manager") {
        ("過場/教練", PpmHintKind::CutsceneManager)
    } else if low.contains("gesture") {
        ("情緒手勢", PpmHintKind::Gesture)
    } else {
        ("場邊/其他", PpmHintKind::ContextMisc)
    }
}

/// Classifies a `pack.cat` clip into category, sub-category, tier, hidden flag, and 5-language PPM hint.
pub fn classify_pack_clip(rel_path: &str, action_ids: &[u32]) -> ClipClassification {
    let low = rel_path.to_ascii_lowercase();
    let sub_category = rel_path.split('/').nth(2).unwrap_or("general").to_string();
    let is_action_folder = low.contains("/actions/");
    let only_none = action_ids.is_empty() || action_ids.iter().all(|&id| id == 0);
    let has = |id: u32| action_ids.contains(&id);

    let is_celebration = low.contains("celebrat") || has(41);
    let is_official_or_cutscene = !is_celebration
        && (low.starts_with("cutscene/")
            || low.contains("/ref/")
            || low.contains("referee")
            || low.contains("linesman")
            || low.contains("/gestures/"));

    let (category, tier, tier_label, is_hidden, ppm_hint_kind) =
        if is_official_or_cutscene {
            let (tl, hint) = classify_other(&low, action_ids);
            (AnimCategoryId::Other, AnimTier::Standard, tl, false, hint)
        } else if low.contains("/actions/skills/") || has(4) || has(5) || has(6) {
            let (t, tl, h, hint) = classify_skills(action_ids, only_none);
            (AnimCategoryId::Skills, t, tl, h, hint)
        } else if is_special_kick_clip(&low, action_ids) {
            if is_action_folder && only_none {
                (AnimCategoryId::SpecialKicks, AnimTier::Hidden, "隱藏封存", true, PpmHintKind::PassHiddenNone)
            } else {
                let (t, tl, hint) = classify_special_kicks(&low, action_ids);
                (AnimCategoryId::SpecialKicks, t, tl, false, hint)
            }
        } else if low.contains("/gk") || low.contains("goalkeeper") || action_ids.iter().any(|&id| id == 7 || (17..=25).contains(&id) || id == 45) {
            let (tl, hint) = classify_goalkeeper(action_ids);
            (AnimCategoryId::Goalkeeper, AnimTier::Gk, tl, false, hint)
        } else if low.contains("tackle") || low.contains("/defend") || action_ids.iter().any(|&id| id == 12 || (26..=37).contains(&id)) {
            let (t, tl, h, hint) = classify_defending(action_ids, is_action_folder, only_none);
            (AnimCategoryId::Defending, t, tl, h, hint)
        } else if low.contains("celebrat") || has(41) {
            let tl = if has(41) { "跑動大慶祝" } else { "進球慶祝" };
            let hint = if has(41) { PpmHintKind::CelebrateMovingBig } else { PpmHintKind::CelebrateGoal };
            (AnimCategoryId::Celebrations, AnimTier::Celebrate, tl, false, hint)
        } else if low.contains("warm_up") || low.contains("warmup") {
            let (tl, hint) = classify_other(&low, action_ids);
            (AnimCategoryId::Other, AnimTier::Standard, tl, false, hint)
        } else if low.contains("/dribbl") || low.contains("turn_on_ball") || low.contains("hold_up") || has(8) {
            if is_action_folder && only_none {
                (AnimCategoryId::Dribbling, AnimTier::Hidden, "隱藏封存", true, PpmHintKind::DribbleHiddenNone)
            } else if has(8) {
                (AnimCategoryId::Dribbling, AnimTier::Basic, "背身護球", false, PpmHintKind::HoldUpBall)
            } else {
                (AnimCategoryId::Dribbling, AnimTier::Standard, "盤帶變向", false, PpmHintKind::DribbleTurn)
            }
        } else if action_ids.iter().any(|&id| matches!(id, 1 | 9 | 13..=16))
            || ["/kick/", "/header", "/pass", "/control", "throw_in"].iter().any(|kw| low.contains(kw))
        {
            if is_action_folder && only_none {
                (AnimCategoryId::PassesControl, AnimTier::Hidden, "隱藏封存", true, PpmHintKind::PassHiddenNone)
            } else if has(9) {
                (AnimCategoryId::PassesControl, AnimTier::Standard, "頭球爭頂", false, PpmHintKind::HeaderContest)
            } else if has(16) {
                (AnimCategoryId::PassesControl, AnimTier::Standard, "界外球", false, PpmHintKind::ThrowIn)
            } else {
                (AnimCategoryId::PassesControl, AnimTier::Standard, "傳控球", false, PpmHintKind::PassControlKick)
            }
        } else {
            let (tl, hint) = classify_other(&low, action_ids);
            (AnimCategoryId::Other, AnimTier::Standard, tl, false, hint)
        };

    ClipClassification {
        category,
        sub_category,
        tier,
        tier_label: tier_label.to_string(),
        is_hidden,
        ppm_hint_kind,
        ppm_hint: ppm_hint_kind.text(Lang::ZhTw).to_string(),
        ppm_hint_zh_cn: ppm_hint_kind.text(Lang::ZhCn).to_string(),
        ppm_hint_en: ppm_hint_kind.text(Lang::En).to_string(),
        ppm_hint_ko: ppm_hint_kind.text(Lang::Ko).to_string(),
        ppm_hint_ja: ppm_hint_kind.text(Lang::Ja).to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a19_special_kick_action_folder_only_none_clip_4152_is_classified_hidden() {
        let hidden = classify_pack_clip(
            "male/actions/kick/pass/move/forward_in_135d_out_270d_soft_10cm_heel_01a",
            &[0],
        );
        assert_eq!(hidden.category, AnimCategoryId::SpecialKicks);
        assert_eq!(hidden.tier, AnimTier::Hidden);
        assert!(hidden.is_hidden);

        let active = classify_pack_clip(
            "male/actions/kick/pass/move/forward_in_135d_out_270d_soft_10cm_heel_01a",
            &[1],
        );
        assert_eq!(active.category, AnimCategoryId::SpecialKicks);
        assert_eq!(active.tier, AnimTier::Flair);
        assert!(!active.is_hidden);
    }
}
