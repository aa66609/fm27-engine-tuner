use crate::i18n::Lang;
use crate::tokens::ThemeMode;
use crate::ui_scale::{DEFAULT_UI_ZOOM, clamp_ui_zoom};
use anyhow::{Context, Result};
use fm27_sandbox::patch::{
    HIDDEN_PATCH_SPECS, PassSkillTarget, SCHEMA_FEATURE_COUNT, SchemaOverride, SianimPatchConfig,
    SkillsLongMode, format_json_float,
};
use std::collections::BTreeMap;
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
        match self { LangPref::Auto => "auto", LangPref::Fixed(lang) => lang.code() }
    }

    pub fn from_code(raw: &str) -> Option<Self> {
        let trimmed = raw.trim();
        if trimmed.eq_ignore_ascii_case("auto") { Some(LangPref::Auto) }
        else { Lang::from_code(trimmed).map(LangPref::Fixed) }
    }

    pub fn resolve(self) -> Lang {
        match self { LangPref::Auto => detect_system_lang(), LangPref::Fixed(lang) => lang }
    }
}

/// Persistent application settings (`%APPDATA%\FM27EngineTuner\settings.json`).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct AppSettings {
    pub lang_pref: LangPref,
    pub ui_zoom: f32,
    pub auto_scale: bool,
    pub theme: ThemeMode,
    pub sianim_prompt_dismissed: bool,
}

impl Default for AppSettings {
    fn default() -> Self {
        Self {
            lang_pref: LangPref::Auto, ui_zoom: DEFAULT_UI_ZOOM, auto_scale: true,
            theme: ThemeMode::Light, sianim_prompt_dismissed: false,
        }
    }
}

#[cfg(target_os = "macos")]
pub(crate) fn macos_appdata_dir() -> Option<PathBuf> {
    std::env::var_os("HOME")
        .filter(|home| !home.to_string_lossy().trim().is_empty())
        .map(|home| PathBuf::from(home).join("Library/Application Support/FM27EngineTuner"))
}

fn default_appdata_file(appdata_name: &str, fallback_name: &str) -> PathBuf {
    #[cfg(target_os = "macos")]
    if let Some(dir) = macos_appdata_dir() {
        return dir.join(appdata_name);
    }
    if let Ok(appdata) = std::env::var("APPDATA") && !appdata.trim().is_empty() {
        return PathBuf::from(appdata).join("FM27EngineTuner").join(appdata_name);
    }
    if let Ok(exe) = std::env::current_exe() && let Some(dir) = exe.parent() {
        return dir.join(fallback_name);
    }
    PathBuf::from(fallback_name)
}

fn write_atomic_json(path: &Path, json: &str, kind: &str) -> Result<()> {
    if let Some(parent) = path.parent() && !parent.as_os_str().is_empty() {
        fs::create_dir_all(parent).with_context(|| format!("Failed to create {kind} directory: {}", parent.display()))?;
    }
    let tmp = path.with_extension("json.tmp");
    fs::write(&tmp, json.as_bytes()).with_context(|| format!("Failed to write temporary {kind} file: {}", tmp.display()))?;
    if fs::rename(&tmp, path).is_err() {
        fs::write(path, json.as_bytes()).with_context(|| format!("Failed to write {kind} file: {}", path.display()))?;
        let _ = fs::remove_file(&tmp);
    }
    Ok(())
}

/// Default settings storage path: `%APPDATA%\FM27EngineTuner\settings.json`.
pub fn default_settings_path() -> PathBuf { default_appdata_file("settings.json", "fm27-engine-tuner-settings.json") }

/// Default sandbox patch draft path: `%APPDATA%\FM27EngineTuner\sandbox.json`.
pub fn default_sandbox_path() -> PathBuf { default_appdata_file("sandbox.json", "fm27-engine-tuner-sandbox.json") }

/// Loads `AppSettings` from `path`, defaulting to `LangPref::Auto` if missing or invalid.
pub fn load_settings_from_path(path: &Path) -> AppSettings {
    fs::read_to_string(path).map_or_else(|_| AppSettings::default(), |t| parse_settings_json(&t))
}

/// Atomically persists `AppSettings` as clean JSON.
pub fn save_settings_to_path(path: &Path, settings: &AppSettings) -> Result<()> {
    write_atomic_json(path, &serialize_settings_json(settings), "settings")
}

/// Loads persisted `SianimPatchConfig` from `sandbox.json`, defaulting cleanly if absent or invalid.
pub fn load_sandbox_patch_from_path(path: &Path) -> SianimPatchConfig {
    fs::read_to_string(path).map_or_else(|_| SianimPatchConfig::default(), |t| parse_sandbox_patch_json(&t))
}

/// Atomically persists `SianimPatchConfig` to `sandbox.json` without touching `settings.json`.
pub fn save_sandbox_patch_to_path(path: &Path, cfg: &SianimPatchConfig) -> Result<()> {
    write_atomic_json(path, &serialize_sandbox_patch_json(cfg), "sandbox")
}

fn serialize_schema_override_json(ov: &SchemaOverride) -> String {
    let opt = |v: Option<f64>| v.filter(|n| n.is_finite()).map_or_else(|| "null".to_string(), format_json_float);
    let mut body = format!("    \"fallback_cost_threshold\": {},\n    \"root_pos_dir_weight\": {}", opt(ov.fallback_cost_threshold), opt(ov.root_pos_dir_weight));
    let pairs: Vec<String> = ov.feature_weights.iter()
        .filter(|&(&i, &w)| i < SCHEMA_FEATURE_COUNT && w.is_finite() && w >= 0.0)
        .map(|(i, w)| format!("      \"{i}\": {}", format_json_float(*w)))
        .collect();
    if !pairs.is_empty() {
        body.push_str(&format!(",\n    \"feature_weights\": {{\n{}\n    }}", pairs.join(",\n")));
    }
    format!("{{\n{body}\n  }}")
}

/// Serializes `SianimPatchConfig` into clean UTF-8 JSON compatible with serde.
pub fn serialize_sandbox_patch_json(cfg: &SianimPatchConfig) -> String {
    let ids: Vec<String> = cfg.enabled_hidden_ids.iter().map(u32::to_string).collect();
    let lm = match cfg.skills_long_mode { SkillsLongMode::ModeB => "ModeB", SkillsLongMode::ModeA => "ModeA" };
    let pt = match cfg.pass_skill_target { PassSkillTarget::KickSkillRare => "KickSkillRare", PassSkillTarget::Kick => "Kick" };
    format!(
        "{{\n  \"basic\": {},\n  \"flair\": {},\n  \"rare\": {},\n  \"enabled_hidden_ids\": [{}],\n  \"skills_long_mode\": \"{lm}\",\n  \"pass_skill_target\": \"{pt}\"\n}}\n",
        serialize_schema_override_json(&cfg.basic), serialize_schema_override_json(&cfg.flair),
        serialize_schema_override_json(&cfg.rare), ids.join(", "),
    )
}

fn find_json_field_values<'a, T>(text: &'a str, field: &str, mut parse: impl FnMut(&'a str) -> Option<T>) -> Option<T> {
    let needle = format!("\"{field}\"");
    let mut rest = text;
    while let Some(idx) = rest.find(&needle) {
        let after_key = rest[idx + needle.len()..].trim_start();
        if let Some(after_colon) = after_key.strip_prefix(':') {
            if let Some(v) = parse(after_colon.trim_start()) {
                return Some(v);
            }
        }
        rest = &rest[idx + needle.len()..];
    }
    None
}

fn find_delimited_value<'a>(text: &'a str, field: &str, open: char, close: char) -> Option<&'a str> {
    find_json_field_values(text, field, |after_ws| {
        if !after_ws.starts_with(open) { return None; }
        let (mut depth, mut in_str, mut esc) = (0usize, false, false);
        for (pos, ch) in after_ws.char_indices() {
            if in_str {
                if esc { esc = false; } else if ch == '\\' { esc = true; } else if ch == '"' { in_str = false; }
                continue;
            }
            if ch == '"' { in_str = true; }
            else if ch == open { depth += 1; }
            else if ch == close {
                depth -= 1;
                if depth == 0 { return Some(&after_ws[1..pos]); }
            }
        }
        None
    })
}

fn is_json_value_terminator(ch: char) -> bool {
    ch.is_ascii_whitespace() || matches!(ch, ',' | '}' | ']')
}

fn extract_json_f64_field(text: &str, field: &str) -> Option<f64> {
    find_json_field_values(text, field, |s| {
        let end = s.find(is_json_value_terminator).unwrap_or(s.len());
        s[..end].parse::<f64>().ok().filter(|v| v.is_finite())
    })
}

fn extract_json_bool_field(text: &str, field: &str) -> Option<bool> {
    find_json_field_values(text, field, |s| {
        let end = s.find(is_json_value_terminator).unwrap_or(s.len());
        match &s[..end] { "true" => Some(true), "false" => Some(false), _ => None }
    })
}

fn extract_json_string_field(text: &str, field: &str) -> Option<String> {
    find_json_field_values(text, field, |s| {
        let mut chars = s.strip_prefix('"')?.chars();
        let mut out = String::new();
        while let Some(ch) = chars.next() {
            if ch == '\\' {
                match chars.next()? {
                    '"' => out.push('"'), '\\' => out.push('\\'), '/' => out.push('/'),
                    'n' => out.push('\n'), 'r' => out.push('\r'), 't' => out.push('\t'), other => out.push(other),
                }
            } else if ch == '"' {
                return Some(out);
            } else {
                out.push(ch);
            }
        }
        None
    })
}

fn parse_schema_override_slice(inner: &str) -> SchemaOverride {
    let mut feature_weights = BTreeMap::new();
    if let Some(fw) = find_delimited_value(inner, "feature_weights", '{', '}') {
        for idx in 0..SCHEMA_FEATURE_COUNT {
            if let Some(w) = extract_json_f64_field(fw, &idx.to_string()) && w >= 0.0 {
                feature_weights.insert(idx, w);
            }
        }
    }
    SchemaOverride {
        fallback_cost_threshold: extract_json_f64_field(inner, "fallback_cost_threshold").filter(|&v| v >= 1.0),
        root_pos_dir_weight: extract_json_f64_field(inner, "root_pos_dir_weight").filter(|&v| v >= 0.0),
        feature_weights,
    }
}

/// Parses `sandbox.json` into `SianimPatchConfig`, safely ignoring invalid or unknown entries.
pub fn parse_sandbox_patch_json(raw: &str) -> SianimPatchConfig {
    let text = raw.trim_start_matches('\u{feff}');
    let mut out = SianimPatchConfig::default();
    if let Some(sub) = find_delimited_value(text, "basic", '{', '}') { out.basic = parse_schema_override_slice(sub); }
    if let Some(sub) = find_delimited_value(text, "flair", '{', '}') { out.flair = parse_schema_override_slice(sub); }
    if let Some(sub) = find_delimited_value(text, "rare", '{', '}') { out.rare = parse_schema_override_slice(sub); }
    if let Some(arr) = find_delimited_value(text, "enabled_hidden_ids", '[', ']') {
        for item in arr.split(',') {
            if let Ok(id) = item.trim().parse::<u32>()
                && HIDDEN_PATCH_SPECS.iter().any(|s| s.id == id)
                && !out.enabled_hidden_ids.contains(&id)
            {
                out.enabled_hidden_ids.push(id);
            }
        }
    }
    if extract_json_string_field(text, "skills_long_mode").is_some_and(|m| m.eq_ignore_ascii_case("ModeA") || m.eq_ignore_ascii_case("A")) {
        out.skills_long_mode = SkillsLongMode::ModeA;
    }
    if extract_json_string_field(text, "pass_skill_target").is_some_and(|t| t.eq_ignore_ascii_case("Kick") || t == "1") {
        out.pass_skill_target = PassSkillTarget::Kick;
    }
    out
}

pub fn serialize_settings_json(settings: &AppSettings) -> String {
    let (zoom, auto_str) = (clamp_ui_zoom(settings.ui_zoom), if settings.auto_scale { "true" } else { "false" });
    format!(
        "{{\n  \"lang\": \"{}\",\n  \"ui_zoom\": {:.2},\n  \"auto_scale\": {},\n  \"theme\": \"{}\",\n  \"sianim_prompt_dismissed\": {}\n}}\n",
        settings.lang_pref.code(), zoom, auto_str, settings.theme.code(), settings.sianim_prompt_dismissed,
    )
}

pub fn parse_settings_json(raw: &str) -> AppSettings {
    let text = raw.trim_start_matches('\u{feff}');
    let mut out = AppSettings::default();
    if let Some(val) = extract_json_string_field(text, "lang") && let Some(pref) = LangPref::from_code(&val) {
        out.lang_pref = pref;
    }
    if let Some(zoom) = extract_json_f64_field(text, "ui_zoom").map(|v| v as f32).filter(|v| v.is_finite()) {
        out.ui_zoom = clamp_ui_zoom(zoom);
    }
    if let Some(auto) = extract_json_bool_field(text, "auto_scale") {
        out.auto_scale = auto;
    }
    if let Some(th) = extract_json_string_field(text, "theme") && let Some(mode) = ThemeMode::from_code(&th) {
        out.theme = mode;
    }
    out.sianim_prompt_dismissed = extract_json_bool_field(text, "sianim_prompt_dismissed").unwrap_or(false);
    out
}

/// Maps any BCP-47 / POSIX locale tag to one of the 5 supported UI languages.
pub fn map_locale_tag_to_lang(tag: &str) -> Lang {
    let base = tag.trim().split(['.', '@']).next().unwrap_or("").trim();
    if base.is_empty() { return Lang::En; }
    let norm = base.replace('_', "-").to_ascii_lowercase();
    if norm == "zh-tw" || norm.starts_with("zh-tw-") || norm == "zh-hk" || norm.starts_with("zh-hk-")
        || norm == "zh-mo" || norm.starts_with("zh-mo-") || norm.contains("-hant")
    {
        return Lang::ZhTw;
    }
    if norm == "zh" || norm.starts_with("zh-") || norm.contains("-hans") { return Lang::ZhCn; }
    if norm == "ja" || norm.starts_with("ja-") { return Lang::Ja; }
    if norm == "ko" || norm.starts_with("ko-") { return Lang::Ko; }
    Lang::En
}

/// Reads the current Windows user preferred UI display language via `kernel32`.
#[cfg(target_os = "windows")]
pub fn detect_system_locale_tag() -> Option<String> {
    const MUI_LANGUAGE_NAME: u32 = 0x8;
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn GetUserPreferredUILanguages(dw_flags: u32, pul_num: *mut u32, buf: *mut u16, pcch: *mut u32) -> i32;
        fn GetUserDefaultLocaleName(lp_locale_name: *mut u16, cch_locale_name: i32) -> i32;
    }
    let (mut num_langs, mut cch_buf) = (0u32, 0u32);
    if unsafe { GetUserPreferredUILanguages(MUI_LANGUAGE_NAME, &mut num_langs, std::ptr::null_mut(), &mut cch_buf) } != 0 && cch_buf > 1 {
        let mut ui_buf = vec![0u16; cch_buf as usize];
        let (mut out_langs, mut out_cch) = (0u32, cch_buf);
        if unsafe { GetUserPreferredUILanguages(MUI_LANGUAGE_NAME, &mut out_langs, ui_buf.as_mut_ptr(), &mut out_cch) } != 0 && out_langs > 0 {
            let slice = &ui_buf[..(out_cch as usize).min(ui_buf.len())];
            let end = slice.iter().position(|&c| c == 0).unwrap_or(slice.len());
            if end > 0 {
                let first = String::from_utf16_lossy(&slice[..end]);
                if !first.trim().is_empty() { return Some(first); }
            }
        }
    }
    let mut buf = [0u16; 85];
    let len = unsafe { GetUserDefaultLocaleName(buf.as_mut_ptr(), buf.len() as i32) };
    if len <= 0 { return None; }
    let slice = &buf[..(len as usize).min(buf.len())];
    let end = slice.iter().position(|&c| c == 0).unwrap_or(slice.len());
    (end > 0).then(|| String::from_utf16_lossy(&slice[..end]))
}

#[cfg(any(test, not(target_os = "windows")))]
fn is_neutral_locale_env(value: &str) -> bool {
    let value = value.trim();
    ["", "C", "POSIX", "UTF-8", "UTF8", "C.UTF-8", "C.utf8"]
        .iter().any(|neutral| value.eq_ignore_ascii_case(neutral))
}

#[cfg(any(test, target_os = "macos"))]
fn parse_apple_languages_output(output: &str) -> Option<&str> {
    let list = output.trim().strip_prefix('(')?.strip_suffix(')')?;
    let tag = list.split(',').next()?.trim().trim_matches('"');
    let mut parts = tag.split(['-', '_']);
    let language = parts.next()?;
    let valid = (2..=3).contains(&language.len()) && language.bytes().all(|b| b.is_ascii_alphabetic())
        && parts.all(|s| !s.is_empty() && s.bytes().all(|b| b.is_ascii_alphanumeric()));
    (valid && !is_neutral_locale_env(tag)).then_some(tag)
}

#[cfg(target_os = "macos")]
fn apple_default(key: &str) -> Option<String> {
    let output = std::process::Command::new("/usr/bin/defaults").args(["read", "-g", key]).output().ok()?;
    if !output.status.success() { return None; }
    Some(String::from_utf8(output.stdout).ok()?.trim().to_owned())
}

#[cfg(not(target_os = "windows"))]
pub fn detect_system_locale_tag() -> Option<String> {
    for key in ["LC_ALL", "LC_MESSAGES", "LANG"] {
        if let Ok(val) = std::env::var(key) {
            let trimmed = val.trim();
            if !is_neutral_locale_env(trimmed) {
                return Some(trimmed.to_string());
            }
        }
    }
    #[cfg(target_os = "macos")]
    {
        return apple_default("AppleLanguages")
            .as_deref().and_then(parse_apple_languages_output).map(str::to_owned)
            .or_else(|| apple_default("AppleLocale").filter(|tag| !is_neutral_locale_env(tag)));
    }
    #[cfg(not(target_os = "macos"))]
    None
}

pub fn detect_system_lang() -> Lang {
    detect_system_locale_tag().as_deref().map(map_locale_tag_to_lang).unwrap_or(Lang::En)
}

/// Resolves persisted settings and the effective startup UI language before opening the main window.
pub fn resolve_startup_lang() -> (AppSettings, Lang) {
    let settings = load_settings_from_path(&default_settings_path());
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
    fn ignores_neutral_and_encoding_only_locale_values() {
        for value in ["", " c ", "PoSiX", "UTF-8", "utf8", "C.UTF-8", "c.utf8"] {
            assert!(is_neutral_locale_env(value), "{value}");
        }
        for value in ["en_US.UTF-8", "zh-Hant-TW", "ja_JP", "ko-KR"] {
            assert!(!is_neutral_locale_env(value), "{value}");
        }
    }

    #[test]
    fn apple_languages_uses_first_quoted_or_unquoted_tag() {
        for tag in ["zh-Hant-TW", "zh-Hans-CN", "ja-JP", "ko-KR", "en-US", "fr"] {
            assert_eq!(parse_apple_languages_output(&format!("(\n    \"{tag}\",\n    en\n)\n")), Some(tag));
            assert_eq!(parse_apple_languages_output(&format!("({tag}, ja)")), Some(tag));
        }
        for output in ["", "()", "(\n)", "(\"\")", "(not a tag)", "invalid"] {
            assert_eq!(parse_apple_languages_output(output), None);
        }
    }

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

        let missing = load_settings_from_path(&tmp);
        assert_eq!(missing.lang_pref, LangPref::Auto);
        assert_eq!(missing.ui_zoom, 1.0);
        assert!(missing.auto_scale);

        for (i, &lang) in Lang::ALL.iter().enumerate() {
            let zoom = crate::ui_scale::ZOOM_STEPS[i % crate::ui_scale::ZOOM_STEPS.len()];
            let auto_scale = i % 2 == 0;
            let s = AppSettings {
                lang_pref: LangPref::Fixed(lang),
                ui_zoom: zoom,
                auto_scale,
                theme: if i % 2 == 0 { ThemeMode::Light } else { ThemeMode::Dark },
                sianim_prompt_dismissed: i % 2 != 0,
            };
            save_settings_to_path(&tmp, &s).unwrap();
            let raw = fs::read_to_string(&tmp).unwrap();
            assert!(raw.contains(&format!("\"lang\": \"{}\"", lang.code())));
            assert!(raw.contains(&format!("\"ui_zoom\": {zoom:.2}")));
            assert!(raw.contains(&format!("\"auto_scale\": {auto_scale}")));
            assert!(raw.contains(&format!("\"theme\": \"{}\"", s.theme.code())));
            let loaded = load_settings_from_path(&tmp);
            assert_eq!(loaded, s);
        }

        let auto = AppSettings::default();
        save_settings_to_path(&tmp, &auto).unwrap();
        let raw = fs::read_to_string(&tmp).unwrap();
        assert_eq!(
            raw,
            "{\n  \"lang\": \"auto\",\n  \"ui_zoom\": 1.00,\n  \"auto_scale\": true,\n  \"theme\": \"light\",\n  \"sianim_prompt_dismissed\": false\n}\n"
        );
        assert_eq!(load_settings_from_path(&tmp), auto);

        fs::write(&tmp, "{\n  \"lang\": \"zh-TW\"\n}\n").unwrap();
        assert_eq!(
            load_settings_from_path(&tmp),
            AppSettings {
                lang_pref: LangPref::Fixed(Lang::ZhTw),
                ui_zoom: 1.0,
                auto_scale: true,
                theme: ThemeMode::Light,
                sianim_prompt_dismissed: false,
            }
        );

        fs::write(
            &tmp,
            "\u{feff}{\n  \"other\": 1,\n  \"auto_scale\": false,\n  \"ui_zoom\": 2.75,\n  \"lang\": \"ja\",\n  \"theme\": \"dark\"\n}\n",
        )
        .unwrap();
        assert_eq!(
            load_settings_from_path(&tmp),
            AppSettings {
                lang_pref: LangPref::Fixed(Lang::Ja),
                ui_zoom: 1.50,
                auto_scale: false,
                theme: ThemeMode::Dark,
                sianim_prompt_dismissed: false,
            }
        );

        fs::write(
            &tmp,
            "{ \"lang\": \"klingon\", \"ui_zoom\": \"1.2\", \"auto_scale\": \"yes\", \"theme\": \"neon\" }",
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
                theme: ThemeMode::Light,
                sianim_prompt_dismissed: false,
            }
        );
        fs::write(&tmp, "not json at all").unwrap();
        assert_eq!(load_settings_from_path(&tmp), AppSettings::default());

        let _ = fs::remove_file(&tmp);
    }

    #[test]
    fn sianim_prompt_dismissal_roundtrips_and_legacy_settings_still_prompt() {
        let settings = AppSettings { sianim_prompt_dismissed: true, ..AppSettings::default() };
        let json = serialize_settings_json(&settings);
        assert!(json.contains("\"sianim_prompt_dismissed\": true"));
        assert_eq!(parse_settings_json(&json), settings);
        assert!(!parse_settings_json(r#"{"lang":"en","theme":"dark"}"#).sianim_prompt_dismissed);
    }

    #[test]
    fn sandbox_json_roundtrips_without_affecting_settings_json() {
        let dir = std::env::temp_dir().join(format!("fm27_sandbox_cfg_test_{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        let settings_file = dir.join("settings.json");
        let sandbox_file = dir.join("sandbox.json");
        assert_eq!(load_sandbox_patch_from_path(&sandbox_file), SianimPatchConfig::default());

        let settings = AppSettings {
            lang_pref: LangPref::Fixed(Lang::ZhTw),
            ui_zoom: 1.15,
            auto_scale: false,
            theme: ThemeMode::Dark,
            sianim_prompt_dismissed: true,
        };
        save_settings_to_path(&settings_file, &settings).unwrap();

        let mut cfg = SianimPatchConfig {
            enabled_hidden_ids: vec![5098, 5130, 4716],
            skills_long_mode: SkillsLongMode::ModeA,
            pass_skill_target: PassSkillTarget::Kick,
            ..Default::default()
        };
        cfg.rare.fallback_cost_threshold = Some(9999.0);
        cfg.rare.root_pos_dir_weight = Some(2.5);
        cfg.flair.feature_weights.insert(3, 1.25);
        save_sandbox_patch_to_path(&sandbox_file, &cfg).unwrap();

        assert_eq!(load_sandbox_patch_from_path(&sandbox_file), cfg);
        assert_eq!(load_settings_from_path(&settings_file), settings);

        fs::write(&sandbox_file, "\u{feff}{ \"enabled_hidden_ids\": [5098, 99999, 5098], \"skills_long_mode\": \"ModeA\" }").unwrap();
        let filtered = load_sandbox_patch_from_path(&sandbox_file);
        assert_eq!(filtered.enabled_hidden_ids, vec![5098]);
        assert_eq!(filtered.skills_long_mode, SkillsLongMode::ModeA);

        fs::write(&sandbox_file, "corrupt json").unwrap();
        assert_eq!(load_sandbox_patch_from_path(&sandbox_file), SianimPatchConfig::default());
        assert!(default_sandbox_path().to_string_lossy().ends_with("sandbox.json"));
        let _ = fs::remove_dir_all(&dir);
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
