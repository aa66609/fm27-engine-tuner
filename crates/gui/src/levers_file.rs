use crate::export_gate::normalized;
use anyhow::{Context, Result, bail};
use fm27_tuner_core::{Lang, LeverConfig};
use std::fs::{self, File};
use std::hash::{BuildHasher, RandomState};
use std::io::{ErrorKind, Write};
use std::path::{Path, PathBuf};

#[derive(Debug, Clone)]
pub enum ExistingLevers {
    Missing,
    Valid {
        config: LeverConfig,
        bytes: Vec<u8>,
    },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LeversReadError {
    Io { path: PathBuf, reason: String },
    InvalidUtf8 { path: PathBuf },
    LoneCarriageReturn { path: PathBuf },
    InvalidSyntax { path: PathBuf, first_error: String },
}

impl LeversReadError {
    pub fn path(&self) -> &Path {
        match self {
            Self::Io { path, .. }
            | Self::InvalidUtf8 { path }
            | Self::LoneCarriageReturn { path }
            | Self::InvalidSyntax { path, .. } => path,
        }
    }

    pub fn startup_warning(&self, lang: Lang) -> String {
        match self {
            Self::Io { reason, .. } => match lang {
                Lang::ZhTw => format!("無法讀取遊戲資料夾中現有的 levers.cfg（{reason}），暫以預設方案開啟；該檔案未做更動"),
                Lang::ZhCn => format!("无法读取游戏文件夹中现有的 levers.cfg（{reason}），暂以默认方案打开；该文件未作更改"),
                Lang::En => format!("Could not read the existing levers.cfg ({reason}); opened with Realism defaults and left the file untouched."),
                Lang::Ko => format!("기존 levers.cfg를 읽지 못해 ({reason}) 리얼리즘 기본값으로 열었으며 파일은 변경하지 않았습니다."),
                Lang::Ja => format!("既存の levers.cfg を読み込めないため（{reason}）リアル標準で開きました。ファイルは変更していません。"),
            },
            Self::InvalidUtf8 { .. } => match lang {
                Lang::ZhTw => "遊戲資料夾中現有的 levers.cfg 不是有效的 UTF-8 文字檔，暫以預設方案開啟；該檔案未做更動".to_string(),
                Lang::ZhCn => "游戏文件夹中现有的 levers.cfg 不是有效的 UTF-8 文本文件，暂以默认方案打开；该文件未作更改".to_string(),
                Lang::En => "The existing levers.cfg is not valid UTF-8; opened with Realism defaults and left the file untouched.".to_string(),
                Lang::Ko => "기존 levers.cfg가 올바른 UTF-8 파일이 아니므로 리얼리즘 기본값으로 열었으며 파일은 변경하지 않았습니다.".to_string(),
                Lang::Ja => "既存の levers.cfg が有効な UTF-8 ではないためリアル標準で開きました。ファイルは変更していません。".to_string(),
            },
            Self::LoneCarriageReturn { .. } => match lang {
                Lang::ZhTw => "遊戲資料夾中現有的 levers.cfg 含有單獨的 CR 換行字元，暫以預設方案開啟；該檔案未做更動".to_string(),
                Lang::ZhCn => "游戏文件夹中现有的 levers.cfg 包含单独的 CR 换行符，暂以默认方案打开；该文件未作更改".to_string(),
                Lang::En => "The existing levers.cfg contains lone carriage-return line breaks; opened with Realism defaults and left the file untouched.".to_string(),
                Lang::Ko => "기존 levers.cfg에 단독 CR 줄바꿈이 있어 리얼리즘 기본값으로 열었으며 파일은 변경하지 않았습니다.".to_string(),
                Lang::Ja => "既存の levers.cfg に単独の CR 改行が含まれるためリアル標準で開きました。ファイルは変更していません。".to_string(),
            },
            Self::InvalidSyntax { first_error, .. } => match lang {
                Lang::ZhTw => format!("遊戲資料夾中現有的 levers.cfg 含有無效規則（{first_error}），暫以預設方案開啟；該檔案未做更動"),
                Lang::ZhCn => format!("游戏文件夹中现有的 levers.cfg 含有无效规则（{first_error}），暂以默认方案打开；该文件未作更改"),
                Lang::En => format!("The existing levers.cfg has invalid syntax ({first_error}); opened with Realism defaults and left the file untouched."),
                Lang::Ko => format!("기존 levers.cfg에 잘못된 규칙이 있어 ({first_error}) 리얼리즘 기본값으로 열었으며 파일은 변경하지 않았습니다."),
                Lang::Ja => format!("既存の levers.cfg に無効な記述があるため（{first_error}）リアル標準で開きました。ファイルは変更していません。"),
            },
        }
    }

    pub fn folder_switch_warning(&self, lang: Lang) -> String {
        match self {
            Self::Io { reason, .. } => match lang {
                Lang::ZhTw => format!("無法讀取所選資料夾的 levers.cfg（{reason}），已保留目前工作台設定，該檔案未做更動"),
                Lang::ZhCn => format!("无法读取所选文件夹的 levers.cfg（{reason}），已保留当前工作台设置，该文件未作更改"),
                Lang::En => format!("Could not read levers.cfg in the selected folder ({reason}); kept your current workbench settings and left the file untouched."),
                Lang::Ko => format!("선택한 폴더의 levers.cfg를 읽지 못해 ({reason}) 현재 작업대 설정을 유지했으며 파일은 변경하지 않았습니다."),
                Lang::Ja => format!("選択フォルダの levers.cfg を読み込めないため（{reason}）現在の設定を保持し、ファイルは変更していません。"),
            },
            Self::InvalidUtf8 { .. } => match lang {
                Lang::ZhTw => "所選資料夾的 levers.cfg 不是有效的 UTF-8 文字檔，已保留目前工作台設定，該檔案未做更動".to_string(),
                Lang::ZhCn => "所选文件夹的 levers.cfg 不是有效的 UTF-8 文本文件，已保留当前工作台设置，该文件未作更改".to_string(),
                Lang::En => "levers.cfg in the selected folder is not valid UTF-8; kept your current workbench settings and left the file untouched.".to_string(),
                Lang::Ko => "선택한 폴더의 levers.cfg가 올바른 UTF-8 파일이 아니므로 현재 작업대 설정을 유지했으며 파일은 변경하지 않았습니다.".to_string(),
                Lang::Ja => "選択フォルダの levers.cfg が有効な UTF-8 ではないため現在の設定を保持し、ファイルは変更していません。".to_string(),
            },
            Self::LoneCarriageReturn { .. } => match lang {
                Lang::ZhTw => "所選資料夾的 levers.cfg 含有單獨的 CR 換行字元，已保留目前工作台設定，該檔案未做更動".to_string(),
                Lang::ZhCn => "所选文件夹的 levers.cfg 包含单独的 CR 换行符，已保留当前工作台设置，该文件未作更改".to_string(),
                Lang::En => "levers.cfg in the selected folder contains lone carriage-return line breaks; kept your current workbench settings and left the file untouched.".to_string(),
                Lang::Ko => "선택한 폴더의 levers.cfg에 단독 CR 줄바꿈이 있어 현재 작업대 설정을 유지했으며 파일은 변경하지 않았습니다.".to_string(),
                Lang::Ja => "選択フォルダの levers.cfg に単独の CR 改行が含まれるため現在の設定を保持し、ファイルは変更していません。".to_string(),
            },
            Self::InvalidSyntax { first_error, .. } => match lang {
                Lang::ZhTw => format!("所選資料夾的 levers.cfg 含有無效規則（{first_error}），已保留目前工作台設定，該檔案未做更動"),
                Lang::ZhCn => format!("所选文件夹的 levers.cfg 含有无效规则（{first_error}），已保留当前工作台设置，该文件未作更改"),
                Lang::En => format!("levers.cfg in the selected folder has invalid syntax ({first_error}); kept your current workbench settings and left the file untouched."),
                Lang::Ko => format!("선택한 폴더의 levers.cfg에 잘못된 규칙이 있어 ({first_error}) 현재 작업대 설정을 유지했으며 파일은 변경하지 않았습니다."),
                Lang::Ja => format!("選択フォルダの levers.cfg に無効な記述があるため（{first_error}）現在の設定を保持し、ファイルは変更していません。"),
            },
        }
    }

    pub fn refuse_overwrite_message(&self, lang: Lang) -> String {
        match self {
            Self::Io { reason, .. } => match lang {
                Lang::ZhTw => format!("無法讀取現有的 levers.cfg（{reason}），為避免覆蓋受保護或異常檔案已中止操作；請檢查檔案權限或移開後再重試"),
                Lang::ZhCn => format!("无法读取现有的 levers.cfg（{reason}），为避免覆盖异常文件已中止操作；请检查文件权限或移开后重试"),
                Lang::En => format!("Could not read the existing levers.cfg ({reason}); aborted to keep the file untouched. Fix permissions or move it, then try again."),
                Lang::Ko => format!("기존 levers.cfg를 읽을 수 없어 ({reason}) 파일을 보호하기 위해 작업을 중단했습니다. 권한을 확인하거나 파일을 옮긴 뒤 다시 시도하세요."),
                Lang::Ja => format!("既存の levers.cfg を読み込めないため（{reason}）上書きを中止しました。権限を確認するかファイルを移動してからやり直してください。"),
            },
            Self::InvalidUtf8 { .. } => match lang {
                Lang::ZhTw => "現有的 levers.cfg 不是有效的 UTF-8 文字檔，為避免覆蓋手動修改已中止操作；請修復或移開該檔案後再重試".to_string(),
                Lang::ZhCn => "现有的 levers.cfg 不是有效的 UTF-8 文本文件，为避免覆盖手动修改已中止操作；请修复或移开该文件后重试".to_string(),
                Lang::En => "The existing levers.cfg is not valid UTF-8; aborted to avoid overwriting it. Repair or move the file, then try again.".to_string(),
                Lang::Ko => "기존 levers.cfg가 올바른 UTF-8 파일이 아니므로 덮어쓰지 않고 중단했습니다. 파일을 수정하거나 옮긴 뒤 다시 시도하세요.".to_string(),
                Lang::Ja => "既存の levers.cfg が有効な UTF-8 ではないため上書きを中止しました。修復するか移動してからやり直してください。".to_string(),
            },
            Self::LoneCarriageReturn { .. } => match lang {
                Lang::ZhTw => "現有的 levers.cfg 含有單獨的 CR 換行字元，為避免覆蓋手動修改已中止操作；請修正換行或移開該檔案後再重試".to_string(),
                Lang::ZhCn => "现有的 levers.cfg 包含单独的 CR 换行符，为避免覆盖手动修改已中止操作；请修正换行或移开该文件后重试".to_string(),
                Lang::En => "The existing levers.cfg contains lone carriage returns; aborted to avoid overwriting it. Fix line endings or move the file, then try again.".to_string(),
                Lang::Ko => "기존 levers.cfg에 단독 CR 줄바꿈이 있어 덮어쓰지 않고 중단했습니다. 줄바꿈을 고치거나 파일을 옮긴 뒤 다시 시도하세요.".to_string(),
                Lang::Ja => "既存の levers.cfg に単独の CR 改行が含まれるため上書きを中止しました。改行を修正するか移動してからやり直してください。".to_string(),
            },
            Self::InvalidSyntax { first_error, .. } => match lang {
                Lang::ZhTw => format!("現有的 levers.cfg 含有無效規則（{first_error}），為避免覆蓋手動修改已中止操作；請修復或移開該檔案後再重試"),
                Lang::ZhCn => format!("现有的 levers.cfg 含有无效规则（{first_error}），为避免覆盖手动修改已中止操作；请修复或移开该文件后重试"),
                Lang::En => format!("The existing levers.cfg has invalid syntax ({first_error}); aborted to avoid overwriting it. Repair or move the file, then try again."),
                Lang::Ko => format!("기존 levers.cfg에 잘못된 규칙이 있어 ({first_error}) 덮어쓰지 않고 중단했습니다. 파일을 수정하거나 옮긴 뒤 다시 시도하세요."),
                Lang::Ja => format!("既存の levers.cfg に無効な記述があるため（{first_error}）上書きを中止しました。修復するか移動してからやり直してください。"),
            },
        }
    }
}

pub fn is_levers_cfg_path(path: &Path) -> bool {
    normalized(path)
        .file_name()
        .and_then(|n| n.to_str())
        .is_some_and(|name| name == "levers.cfg")
}

pub fn has_lone_cr(bytes: &[u8]) -> bool {
    bytes
        .iter()
        .enumerate()
        .any(|(i, &b)| b == b'\r' && bytes.get(i + 1) != Some(&b'\n'))
}

pub fn read_existing_levers(path: &Path, lang: Lang) -> Result<ExistingLevers, LeversReadError> {
    let bytes = match fs::read(path) {
        Ok(b) => b,
        Err(e) if e.kind() == ErrorKind::NotFound => return Ok(ExistingLevers::Missing),
        Err(e) => {
            return Err(LeversReadError::Io {
                path: path.to_path_buf(),
                reason: e.to_string(),
            });
        }
    };
    let text = String::from_utf8(bytes.clone()).map_err(|_| LeversReadError::InvalidUtf8 {
        path: path.to_path_buf(),
    })?;
    if has_lone_cr(text.as_bytes()) {
        return Err(LeversReadError::LoneCarriageReturn {
            path: path.to_path_buf(),
        });
    }
    let config = LeverConfig::parse_strict_lang(&text, lang).map_err(|errs| {
        LeversReadError::InvalidSyntax {
            path: path.to_path_buf(),
            first_error: errs.into_iter().next().unwrap_or_default(),
        }
    })?;
    Ok(ExistingLevers::Valid { config, bytes })
}

pub fn matches_snapshot(path: &Path, expected: &ExistingLevers) -> Result<bool, std::io::Error> {
    match (expected, fs::read(path)) {
        (ExistingLevers::Missing, Err(e)) if e.kind() == ErrorKind::NotFound => Ok(true),
        (ExistingLevers::Missing, Ok(_)) => Ok(false),
        (ExistingLevers::Valid { bytes, .. }, Ok(cur)) => Ok(cur == *bytes),
        (ExistingLevers::Valid { .. }, Err(e)) if e.kind() == ErrorKind::NotFound => Ok(false),
        (_, Err(e)) => Err(e),
    }
}

pub fn stage_unique_file(dir: &Path, prefix: &str, bytes: &[u8]) -> Result<PathBuf> {
    let mut attempt = 0u32;
    loop {
        let nonce = RandomState::new().hash_one((prefix, attempt));
        let candidate = dir.join(format!("{prefix}.{nonce:016x}.tmp"));
        match File::options()
            .write(true)
            .create_new(true)
            .open(&candidate)
        {
            Ok(mut file) => {
                let write_res = file.write_all(bytes).and_then(|()| file.sync_all());
                drop(file);
                if let Err(e) = write_res {
                    let _ = fs::remove_file(&candidate);
                    return Err(e).with_context(|| {
                        format!("Failed to stage temporary file {}", candidate.display())
                    });
                }
                return Ok(candidate);
            }
            Err(e) if e.kind() == ErrorKind::AlreadyExists && attempt < 16 => {
                attempt += 1;
            }
            Err(e) => {
                return Err(e).with_context(|| {
                    format!("Failed to create temporary file {}", candidate.display())
                });
            }
        }
    }
}

pub fn publish_levers_protected(target: &Path, cfg_text: &str, lang: Lang) -> Result<PathBuf> {
    crate::export_gate::check_export_target(target, crate::export_gate::ExportKind::Config, lang)?;
    let guarded = is_levers_cfg_path(target);
    let snapshot = if guarded {
        validate_outgoing_levers(cfg_text, lang)?;
        Some(
            read_existing_levers(target, lang)
                .map_err(|e| anyhow::Error::msg(e.refuse_overwrite_message(lang)))?,
        )
    } else {
        None
    };
    let parent = match target.parent() {
        Some(p) if !p.as_os_str().is_empty() => {
            fs::create_dir_all(p)
                .with_context(|| format!("Failed to create directory {}", p.display()))?;
            p
        }
        _ => Path::new("."),
    };
    let tmp = stage_unique_file(parent, "levers.cfg", cfg_text.as_bytes())?;
    if let Some(expected) = &snapshot {
        let unchanged = matches_snapshot(target, expected).unwrap_or(false);
        if !unchanged {
            let _ = fs::remove_file(&tmp);
            bail!("{}", changed_during_publish_message(lang));
        }
    }
    if let Err(e) = fs::rename(&tmp, target) {
        let _ = fs::remove_file(&tmp);
        return Err(e)
            .with_context(|| format!("Failed to write config file {}", target.display()));
    }
    Ok(target.to_path_buf())
}

pub fn changed_during_publish_message(lang: Lang) -> &'static str {
    match lang {
        Lang::ZhTw => "寫入期間 levers.cfg 已被其他程式變更，已取消寫入以保留最新內容；請重新檢查後再試",
        Lang::ZhCn => "写入期间 levers.cfg 已被其他程序修改，已取消写入以保留最新内容；请重新检查后重试",
        Lang::En => "levers.cfg changed externally during save; aborted to preserve external changes. Review and try again.",
        Lang::Ko => "저장하는 동안 다른 프로그램이 levers.cfg를 변경하여 외부 변경을 보호하기 위해 중단했습니다. 확인 후 다시 시도하세요.",
        Lang::Ja => "保存中に他のプログラムが levers.cfg を変更したため中止しました。内容を確認してからやり直してください。",
    }
}

pub fn lone_cr_content_message(lang: Lang) -> &'static str {
    match lang {
        Lang::ZhTw => "設定內容含有單獨的 CR 換行字元（\\r），請改用 LF 或 CRLF 換行後再匯入或寫入",
        Lang::ZhCn => "设置内容包含单独的 CR 换行符（\\r），请改用 LF 或 CRLF 换行后再导入或写入",
        Lang::En => "Config text contains lone carriage-return (\\r) line breaks; convert to LF or CRLF before importing or saving.",
        Lang::Ko => "설정 내용에 단독 CR(\\r) 줄바꿈이 포함되어 있습니다. LF 또는 CRLF로 바꾼 뒤 다시 시도하세요.",
        Lang::Ja => "設定内容に単独の CR（\\r）改行が含まれています。LF または CRLF に変換してからやり直してください。",
    }
}

pub fn share_json_levers_target_message(lang: Lang) -> &'static str {
    match lang {
        Lang::ZhTw => "分享檔（.rfpreset.json）不可存成 levers.cfg，以免覆蓋比賽引擎設定；請改存為 .rfpreset.json 檔名",
        Lang::ZhCn => "分享档（.rfpreset.json）不可存成 levers.cfg，以免覆盖比赛引擎设置；请改存为 .rfpreset.json 文件名",
        Lang::En => "Cannot save a share preset (.rfpreset.json) as levers.cfg; choose a .rfpreset.json filename instead.",
        Lang::Ko => "공유 프리셋(.rfpreset.json)은 levers.cfg로 저장할 수 없습니다. .rfpreset.json 파일 이름을 선택하세요.",
        Lang::Ja => "共有プリセット（.rfpreset.json）は levers.cfg として保存できません。.rfpreset.json のファイル名を選んでください。",
    }
}

pub fn incomplete_recovery_message(lang: Lang, err: &anyhow::Error, detail: &str) -> String {
    match lang {
        Lang::ZhTw => format!("{err:#}；復原未完成，已保留原始備份檔，請手動改回原檔名：{detail}"),
        Lang::ZhCn => format!("{err:#}；恢复未完成，已保留原始备份文件，请手动改回原文件名：{detail}"),
        Lang::En => format!("{err:#}; incomplete recovery — preserved originals (rename back if needed): {detail}"),
        Lang::Ko => format!("{err:#}; 복구가 완료되지 않아 원본 백업을 유지했습니다(필요 시 원래 이름으로 복원): {detail}"),
        Lang::Ja => format!("{err:#}；復旧が完了せず元のバックアップを保持しています（必要に応じて元の名前に戻してください）：{detail}"),
    }
}

pub fn validate_outgoing_levers(cfg_text: &str, lang: Lang) -> Result<()> {
    if has_lone_cr(cfg_text.as_bytes()) {
        bail!("{}", lone_cr_content_message(lang));
    }
    if let Err(errs) = LeverConfig::parse_strict_lang(cfg_text, lang) {
        let first = errs.into_iter().next().unwrap_or_default();
        bail!("{}", match lang {
            Lang::ZhTw => format!("欲寫入的 levers.cfg 內容無效（{first}），已取消寫入"),
            Lang::ZhCn => format!("待写入的 levers.cfg 内容无效（{first}），已取消写入"),
            Lang::En => format!("Outgoing levers.cfg content is invalid ({first}); aborted without writing."),
            Lang::Ko => format!("저장할 levers.cfg 내용이 잘못되어 ({first}) 쓰기를 중단했습니다."),
            Lang::Ja => format!("書き込む levers.cfg の内容が無効なため（{first}）保存を中止しました。"),
        });
    }
    Ok(())
}
