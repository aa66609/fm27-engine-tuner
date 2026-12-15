use crate::levers_file::{
    ExistingLevers, changed_during_publish_message, incomplete_recovery_message, matches_snapshot,
    read_existing_levers, stage_unique_file, validate_outgoing_levers,
};
use anyhow::{Context, Result, bail};
use fm27_tuner_core::Lang;
use std::fs::{self, OpenOptions};
use std::io::ErrorKind;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DllDisposition {
    Unbundled,
    Unchanged,
    Updated,
    SkippedLocked,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DllRole {
    NativeHook,
    RequiredLoader,
    OptionalAddon,
}

pub struct DllSpec<'a> {
    pub file_name: &'a str,
    pub bytes: &'a [u8],
    pub role: DllRole,
}

#[derive(Debug, Clone)]
pub struct CommitOutcome<F> {
    pub disposition: DllDisposition,
    pub hook_missing_features: Vec<F>,
}

#[cfg_attr(not(test), allow(dead_code))]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum CommitFault {
    None,
    StageDll(usize),
    StageCfg,
    CommitDll(usize),
    CommitCfg,
    CommitCfgAndRollbackDll(usize),
}

struct PlannedDll<'a> {
    dst: PathBuf,
    file_name: &'a str,
    new_bytes: &'a [u8],
    orig_bytes: Option<Vec<u8>>,
    is_native_hook: bool,
}

struct StagedDll<'a> {
    dst: PathBuf,
    staged: PathBuf,
    recovery: Option<PathBuf>,
    new_bytes: &'a [u8],
    had_orig: bool,
}

struct CommittedDll<'a> {
    dst: PathBuf,
    recovery: Option<PathBuf>,
    new_bytes: &'a [u8],
    had_orig: bool,
}

fn is_lock_error(err: &std::io::Error) -> bool {
    err.kind() == ErrorKind::PermissionDenied || matches!(err.raw_os_error(), Some(5 | 32 | 1224))
}

#[cfg(windows)]
fn probe_writable(path: &Path) -> std::io::Result<()> {
    use std::os::windows::fs::OpenOptionsExt;
    OpenOptions::new().access_mode(0x4001_0000).open(path).map(|_| ())
}

#[cfg(not(windows))]
fn probe_writable(path: &Path) -> std::io::Result<()> {
    OpenOptions::new().write(true).open(path).map(|_| ())
}

fn locked_incomplete_message(lang: Lang) -> &'static str {
    match lang {
        Lang::ZhTw => "現有引擎外掛檔案不完整且其中部分檔案被鎖定或為唯讀，為避免產生混合版本已中止部署；請先關閉 FM27 後重試",
        Lang::ZhCn => "现有引擎插件文件不完整且部分文件被锁定或为只读，为避免产生混合版本已中止部署；请先关闭 FM27 后重试",
        Lang::En => "The existing plugin installation is incomplete and a present DLL is locked or read-only; aborted to avoid a mixed installation. Close FM27 and try again.",
        Lang::Ko => "기존 플러그인 설치가 불완전하고 일부 DLL이 잠겨 있거나 읽기 전용이라 혼합 버전을 막기 위해 중단했습니다. FM27을 종료한 뒤 다시 시도하세요.",
        Lang::Ja => "既存のプラグイン構成が不完全で一部 DLL がロックまたは読み取り専用のため、混在を防ぐため中断しました。FM27 を終了してやり直してください。",
    }
}

fn inspect_installed_dlls<'a>(
    dest_dir: &Path,
    specs: &[DllSpec<'a>],
) -> Result<(Vec<PlannedDll<'a>>, bool, Option<Vec<u8>>)> {
    let mut changed = Vec::new();
    let mut all_present = true;
    let mut existing_hook = None;
    for spec in specs {
        if spec.bytes.is_empty() {
            bail!("Plugin binary `{}` is empty", spec.file_name);
        }
        let dst = dest_dir.join(spec.file_name);
        let orig = match fs::read(&dst) {
            Ok(b) => Some(b),
            Err(e) if e.kind() == ErrorKind::NotFound => {
                if spec.role != DllRole::OptionalAddon {
                    all_present = false;
                }
                None
            }
            Err(e) => {
                return Err(e).with_context(|| {
                    format!("Failed to inspect existing DLL {}", dst.display())
                });
            }
        };
        let is_native_hook = spec.role == DllRole::NativeHook;
        if is_native_hook {
            existing_hook = orig.clone();
        }
        if orig.as_deref() != Some(spec.bytes) {
            changed.push(PlannedDll {
                dst,
                file_name: spec.file_name,
                new_bytes: spec.bytes,
                orig_bytes: orig,
                is_native_hook,
            });
        }
    }
    changed.sort_by_key(|p| !p.is_native_hook);
    Ok((changed, all_present, existing_hook))
}

fn evaluate_dll_policy<'a, F: Clone>(
    dest_dir: &Path,
    specs: Option<&[DllSpec<'a>]>,
    native_hook_name: &str,
    required: &[F],
    missing_for: &impl Fn(&[u8]) -> Vec<F>,
    lang: Lang,
) -> Result<(DllDisposition, Vec<PlannedDll<'a>>, Vec<F>)> {
    let Some(specs) = specs else {
        let hook_path = dest_dir.join(native_hook_name);
        let missing = if required.is_empty() {
            Vec::new()
        } else {
            match fs::read(&hook_path) {
                Ok(b) => missing_for(&b),
                Err(e) if e.kind() == ErrorKind::NotFound => Vec::new(),
                Err(_) => required.to_vec(),
            }
        };
        return Ok((DllDisposition::Unbundled, Vec::new(), missing));
    };
    if specs.is_empty() {
        bail!("Supplied DLL set is empty");
    }
    let (changed, all_present, existing_hook) = inspect_installed_dlls(dest_dir, specs)?;
    if changed.is_empty() {
        let missing = existing_hook
            .as_deref()
            .map(missing_for)
            .unwrap_or_default();
        return Ok((DllDisposition::Unchanged, Vec::new(), missing));
    }
    let mut locked = false;
    for item in &changed {
        if item.orig_bytes.is_some()
            && let Err(e) = probe_writable(&item.dst)
        {
            if is_lock_error(&e) {
                locked = true;
            } else {
                return Err(e).with_context(|| {
                    format!("Failed to check write access for {}", item.dst.display())
                });
            }
        }
    }
    if locked {
        if !all_present {
            bail!("{}", locked_incomplete_message(lang));
        }
        let missing = existing_hook
            .as_deref()
            .map(missing_for)
            .unwrap_or_else(|| required.to_vec());
        return Ok((DllDisposition::SkippedLocked, Vec::new(), missing));
    }
    let intended_hook = specs
        .iter()
        .find(|s| s.role == DllRole::NativeHook)
        .map(|s| s.bytes)
        .or(existing_hook.as_deref());
    let missing = intended_hook.map(missing_for).unwrap_or_default();
    Ok((DllDisposition::Updated, changed, missing))
}

fn cleanup_paths(paths: impl IntoIterator<Item = PathBuf>) {
    for p in paths { let _ = fs::remove_file(p); }
}

fn stage_all<'a>(dest_dir: &Path, planned: &[PlannedDll<'a>], cfg_bytes: &[u8], fault: CommitFault) -> Result<(Vec<StagedDll<'a>>, PathBuf)> {
    let mut staged = Vec::with_capacity(planned.len());
    for (idx, item) in planned.iter().enumerate() {
        let step = (|| -> Result<StagedDll<'a>> {
            if fault == CommitFault::StageDll(idx) { bail!("Injected DLL staging failure at index {idx}"); }
            let tmp = stage_unique_file(dest_dir, &format!("stage.{}", item.file_name), item.new_bytes)?;
            let recovery = if let Some(orig) = &item.orig_bytes {
                match stage_unique_file(dest_dir, &format!("orig.{}", item.file_name), orig) {
                    Ok(p) => Some(p),
                    Err(e) => { let _ = fs::remove_file(&tmp); return Err(e); }
                }
            } else {
                None
            };
            Ok(StagedDll { dst: item.dst.clone(), staged: tmp, recovery, new_bytes: item.new_bytes, had_orig: item.orig_bytes.is_some() })
        })();
        match step {
            Ok(s) => staged.push(s),
            Err(e) => { cleanup_staged(&staged); return Err(e); }
        }
    }
    let cfg_staged = if fault == CommitFault::StageCfg {
        Err(anyhow::anyhow!("Injected config staging failure"))
    } else {
        stage_unique_file(dest_dir, "levers.cfg", cfg_bytes)
    };
    match cfg_staged {
        Ok(p) => Ok((staged, p)),
        Err(e) => { cleanup_staged(&staged); Err(e) }
    }
}

fn cleanup_staged(staged: &[StagedDll<'_>]) {
    for s in staged {
        let _ = fs::remove_file(&s.staged);
        if let Some(rec) = &s.recovery { let _ = fs::remove_file(rec); }
    }
}

fn rollback_committed(
    committed: &[CommittedDll<'_>],
    fault: CommitFault,
) -> Result<(), Vec<(PathBuf, String)>> {
    let mut failures = Vec::new();
    for (rev_idx, item) in committed.iter().enumerate().rev() {
        if matches!(
            fault,
            CommitFault::CommitCfgAndRollbackDll(i) if i == rev_idx
        ) {
            failures.push((
                item.recovery.clone().unwrap_or_else(|| item.dst.clone()),
                "injected rollback failure".to_string(),
            ));
            continue;
        }
        if item.had_orig {
            if let Some(rec) = &item.recovery {
                if let Err(e) = fs::rename(rec, &item.dst) {
                    failures.push((rec.clone(), e.to_string()));
                }
            }
        } else {
            match fs::read(&item.dst) {
                Ok(cur) if cur == item.new_bytes => {
                    if let Err(e) = fs::remove_file(&item.dst) {
                        failures.push((item.dst.clone(), e.to_string()));
                    }
                }
                Ok(_) => {}
                Err(e) if e.kind() == ErrorKind::NotFound => {}
                Err(e) => failures.push((item.dst.clone(), e.to_string())),
            }
        }
    }
    if failures.is_empty() {
        Ok(())
    } else {
        Err(failures)
    }
}

pub struct DeployTarget<'a> {
    pub dest_dir: &'a Path,
    pub dest_cfg: &'a Path,
    pub native_hook_name: &'a str,
    pub cfg_text: &'a str,
    pub lang: Lang,
}

pub(crate) fn commit_coordinated_deploy<F: Clone>(
    target: &DeployTarget<'_>,
    specs: Option<&[DllSpec<'_>]>,
    required: &[F],
    missing_for: impl Fn(&[u8]) -> Vec<F>,
    fault: CommitFault,
) -> Result<CommitOutcome<F>> {
    validate_outgoing_levers(target.cfg_text, target.lang)?;
    let snapshot: ExistingLevers = read_existing_levers(target.dest_cfg, target.lang)
        .map_err(|e| anyhow::Error::msg(e.refuse_overwrite_message(target.lang)))?;
    let (disposition, planned, missing) = evaluate_dll_policy(
        target.dest_dir,
        specs,
        target.native_hook_name,
        required,
        &missing_for,
        target.lang,
    )?;
    if !missing.is_empty() {
        return Ok(CommitOutcome { disposition, hook_missing_features: missing });
    }
    let (staged, cfg_tmp) = stage_all(target.dest_dir, &planned, target.cfg_text.as_bytes(), fault)?;
    let mut committed: Vec<CommittedDll<'_>> = Vec::with_capacity(staged.len());
    let mut commit_err: Option<anyhow::Error> = None;

    for (idx, item) in staged.iter().enumerate() {
        let res = if fault == CommitFault::CommitDll(idx) {
            Err(std::io::Error::other("injected DLL commit failure"))
        } else {
            fs::rename(&item.staged, &item.dst)
        };
        match res {
            Ok(()) => committed.push(CommittedDll {
                dst: item.dst.clone(),
                recovery: item.recovery.clone(),
                new_bytes: item.new_bytes,
                had_orig: item.had_orig,
            }),
            Err(e) => {
                commit_err = Some(anyhow::Error::new(e).context(format!("Failed to publish {}", item.dst.display())));
                break;
            }
        }
    }

    if commit_err.is_none() {
        match matches_snapshot(target.dest_cfg, &snapshot) {
            Ok(true) => {
                let res = if matches!(fault, CommitFault::CommitCfg | CommitFault::CommitCfgAndRollbackDll(_)) {
                    Err(std::io::Error::other("injected config commit failure"))
                } else {
                    fs::rename(&cfg_tmp, target.dest_cfg)
                };
                if let Err(e) = res {
                    commit_err = Some(anyhow::Error::new(e).context(format!("Failed to publish {}", target.dest_cfg.display())));
                }
            }
            Ok(false) => {
                commit_err = Some(anyhow::Error::msg(changed_during_publish_message(target.lang)));
            }
            Err(e) => {
                commit_err = Some(anyhow::Error::new(e).context(format!("Failed to re-check {}", target.dest_cfg.display())));
            }
        }
    }

    if let Some(err) = commit_err {
        let _ = fs::remove_file(&cfg_tmp);
        let committed_len = committed.len();
        for item in &staged[committed_len..] {
            let _ = fs::remove_file(&item.staged);
            if let Some(rec) = &item.recovery {
                let _ = fs::remove_file(rec);
            }
        }
        if let Err(rb_errs) = rollback_committed(&committed, fault) {
            let detail = rb_errs
                .iter()
                .map(|(p, r)| format!("{} ({r})", p.display()))
                .collect::<Vec<_>>()
                .join("; ");
            bail!("{}", incomplete_recovery_message(target.lang, &err, &detail));
        }
        return Err(err);
    }

    cleanup_paths(staged.into_iter().filter_map(|s| s.recovery));
    Ok(CommitOutcome { disposition, hook_missing_features: Vec::new() })
}

/// Explicit opt-in request to apply `shared/data/sianim/` patches during deployment.
pub struct SianimOptIn<'a> {
    pub fm27_game_dir: &'a Path,
    pub patch_cfg: &'a fm27_sandbox::patch::SianimPatchConfig,
    pub lang: Lang,
}

/// Applies `shared/data/sianim/` patches only when explicitly opted in with active changes.
pub(crate) fn commit_opt_in_sianim(opt_in: Option<SianimOptIn<'_>>) -> Result<Option<fm27_sandbox::patch::ApplyReport>> {
    let Some(req) = opt_in else { return Ok(None); };
    if !req.patch_cfg.has_any_changes() { return Ok(None); }
    Ok(Some(fm27_sandbox::patch::apply_sianim_patches(req.fm27_game_dir, req.patch_cfg, req.lang)?))
}

#[cfg(test)]
pub(crate) fn check_fresh_rollback_failure_for_test(
    dst: &Path,
    new_bytes: &[u8],
) -> Result<(), Vec<(PathBuf, String)>> {
    let items = [CommittedDll {
        dst: dst.to_path_buf(),
        recovery: None,
        new_bytes,
        had_orig: false,
    }];
    rollback_committed(&items, CommitFault::None)
}
