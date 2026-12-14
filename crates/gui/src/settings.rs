use crate::i18n::Lang;
use crate::ui_scale::{DEFAULT_UI_ZOOM, clamp_ui_zoom};
use anyhow::{Context, Result};
use std::fs;
use std::path::{Path, PathBuf};

/// User language preference persisted in `settings.json`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LangPref {
    Auto,
    Fixed(Lang),
}

impl LangPref {
    pub fn code(self) -> &'static str {
        match self {
            LangPref::Auto => "auto",
            LangPref::Fixed(lang) => lang.code(),
        }
    }

    pub fn from_code(raw: &str) -> Option<Self> {
        let trimmed = raw.trim();
        if trimmed.eq_ignore_ascii_case("auto") {
            return Some(LangPref::Auto);
        }
        Lang::from_code(trimmed).map(LangPref::Fixed)
    }

    pub fn resolve(self) -> Lang {
        match self {
            LangPref::Auto => detect_system_lang(),
            LangPref::Fixed(lang) => lang,
        }
    }
}

/// Persistent application settings (`%APPDATA%\FM27EngineTuner\settings.json`).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct AppSettings {
    pub lang_pref: LangPref,
    pub ui_zoom: f32,
    pub auto_scale: bool,
}

impl Default for AppSettings {
    fn default() -> Self {
        Self {
            lang_pref: LangPref::Auto,
            ui_zoom: DEFAULT_UI_ZOOM,
            auto_scale: true,
        }
    }
}

/// Default settings storage path: `%APPDATA%\FM27EngineTuner\settings.json`
/// (falls back to `<exe_dir>\fm27-engine-tuner-settings.json`).
pub fn default_settings_path() -> PathBuf {
    #[cfg(target_os = "macos")]
    if let Ok(home) = std::env::var("HOME") {
        return PathBuf::from(home)
            .join("Library/Application Support/FM27EngineTuner/settings.json");
    }
    if let Ok(appdata) = std::env::var("APPDATA") {
        if !appdata.trim().is_empty() {
            return PathBuf::from(appdata)
                .join("FM27EngineTuner")
                .join("settings.json");
        }
    }
    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe.parent() {
            return dir.join("fm27-engine-tuner-settings.json");
        }
    }
    PathBuf::from("fm27-engine-tuner-settings.json")
}

/// Loads `AppSettings` from `path`, defaulting to `LangPref::Auto` if missing or invalid.
pub fn load_settings_from_path(path: &Path) -> AppSettings {
    let Ok(text) = fs::read_to_string(path) else {
        return AppSettings::default();
    };
    parse_settings_json(&text)
}

/// Atomically persists `AppSettings` as clean JSON (`lang`, `ui_zoom`, `auto_scale`).
pub fn save_settings_to_path(path: &Path, settings: &AppSettings) -> Result<()> {
    if let Some(parent) = path.parent() {
        if !parent.as_os_str().is_empty() {
            fs::create_dir_all(parent).with_context(|| {
                format!("Failed to create settings directory: {}", parent.display())
            })?;
        }
    }
    let json = serialize_settings_json(settings);
    let tmp = path.with_extension("json.tmp");
    fs::write(&tmp, json.as_bytes()).with_context(|| {
        format!(
            "Failed to write temporary settings file: {}",
            tmp.display()
        )
    })?;
    if fs::rename(&tmp, path).is_err() {
        fs::write(path, json.as_bytes())
            .with_context(|| format!("Failed to write settings file: {}", path.display()))?;
        let _ = fs::remove_file(&tmp);
    }
    Ok(())
}

pub fn serialize_settings_json(settings: &AppSettings) -> String {
    let zoom = clamp_ui_zoom(settings.ui_zoom);
    let auto_str = if settings.auto_scale { "true" } else { "false" };
    format!(
        "{{\n  \"lang\": \"{}\",\n  \"ui_zoom\": {:.2},\n  \"auto_scale\": {}\n}}\n",
        settings.lang_pref.code(),
        zoom,
        auto_str
    )
}

pub fn parse_settings_json(raw: &str) -> AppSettings {
    let text = raw.trim_start_matches('\u{feff}');
    let mut out = AppSettings::default();
    if let Some(val) = extract_json_string_field(text, "lang")
        && let Some(pref) = LangPref::from_code(&val)
    {
        out.lang_pref = pref;
    }
    if let Some(zoom) = extract_json_number_field(text, "ui_zoom") {
        out.ui_zoom = clamp_ui_zoom(zoom);
    }
    if let Some(auto) = extract_json_bool_field(text, "auto_scale") {
        out.auto_scale = auto;
    }
    out
}

fn is_json_value_terminator(ch: char) -> bool {
    ch.is_ascii_whitespace() || matches!(ch, ',' | '}' | ']')
}

fn extract_json_number_field(text: &str, field: &str) -> Option<f32> {
    let needle = format!("\"{field}\"");
    let mut rest = text;
    while let Some(idx) = rest.find(&needle) {
        let after_key = rest[idx + needle.len()..].trim_start();
        if let Some(after_colon) = after_key.strip_prefix(':') {
            let after_ws = after_colon.trim_start();
            let end = after_ws
                .find(is_json_value_terminator)
                .unwrap_or(after_ws.len());
            let tok = &after_ws[..end];
            if !tok.is_empty()
                && let Ok(v) = tok.parse::<f32>()
                && v.is_finite()
            {
                return Some(v);
            }
        }
        rest = &rest[idx + needle.len()..];
    }
    None
}

fn extract_json_bool_field(text: &str, field: &str) -> Option<bool> {
    let needle = format!("\"{field}\"");
    let mut rest = text;
    while let Some(idx) = rest.find(&needle) {
        let after_key = rest[idx + needle.len()..].trim_start();
        if let Some(after_colon) = after_key.strip_prefix(':') {
            let after_ws = after_colon.trim_start();
            let end = after_ws
                .find(is_json_value_terminator)
                .unwrap_or(after_ws.len());
            match &after_ws[..end] {
                "true" => return Some(true),
                "false" => return Some(false),
                _ => {}
            }
        }
        rest = &rest[idx + needle.len()..];
    }
    None
}

fn extract_json_string_field(text: &str, field: &str) -> Option<String> {
    let needle = format!("\"{field}\"");
    let mut rest = text;
    while let Some(idx) = rest.find(&needle) {
        let after_key = rest[idx + needle.len()..].trim_start();
        if let Some(after_colon) = after_key.strip_prefix(':') {
            let after_ws = after_colon.trim_start();
            if let Some(inner) = after_ws.strip_prefix('"') {
                let mut out = String::new();
                let mut chars = inner.chars();
                while let Some(ch) = chars.next() {
                    if ch == '\\' {
                        if let Some(esc) = chars.next() {
                            match esc {
                                '"' => out.push('"'),
                                '\\' => out.push('\\'),
                                '/' => out.push('/'),
                                'n' => out.push('\n'),
                                'r' => out.push('\r'),
                                't' => out.push('\t'),
                                other => out.push(other),
                            }
                        } else {
                            return None;
                        }
                    } else if ch == '"' {
                        return Some(out);
                    } else {
                        out.push(ch);
                    }
                }
                return None;
            }
        }
        rest = &rest[idx + needle.len()..];
    }
    None
}

/// Maps any BCP-47 / POSIX locale tag to one of the 5 supported UI languages.
pub fn map_locale_tag_to_lang(tag: &str) -> Lang {
    let base = tag
        .trim()
        .split(['.', '@'])
        .next()
        .unwrap_or("")
        .trim();
    if base.is_empty() {
        return Lang::En;
    }
    let norm = base.replace('_', "-").to_ascii_lowercase();

    if norm == "zh-tw"
        || norm.starts_with("zh-tw-")
        || norm == "zh-hk"
        || norm.starts_with("zh-hk-")
        || norm == "zh-mo"
        || norm.starts_with("zh-mo-")
        || norm.contains("-hant")
    {
        return Lang::ZhTw;
    }
    if norm == "zh" || norm.starts_with("zh-") || norm.contains("-hans") {
        return Lang::ZhCn;
    }
    if norm == "ja" || norm.starts_with("ja-") {
        return Lang::Ja;
    }
    if norm == "ko" || norm.starts_with("ko-") {
        return Lang::Ko;
    }
    Lang::En
}

/// Reads the current Windows user preferred UI display language via
/// `kernel32!GetUserPreferredUILanguages(MUI_LANGUAGE_NAME)`, falling back to
/// `kernel32!GetUserDefaultLocaleName` if unavailable.
#[cfg(target_os = "windows")]
pub fn detect_system_locale_tag() -> Option<String> {
    const MUI_LANGUAGE_NAME: u32 = 0x8;

    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn GetUserPreferredUILanguages(
            dw_flags: u32,
            pul_num_languages: *mut u32,
            pwsz_languages_buffer: *mut u16,
            pcch_languages_buffer: *mut u32,
        ) -> i32;
        fn GetUserDefaultLocaleName(lp_locale_name: *mut u16, cch_locale_name: i32) -> i32;
    }

    // 1. Prefer OS UI Display Language (e.g. "en-US" even when Regional Format is "zh-TW").
    let mut num_langs: u32 = 0;
    let mut cch_buf: u32 = 0;
    let ok_size = unsafe {
        GetUserPreferredUILanguages(
            MUI_LANGUAGE_NAME,
            &mut num_langs,
            std::ptr::null_mut(),
            &mut cch_buf,
        )
    };
    if ok_size != 0 && cch_buf > 1 {
        let mut ui_buf = vec![0u16; cch_buf as usize];
        let mut out_langs: u32 = 0;
        let mut out_cch: u32 = cch_buf;
        let ok_read = unsafe {
            GetUserPreferredUILanguages(
                MUI_LANGUAGE_NAME,
                &mut out_langs,
                ui_buf.as_mut_ptr(),
                &mut out_cch,
            )
        };
        if ok_read != 0 && out_langs > 0 {
            let max_len = (out_cch as usize).min(ui_buf.len());
            let end = ui_buf[..max_len]
                .iter()
                .position(|&c| c == 0)
                .unwrap_or(max_len);
            if end > 0 {
                let first = String::from_utf16_lossy(&ui_buf[..end]);
                if !first.trim().is_empty() {
                    return Some(first);
                }
            }
        }
    }

    // 2. Fallback to user default regional locale name (LOCALE_NAME_MAX_LENGTH = 85).
    let mut buf = [0u16; 85];
    let len = unsafe { GetUserDefaultLocaleName(buf.as_mut_ptr(), buf.len() as i32) };
    if len <= 0 {
        return None;
    }
    let max_len = (len as usize).min(buf.len());
    let end = buf[..max_len]
        .iter()
        .position(|&c| c == 0)
        .unwrap_or(max_len);
    if end == 0 {
        return None;
    }
    Some(String::from_utf16_lossy(&buf[..end]))
}

#[cfg(not(target_os = "windows"))]
pub fn detect_system_locale_tag() -> Option<String> {
    for key in ["LC_ALL", "LC_MESSAGES", "LANG"] {
        if let Ok(val) = std::env::var(key) {
            let trimmed = val.trim();
            if !trimmed.is_empty() && !trimmed.eq_ignore_ascii_case("C") && !trimmed.eq_ignore_ascii_case("POSIX") {
                return Some(trimmed.to_string());
            }
        }
    }
    None
}

pub fn detect_system_lang() -> Lang {
    detect_system_locale_tag()
        .as_deref()
        .map(map_locale_tag_to_lang)
        .unwrap_or(Lang::En)
}

/// Resolves persisted settings and the effective startup UI language before opening the main window.
pub fn resolve_startup_lang() -> (AppSettings, Lang) {
    let path = default_settings_path();
    let settings = load_settings_from_path(&path);
    let lang = settings.lang_pref.resolve();
    (settings, lang)
}

/// Returns the localized OS window title for the main application window.
pub fn window_title_for_lang(lang: Lang) -> &'static str {
    match lang {
        Lang::ZhTw => "FM27 引擎調校台 v2",
        Lang::ZhCn => "FM27 引擎调校台 v2",
        Lang::En => "FM27 Engine Tuner v2",
        Lang::Ko => "FM27 엔진 튜너 v2",
        Lang::Ja => "FM27 エンジンチューナー v2",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn maps_all_locale_variants_accurately() {
        for tag in [
            "zh-TW",
            "zh-tw",
            "zh_TW",
            "zh-HK",
            "zh-MO",
            "zh-Hant",
            "zh-Hant-TW",
            "zh-Hant-HK",
            "zh-Hant-MO",
            "zh-Hant-US",
            "zh_TW.UTF-8",
        ] {
            assert_eq!(
                map_locale_tag_to_lang(tag),
                Lang::ZhTw,
                "expected ZhTw for tag {tag:?}"
            );
        }

        for tag in [
            "zh-CN",
            "zh-cn",
            "zh_CN",
            "zh-SG",
            "zh-Hans",
            "zh-Hans-CN",
            "zh-Hans-SG",
            "zh-Hans-HK",
            "zh",
            "zh-MY",
            "zh_CN.UTF-8",
        ] {
            assert_eq!(
                map_locale_tag_to_lang(tag),
                Lang::ZhCn,
                "expected ZhCn for tag {tag:?}"
            );
        }

        for tag in ["ja", "ja-JP", "JA-jp", "ja_JP.UTF-8"] {
            assert_eq!(
                map_locale_tag_to_lang(tag),
                Lang::Ja,
                "expected Ja for tag {tag:?}"
            );
        }

        for tag in ["ko", "ko-KR", "KO-kr", "ko_KR.UTF-8"] {
            assert_eq!(
                map_locale_tag_to_lang(tag),
                Lang::Ko,
                "expected Ko for tag {tag:?}"
            );
        }

        for tag in [
            "",
            "   ",
            "en",
            "en-US",
            "en-GB",
            "fr-FR",
            "de-DE",
            "es-ES",
            "it-IT",
            "pt-BR",
            "ru-RU",
            "C",
        ] {
            assert_eq!(
                map_locale_tag_to_lang(tag),
                Lang::En,
                "expected En for tag {tag:?}"
            );
        }
    }

    #[test]
    fn settings_json_auto_and_fixed_roundtrip() {
        let tmp = std::env::temp_dir().join("fm27_tuner_settings_unit_test.json");
        let _ = fs::remove_file(&tmp);

        // Missing file -> defaults
        let missing = load_settings_from_path(&tmp);
        assert_eq!(missing.lang_pref, LangPref::Auto);
        assert_eq!(missing.ui_zoom, 1.0);
        assert!(missing.auto_scale);

        // Roundtrip every fixed language + zoom/auto combinations
        for (i, &lang) in Lang::ALL.iter().enumerate() {
            let zoom = crate::ui_scale::ZOOM_STEPS[i % crate::ui_scale::ZOOM_STEPS.len()];
            let auto_scale = i % 2 == 0;
            let s = AppSettings {
                lang_pref: LangPref::Fixed(lang),
                ui_zoom: zoom,
                auto_scale,
            };
            save_settings_to_path(&tmp, &s).unwrap();
            let raw = fs::read_to_string(&tmp).unwrap();
            assert!(raw.contains(&format!("\"lang\": \"{}\"", lang.code())));
            assert!(raw.contains(&format!("\"ui_zoom\": {zoom:.2}")));
            assert!(raw.contains(&format!("\"auto_scale\": {auto_scale}")));
            let loaded = load_settings_from_path(&tmp);
            assert_eq!(loaded, s);
        }

        // Roundtrip Auto default
        let auto = AppSettings::default();
        save_settings_to_path(&tmp, &auto).unwrap();
        let raw = fs::read_to_string(&tmp).unwrap();
        assert_eq!(
            raw,
            "{\n  \"lang\": \"auto\",\n  \"ui_zoom\": 1.00,\n  \"auto_scale\": true\n}\n"
        );
        assert_eq!(load_settings_from_path(&tmp), auto);

        // Legacy v2.0/v2.1 settings.json with only {"lang"} stays backward-compatible
        fs::write(&tmp, "{\n  \"lang\": \"zh-TW\"\n}\n").unwrap();
        assert_eq!(
            load_settings_from_path(&tmp),
            AppSettings {
                lang_pref: LangPref::Fixed(Lang::ZhTw),
                ui_zoom: 1.0,
                auto_scale: true,
            }
        );

        // UTF-8 BOM + extra fields + out-of-range zoom clamp cleanly
        fs::write(
            &tmp,
            "\u{feff}{\n  \"other\": 1,\n  \"auto_scale\": false,\n  \"ui_zoom\": 2.75,\n  \"lang\": \"ja\"\n}\n",
        )
        .unwrap();
        assert_eq!(
            load_settings_from_path(&tmp),
            AppSettings {
                lang_pref: LangPref::Fixed(Lang::Ja),
                ui_zoom: 1.50,
                auto_scale: false,
            }
        );

        // Malformed / NaN / Inf / wrong-typed values safely fall back to defaults
        fs::write(
            &tmp,
            "{ \"lang\": \"klingon\", \"ui_zoom\": \"1.2\", \"auto_scale\": \"yes\" }",
        )
        .unwrap();
        assert_eq!(load_settings_from_path(&tmp), AppSettings::default());
        fs::write(&tmp, "{ \"ui_zoom\": NaN, \"auto_scale\": 123 }").unwrap();
        assert_eq!(load_settings_from_path(&tmp), AppSettings::default());
        fs::write(&tmp, "{ \"ui_zoom\": 0.10, \"auto_scale\": false }").unwrap();
        assert_eq!(
            load_settings_from_path(&tmp),
            AppSettings {
                lang_pref: LangPref::Auto,
                ui_zoom: 0.90,
                auto_scale: false,
            }
        );
        fs::write(&tmp, "not json at all").unwrap();
        assert_eq!(load_settings_from_path(&tmp), AppSettings::default());

        let _ = fs::remove_file(&tmp);
    }

    #[test]
    fn window_titles_cover_all_languages_without_cjk_leak() {
        let has_cjk = |s: &str| s.chars().any(|c| ('\u{4E00}'..='\u{9FFF}').contains(&c));
        for lang in Lang::ALL {
            let title = window_title_for_lang(lang);
            assert!(!title.is_empty());
            assert!(title.contains("FM27"));
            if matches!(lang, Lang::En | Lang::Ko) {
                assert!(!has_cjk(title), "CJK leaked into {:?} title: {title}", lang);
            }
        }
    }
}
