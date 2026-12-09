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

    /// Native Windows UI font matched to each script.
    pub fn font(self) -> &'static str {
        match self {
            Lang::ZhTw => "Microsoft JhengHei UI",
            Lang::ZhCn => "Microsoft YaHei UI",
            Lang::En => "Segoe UI",
            Lang::Ko => "Malgun Gothic",
            Lang::Ja => "Yu Gothic UI",
        }
    }
}
