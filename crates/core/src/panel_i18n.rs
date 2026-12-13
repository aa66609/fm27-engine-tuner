//! Localized UI strings for the in-game daily Hero Panel across all 5 languages.

use crate::Lang;

mod edit;
mod shell;
mod tabs;

/// Total number of localized UI keys exported to the in-game panel.
pub const KEY_COUNT: usize = shell::ROWS.len() + edit::ROWS.len() + tabs::ROWS.len();

fn lang_slot(lang: Lang) -> usize {
    match lang {
        Lang::ZhTw => 0,
        Lang::ZhCn => 1,
        Lang::En => 2,
        Lang::Ko => 3,
        Lang::Ja => 4,
    }
}

/// Iterates every `(key, localized_text)` pair for `lang` in deterministic order.
pub fn all_strings(lang: Lang) -> impl Iterator<Item = (&'static str, &'static str)> {
    let idx = lang_slot(lang);
    shell::ROWS
        .iter()
        .chain(edit::ROWS.iter())
        .chain(tabs::ROWS.iter())
        .map(move |&(k, vals)| (k, vals[idx]))
}

/// Looks up one localized UI string by `key` and `lang`.
pub fn get(key: &str, lang: Lang) -> Option<&'static str> {
    let idx = lang_slot(lang);
    shell::ROWS
        .iter()
        .chain(edit::ROWS.iter())
        .chain(tabs::ROWS.iter())
        .find(|&&(k, _)| k == key)
        .map(|&(_, vals)| vals[idx])
}

#[cfg(test)]
mod tests {
    use std::collections::{BTreeSet, HashSet};

    use super::*;
    use crate::lang::test_support::assert_traditional_zh_tw;

    fn extract_placeholders(s: &str) -> BTreeSet<String> {
        let mut out = BTreeSet::new();
        let bytes = s.as_bytes();
        let mut i = 0;
        while i < bytes.len() {
            if bytes[i] == b'{' {
                if let Some(rel) = bytes[i + 1..].iter().position(|&b| b == b'}') {
                    let end = i + 1 + rel;
                    if let Ok(tok) = std::str::from_utf8(&bytes[i..=end]) {
                        out.insert(tok.to_string());
                    }
                    i = end + 1;
                    continue;
                }
            }
            i += 1;
        }
        out
    }

    fn has_cjk_or_fullwidth(s: &str) -> bool {
        s.chars().any(|c| {
            ('\u{4E00}'..='\u{9FFF}').contains(&c)
                || ('\u{3400}'..='\u{4DBF}').contains(&c)
                || ('\u{3040}'..='\u{30FF}').contains(&c)
                || ('\u{3000}'..='\u{303F}').contains(&c)
                || ('\u{FF00}'..='\u{FFEF}').contains(&c)
        })
    }

    #[test]
    fn all_keys_unique_non_empty_and_placeholders_match_across_five_languages() {
        assert_eq!(KEY_COUNT, 211);
        let mut seen = HashSet::new();
        for (key, _) in all_strings(Lang::En) {
            assert!(seen.insert(key), "duplicate panel i18n key: {key}");
        }
        assert_eq!(seen.len(), KEY_COUNT);

        for lang in Lang::ALL {
            assert_eq!(all_strings(lang).count(), KEY_COUNT);
        }

        let forbidden = [
            "Plan A",
            "Plan B",
            "B-1",
            "B-2",
            "plan_",
            "PPM",
            "UID",
            "0x",
            "Flair_rolled",
            "明星分檔",
            "明星分档",
        ];

        for (key, zh_tw) in all_strings(Lang::ZhTw) {
            let ref_ph = extract_placeholders(zh_tw);
            for lang in Lang::ALL {
                let text = get(key, lang).unwrap_or_else(|| panic!("missing {key} for {lang:?}"));
                assert!(!text.trim().is_empty(), "empty text for {key} ({lang:?})");
                assert_eq!(
                    extract_placeholders(text),
                    ref_ph,
                    "placeholder mismatch for {key} ({lang:?}): {text}"
                );
                for bad in forbidden {
                    assert!(
                        !text.contains(bad),
                        "forbidden token '{bad}' in {key} ({lang:?}): {text}"
                    );
                }
                if matches!(lang, Lang::En | Lang::Ko) {
                    assert!(
                        !has_cjk_or_fullwidth(text),
                        "CJK/fullwidth leaked into {key} ({lang:?}): {text}"
                    );
                }
            }

            assert_traditional_zh_tw(key, zh_tw);
            assert!(!zh_tw.contains('“') && !zh_tw.contains('”'), "curly quotes in zh-TW {key}: {zh_tw}");

            let zh_cn = get(key, Lang::ZhCn).unwrap();
            assert!(
                !zh_cn.contains('「')
                    && !zh_cn.contains('」')
                    && !zh_cn.contains('『')
                    && !zh_cn.contains('』')
                    && !zh_cn.contains("模组"),
                "zh-CN hygiene violation in {key}: {zh_cn}"
            );
        }
    }

    #[test]
    fn get_returns_none_for_unknown_key() {
        assert_eq!(get("nonexistent.key", Lang::En), None);
        assert_eq!(get("panel.subtitle", Lang::ZhTw), Some("英雄面板"));
        assert_eq!(get("panel.subtitle", Lang::En), Some("Hero Panel"));
        assert_eq!(get("panel.subtitle", Lang::Ko), Some("히어로 패널"));
        assert_eq!(get("panel.subtitle", Lang::Ja), Some("ヒーローパネル"));
    }
}
