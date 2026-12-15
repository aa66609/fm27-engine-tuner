use crate::model::LeverConfig;
use anyhow::{Context, Result};
use std::fs::{self, File};
use std::io::Read;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};
use zip::ZipArchive;

pub const MAX_PROFILE_NAME_CHARS: usize = 14;
pub const MAX_PROFILE_NOTE_CHARS: usize = 40;
const MAX_IMPORT_BYTES: u64 = 2 * 1024 * 1024; // 2 MiB safety cap

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SavedProfile {
    pub id: String,
    pub name: String,
    pub note: String,
    pub updated_unix: u64,
    pub cfg_text: String,
}

#[derive(Debug, Clone)]
pub struct ParsedImport {
    pub suggested_name: String,
    pub note: String,
    pub source_label: String,
    pub config: LeverConfig,
    pub channel_count: usize,
    pub rule_count: usize,
}

#[derive(Debug, Clone)]
pub struct ImportError {
    pub source_label: String,
    pub lines: Vec<String>,
}

pub fn now_unix() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

pub fn truncate_chars(s: &str, max_chars: usize) -> String {
    s.trim().chars().take(max_chars).collect()
}

pub fn sanitize_filename(name: &str) -> String {
    let cleaned: String = name
        .trim()
        .chars()
        .map(|c| match c {
            '\\' | '/' | ':' | '*' | '?' | '"' | '<' | '>' | '|' => '_',
            c if c.is_control() => '_',
            c => c,
        })
        .collect();
    if cleaned.is_empty() {
        "fm27-tuner-preset".to_string()
    } else {
        cleaned
    }
}

/// Default persistent storage file: `%APPDATA%\FM27EngineTuner\profiles.json`
/// (falls back to `<exe_dir>\fm27-engine-tuner-profiles.json`).
pub fn default_profiles_path() -> PathBuf {
    #[cfg(target_os = "macos")]
    if let Some(dir) = crate::settings::macos_appdata_dir() {
        return dir.join("profiles.json");
    }
    if let Ok(appdata) = std::env::var("APPDATA") {
        let dir = PathBuf::from(appdata).join("FM27EngineTuner");
        return dir.join("profiles.json");
    }
    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe.parent() {
            return dir.join("fm27-engine-tuner-profiles.json");
        }
    }
    PathBuf::from("fm27-engine-tuner-profiles.json")
}

#[derive(Debug, Clone)]
pub struct ProfileLoadOutcome {
    pub profiles: Vec<SavedProfile>,
    pub warning: Option<String>,
    /// `true` when `profiles.json` exists on disk, failed to read or parse, AND
    /// could NOT be copied to a `.corrupt.bak` backup (e.g., transient Windows sharing lock).
    /// Callers must reload before writing so a subsequent save never wipes the user's library.
    pub unbacked_read_error: bool,
}

#[allow(dead_code)]
pub fn load_profiles_from_path(path: &Path) -> Vec<SavedProfile> {
    load_profiles_detailed(path, crate::i18n::Lang::En).profiles
}

#[allow(dead_code)]
pub fn load_profiles_with_status(
    path: &Path,
    lang: crate::i18n::Lang,
) -> (Vec<SavedProfile>, Option<String>) {
    let out = load_profiles_detailed(path, lang);
    (out.profiles, out.warning)
}

/// Loads saved profiles from `path` with full corruption & lock-safety diagnostics.
/// Never claims a backup exists unless `fs::copy` actually succeeded, and flags
/// `unbacked_read_error = true` whenever the existing file could neither be parsed
/// nor backed up (so the caller can reload before overwriting).
pub fn load_profiles_detailed(
    path: &Path,
    lang: crate::i18n::Lang,
) -> ProfileLoadOutcome {
    use crate::i18n::Lang;

    if !path.exists() {
        return ProfileLoadOutcome {
            profiles: Vec::new(),
            warning: None,
            unbacked_read_error: false,
        };
    }

    let text = match fs::read_to_string(path) {
        Ok(t) => t,
        Err(e) => {
            if let Some(bak_name) = backup_corrupt_profiles_file(path) {
                let warn = match lang {
                    Lang::ZhTw => format!("無法讀取 profiles.json（{e}），已保留備份檔 {bak_name}"),
                    Lang::ZhCn => format!("无法读取 profiles.json（{e}），已保留备份文件 {bak_name}"),
                    Lang::En => format!("Could not read profiles.json ({e}); preserved backup at {bak_name}"),
                    Lang::Ko => format!("profiles.json을 읽을 수 없습니다 ({e}). 백업 파일 보관됨: {bak_name}"),
                    Lang::Ja => format!("profiles.json を読み込めません（{e}）。バックアップを保存しました：{bak_name}"),
                };
                return ProfileLoadOutcome {
                    profiles: Vec::new(),
                    warning: Some(warn),
                    unbacked_read_error: false,
                };
            }
            let warn = match lang {
                Lang::ZhTw => format!(
                    "無法讀取 profiles.json（{e}）且無法建立備份（可能正被其他程式鎖定）；已暫停覆寫以保護既有方案"
                ),
                Lang::ZhCn => format!(
                    "无法读取 profiles.json（{e}）且无法建立备份（可能正被其他程序锁定）；已暂停覆盖以保护既有方案"
                ),
                Lang::En => format!(
                    "Could not read profiles.json ({e}) and could not create a backup (file may be locked); overwriting is paused to protect existing profiles"
                ),
                Lang::Ko => format!(
                    "profiles.json을 읽을 수 없고 백업도 만들 수 없습니다 ({e}). 기존 프리셋 보호를 위해 덮어쓰기를 일시 중지했습니다"
                ),
                Lang::Ja => format!(
                    "profiles.json を読み込めずバックアップも作成できません（{e}）。既存プリセット保護のため上書きを保護しています"
                ),
            };
            return ProfileLoadOutcome {
                profiles: Vec::new(),
                warning: Some(warn),
                unbacked_read_error: true,
            };
        }
    };

    if text.trim_start_matches('\u{feff}').trim().is_empty() {
        return ProfileLoadOutcome {
            profiles: Vec::new(),
            warning: None,
            unbacked_read_error: false,
        };
    }

    match parse_profiles_json(&text) {
        Ok(list) => ProfileLoadOutcome {
            profiles: list,
            warning: None,
            unbacked_read_error: false,
        },
        Err(reason) => {
            if let Some(bak_name) = backup_corrupt_profiles_file(path) {
                let warn = match lang {
                    Lang::ZhTw => format!(
                        "profiles.json 格式損毀（{reason}），已備份原檔至 {bak_name} 以避免資料遺失"
                    ),
                    Lang::ZhCn => format!(
                        "profiles.json 格式损坏（{reason}），已备份原文件至 {bak_name} 以避免数据丢失"
                    ),
                    Lang::En => format!(
                        "profiles.json appears corrupted ({reason}); backed up original to {bak_name} to prevent data loss"
                    ),
                    Lang::Ko => format!(
                        "profiles.json 형식이 손상되었습니다 ({reason}). 데이터 손실 방지를 위해 원본을 {bak_name}에 백업했습니다"
                    ),
                    Lang::Ja => format!(
                        "profiles.json が破損しています（{reason}）。データ保護のため元ファイルを {bak_name} にバックアップしました"
                    ),
                };
                return ProfileLoadOutcome {
                    profiles: Vec::new(),
                    warning: Some(warn),
                    unbacked_read_error: false,
                };
            }
            let warn = match lang {
                Lang::ZhTw => format!(
                    "profiles.json 格式損毀（{reason}）且無法建立備份檔；已暫停覆寫以保護原檔"
                ),
                Lang::ZhCn => format!(
                    "profiles.json 格式损坏（{reason}）且无法建立备份文件；已暂停覆盖以保护原文件"
                ),
                Lang::En => format!(
                    "profiles.json appears corrupted ({reason}) and could not be backed up; overwriting is paused to protect the original file"
                ),
                Lang::Ko => format!(
                    "profiles.json 형식이 손상되었고 백업 파일을 만들 수 없습니다 ({reason}). 원본 보호를 위해 덮어쓰기를 중지했습니다"
                ),
                Lang::Ja => format!(
                    "profiles.json が破損しておりバックアップを作成できません（{reason}）。元ファイル保護のため上書きを停止しました"
                ),
            };
            ProfileLoadOutcome {
                profiles: Vec::new(),
                warning: Some(warn),
                unbacked_read_error: true,
            }
        }
    }
}

fn backup_corrupt_profiles_file(path: &Path) -> Option<String> {
    let base_name = path
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("profiles.json");
    let parent = path.parent().unwrap_or_else(|| Path::new("."));
    let mut bak = parent.join(format!("{base_name}.corrupt.bak"));
    if bak.exists() {
        let ms = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_millis())
            .unwrap_or(0);
        bak = parent.join(format!("{base_name}.corrupt.{ms}.bak"));
    }
    fs::copy(path, &bak).ok()?;
    bak.file_name()
        .and_then(|n| n.to_str())
        .map(str::to_string)
}

pub fn save_profiles_to_path(path: &Path, profiles: &[SavedProfile]) -> Result<()> {
    if let Some(parent) = path.parent() {
        if !parent.as_os_str().is_empty() {
            fs::create_dir_all(parent)
                .with_context(|| format!("Failed to create profiles directory: {}", parent.display()))?;
        }
    }
    let json = serialize_profiles_json(profiles);
    let tmp = path.with_extension("json.tmp");
    fs::write(&tmp, json.as_bytes())
        .with_context(|| format!("Failed to write temporary profiles file: {}", tmp.display()))?;
    if fs::rename(&tmp, path).is_err() {
        fs::write(path, json.as_bytes())
            .with_context(|| format!("Failed to write profiles file: {}", path.display()))?;
        let _ = fs::remove_file(&tmp);
    }
    Ok(())
}

/// Inserts or overwrites a profile by exact trimmed name. Returns `(profile, was_updated)`.
#[allow(dead_code)]
pub fn upsert_profile(
    list: &mut Vec<SavedProfile>,
    raw_name: &str,
    raw_note: &str,
    cfg: &LeverConfig,
) -> (SavedProfile, bool) {
    upsert_profile_lang(list, raw_name, raw_note, cfg, crate::i18n::Lang::ZhTw)
}

pub fn upsert_profile_lang(
    list: &mut Vec<SavedProfile>,
    raw_name: &str,
    raw_note: &str,
    cfg: &LeverConfig,
    lang: crate::i18n::Lang,
) -> (SavedProfile, bool) {
    use crate::i18n::pick;
    let mut name = truncate_chars(raw_name, MAX_PROFILE_NAME_CHARS);
    if name.is_empty() {
        let prefix = pick(lang, "我的方案", "我的方案", "My Profile", "내 프리셋", "マイプリセット");
        let mut idx = list.len() + 1;
        while list.iter().any(|p| p.name == format!("{prefix} {idx}")) {
            idx += 1;
        }
        name = format!("{prefix} {idx}");
    }
    let note = truncate_chars(raw_note, MAX_PROFILE_NOTE_CHARS);
    let cfg_text = cfg.serialize();
    let ts = now_unix();

    if let Some(existing) = list.iter_mut().find(|p| p.name == name) {
        if !note.is_empty() {
            existing.note = note;
        }
        existing.cfg_text = cfg_text;
        existing.updated_unix = ts;
        return (existing.clone(), true);
    }

    let id = format!("p-{ts}-{}", list.len() + 1);
    let item = SavedProfile {
        id,
        name,
        note,
        updated_unix: ts,
        cfg_text,
    };
    list.push(item.clone());
    (item, false)
}

pub fn serialize_share_json(p: &SavedProfile) -> String {
    let mut out = String::new();
    out.push_str("{\n");
    out.push_str("  \"format\": \"rf-tuner-preset\",\n");
    out.push_str("  \"version\": 1,\n");
    out.push_str(&format!("  \"name\": \"{}\",\n", json_escape(&p.name)));
    out.push_str(&format!("  \"note\": \"{}\",\n", json_escape(&p.note)));
    out.push_str(&format!("  \"updated\": {},\n", p.updated_unix));
    out.push_str(&format!("  \"cfgText\": \"{}\"\n", json_escape(&p.cfg_text)));
    out.push_str("}\n");
    out
}

pub fn serialize_profiles_json(list: &[SavedProfile]) -> String {
    let mut out = String::from("[\n");
    for (idx, p) in list.iter().enumerate() {
        out.push_str("  {\n");
        out.push_str(&format!("    \"id\": \"{}\",\n", json_escape(&p.id)));
        out.push_str(&format!("    \"name\": \"{}\",\n", json_escape(&p.name)));
        out.push_str(&format!("    \"note\": \"{}\",\n", json_escape(&p.note)));
        out.push_str(&format!("    \"updated\": {},\n", p.updated_unix));
        out.push_str(&format!("    \"cfgText\": \"{}\"\n", json_escape(&p.cfg_text)));
        if idx + 1 < list.len() {
            out.push_str("  },\n");
        } else {
            out.push_str("  }\n");
        }
    }
    out.push_str("]\n");
    out
}

/// Imports a user-selected file: supports `.zip` (Mod archive containing `levers.cfg` or `.rfpreset.json`),
/// `.rfpreset.json` / `.json`, and `levers.cfg` / `.cfg` / `.txt`.
#[allow(dead_code)]
pub fn import_from_file(path: &Path) -> Result<ParsedImport, ImportError> {
    import_from_file_lang(path, crate::i18n::Lang::ZhTw)
}

pub fn import_from_file_lang(path: &Path, lang: crate::i18n::Lang) -> Result<ParsedImport, ImportError> {
    use crate::i18n::{Lang, pick};
    let file_name = path
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("import")
        .to_string();
    let fallback = pick(lang, "匯入方案", "导入方案", "Imported Profile", "가져온 프리셋", "インポート設定");
    let stem = path
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or(fallback)
        .trim_end_matches(".rfpreset")
        .to_string();
    let ext = path
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();

    if ext == "zip" {
        return import_from_zip_lang(path, &file_name, &stem, lang);
    }

    let meta = fs::metadata(path).map_err(|e| ImportError {
        source_label: file_name.clone(),
        lines: vec![match lang {
            Lang::ZhTw => format!("無法讀取檔案：{e}"),
            Lang::ZhCn => format!("无法读取文件：{e}"),
            Lang::En => format!("Could not read file: {e}"),
            Lang::Ko => format!("파일을 읽을 수 없습니다: {e}"),
            Lang::Ja => format!("ファイルを読み込めません：{e}"),
        }],
    })?;
    if meta.len() > MAX_IMPORT_BYTES {
        return Err(ImportError {
            source_label: file_name,
            lines: vec![pick(
                lang,
                "檔案過大（超過 2 MB），請確認是否選錯檔案。",
                "文件过大（超过 2 MB），请确认是否选错文件。",
                "File is too large (over 2 MB). Please check that you selected the right file.",
                "파일 크기가 너무 큽니다 (2 MB 초과). 올바른 파일인지 확인해 주세요.",
                "ファイルサイズが大きすぎます（2 MB 超）。正しいファイルか確認してください。",
            ).to_string()],
        });
    }

    let text = fs::read_to_string(path).map_err(|e| ImportError {
        source_label: file_name.clone(),
        lines: vec![match lang {
            Lang::ZhTw => format!("檔案不是有效的 UTF-8 純文字（{e}）。"),
            Lang::ZhCn => format!("文件不是有效的 UTF-8 纯文本（{e}）。"),
            Lang::En => format!("File is not valid UTF-8 plain text ({e})."),
            Lang::Ko => format!("유효한 UTF-8 텍스트 파일이 아닙니다 ({e})."),
            Lang::Ja => format!("有効な UTF-8 テキストファイルではありません（{e}）。"),
        }],
    })?;

    let trimmed = text.trim_start_matches('\u{feff}').trim();
    let lbl = if ext == "json" || ext == "rfpreset" || trimmed.starts_with('{') {
        pick(lang, "分享檔 · .rfpreset.json", "分享档 · .rfpreset.json", "Share File · .rfpreset.json", "공유 파일 · .rfpreset.json", "共有ファイル · .rfpreset.json")
    } else {
        pick(lang, "檔案 · levers.cfg", "文件 · levers.cfg", "File · levers.cfg", "파일 · levers.cfg", "ファイル · levers.cfg")
    };
    parse_import_text_lang(trimmed, &file_name, &stem, lbl, lang)
}

fn import_from_zip_lang(
    path: &Path,
    file_name: &str,
    stem: &str,
    lang: crate::i18n::Lang,
) -> Result<ParsedImport, ImportError> {
    use crate::i18n::{Lang, pick};
    let f = File::open(path).map_err(|e| ImportError {
        source_label: file_name.to_string(),
        lines: vec![match lang {
            Lang::ZhTw => format!("無法開啟壓縮包：{e}"),
            Lang::ZhCn => format!("无法打开压缩包：{e}"),
            Lang::En => format!("Could not open ZIP archive: {e}"),
            Lang::Ko => format!("ZIP 압축 파일을 열 수 없습니다: {e}"),
            Lang::Ja => format!("ZIP アーカイブを開けません：{e}"),
        }],
    })?;
    let mut ar = ZipArchive::new(f).map_err(|_| ImportError {
        source_label: file_name.to_string(),
        lines: vec![pick(
            lang,
            "這不是有效的 .zip 壓縮包（檔頭或目錄不符）。",
            "这不是有效的 .zip 压缩包（文件头或目录不符）。",
            "Not a valid .zip archive (invalid header or directory).",
            "유효한 .zip 압축 파일이 아닙니다.",
            "有効な .zip ファイルではありません。",
        ).to_string()],
    })?;

    // Prefer `BepInEx/plugins/FM27EngineTuner/levers.cfg`, then any non-backup `levers.cfg`
    // under `BepInEx/plugins/`, then any `levers.cfg`, then `.rfpreset.json` / `.cfg`.
    let mut best_match: Option<(u8, usize, String, bool)> = None;
    for i in 0..ar.len() {
        let Ok(entry) = ar.by_index(i) else { continue };
        if entry.is_dir() {
            continue;
        }
        let norm = entry.name().replace('\\', "/");
        let lower = norm.to_ascii_lowercase();
        let trimmed_lower = lower.trim_start_matches("./");
        let base = trimmed_lower.rsplit('/').next().unwrap_or(trimmed_lower);
        let candidate = if trimmed_lower == "bepinex/plugins/fm27enginetuner/levers.cfg" {
            Some((0u8, false))
        } else if trimmed_lower.starts_with("bepinex/plugins/")
            && base == "levers.cfg"
            && !trimmed_lower.contains("/backup/")
        {
            Some((1u8, false))
        } else if base == "levers.cfg" && !trimmed_lower.contains("/backup/") {
            Some((2u8, false))
        } else if base == "levers.cfg" {
            Some((3u8, false))
        } else if base.ends_with(".rfpreset.json") {
            Some((4u8, true))
        } else if base.ends_with(".cfg") && !matches!(base, "heroes.cfg" | "heroes.import.cfg") {
            Some((5u8, false))
        } else {
            None
        };
        if let Some((rank, is_json)) = candidate
            && best_match.as_ref().is_none_or(|(cur_rank, _, _, _)| rank < *cur_rank)
        {
            best_match = Some((rank, i, norm, is_json));
            if rank == 0 { break; }
        }
    }
    let target_idx = best_match.map(|(_, i, norm, is_json)| (i, norm, is_json));

    let Some((idx, inner_name, is_json)) = target_idx else {
        let n = ar.len();
        return Err(ImportError {
            source_label: file_name.to_string(),
            lines: vec![match lang {
                Lang::ZhTw => format!("壓縮包內共有 {n} 個項目，但找不到 levers.cfg 或 .rfpreset.json。"),
                Lang::ZhCn => format!("压缩包内共有 {n} 个项目，但找不到 levers.cfg 或 .rfpreset.json。"),
                Lang::En => format!("ZIP contains {n} entries, but no levers.cfg or .rfpreset.json was found."),
                Lang::Ko => format!("ZIP 내 {n}개 항목 중 levers.cfg 또는 .rfpreset.json을 찾을 수 없습니다."),
                Lang::Ja => format!("ZIP 内の{n}件に levers.cfg または .rfpreset.json が見つかりません。"),
            }],
        });
    };

    let entry = ar.by_index(idx).map_err(|e| ImportError {
        source_label: file_name.to_string(),
        lines: vec![match lang {
            Lang::ZhTw => format!("無法解壓縮 {inner_name}：{e}"),
            Lang::ZhCn => format!("无法解压缩 {inner_name}：{e}"),
            Lang::En => format!("Could not extract {inner_name}: {e}"),
            Lang::Ko => format!("{inner_name} 압축 해제 실패: {e}"),
            Lang::Ja => format!("{inner_name} を展開できません：{e}"),
        }],
    })?;
    if entry.size() > MAX_IMPORT_BYTES {
        return Err(ImportError {
            source_label: file_name.to_string(),
            lines: vec![match lang {
                Lang::ZhTw => format!("{inner_name} 檔案過大（超過 2 MB）。"),
                Lang::ZhCn => format!("{inner_name} 文件过大（超过 2 MB）。"),
                Lang::En => format!("{inner_name} is too large (over 2 MB)."),
                Lang::Ko => format!("{inner_name} 파일이 너무 큽니다 (2 MB 초과)."),
                Lang::Ja => format!("{inner_name} のサイズが大きすぎます（2 MB 超）。"),
            }],
        });
    }
    let mut text = String::new();
    entry
        .take(MAX_IMPORT_BYTES)
        .read_to_string(&mut text)
        .map_err(|e| ImportError {
            source_label: file_name.to_string(),
            lines: vec![match lang {
                Lang::ZhTw => format!("讀取 {inner_name} 失敗：{e}"),
                Lang::ZhCn => format!("读取 {inner_name} 失败：{e}"),
                Lang::En => format!("Failed to read {inner_name}: {e}"),
                Lang::Ko => format!("{inner_name} 읽기 실패: {e}"),
                Lang::Ja => format!("{inner_name} の読み込みに失敗しました：{e}"),
            }],
        })?;

    let src = if is_json {
        pick(lang, "Mod 壓縮包 · 分享檔", "Mod 压缩包 · 分享档", "Mod ZIP · Share File", "Mod ZIP · 공유 파일", "Mod ZIP · 共有ファイル")
    } else {
        pick(lang, "Mod 壓縮包 · levers.cfg", "Mod 压缩包 · levers.cfg", "Mod ZIP · levers.cfg", "Mod ZIP · levers.cfg", "Mod ZIP · levers.cfg")
    };
    parse_import_text_lang(text.trim_start_matches('\u{feff}'), file_name, stem, src, lang)
}

/// Parses raw pasted or file text (supports both `levers.cfg` and `.rfpreset.json`).
#[allow(dead_code)]
pub fn parse_import_text(
    raw: &str,
    source_name: &str,
    fallback_name: &str,
    default_src_label: &str,
) -> Result<ParsedImport, ImportError> {
    parse_import_text_lang(raw, source_name, fallback_name, default_src_label, crate::i18n::Lang::ZhTw)
}

pub fn parse_import_text_lang(
    raw: &str,
    source_name: &str,
    fallback_name: &str,
    default_src_label: &str,
    lang: crate::i18n::Lang,
) -> Result<ParsedImport, ImportError> {
    use crate::i18n::{Lang, pick};
    let trimmed = raw.trim_start_matches('\u{feff}').trim();
    if trimmed.is_empty() {
        return Err(ImportError {
            source_label: source_name.to_string(),
            lines: vec![pick(
                lang,
                "內容是空的；請選擇檔案或貼上 levers.cfg 規則。",
                "内容是空的；请选择文件或粘贴 levers.cfg 规则。",
                "Input is empty; choose a file or paste levers.cfg rules.",
                "내용이 비어 있습니다. 파일을 선택하거나 levers.cfg 규칙을 붙여넣어 주세요.",
                "内容が空です。ファイルを選択するか levers.cfg ルールを貼り付けてください。",
            ).to_string()],
        });
    }

    let mut suggested_name = truncate_chars(fallback_name, MAX_PROFILE_NAME_CHARS);
    let mut note = String::new();
    let mut src_label = default_src_label.to_string();
    let cfg_body: String;

    if trimmed.starts_with('{') {
        let obj = parse_json_object(trimmed).map_err(|msg| ImportError {
            source_label: source_name.to_string(),
            lines: vec![match lang {
                Lang::ZhTw => format!("分享檔 JSON 格式有誤：{msg}"),
                Lang::ZhCn => format!("分享档 JSON 格式有误：{msg}"),
                Lang::En => format!("Invalid share JSON format: {msg}"),
                Lang::Ko => format!("공유 JSON 형식 오류: {msg}"),
                Lang::Ja => format!("共有 JSON 形式エラー：{msg}"),
            }],
        })?;
        let Some(cfg_str) = obj
            .get_str("cfgText")
            .or_else(|| obj.get_str("leversCfg"))
            .or_else(|| obj.get_str("cfg"))
        else {
            return Err(ImportError {
                source_label: source_name.to_string(),
                lines: vec![pick(
                    lang,
                    "JSON 內找不到設定內容欄位（cfgText 或 leversCfg）。",
                    "JSON 内找不到设置内容字段（cfgText 或 leversCfg）。",
                    "JSON is missing the config field (`cfgText` or `leversCfg`).",
                    "JSON에 설정 필드(`cfgText` 또는 `leversCfg`)가 없습니다.",
                    "JSON に設定フィールド（cfgText または leversCfg）が見つかりません。",
                ).to_string()],
            });
        };
        if let Some(n) = obj.get_str("name") {
            let t = truncate_chars(n, MAX_PROFILE_NAME_CHARS);
            if !t.is_empty() {
                suggested_name = t;
            }
        }
        if let Some(nt) = obj.get_str("note") {
            note = truncate_chars(nt, MAX_PROFILE_NOTE_CHARS);
        }
        src_label = if default_src_label.contains("ZIP")
            || default_src_label.contains("壓縮包")
            || default_src_label.contains("压缩包")
        {
            default_src_label.to_string()
        } else {
            pick(lang, "分享檔 · .rfpreset.json", "分享档 · .rfpreset.json", "Share File · .rfpreset.json", "공유 파일 · .rfpreset.json", "共有ファイル · .rfpreset.json").to_string()
        };
        cfg_body = cfg_str.to_string();
    } else {
        cfg_body = trimmed.to_string();
    }

    if crate::levers_file::has_lone_cr(cfg_body.as_bytes()) {
        return Err(ImportError {
            source_label: source_name.to_string(),
            lines: vec![crate::levers_file::lone_cr_content_message(lang).to_string()],
        });
    }
    let config = LeverConfig::parse_strict_lang(&cfg_body, lang).map_err(|lines| ImportError {
        source_label: source_name.to_string(),
        lines,
    })?;

    if suggested_name.is_empty() || suggested_name.eq_ignore_ascii_case("levers") {
        suggested_name = pick(lang, "匯入方案", "导入方案", "Imported Profile", "가져온 프리셋", "インポート設定").to_string();
    }

    let channel_count = config.active_channel_count();
    let rule_count = config.active_rule_count();
    Ok(ParsedImport {
        suggested_name,
        note,
        source_label: src_label,
        config,
        channel_count,
        rule_count,
    })
}

pub fn format_short_time(unix_secs: u64) -> String {
    if unix_secs == 0 {
        return String::new();
    }
    let local_secs = unix_secs_to_local_secs(unix_secs);
    let days = local_secs.div_euclid(86_400);
    let secs_of_day = local_secs.rem_euclid(86_400);
    let hour = secs_of_day / 3600;
    let min = (secs_of_day % 3600) / 60;
    let (_y, m, d) = civil_from_days(days);
    format!("{m}/{d} {hour:02}:{min:02}")
}

#[cfg(target_os = "windows")]
fn unix_secs_to_local_secs(unix_secs: u64) -> i64 {
    #[repr(C)]
    #[derive(Clone, Copy)]
    struct FileTime {
        low_date_time: u32,
        high_date_time: u32,
    }

    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn FileTimeToLocalFileTime(lp_file_time: *const FileTime, lp_local_file_time: *mut FileTime) -> i32;
    }

    const WINDOWS_TO_UNIX_EPOCH_SECS: u64 = 11_644_473_600;
    const TICKS_PER_SEC: u64 = 10_000_000;

    let Some(ticks) = unix_secs
        .checked_add(WINDOWS_TO_UNIX_EPOCH_SECS)
        .and_then(|s| s.checked_mul(TICKS_PER_SEC))
    else {
        return unix_secs as i64;
    };

    let utc_ft = FileTime {
        low_date_time: (ticks & 0xFFFF_FFFF) as u32,
        high_date_time: (ticks >> 32) as u32,
    };
    let mut local_ft = FileTime {
        low_date_time: 0,
        high_date_time: 0,
    };
    let ok = unsafe { FileTimeToLocalFileTime(&utc_ft, &mut local_ft) };
    if ok == 0 {
        return unix_secs as i64;
    }
    let local_ticks =
        ((local_ft.high_date_time as u64) << 32) | (local_ft.low_date_time as u64);
    let local_win_secs = (local_ticks / TICKS_PER_SEC) as i64;
    local_win_secs - WINDOWS_TO_UNIX_EPOCH_SECS as i64
}

#[cfg(all(unix, target_pointer_width = "64", any(target_os = "macos", target_os = "linux")))]
fn unix_secs_to_local_secs(unix_secs: u64) -> i64 {
    use std::ffi::{c_char, c_int, c_long};

    #[repr(C)]
    struct Tm {
        tm_sec: c_int,
        tm_min: c_int,
        tm_hour: c_int,
        tm_mday: c_int,
        tm_mon: c_int,
        tm_year: c_int,
        tm_wday: c_int,
        tm_yday: c_int,
        tm_isdst: c_int,
        tm_gmtoff: c_long,
        tm_zone: *const c_char,
    }

    unsafe extern "C" {
        fn localtime_r(time: *const c_long, result: *mut Tm) -> *mut Tm;
    }

    let Ok(secs) = c_long::try_from(unix_secs) else { return unix_secs as i64 };
    let mut local = std::mem::MaybeUninit::<Tm>::uninit();
    if unsafe { localtime_r(&secs, local.as_mut_ptr()) }.is_null() {
        return secs;
    }
    secs.checked_add(unsafe { local.assume_init() }.tm_gmtoff).unwrap_or(secs)
}

#[cfg(not(any(target_os = "windows", all(target_pointer_width = "64", any(target_os = "macos", target_os = "linux")))))]
fn unix_secs_to_local_secs(unix_secs: u64) -> i64 {
    unix_secs as i64
}

fn civil_from_days(z: i64) -> (i64, u32, u32) {
    // Howard Hinnant's civil-from-days algorithm
    let z = z + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = (z - era * 146_097) as u64;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146_096) / 365;
    let y = yoe as i64 + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = y + i64::from(m <= 2);
    (y, m as u32, d as u32)
}

/* ---------- Minimal, rock-solid JSON helper (zero external dependencies) ---------- */

fn json_escape(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 8);
    for ch in s.chars() {
        match ch {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if (c as u32) < 0x20 => out.push_str(&format!("\\u{:04x}", c as u32)),
            c => out.push(c),
        }
    }
    out
}

#[derive(Default)]
struct FlatJsonObj {
    strings: Vec<(String, String)>,
    numbers: Vec<(String, u64)>,
}

impl FlatJsonObj {
    fn get_str(&self, key: &str) -> Option<&str> {
        self.strings
            .iter()
            .find(|(k, _)| k == key)
            .map(|(_, v)| v.as_str())
    }

    fn get_u64(&self, key: &str) -> Option<u64> {
        self.numbers.iter().find(|(k, _)| k == key).map(|(_, v)| *v)
    }
}

struct JsonCursor<'a> {
    src: &'a str,
    bytes: &'a [u8],
    pos: usize,
}

impl<'a> JsonCursor<'a> {
    fn new(s: &'a str) -> Self {
        Self {
            src: s,
            bytes: s.as_bytes(),
            pos: 0,
        }
    }

    fn skip_ws(&mut self) {
        while self.pos < self.bytes.len() && matches!(self.bytes[self.pos], b' ' | b'\t' | b'\r' | b'\n') {
            self.pos += 1;
        }
    }

    fn peek(&self) -> Option<u8> {
        self.bytes.get(self.pos).copied()
    }

    fn parse_string(&mut self) -> Result<String, String> {
        self.skip_ws();
        if self.peek() != Some(b'"') {
            return Err("expected string quote".to_string());
        }
        self.pos += 1;
        let mut out = String::new();
        while self.pos < self.bytes.len() {
            let b = self.bytes[self.pos];
            if b == b'"' {
                self.pos += 1;
                return Ok(out);
            }
            if b == b'\\' {
                self.pos += 1;
                let Some(esc) = self.src[self.pos..].chars().next() else {
                    return Err("unterminated escape sequence".to_string());
                };
                self.pos += esc.len_utf8();
                match esc {
                    '"' => out.push('"'),
                    '\\' => out.push('\\'),
                    '/' => out.push('/'),
                    'n' => out.push('\n'),
                    'r' => out.push('\r'),
                    't' => out.push('\t'),
                    'b' => out.push('\u{0008}'),
                    'f' => out.push('\u{000c}'),
                    'u' => {
                        if self.pos + 4 > self.bytes.len() {
                            return Err("incomplete unicode escape".to_string());
                        }
                        let hex = std::str::from_utf8(&self.bytes[self.pos..self.pos + 4])
                            .map_err(|_| "invalid unicode escape".to_string())?;
                        let code = u16::from_str_radix(hex, 16)
                            .map_err(|_| "invalid unicode hex".to_string())?;
                        self.pos += 4;
                        if (0xD800..=0xDBFF).contains(&code) {
                            if self.pos + 6 > self.bytes.len()
                                || &self.bytes[self.pos..self.pos + 2] != b"\\u"
                            {
                                return Err("invalid surrogate pair".to_string());
                            }
                            let hex2 = std::str::from_utf8(&self.bytes[self.pos + 2..self.pos + 6])
                                .map_err(|_| "invalid surrogate pair".to_string())?;
                            let low = u16::from_str_radix(hex2, 16)
                                .map_err(|_| "invalid surrogate pair".to_string())?;
                            if !(0xDC00..=0xDFFF).contains(&low) {
                                return Err("invalid surrogate pair".to_string());
                            }
                            self.pos += 6;
                            let cp = 0x10000
                                + (((code as u32 - 0xD800) << 10) | (low as u32 - 0xDC00));
                            let ch = char::from_u32(cp)
                                .ok_or_else(|| "invalid surrogate pair".to_string())?;
                            out.push(ch);
                        } else if (0xDC00..=0xDFFF).contains(&code) {
                            return Err("invalid surrogate pair".to_string());
                        } else if let Some(ch) = char::from_u32(code as u32) {
                            out.push(ch);
                        } else {
                            return Err("invalid unicode scalar".to_string());
                        }
                    }
                    _ => return Err("invalid escape sequence".to_string()),
                }
            } else {
                // O(1) char decode directly from already-UTF-8-validated `self.src`
                let ch = self.src[self.pos..]
                    .chars()
                    .next()
                    .ok_or_else(|| "unterminated string".to_string())?;
                out.push(ch);
                self.pos += ch.len_utf8();
            }
        }
        Err("unterminated string".to_string())
    }

    fn skip_value(&mut self) -> Result<(), String> {
        self.skip_ws();
        match self.peek() {
            Some(b'"') => {
                let _ = self.parse_string()?;
                Ok(())
            }
            Some(b'{') => {
                let _ = self.parse_object()?;
                Ok(())
            }
            Some(b'[') => {
                self.pos += 1;
                self.skip_ws();
                if self.peek() == Some(b']') {
                    self.pos += 1;
                    return Ok(());
                }
                loop {
                    self.skip_value()?;
                    self.skip_ws();
                    match self.peek() {
                        Some(b',') => self.pos += 1,
                        Some(b']') => {
                            self.pos += 1;
                            return Ok(());
                        }
                        _ => return Err("malformed JSON array".to_string()),
                    }
                }
            }
            Some(_) => {
                while let Some(b) = self.peek() {
                    if matches!(b, b',' | b'}' | b']' | b' ' | b'\t' | b'\r' | b'\n') {
                        break;
                    }
                    self.pos += 1;
                }
                Ok(())
            }
            None => Err("unexpected end of JSON".to_string()),
        }
    }

    fn parse_u64_token(&mut self) -> Result<u64, String> {
        self.skip_ws();
        let start = self.pos;
        while let Some(b) = self.peek() {
            if b.is_ascii_digit() || b == b'-' || b == b'.' || b == b'e' || b == b'E' || b == b'+' {
                self.pos += 1;
            } else {
                break;
            }
        }
        let s = std::str::from_utf8(&self.bytes[start..self.pos])
            .map_err(|_| "invalid number".to_string())?;
        s.parse::<u64>()
            .or_else(|_| s.parse::<f64>().map(|f| f.max(0.0) as u64))
            .map_err(|_| "invalid number".to_string())
    }

    fn parse_object(&mut self) -> Result<FlatJsonObj, String> {
        self.skip_ws();
        if self.peek() != Some(b'{') {
            return Err("expected `{`".to_string());
        }
        self.pos += 1;
        let mut obj = FlatJsonObj::default();
        self.skip_ws();
        if self.peek() == Some(b'}') {
            self.pos += 1;
            return Ok(obj);
        }
        loop {
            let key = self.parse_string()?;
            self.skip_ws();
            if self.peek() != Some(b':') {
                return Err("expected `:`".to_string());
            }
            self.pos += 1;
            self.skip_ws();
            match self.peek() {
                Some(b'"') => {
                    let val = self.parse_string()?;
                    obj.strings.push((key, val));
                }
                Some(b) if b.is_ascii_digit() => {
                    let num = self.parse_u64_token()?;
                    obj.numbers.push((key, num));
                }
                _ => self.skip_value()?,
            }
            self.skip_ws();
            match self.peek() {
                Some(b',') => self.pos += 1,
                Some(b'}') => {
                    self.pos += 1;
                    return Ok(obj);
                }
                _ => return Err("expected `,` or `}`".to_string()),
            }
        }
    }
}

fn parse_json_object(s: &str) -> Result<FlatJsonObj, String> {
    let trimmed = s.trim_start_matches('\u{feff}');
    let mut cur = JsonCursor::new(trimmed);
    let obj = cur.parse_object()?;
    cur.skip_ws();
    if cur.peek().is_some() {
        return Err("unexpected trailing characters".to_string());
    }
    Ok(obj)
}

fn parse_profiles_json(s: &str) -> Result<Vec<SavedProfile>, String> {
    let trimmed = s.trim_start_matches('\u{feff}');
    let mut cur = JsonCursor::new(trimmed);
    cur.skip_ws();
    if cur.peek() != Some(b'[') {
        return Err("expected `[`".to_string());
    }
    cur.pos += 1;
    let mut out = Vec::new();
    cur.skip_ws();
    if cur.peek() == Some(b']') {
        cur.pos += 1;
        cur.skip_ws();
        if cur.peek().is_some() {
            return Err("unexpected trailing characters".to_string());
        }
        return Ok(out);
    }
    loop {
        let obj = cur.parse_object()?;
        let Some(raw_name) = obj.get_str("name") else {
            return Err("profile entry missing `name`".to_string());
        };
        let name = truncate_chars(raw_name, MAX_PROFILE_NAME_CHARS);
        if name.is_empty() {
            return Err("profile entry has empty `name`".to_string());
        }
        let Some(cfg_text) = obj.get_str("cfgText") else {
            return Err("profile entry missing `cfgText`".to_string());
        };
        let id = obj
            .get_str("id")
            .map(str::to_string)
            .unwrap_or_else(|| format!("p-{}", out.len() + 1));
        out.push(SavedProfile {
            id,
            name,
            note: truncate_chars(obj.get_str("note").unwrap_or(""), MAX_PROFILE_NOTE_CHARS),
            updated_unix: obj.get_u64("updated").unwrap_or(0),
            cfg_text: cfg_text.to_string(),
        });
        cur.skip_ws();
        match cur.peek() {
            Some(b',') => cur.pos += 1,
            Some(b']') => {
                cur.pos += 1;
                cur.skip_ws();
                if cur.peek().is_some() {
                    return Err("unexpected trailing characters".to_string());
                }
                return Ok(out);
            }
            _ => return Err("expected `,` or `]`".to_string()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::packager::{ModAssetOrigin, package_mod_zip};

    #[test]
    fn save_load_and_share_json_roundtrip() {
        let tmp = std::env::temp_dir().join("rf_tuner_profiles_unit_test.json");
        let _ = fs::remove_file(&tmp);

        let mut list = Vec::new();
        let mut cfg = LeverConfig::balanced();
        cfg.set_gap_a(38, 2.8, -55, &LeverConfig::balanced());
        let (p, updated) = upsert_profile(&mut list, "高控球技術流", "測試「引號」與\\斜線", &cfg);
        assert!(!updated);
        assert_eq!(list.len(), 1);

        save_profiles_to_path(&tmp, &list).unwrap();
        let loaded = load_profiles_from_path(&tmp);
        assert_eq!(loaded.len(), 1);
        assert_eq!(loaded[0].name, "高控球技術流");
        assert_eq!(loaded[0].note, "測試「引號」與\\斜線");
        assert_eq!(loaded[0].cfg_text, p.cfg_text);

        // Overwrite same name
        let (_p2, updated2) = upsert_profile(&mut list, "高控球技術流", "更新備註", &cfg);
        assert!(updated2);
        assert_eq!(list.len(), 1);

        // Export share JSON and re-import
        let share = serialize_share_json(&loaded[0]);
        let parsed = parse_import_text(&share, "test.rfpreset.json", "fallback", "分享檔").unwrap();
        assert_eq!(parsed.suggested_name, "高控球技術流");
        assert_eq!(parsed.channel_count, 22);
        assert_eq!(parsed.rule_count, 63);

        let _ = fs::remove_file(&tmp);
    }

    #[test]
    fn strict_import_rejects_locked_positions_and_bad_syntax() {
        let bad = "mix 5 5 1\nremap 5 2 -60 1 100\n";
        let err = parse_import_text(bad, "paste", "匯入", "貼上").unwrap_err();
        assert_eq!(err.lines.len(), 2);
        assert!(err.lines[0].contains("#5"));
        assert!(err.lines[0].contains("#0–#14"));

        let out_of_range = "remap 69 2 -60 1 100\n";
        let err2 = parse_import_text(out_of_range, "paste", "匯入", "貼上").unwrap_err();
        assert!(err2.lines[0].contains("#69"));

        let junk = "hello 1 2 3\n";
        let err3 = parse_import_text(junk, "paste", "匯入", "貼上").unwrap_err();
        assert!(err3.lines[0].contains("hello"));
    }

    #[test]
    fn import_from_new_and_legacy_packaged_mod_zips() {
        use std::io::Write;
        use zip::write::SimpleFileOptions;
        use zip::{CompressionMethod, ZipWriter};

        // 1. Self-owned FM27EngineTuner Mod ZIP
        let mock_root = std::env::temp_dir().join("fm27_tuner_import_mock_mod");
        let _ = fs::remove_dir_all(&mock_root);
        let plugin_dir = mock_root
            .join("BepInEx")
            .join("plugins")
            .join(crate::packager::PLUGIN_DIR_NAME);
        fs::create_dir_all(&plugin_dir).unwrap();
        fs::write(plugin_dir.join(crate::packager::FILE_CSHARP_DLL), b"MZ_CS").unwrap();
        fs::write(plugin_dir.join(crate::packager::FILE_NATIVE_DLL), b"MZ_NAT").unwrap();

        let tmp_zip = std::env::temp_dir().join("fm27_tuner_import_zip_test.zip");
        let cfg_text = LeverConfig::balanced().serialize();
        let origin = if crate::packager::has_bundled_plugin() {
            ModAssetOrigin::Embedded
        } else {
            ModAssetOrigin::External(mock_root.clone())
        };
        package_mod_zip(&origin, &cfg_text, &tmp_zip, None, fm27_tuner_core::Lang::En).unwrap();

        let imported = import_from_file(&tmp_zip).unwrap();
        assert_eq!(imported.channel_count, 22);
        assert_eq!(imported.rule_count, 63);
        assert!(imported.source_label.contains("壓縮包"));
        let _ = fs::remove_file(&tmp_zip);
        let _ = fs::remove_dir_all(&mock_root);

        // 2. Generic third-party plugin ZIP containing `BepInEx/plugins/<OtherMod>/levers.cfg`
        let other_zip = std::env::temp_dir().join("fm27_tuner_import_other_zip_test.zip");
        {
            let f = File::create(&other_zip).unwrap();
            let mut zw = ZipWriter::new(f);
            let opts = SimpleFileOptions::default().compression_method(CompressionMethod::Deflated);
            zw.start_file("BepInEx/plugins/CustomEngineMod/levers.cfg", opts)
                .unwrap();
            zw.write_all(cfg_text.as_bytes()).unwrap();
            zw.finish().unwrap();
        }
        let imported_other = import_from_file(&other_zip).unwrap();
        assert_eq!(imported_other.channel_count, 22);
        assert_eq!(imported_other.rule_count, 63);
        let _ = fs::remove_file(&other_zip);
    }

    #[test]
    fn localized_import_and_validation_have_zero_cjk_in_en_and_ko() {
        use crate::i18n::Lang;
        let has_cjk = |s: &str| s.chars().any(|c| ('\u{4E00}'..='\u{9FFF}').contains(&c));
        for lang in [Lang::En, Lang::Ko] {
            let err_empty = parse_import_text_lang("", "paste", "Imported", "Paste", lang).unwrap_err();
            for line in &err_empty.lines {
                assert!(!has_cjk(line), "CJK leaked into {:?} empty import error: {line}", lang);
            }
            let err_bad = parse_import_text_lang(
                "mix 5 5 1\nremap 69 2 -60 1 100\nfoo bar\n",
                "paste",
                "Imported",
                "Paste",
                lang,
            )
            .unwrap_err();
            assert_eq!(err_bad.lines.len(), 3);
            for line in &err_bad.lines {
                assert!(!has_cjk(line), "CJK leaked into {:?} strict error: {line}", lang);
            }
            let err_json = parse_import_text_lang("{bad", "paste", "Imported", "Paste", lang).unwrap_err();
            for line in &err_json.lines {
                assert!(!has_cjk(line), "CJK leaked into {:?} json error: {line}", lang);
            }
            let mut list = Vec::new();
            let (p, _) = upsert_profile_lang(&mut list, "", "", &LeverConfig::balanced(), lang);
            assert!(!has_cjk(&p.name), "CJK leaked into {:?} default profile name: {}", lang, p.name);
        }
    }

    #[test]
    fn profiles_bom_corrupt_backup_and_malformed_surrogate_handling() {
        use crate::i18n::Lang;

        let dir = std::env::temp_dir().join("fm27_tuner_profiles_r1_test");
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let path = dir.join("profiles.json");

        // 1. UTF-8 BOM-prefixed profiles.json loads cleanly with no warning
        let mut list = Vec::new();
        let cfg = LeverConfig::balanced();
        upsert_profile(&mut list, "BOM方案", "備註", &cfg);
        let bom_json = format!("\u{feff}{}", serialize_profiles_json(&list));
        fs::write(&path, bom_json.as_bytes()).unwrap();
        let (loaded, warn) = load_profiles_with_status(&path, Lang::En);
        assert!(warn.is_none(), "unexpected warning for BOM profiles.json: {warn:?}");
        assert_eq!(loaded.len(), 1);
        assert_eq!(loaded[0].name, "BOM方案");

        // 2. Truncated/corrupt profiles.json creates .corrupt.bak and surfaces warning
        let corrupt = "[{\"id\":\"1\",\"name\":\"A\",\"cfgText\":\"remap 22 2 -60 1 100\"}";
        fs::write(&path, corrupt).unwrap();
        let (loaded_bad, warn_bad) = load_profiles_with_status(&path, Lang::En);
        assert!(loaded_bad.is_empty());
        let warn_msg = warn_bad.expect("expected warning on corrupt profiles.json");
        assert!(warn_msg.contains("corrupt.bak"));
        let bak = dir.join("profiles.json.corrupt.bak");
        assert!(bak.is_file());
        assert_eq!(fs::read_to_string(&bak).unwrap(), corrupt);

        // 3. Malformed surrogate escapes return Err (no underflow panic or corruption)
        let bad_surrogate = "{\"name\":\"\\uD800\\u0041\",\"cfgText\":\"remap 22 2 -60 1 100\"}";
        assert!(parse_json_object(bad_surrogate).is_err());
        let lone_high = "{\"name\":\"\\uD800\",\"cfgText\":\"\"}";
        assert!(parse_json_object(lone_high).is_err());
        let lone_low = "{\"name\":\"\\uDC00\",\"cfgText\":\"\"}";
        assert!(parse_json_object(lone_low).is_err());

        // 4. Valid surrogate pair decodes cleanly
        let valid_pair = "{\"name\":\"\\uD83D\\uDE00\",\"cfgText\":\"\"}";
        let obj = parse_json_object(valid_pair).unwrap();
        assert_eq!(obj.get_str("name"), Some("😀"));

        // 5. Backslash before multi-byte UTF-8 char never panics (R3-B1): backs up & returns Err
        let bad_esc_path = dir.join("bad_escape_profiles.json");
        let bad_esc_json = "[{\"id\":\"1\",\"name\":\"\\é\",\"cfgText\":\"\"}]";
        fs::write(&bad_esc_path, bad_esc_json).unwrap();
        let bad_esc_out = load_profiles_detailed(&bad_esc_path, Lang::En);
        assert!(bad_esc_out.profiles.is_empty());
        assert!(bad_esc_out.warning.is_some());
        assert!(dir.join("bad_escape_profiles.json.corrupt.bak").is_file());

        let cjk_esc_import = parse_import_text_lang(
            "{\"name\":\"D:\\遊戲\",\"cfgText\":\"\"}",
            "bad.rfpreset.json",
            "fallback",
            "Share",
            Lang::En,
        );
        assert!(cjk_esc_import.is_err());

        // 6. Damaged profile row missing required `name` or `cfgText` triggers corrupt backup (R3-M2)
        let missing_field_path = dir.join("missing_field_profiles.json");
        let missing_field_json =
            "[{\"id\":\"1\",\"name\":\"Keep\",\"cfgText\":\"\"},{\"id\":\"2\",\"note\":\"n\",\"cfgText\":\"remap 22 2 -60 1 100\"}]";
        fs::write(&missing_field_path, missing_field_json).unwrap();
        let mf_out = load_profiles_detailed(&missing_field_path, Lang::En);
        assert!(mf_out.profiles.is_empty());
        assert!(mf_out.warning.is_some());
        assert!(dir.join("missing_field_profiles.json.corrupt.bak").is_file());

        let _ = fs::remove_dir_all(&dir);
    }

    #[cfg(target_os = "windows")]
    #[test]
    fn transient_profile_lock_flags_unbacked_error_without_false_backup_and_recovers() {
        use crate::i18n::Lang;
        use std::os::windows::fs::OpenOptionsExt;

        let dir = std::env::temp_dir().join("fm27_tuner_profiles_lock_r2_test");
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let path = dir.join("profiles.json");

        let mut initial = Vec::new();
        let cfg = LeverConfig::balanced();
        upsert_profile(&mut initial, "Existing", "keep me", &cfg);
        save_profiles_to_path(&path, &initial).unwrap();

        // Hold exclusive sharing lock (share_mode = 0) simulating transient AV/sync lock
        let lock_handle = fs::OpenOptions::new()
            .read(true)
            .write(true)
            .share_mode(0)
            .open(&path)
            .unwrap();

        let locked_out = load_profiles_detailed(&path, Lang::En);
        assert!(locked_out.unbacked_read_error);
        assert!(locked_out.profiles.is_empty());
        let warn = locked_out.warning.expect("expected warning while locked");
        assert!(
            !warn.contains("corrupt.bak"),
            "warning must not claim backup exists when copy failed: {warn}"
        );
        assert!(!dir.join("profiles.json.corrupt.bak").exists());

        // Release lock: reload recovers Existing, then adding New preserves both
        drop(lock_handle);
        let recovered = load_profiles_detailed(&path, Lang::En);
        assert!(!recovered.unbacked_read_error);
        assert!(recovered.warning.is_none());
        let mut merged = recovered.profiles;
        assert_eq!(merged.len(), 1);
        assert_eq!(merged[0].name, "Existing");
        upsert_profile(&mut merged, "New", "", &cfg);
        save_profiles_to_path(&path, &merged).unwrap();

        let final_list = load_profiles_from_path(&path);
        let names: Vec<&str> = final_list.iter().map(|p| p.name.as_str()).collect();
        assert_eq!(names, vec!["Existing", "New"]);

        let _ = fs::remove_dir_all(&dir);
    }
}
