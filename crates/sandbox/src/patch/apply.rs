//! Atomic `sianim` vanilla backup, idempotent patching with rollback, and one-click revert.

use crate::patch::diff::build_schema_diffs;
use crate::patch::specs::{FM27_TARGET_VERSION, SchemaTier, SkillSchema, builtin_vanilla_schema};
pub use crate::patch::state::BackupManifest;
use crate::patch::state::{
    BackupStatus, PackBaseline, SianimDiskStatus, SianimPatchConfig, backup_dir,
    compute_bytes_sha256, compute_file_sha256, inspect_backup_status_with_baseline,
    inspect_live_sianim_patch_with_baseline, inspect_sianim_disk_status_with_baseline,
    is_code_signed_sianim, pack_cat_path, schemas_dir, schemas_numerically_differ,
};
use anyhow::{Context, Result, bail};
use fm27_tuner_core::Lang;
use std::collections::{BTreeMap, BTreeSet};
use std::fs::{self, OpenOptions};
use std::io::{ErrorKind, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

static TEMP_SEQ: AtomicU64 = AtomicU64::new(1);

/// Injectable failure point for deterministic staging and rollback tests.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum PatchFault { #[default] None, StageFile(usize), CommitFile(usize) }

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ApplyReport {
    pub backup_created: bool, pub patched_clips: Vec<u32>, pub byte_patch_count: usize,
    pub modified_schemas: Vec<String>, pub files_written: usize, pub post_pack_sha256: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RevertReport { pub files_restored: usize, pub verified_pack_sha256: String }

struct PlannedWrite { dst: PathBuf, new_bytes: Vec<u8>, orig_bytes: Option<Vec<u8>> }
struct StagedWrite { dst: PathBuf, staged: PathBuf, recovery: Option<PathBuf>, orig_bytes: Option<Vec<u8>> }
pub(crate) struct CommittedWrite {
    pub(crate) dst: PathBuf, pub(crate) recovery: Option<PathBuf>, pub(crate) orig_bytes: Option<Vec<u8>>,
}

fn msg_code_signed_readonly(lang: Lang) -> &'static str {
    match lang {
        Lang::ZhTw => "macOS 的 fm.app 內的 sianim 受 Apple 程式碼簽章保護，已停用磁碟上的動作檔補丁。仍可在動作庫與沙盒中唯讀預覽。",
        Lang::ZhCn => "macOS 的 fm.app 中的 sianim 受 Apple 代码签名保护，已禁用磁盘上的动作文件补丁。仍可在动作库和沙盒中只读预览。",
        Lang::En => "Apple code signing protects sianim inside fm.app on macOS. On-disk patching is disabled. Read-only previews remain available in the Move Library and Sandbox.",
        Lang::Ko => "macOS의 fm.app 안에 있는 sianim은 Apple 코드 서명으로 보호되므로 디스크 패치가 비활성화됩니다. 동작 라이브러리와 샌드박스에서 읽기 전용 미리 보기는 계속 사용할 수 있습니다.",
        Lang::Ja => "macOS の fm.app 内の sianim は Apple のコード署名で保護されているため、ディスク上のファイルへのパッチ適用は無効です。モーションライブラリとサンドボックスでは引き続き読み取り専用でプレビューできます。",
    }
}

fn msg_missing_sianim(lang: Lang) -> &'static str {
    match lang {
        Lang::ZhTw => "找不到 FM27 shared/data/sianim/animations/pack.cat，無法套用動作檔補丁。",
        Lang::ZhCn => "找不到 FM27 shared/data/sianim/animations/pack.cat，无法应用动作文件补丁。",
        Lang::En => "FM27 shared/data/sianim/animations/pack.cat was not found; cannot apply animation patches.",
        Lang::Ko => "FM27 shared/data/sianim/animations/pack.cat 파일을 찾을 수 없어 애니메이션 패치를 적용할 수 없습니다.",
        Lang::Ja => "FM27 の shared/data/sianim/animations/pack.cat が見つからないため適用できません。",
    }
}

fn msg_unsupported_version(lang: Lang, observed: &str, expected: &str) -> String {
    match lang {
        Lang::ZhTw => format!("pack.cat 版本指紋不符（實測 {observed}，僅支援 FM27 {FM27_TARGET_VERSION} 原版 {expected}），已安全鎖定並中止修改。"),
        Lang::ZhCn => format!("pack.cat 版本指纹不符（实测 {observed}，仅支持 FM27 {FM27_TARGET_VERSION} 原版 {expected}），已安全锁定并中止修改。"),
        Lang::En => format!("pack.cat SHA-256 mismatch (observed {observed}; only FM27 {FM27_TARGET_VERSION} vanilla {expected} is supported). Safely locked; zero bytes written."),
        Lang::Ko => format!("pack.cat SHA-256 해시 불일치(확인값 {observed}, 지원 대상 FM27 {FM27_TARGET_VERSION} 원본 {expected}). 안전 잠금으로 수정을 중단했습니다."),
        Lang::Ja => format!("pack.cat の SHA-256 が一致しません（検出 {observed}、対応 FM27 {FM27_TARGET_VERSION} 標準 {expected}）。安全のため変更を中止しました。"),
    }
}

fn msg_backup_invalid(lang: Lang, detail: &str) -> String {
    match lang {
        Lang::ZhTw => format!("原版 sianim 備份遺失或驗證失敗（{detail}）；請先透過 Steam 驗證遊戲檔案完整性後再重試。"),
        Lang::ZhCn => format!("原版 sianim 备份缺失或验证失败（{detail}）；请先通过 Steam 验证游戏文件完整性后再重试。"),
        Lang::En => format!("Vanilla sianim backup is missing or invalid ({detail}); verify game files via Steam before retrying."),
        Lang::Ko => format!("원본 sianim 백업이 없거나 검증에 실패했습니다({detail}). Steam 무결성 검사 후 다시 시도하세요."),
        Lang::Ja => format!("標準 sianim バックアップが不足または破損しています（{detail}）。Steam の整合性確認後に再試行してください。"),
    }
}

fn msg_locked_rolled_back(lang: Lang, target: &Path) -> String {
    let p = target.display();
    match lang {
        Lang::ZhTw => format!("寫入 {p} 失敗（檔案可能正被執行中的 FM27 鎖定），已完整回復所有變更；請先關閉 FM27 後重試。"),
        Lang::ZhCn => format!("写入 {p} 失败（文件可能正被运行中的 FM27 锁定），已完整回滚所有更改；请先关闭 FM27 后重试。"),
        Lang::En => format!("Failed writing {p} (file may be locked by a running FM27 process); all changes were rolled back. Close FM27 and retry."),
        Lang::Ko => format!("{p} 쓰기 실패(실행 중인 FM27이 파일을 잠갔을 수 있음). 모든 변경을 롤백했습니다. FM27을 종료한 뒤 다시 시도하세요."),
        Lang::Ja => format!("{p} への書き込みに失敗しました（起動中の FM27 がロックしている可能性があります）。変更をすべてロールバックしました。FM27 を終了して再試行してください。"),
    }
}

fn msg_rollback_incomplete(lang: Lang, target: &Path, unrecovered: &str) -> String {
    let p = target.display();
    match lang {
        Lang::ZhTw => format!("寫入 {p} 失敗且部分變更未能回復（已保留復原暫存檔）：{unrecovered}"),
        Lang::ZhCn => format!("写入 {p} 失败且部分更改未能回滚（已保留恢复临时文件）：{unrecovered}"),
        Lang::En => format!("Failed writing {p} and rollback did not finish (recovery temp files preserved): {unrecovered}"),
        Lang::Ko => format!("{p} 쓰기 실패 후 일부 변경을 롤백하지 못했습니다(복구 임시 파일 보존됨): {unrecovered}"),
        Lang::Ja => format!("{p} への書き込みに失敗し、一部のロールバックも完了できませんでした（復元用一時ファイルを保持）: {unrecovered}"),
    }
}

fn msg_byte_mismatch(lang: Lang, offset: usize, expected: u8, actual: u8) -> String {
    match lang {
        Lang::ZhTw => format!("pack.cat 位移 0x{offset:x} 原版位元組不符（預期 0x{expected:02x}，實測 0x{actual:02x}），已中止套用。"),
        Lang::ZhCn => format!("pack.cat 偏移 0x{offset:x} 原版字节不符（预期 0x{expected:02x}，实测 0x{actual:02x}），已中止应用。"),
        Lang::En => format!("pack.cat vanilla byte mismatch at 0x{offset:x} (expected 0x{expected:02x}, got 0x{actual:02x}); aborted with zero writes."),
        Lang::Ko => format!("pack.cat 오프셋 0x{offset:x} 원본 바이트 불일치(예상 0x{expected:02x}, 실제 0x{actual:02x}). 적용을 중단했습니다."),
        Lang::Ja => format!("pack.cat オフセット 0x{offset:x} の標準バイトが一致しません（期待 0x{expected:02x}、実際 0x{actual:02x}）。適用を中止しました。"),
    }
}

fn is_lock_error(err: &std::io::Error) -> bool {
    err.kind() == ErrorKind::PermissionDenied || matches!(err.raw_os_error(), Some(5 | 32 | 1224))
}

pub(crate) fn read_optional_file(path: &Path) -> Result<Option<Vec<u8>>> {
    match fs::read(path) {
        Ok(bytes) => Ok(Some(bytes)),
        Err(e) if e.kind() == ErrorKind::NotFound => Ok(None),
        Err(e) => Err(e).with_context(|| format!("Failed reading existing file {}", path.display())),
    }
}

fn now_utc_iso8601() -> String {
    let secs = SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_secs();
    let (days, rem) = ((secs / 86_400) as i64, secs % 86_400);
    let (h, m, s) = (rem / 3600, (rem % 3600) / 60, rem % 60);
    let z = days + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = (z - era * 146_097) as u64;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let (y, doy) = (yoe as i64 + era * 400, doe - (365 * yoe + yoe / 4 - yoe / 100));
    let mp = (5 * doy + 2) / 153;
    let (d, mo) = (doy - (153 * mp + 2) / 5 + 1, if mp < 10 { mp + 3 } else { mp - 9 });
    format!("{:04}-{mo:02}-{d:02}T{h:02}:{m:02}:{s:02}Z", y + i64::from(mo <= 2))
}

fn stage_unique_file(dir: &Path, prefix: &str, bytes: &[u8]) -> Result<PathBuf> {
    fs::create_dir_all(dir).with_context(|| format!("Failed to create {}", dir.display()))?;
    let pid = std::process::id();
    for _ in 0..32 {
        let seq = TEMP_SEQ.fetch_add(1, Ordering::Relaxed);
        let path = dir.join(format!(".{prefix}.{pid}.{seq}.tmp"));
        match OpenOptions::new().write(true).create_new(true).open(&path) {
            Ok(mut f) => {
                if let Err(e) = f.write_all(bytes).and_then(|_| f.sync_all()) {
                    let _ = fs::remove_file(&path);
                    return Err(e).with_context(|| format!("Failed writing staged file {}", path.display()));
                }
                return Ok(path);
            }
            Err(e) if e.kind() == ErrorKind::AlreadyExists => continue,
            Err(e) => return Err(e).with_context(|| format!("Failed creating staged file {}", path.display())),
        }
    }
    bail!("Exhausted temporary filenames in {}", dir.display());
}

fn cleanup_staged(staged: &[StagedWrite]) {
    for s in staged {
        let _ = fs::remove_file(&s.staged);
        if let Some(rec) = &s.recovery { let _ = fs::remove_file(rec); }
    }
}

pub(crate) fn rollback_committed(committed: &[CommittedWrite]) -> Vec<String> {
    let mut failures = Vec::new();
    for c in committed.iter().rev() {
        if let Some(rec) = &c.recovery {
            if let Err(ren_err) = fs::rename(rec, &c.dst) {
                if let Some(orig) = &c.orig_bytes {
                    match fs::write(&c.dst, orig) {
                        Ok(()) => { let _ = fs::remove_file(rec); }
                        Err(wr_err) => failures.push(format!("{} (kept {}: {wr_err})", c.dst.display(), rec.display())),
                    }
                } else {
                    failures.push(format!("{} (kept {}: {ren_err})", c.dst.display(), rec.display()));
                }
            }
        } else if c.orig_bytes.is_none()
            && let Err(rm_err) = fs::remove_file(&c.dst)
            && rm_err.kind() != ErrorKind::NotFound
        {
            failures.push(format!("{} ({rm_err})", c.dst.display()));
        }
    }
    failures
}

fn commit_file_batch(planned: &[PlannedWrite], fault: PatchFault, lang: Lang) -> Result<usize> {
    if planned.is_empty() { return Ok(0); }
    let mut staged = Vec::with_capacity(planned.len());
    for (idx, item) in planned.iter().enumerate() {
        let step = (|| -> Result<StagedWrite> {
            if fault == PatchFault::StageFile(idx) { bail!("Injected staging failure at index {idx}"); }
            let dir = item.dst.parent().context("Target path has no parent directory")?;
            let fname = item.dst.file_name().and_then(|s| s.to_str()).unwrap_or("file");
            let tmp = stage_unique_file(dir, &format!("stage.{fname}"), &item.new_bytes)?;
            let recovery = match &item.orig_bytes {
                Some(orig) => match stage_unique_file(dir, &format!("orig.{fname}"), orig) {
                    Ok(p) => Some(p),
                    Err(e) => { let _ = fs::remove_file(&tmp); return Err(e); }
                },
                None => None,
            };
            Ok(StagedWrite { dst: item.dst.clone(), staged: tmp, recovery, orig_bytes: item.orig_bytes.clone() })
        })();
        match step { Ok(s) => staged.push(s), Err(e) => { cleanup_staged(&staged); return Err(e); } }
    }
    let mut committed = Vec::with_capacity(staged.len());
    for (idx, s) in staged.iter().enumerate() {
        let res = if fault == PatchFault::CommitFile(idx) {
            Err(std::io::Error::new(ErrorKind::PermissionDenied, format!("Injected commit lock at {idx}")))
        } else { fs::rename(&s.staged, &s.dst) };
        match res {
            Ok(()) => committed.push(CommittedWrite { dst: s.dst.clone(), recovery: s.recovery.clone(), orig_bytes: s.orig_bytes.clone() }),
            Err(e) => {
                let rb_failures = rollback_committed(&committed);
                cleanup_staged(&staged[idx..]);
                if !rb_failures.is_empty() { bail!("{}", msg_rollback_incomplete(lang, &s.dst, &rb_failures.join("; "))); }
                if is_lock_error(&e) { bail!("{}", msg_locked_rolled_back(lang, &s.dst)); }
                return Err(e).with_context(|| msg_locked_rolled_back(lang, &s.dst));
            }
        }
    }
    for c in &committed { if let Some(rec) = &c.recovery { let _ = fs::remove_file(rec); } }
    Ok(committed.len())
}

/// Creates a one-time verified vanilla backup under `BepInEx/.../backups/sianim-vanilla/`.
pub fn ensure_vanilla_backup(fm27_dir: &Path, lang: Lang) -> Result<BackupStatus> {
    ensure_vanilla_backup_with_baseline(fm27_dir, &PackBaseline::FM27_2720, lang)
}

pub fn ensure_vanilla_backup_with_baseline(
    fm27_dir: &Path, baseline: &PackBaseline<'_>, lang: Lang,
) -> Result<BackupStatus> {
    if is_code_signed_sianim(fm27_dir) { bail!("{}", msg_code_signed_readonly(lang)); }
    match inspect_backup_status_with_baseline(fm27_dir, baseline) {
        status @ BackupStatus::Valid { .. } => return Ok(status),
        BackupStatus::Corrupted { reason } => bail!("{}", msg_backup_invalid(lang, &reason)),
        BackupStatus::Absent => {}
    }
    let pack = pack_cat_path(fm27_dir);
    let Ok(meta) = fs::metadata(&pack) else { bail!("{}", msg_missing_sianim(lang)); };
    let live_sha = compute_file_sha256(&pack)?;
    if meta.len() != baseline.expected_size || live_sha != baseline.expected_sha256 {
        bail!("{}", msg_unsupported_version(lang, &live_sha, baseline.expected_sha256));
    }
    let bdir = backup_dir(fm27_dir);
    let mut schema_sha256 = BTreeMap::new();
    let mut writes = vec![PlannedWrite {
        dst: bdir.join("pack.cat"),
        new_bytes: fs::read(&pack).with_context(|| format!("Failed to read {}", pack.display()))?,
        orig_bytes: None,
    }];
    for tier in SchemaTier::ALL {
        let src = schemas_dir(fm27_dir).join(tier.file_name());
        let raw = fs::read(&src).with_context(|| format!("Failed to read vanilla schema {}", src.display()))?;
        let text = std::str::from_utf8(&raw).context("Vanilla schema is not valid UTF-8")?;
        let parsed: SkillSchema = serde_json::from_str(text).with_context(|| format!("Invalid JSON in {}", tier.file_name()))?;
        if schemas_numerically_differ(&parsed, &builtin_vanilla_schema(tier)) {
            bail!("{}", msg_backup_invalid(lang, &format!("live {} is already modified (non-vanilla)", tier.file_name())));
        }
        schema_sha256.insert(tier.file_name().to_string(), compute_bytes_sha256(&raw));
        writes.push(PlannedWrite { dst: bdir.join(tier.file_name()), new_bytes: raw, orig_bytes: None });
    }
    let created_utc = now_utc_iso8601();
    let manifest = BackupManifest {
        fm27_version: FM27_TARGET_VERSION.to_string(), created_utc: created_utc.clone(),
        pack_sha256: live_sha.clone(), pack_size: baseline.expected_size, schema_sha256,
    };
    writes.push(PlannedWrite {
        dst: bdir.join("manifest.json"),
        new_bytes: format!("{}\n", serde_json::to_string_pretty(&manifest)?).into_bytes(),
        orig_bytes: None,
    });
    commit_file_batch(&writes, PatchFault::None, lang)?;
    Ok(BackupStatus::Valid { created_utc: Some(created_utc), pack_sha256: live_sha })
}

fn check_live_version_gate(fm27_dir: &Path, baseline: &PackBaseline<'_>, require_backup: bool, lang: Lang) -> Result<()> {
    if is_code_signed_sianim(fm27_dir) { bail!("{}", msg_code_signed_readonly(lang)); }
    match inspect_sianim_disk_status_with_baseline(fm27_dir, baseline) {
        SianimDiskStatus::CodeSignedReadOnly => bail!("{}", msg_code_signed_readonly(lang)),
        SianimDiskStatus::MissingSianim => bail!("{}", msg_missing_sianim(lang)),
        SianimDiskStatus::UnsupportedVersionLocked { observed_sha256 } => bail!("{}", msg_unsupported_version(lang, &observed_sha256, baseline.expected_sha256)),
        SianimDiskStatus::PatchedByTuner { backup_valid: false, .. } if require_backup => bail!("{}", msg_backup_invalid(lang, "backup missing for patched sianim files")),
        SianimDiskStatus::Vanilla2720 | SianimDiskStatus::PatchedByTuner { .. } => Ok(()),
    }
}

/// Adds recommendations to installed settings, using draft modes only for newly enabled clips.
pub fn apply_recommended_sianim_patches(
    fm27_dir: &Path, draft: &SianimPatchConfig, enable_hidden: bool, enable_9999: bool, lang: Lang,
) -> Result<ApplyReport> {
    apply_recommended_sianim_patches_with_options(
        fm27_dir, draft, enable_hidden, enable_9999, &PackBaseline::FM27_2720, PatchFault::None, lang,
    )
}

pub fn apply_recommended_sianim_patches_with_options(
    fm27_dir: &Path, draft: &SianimPatchConfig, enable_hidden: bool, enable_9999: bool,
    baseline: &PackBaseline<'_>, fault: PatchFault, lang: Lang,
) -> Result<ApplyReport> {
    check_live_version_gate(fm27_dir, baseline, true, lang)?;
    let mut disk_cfg = inspect_live_sianim_patch_with_baseline(fm27_dir, baseline)?;
    if enable_hidden {
        if !disk_cfg.is_hidden_enabled(5130) { disk_cfg.skills_long_mode = draft.skills_long_mode; }
        if !disk_cfg.is_hidden_enabled(4716) { disk_cfg.pass_skill_target = draft.pass_skill_target; }
    }
    disk_cfg.apply_recommended_with(baseline.specs, enable_hidden, enable_9999);
    apply_sianim_patches_with_options(fm27_dir, &disk_cfg, baseline, fault, lang)
}

/// Applies `sianim` schema overrides and hidden clip byte patches idempotently from vanilla baseline.
pub fn apply_sianim_patches(fm27_dir: &Path, cfg: &SianimPatchConfig, lang: Lang) -> Result<ApplyReport> {
    apply_sianim_patches_with_options(fm27_dir, cfg, &PackBaseline::FM27_2720, PatchFault::None, lang)
}

pub fn apply_sianim_patches_with_options(
    fm27_dir: &Path, cfg: &SianimPatchConfig, baseline: &PackBaseline<'_>, fault: PatchFault, lang: Lang,
) -> Result<ApplyReport> {
    check_live_version_gate(fm27_dir, baseline, true, lang)?;
    let backup_created = !inspect_backup_status_with_baseline(fm27_dir, baseline).is_valid();
    ensure_vanilla_backup_with_baseline(fm27_dir, baseline, lang)?;
    let bdir = backup_dir(fm27_dir);
    let mut pack_bytes = fs::read(bdir.join("pack.cat")).context("Failed reading backup pack.cat")?;
    if pack_bytes.len() as u64 != baseline.expected_size || compute_bytes_sha256(&pack_bytes) != baseline.expected_sha256 {
        bail!("{}", msg_backup_invalid(lang, "backup pack.cat verification failed"));
    }
    let clips = cfg.resolved_hidden_clips_with(baseline.specs);
    let patches = cfg.resolved_byte_patches_with(baseline.specs);
    let mut seen_offsets = BTreeSet::new();
    for p in &patches {
        if !seen_offsets.insert(p.offset) { bail!("Conflicting patch offset 0x{:x}", p.offset); }
        let Some(&actual) = pack_bytes.get(p.offset) else { bail!("Patch offset 0x{:x} out of bounds", p.offset); };
        if actual != p.before { bail!("{}", msg_byte_mismatch(lang, p.offset, p.before, actual)); }
        pack_bytes[p.offset] = p.after;
    }
    let post_pack_sha256 = compute_bytes_sha256(&pack_bytes);
    let mut backup_schemas = Vec::with_capacity(3);
    for tier in SchemaTier::ALL {
        backup_schemas.push((tier, fs::read_to_string(bdir.join(tier.file_name()))
            .with_context(|| format!("Failed reading backup schema {}", tier.file_name()))?));
    }
    let diffs = build_schema_diffs(cfg, Some(&backup_schemas));
    let (live_pack, mut planned, mut modified_schemas) = (pack_cat_path(fm27_dir), Vec::with_capacity(4), Vec::new());
    let cur_pack = read_optional_file(&live_pack)?;
    if cur_pack.as_deref() != Some(pack_bytes.as_slice()) {
        planned.push(PlannedWrite { dst: live_pack, new_bytes: pack_bytes, orig_bytes: cur_pack });
    }
    for d in &diffs {
        if d.changed { modified_schemas.push(d.file_name.clone()); }
        let dst = schemas_dir(fm27_dir).join(&d.file_name);
        let (cur, next) = (read_optional_file(&dst)?, d.rendered_json.as_bytes().to_vec());
        if cur.as_deref() != Some(next.as_slice()) { planned.push(PlannedWrite { dst, new_bytes: next, orig_bytes: cur }); }
    }
    let files_written = commit_file_batch(&planned, fault, lang)?;
    Ok(ApplyReport {
        backup_created, patched_clips: clips.iter().map(|c| c.id).collect(),
        byte_patch_count: patches.len(), modified_schemas, files_written, post_pack_sha256,
    })
}

/// Atomically restores `pack.cat` and all 3 `kick_skill_*.json` schemas from the verified backup.
pub fn revert_sianim_to_vanilla(fm27_dir: &Path, lang: Lang) -> Result<RevertReport> {
    revert_sianim_to_vanilla_with_options(fm27_dir, &PackBaseline::FM27_2720, PatchFault::None, lang)
}

pub fn revert_sianim_to_vanilla_with_options(
    fm27_dir: &Path, baseline: &PackBaseline<'_>, fault: PatchFault, lang: Lang,
) -> Result<RevertReport> {
    check_live_version_gate(fm27_dir, baseline, false, lang)?;
    match inspect_backup_status_with_baseline(fm27_dir, baseline) {
        BackupStatus::Valid { .. } => {}
        BackupStatus::Absent => bail!("{}", msg_backup_invalid(lang, "backup directory absent")),
        BackupStatus::Corrupted { reason } => bail!("{}", msg_backup_invalid(lang, &reason)),
    }
    let bdir = backup_dir(fm27_dir);
    let pack_bytes = fs::read(bdir.join("pack.cat")).context("Failed reading backup pack.cat")?;
    if pack_bytes.len() as u64 != baseline.expected_size || compute_bytes_sha256(&pack_bytes) != baseline.expected_sha256 {
        bail!("{}", msg_backup_invalid(lang, "backup pack.cat SHA-256 mismatch"));
    }
    let live_pack = pack_cat_path(fm27_dir);
    let mut planned = vec![PlannedWrite { dst: live_pack.clone(), new_bytes: pack_bytes, orig_bytes: read_optional_file(&live_pack)? }];
    for tier in SchemaTier::ALL {
        let bak_bytes = fs::read(bdir.join(tier.file_name()))
            .with_context(|| format!("Failed reading backup schema {}", tier.file_name()))?;
        let text = std::str::from_utf8(&bak_bytes).context("Backup schema is not valid UTF-8")?;
        let parsed: SkillSchema = serde_json::from_str(text).with_context(|| format!("Backup schema {} invalid JSON", tier.file_name()))?;
        if schemas_numerically_differ(&parsed, &builtin_vanilla_schema(tier)) {
            bail!("{}", msg_backup_invalid(lang, &format!("backup {} is not vanilla", tier.file_name())));
        }
        let dst = schemas_dir(fm27_dir).join(tier.file_name());
        planned.push(PlannedWrite { dst: dst.clone(), new_bytes: bak_bytes, orig_bytes: read_optional_file(&dst)? });
    }
    let files_restored = commit_file_batch(&planned, fault, lang)?;
    let verified_pack_sha256 = compute_file_sha256(&live_pack)?;
    if verified_pack_sha256 != baseline.expected_sha256 {
        bail!("{}", msg_backup_invalid(lang, "post-revert pack.cat SHA-256 verification failed"));
    }
    Ok(RevertReport { files_restored, verified_pack_sha256 })
}
