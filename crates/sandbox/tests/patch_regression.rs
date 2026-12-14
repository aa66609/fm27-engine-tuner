//! Regression suite covering converged Phase 1 patch-safety defects:
//! `[CB-01]` live version lock on revert, `[CB-02]` strict schema & manifest integrity,
//! `[CB-03]` zero-Node PowerShell 5.1 E2E apply/re-apply/missing-schema/revert, and
//! `[CM-01]` non-`NotFound` read error propagation & rollback honesty.

use fm27_sandbox::patch::{
    BackupStatus, BytePatch, HiddenClipCategory, HiddenPatchSpec, LocalizedText, PackBaseline,
    PatchFault, SchemaTier, SianimDiskStatus, SianimPatchConfig, SkillSchema,
    apply_sianim_patches_with_options, backup_dir, build_zip_sianim_entries,
    builtin_vanilla_schema, compute_bytes_sha256, ensure_vanilla_backup_with_baseline,
    format_fm27_schema_json, inspect_backup_status_with_baseline,
    inspect_sianim_disk_status_with_baseline, pack_cat_path, revert_sianim_to_vanilla_with_options,
    schemas_dir,
};
use fm27_tuner_core::Lang;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};
use std::sync::atomic::{AtomicU64, Ordering};

static REG_SEQ: AtomicU64 = AtomicU64::new(1);

const P_5098: &[BytePatch] = &[BytePatch { offset: 4, before: 0x80, after: 0x83, note: "5098" }];
const P_5099: &[BytePatch] = &[BytePatch { offset: 8, before: 0x40, after: 0x43, note: "5099" }];

const REG_SPECS: &[HiddenPatchSpec] = &[
    HiddenPatchSpec {
        id: 5098, clip_key: "pack:5098", name: "reg_5098", pack_path: "reg/5098",
        category: HiddenClipCategory::SkillRare, recommended: true, default_target_action_id: 6,
        default_target_action_name: "KICK_SKILL_RARE", record_start: 0, record_size: 16,
        slot88_file_off: 4, sample_count: 1, frames: &[71], default_patches: P_5098, alt_patches: &[],
        labels: LocalizedText::new("測試一", "测试一", "Reg One", "회귀 1", "回帰1"),
        notes: LocalizedText::new("說明一", "说明一", "Note One", "설명 1", "説明1"),
    },
    HiddenPatchSpec {
        id: 5099, clip_key: "pack:5099", name: "reg_5099", pack_path: "reg/5099",
        category: HiddenClipCategory::SkillRare, recommended: true, default_target_action_id: 6,
        default_target_action_name: "KICK_SKILL_RARE", record_start: 8, record_size: 16,
        slot88_file_off: 8, sample_count: 1, frames: &[88], default_patches: P_5099, alt_patches: &[],
        labels: LocalizedText::new("測試二", "测试二", "Reg Two", "회귀 2", "回帰2"),
        notes: LocalizedText::new("說明二", "说明二", "Note Two", "설명 2", "説明2"),
    },
];

struct RegFixture {
    root: PathBuf,
    vanilla_pack: Vec<u8>,
    vanilla_sha: String,
}

impl RegFixture {
    fn in_base(base_tmp: &Path, tag: &str) -> Self {
        let seq = REG_SEQ.fetch_add(1, Ordering::Relaxed);
        let root = base_tmp.join(format!("fm27_patch_reg_{tag}_{}_{seq}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(pack_cat_path(&root).parent().expect("anim parent")).expect("mkdir anim");
        fs::create_dir_all(schemas_dir(&root)).expect("mkdir schemas");
        let mut pack = vec![0x11u8; 64];
        pack[4] = 0x80;
        pack[8] = 0x40;
        fs::write(pack_cat_path(&root), &pack).expect("write pack");
        for tier in SchemaTier::ALL {
            let txt = format_fm27_schema_json(&builtin_vanilla_schema(tier));
            fs::write(schemas_dir(&root).join(tier.file_name()), txt).expect("write schema");
        }
        let sha = compute_bytes_sha256(&pack);
        Self { root, vanilla_pack: pack, vanilla_sha: sha }
    }

    fn new(tag: &str) -> Self {
        Self::in_base(&std::env::temp_dir(), tag)
    }

    fn baseline(&self) -> PackBaseline<'_> {
        PackBaseline {
            expected_sha256: &self.vanilla_sha,
            expected_size: self.vanilla_pack.len() as u64,
            specs: REG_SPECS,
        }
    }
}

impl Drop for RegFixture {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.root);
    }
}

fn assert_no_temp_leaks(dir: &Path) {
    if !dir.is_dir() {
        return;
    }
    for entry in fs::read_dir(dir).expect("read dir") {
        let name = entry.expect("entry").file_name().to_string_lossy().to_string();
        assert!(
            !name.contains(".fm27tmp") && !name.contains(".fm27bak") && !name.ends_with(".tmp"),
            "leftover temp file in {}: {name}",
            dir.display()
        );
    }
}

#[test]
fn cb01_revert_rejects_unsupported_live_pack_with_zero_writes() {
    let fx = RegFixture::new("cb01");
    let base = fx.baseline();
    ensure_vanilla_backup_with_baseline(&fx.root, &base, Lang::En).expect("create backup");

    let mut foreign = fx.vanilla_pack.clone();
    foreign[0] = 0xDE;
    fs::write(pack_cat_path(&fx.root), &foreign).expect("write foreign 27.3+ pack");

    assert!(matches!(
        inspect_sianim_disk_status_with_baseline(&fx.root, &base),
        SianimDiskStatus::UnsupportedVersionLocked { .. }
    ));
    for lang in Lang::ALL {
        let err = revert_sianim_to_vanilla_with_options(&fx.root, &base, PatchFault::None, lang)
            .expect_err("revert must refuse foreign pack.cat");
        assert!(!err.to_string().trim().is_empty());
    }
    assert_eq!(fs::read(pack_cat_path(&fx.root)).expect("read live"), foreign);
}

#[test]
fn cb02_premodified_live_schema_and_corrupted_backups_are_rejected() {
    let fx = RegFixture::new("cb02");
    let base = fx.baseline();
    let mut cfg = SianimPatchConfig { enabled_hidden_ids: vec![5098], ..Default::default() };
    cfg.rare.fallback_cost_threshold = Some(9999.0);

    let mut mod_rare = builtin_vanilla_schema(SchemaTier::Rare);
    mod_rare.fallback_cost_threshold = 9999.0;
    let live_rare = schemas_dir(&fx.root).join("kick_skill_rare.json");
    fs::write(&live_rare, format_fm27_schema_json(&mod_rare)).expect("write modified live schema");

    assert_eq!(
        inspect_sianim_disk_status_with_baseline(&fx.root, &base),
        SianimDiskStatus::PatchedByTuner { backup_valid: false, patched_clips: vec![] }
    );
    assert!(ensure_vanilla_backup_with_baseline(&fx.root, &base, Lang::En).is_err());
    assert!(apply_sianim_patches_with_options(&fx.root, &cfg, &base, PatchFault::None, Lang::En).is_err());

    fs::write(&live_rare, format_fm27_schema_json(&builtin_vanilla_schema(SchemaTier::Rare))).expect("restore rare");
    ensure_vanilla_backup_with_baseline(&fx.root, &base, Lang::En).expect("valid backup");

    let bdir = backup_dir(&fx.root);
    let bak_rare = bdir.join("kick_skill_rare.json");
    let orig_bak_rare = fs::read(&bak_rare).expect("read bak rare");
    fs::write(&bak_rare, r#"{"fallback_cost_threshold":150.0,"features":[]}"#).expect("corrupt features");
    assert!(matches!(inspect_backup_status_with_baseline(&fx.root, &base), BackupStatus::Corrupted { .. }));

    fs::write(&bak_rare, format_fm27_schema_json(&mod_rare)).expect("corrupt threshold");
    assert!(matches!(inspect_backup_status_with_baseline(&fx.root, &base), BackupStatus::Corrupted { .. }));
    fs::write(&bak_rare, &orig_bak_rare).expect("restore bak rare");

    let man_path = bdir.join("manifest.json");
    let orig_man = fs::read_to_string(&man_path).expect("read manifest");
    let mut man_val: serde_json::Value = serde_json::from_str(&orig_man).expect("parse manifest");
    man_val["schema_sha256"]["kick_skill_rare.json"] = serde_json::json!("0".repeat(64));
    fs::write(&man_path, serde_json::to_string_pretty(&man_val).expect("ser")).expect("tamper manifest");
    assert!(matches!(inspect_backup_status_with_baseline(&fx.root, &base), BackupStatus::Corrupted { .. }));

    fs::remove_file(bdir.join("pack.cat")).expect("rm bak pack");
    fs::remove_file(&man_path).expect("rm manifest");
    assert!(
        matches!(inspect_backup_status_with_baseline(&fx.root, &base), BackupStatus::Corrupted { .. }),
        "partial backup directory with leftover schemas must report Corrupted, not Absent"
    );
}

#[test]
fn cm01_non_notfound_read_errors_propagate_without_mutating_disk() {
    let fx = RegFixture::new("cm01");
    let base = fx.baseline();
    let cfg = SianimPatchConfig { enabled_hidden_ids: vec![5098], ..Default::default() };
    apply_sianim_patches_with_options(&fx.root, &cfg, &base, PatchFault::None, Lang::En).expect("apply");
    let patched_pack = fs::read(pack_cat_path(&fx.root)).expect("read patched pack");

    let live_rare = schemas_dir(&fx.root).join("kick_skill_rare.json");
    fs::remove_file(&live_rare).expect("rm rare file");
    fs::create_dir(&live_rare).expect("replace rare file with dir");

    assert!(apply_sianim_patches_with_options(&fx.root, &cfg, &base, PatchFault::None, Lang::En).is_err());
    assert!(revert_sianim_to_vanilla_with_options(&fx.root, &base, PatchFault::None, Lang::En).is_err());
    assert_eq!(fs::read(pack_cat_path(&fx.root)).expect("pack unchanged"), patched_pack);

    fs::remove_dir(&live_rare).expect("rm rare dir");
    fs::write(&live_rare, format_fm27_schema_json(&builtin_vanilla_schema(SchemaTier::Rare))).expect("restore");
    let rb = revert_sianim_to_vanilla_with_options(&fx.root, &base, PatchFault::CommitFile(1), Lang::En);
    assert!(rb.is_err());
    assert_eq!(fs::read(pack_cat_path(&fx.root)).expect("pack rolled back"), patched_pack);
    assert_no_temp_leaks(pack_cat_path(&fx.root).parent().expect("anim"));
    assert_no_temp_leaks(&schemas_dir(&fx.root));
}

fn resolve_ps_temp_base() -> Option<PathBuf> {
    if cfg!(windows) {
        return Some(std::env::temp_dir());
    }
    let out = Command::new("powershell.exe")
        .args(["-NoProfile", "-Command", "[System.IO.Path]::GetTempPath().Trim()"])
        .stdin(Stdio::null())
        .output()
        .ok()?;
    if !out.status.success() {
        return None;
    }
    let win_tmp = String::from_utf8_lossy(&out.stdout).trim().to_string();
    let wsl = Command::new("wslpath").args(["-u", &win_tmp]).stdin(Stdio::null()).output().ok()?;
    if !wsl.status.success() {
        return None;
    }
    Some(PathBuf::from(String::from_utf8_lossy(&wsl.stdout).trim()))
}

fn to_windows_path(p: &Path) -> String {
    if cfg!(windows) {
        return p.to_string_lossy().to_string();
    }
    let out = Command::new("wslpath")
        .args(["-w", &p.to_string_lossy()])
        .stdin(Stdio::null())
        .output()
        .expect("wslpath -w");
    assert!(out.status.success(), "wslpath failed for {}", p.display());
    String::from_utf8_lossy(&out.stdout).trim().to_string()
}

fn run_ps1(script: &Path, fm27_dir: &Path, dry_run: bool) -> Output {
    let mut cmd = Command::new("powershell.exe");
    cmd.args([
        "-NoProfile",
        "-ExecutionPolicy",
        "Bypass",
        "-File",
        &to_windows_path(script),
        "-Fm27Dir",
        &to_windows_path(fm27_dir),
    ]);
    if dry_run {
        cmd.arg("-DryRun");
    }
    cmd.stdin(Stdio::null()).output().expect("spawn powershell.exe")
}

fn write_mock_ps_bundle(bundle_dir: &Path, fx: &RegFixture, cfg: &SianimPatchConfig) {
    let _ = fs::remove_dir_all(bundle_dir);
    fs::create_dir_all(bundle_dir).expect("mkdir bundle");
    let entries = build_zip_sianim_entries(cfg, None);
    for (rel, bytes) in entries {
        let sub = rel.strip_prefix("sianim_patches/").unwrap_or(&rel);
        let dst = bundle_dir.join(sub);
        if let Some(par) = dst.parent() {
            fs::create_dir_all(par).expect("mkdir sub");
        }
        if sub == "pack_patch_manifest.json" {
            let mut v: serde_json::Value = serde_json::from_slice(&bytes).expect("parse manifest");
            v["expected_pack_sha256"] = serde_json::json!(fx.vanilla_sha);
            v["expected_pack_size"] = serde_json::json!(fx.vanilla_pack.len());
            let mut mock_patches = Vec::new();
            for &id in &cfg.enabled_hidden_ids {
                if let Some(sp) = REG_SPECS.iter().find(|s| s.id == id) {
                    for bp in sp.default_patches {
                        mock_patches.push(serde_json::json!({
                            "clip_id": sp.id, "clip_name": sp.name, "offset": bp.offset,
                            "hex_offset": format!("0x{:x}", bp.offset),
                            "before": bp.before, "after": bp.after, "note": bp.note,
                        }));
                    }
                }
            }
            v["byte_patches"] = serde_json::json!(mock_patches);
            v["known_clip_patches"] = serde_json::json!(REG_SPECS.iter().map(|sp| serde_json::json!({
                "id": sp.id, "name": sp.name,
                "default_patches": sp.default_patches.iter().map(|b| serde_json::json!({"offset": b.offset, "before": b.before, "after": b.after})).collect::<Vec<_>>(),
                "alt_patches": [],
            })).collect::<Vec<_>>());
            fs::write(&dst, serde_json::to_string_pretty(&v).expect("ser manifest")).expect("write manifest");
        } else {
            fs::write(&dst, bytes).expect("write bundle entry");
        }
    }
}

#[test]
fn cb01_cb03_powershell_51_e2e_apply_reapply_missing_schema_and_revert_lock() {
    let Some(base_tmp) = resolve_ps_temp_base() else {
        eprintln!("skipping PowerShell 5.1 E2E test: powershell.exe unavailable");
        return;
    };
    let fx = RegFixture::in_base(&base_tmp, "ps51");
    let b_a = fx.root.join("bundle_a");
    let b_b = fx.root.join("bundle_b");
    let b_c = fx.root.join("bundle_c");

    let mut cfg_a = SianimPatchConfig { enabled_hidden_ids: vec![5098, 5099], ..Default::default() };
    cfg_a.flair.fallback_cost_threshold = Some(500.0);
    write_mock_ps_bundle(&b_a, &fx, &cfg_a);
    let out_a = run_ps1(&b_a.join("apply_sianim_patches.ps1"), &fx.root, false);
    assert!(out_a.status.success(), "Bundle A apply failed: {}", String::from_utf8_lossy(&out_a.stderr));
    let pack_a = fs::read(pack_cat_path(&fx.root)).expect("read pack A");
    assert_eq!((pack_a[4], pack_a[8]), (0x83, 0x43));
    let flair_a: SkillSchema = serde_json::from_str(&fs::read_to_string(schemas_dir(&fx.root).join("kick_skill_flair.json")).expect("flair A")).expect("parse A");
    assert!((flair_a.fallback_cost_threshold - 500.0).abs() < 1e-6);
    let bak_man: serde_json::Value = serde_json::from_str(&fs::read_to_string(backup_dir(&fx.root).join("manifest.json")).expect("bak man")).expect("parse bak man");
    assert_eq!(bak_man["schema_sha256"].as_object().expect("schema_sha256 map").len(), 3);

    let cfg_b = SianimPatchConfig { enabled_hidden_ids: vec![5098], ..Default::default() };
    write_mock_ps_bundle(&b_b, &fx, &cfg_b);
    let out_b = run_ps1(&b_b.join("apply_sianim_patches.ps1"), &fx.root, false);
    assert!(out_b.status.success(), "Bundle B re-apply failed: {}", String::from_utf8_lossy(&out_b.stderr));
    let pack_b = fs::read(pack_cat_path(&fx.root)).expect("read pack B");
    assert_eq!((pack_b[4], pack_b[8]), (0x83, 0x40));
    let flair_b: SkillSchema = serde_json::from_str(&fs::read_to_string(schemas_dir(&fx.root).join("kick_skill_flair.json")).expect("flair B")).expect("parse B");
    assert!((flair_b.fallback_cost_threshold - 150.0).abs() < 1e-6);

    let mut cfg_c = SianimPatchConfig { enabled_hidden_ids: vec![5098], ..Default::default() };
    cfg_c.rare.fallback_cost_threshold = Some(9999.0);
    write_mock_ps_bundle(&b_c, &fx, &cfg_c);
    fs::remove_file(b_c.join("schemas").join("kick_skill_rare.json")).expect("delete bundled schema");
    assert!(!run_ps1(&b_c.join("apply_sianim_patches.ps1"), &fx.root, true).status.success(), "DryRun must reject missing bundled schema");
    assert!(!run_ps1(&b_c.join("apply_sianim_patches.ps1"), &fx.root, false).status.success(), "Apply must reject missing bundled schema");
    assert_eq!(fs::read(pack_cat_path(&fx.root)).expect("pack unchanged after missing schema"), pack_b);
    assert_no_temp_leaks(pack_cat_path(&fx.root).parent().expect("anim"));
    assert_no_temp_leaks(&schemas_dir(&fx.root));

    let mut foreign = fx.vanilla_pack.clone();
    foreign[0] = 0xEE;
    fs::write(pack_cat_path(&fx.root), &foreign).expect("write foreign 27.3+ pack");
    let out_lock = run_ps1(&b_b.join("revert_sianim_patches.ps1"), &fx.root, false);
    assert!(!out_lock.status.success(), "PS1 revert must lock on foreign pack.cat");
    assert_eq!(fs::read(pack_cat_path(&fx.root)).expect("foreign preserved"), foreign);

    fs::write(pack_cat_path(&fx.root), &pack_b).expect("restore known patched pack");
    let out_rev = run_ps1(&b_b.join("revert_sianim_patches.ps1"), &fx.root, false);
    assert!(out_rev.status.success(), "PS1 revert failed: {}", String::from_utf8_lossy(&out_rev.stderr));
    assert_eq!(fs::read(pack_cat_path(&fx.root)).expect("restored vanilla"), fx.vanilla_pack);
    assert_no_temp_leaks(pack_cat_path(&fx.root).parent().expect("anim"));
    assert_no_temp_leaks(&schemas_dir(&fx.root));
}
