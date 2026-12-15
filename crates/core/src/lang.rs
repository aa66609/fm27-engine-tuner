/// Supported UI & diagnostic languages shared across `fm27-tuner-core` and `fm27-engine-tuner`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Lang {
    ZhTw,
    ZhCn,
    En,
    Ko,
    Ja,
}

impl Lang {
    pub const ALL: [Lang; 5] = [Lang::ZhTw, Lang::ZhCn, Lang::En, Lang::Ko, Lang::Ja];

    /// Compact label displayed on the top-bar language selector button.
    pub fn short_code(self) -> &'static str {
        match self {
            Lang::ZhTw => "繁中",
            Lang::ZhCn => "简中",
            Lang::En => "EN",
            Lang::Ko => "한국어",
            Lang::Ja => "日本語",
        }
    }

    /// Full native name displayed in the language dropdown menu.
    pub fn native_name(self) -> &'static str {
        match self {
            Lang::ZhTw => "繁體中文",
            Lang::ZhCn => "简体中文",
            Lang::En => "English",
            Lang::Ko => "한국어",
            Lang::Ja => "日本語",
        }
    }

    /// Stable BCP-47-like code for configuration persistence.
    pub fn code(self) -> &'static str {
        match self {
            Lang::ZhTw => "zh-TW",
            Lang::ZhCn => "zh-CN",
            Lang::En => "en",
            Lang::Ko => "ko",
            Lang::Ja => "ja",
        }
    }

    /// Parses a persisted language code back into `Lang`.
    pub fn from_code(code: &str) -> Option<Self> {
        match code.trim().to_ascii_lowercase().as_str() {
            "zh-tw" | "zh_tw" | "zhtw" => Some(Lang::ZhTw),
            "zh-cn" | "zh_cn" | "zhcn" => Some(Lang::ZhCn),
            "en" | "en-us" | "en-gb" => Some(Lang::En),
            "ko" | "ko-kr" => Some(Lang::Ko),
            "ja" | "ja-jp" => Some(Lang::Ja),
            _ => None,
        }
    }

    /// Native UI font matched to each script.
    pub fn font(self) -> &'static str {
        #[cfg(target_os = "macos")]
        match self {
            Lang::ZhTw => "PingFang TC",
            Lang::ZhCn => "PingFang SC",
            Lang::En => ".SystemUIFont",
            Lang::Ko => "Apple SD Gothic Neo",
            Lang::Ja => "Hiragino Sans",
        }
        #[cfg(not(target_os = "macos"))]
        match self {
            Lang::ZhTw => "Microsoft JhengHei UI",
            Lang::ZhCn => "Microsoft YaHei UI",
            Lang::En => "Segoe UI",
            Lang::Ko => "Malgun Gothic",
            Lang::Ja => "Yu Gothic UI",
        }
    }
}

/// Shared assertions for the per-module "every diagnostic exists in all 5 languages" tests.
#[cfg(test)]
pub(crate) mod test_support {
    use super::Lang;

    /// `true` when `s` contains a CJK Unified Ideograph (`U+4E00..=U+9FFF`).
    pub(crate) fn has_cjk(s: &str) -> bool {
        s.chars().any(|c| ('\u{4E00}'..='\u{9FFF}').contains(&c))
    }

    /// Asserts one diagnostic is non-empty in every [`Lang`], carries no CJK ideographs in
    /// English or Korean, and is genuinely translated (differs from English) everywhere else.
    pub(crate) fn assert_localized(label: &str, message: impl Fn(Lang) -> String) {
        let en = message(Lang::En);
        for lang in Lang::ALL {
            let msg = message(lang);
            assert!(!msg.trim().is_empty(), "[{label}] empty {lang:?} message");
            if matches!(lang, Lang::En | Lang::Ko) {
                assert!(!has_cjk(&msg), "[{label}] CJK leaked into {lang:?}: {msg}");
            }
            if lang != Lang::En {
                assert_ne!(msg, en, "[{label}] {lang:?} falls back to the English text");
            }
        }
    }

    /// Asserts a zh-TW text writes every game term in Traditional characters (none of
    /// [`crate::vocab::ZH_TW_FORBIDDEN_SIMPLIFIED`]).
    pub(crate) fn assert_traditional_zh_tw(label: &str, text: &str) {
        for form in crate::vocab::ZH_TW_FORBIDDEN_SIMPLIFIED {
            assert!(!text.contains(form), "[{label}] zh-TW text contains Simplified {form}: {text}");
        }
    }
}
