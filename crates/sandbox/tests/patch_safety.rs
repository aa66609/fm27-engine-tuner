//! Mock-filesystem safety tests in `std::env::temp_dir()` verifying backup
//! creation, non-overwrite guarantees, idempotent toggle-off, SHA-256 lock,
//! mid-apply write fault rollback, one-click revert, and ZIP bundle entries.

use fm27_sandbox::patch::{
    BackupStatus, BytePatch, EXPECTED_PACK_SHA256, EXPECTED_PACK_SIZE, FM27_TARGET_VERSION,
    HiddenClipCategory, HiddenPatchSpec, LocalizedText, PackBaseline, PassSkillTarget, PatchFault,
    SchemaTier, SianimDiskStatus, SianimPatchConfig, SkillSchema, SkillsLongMode,
    apply_sianim_patches_with_options, backup_dir, build_zip_sianim_entries,
    builtin_vanilla_schema, compute_bytes_sha256, compute_file_sha256, detect_renorm_paradox,
    ensure_vanilla_backup_with_baseline, format_fm27_schema_json, inspect_backup_status_with_baseline,
    inspect_sianim_disk_status_with_baseline, pack_cat_path, revert_sianim_to_vanilla_with_options,
    schemas_dir,
};
use fm27_tuner_core::Lang;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

static TEST_SEQ: AtomicU64 = AtomicU64::new(1);

const P_5098: &[BytePatch] = &[BytePatch { offset: 8, before: 0x80, after: 0x83, note: "5098" }];
const P_5130_B: &[BytePatch] = &[BytePatch { offset: 23, before: 0x00, after: 0x06, note: "5130B" }];
const P_5130_A: &[BytePatch] = &[
    BytePatch { offset: 16, before: 0x00, after: 0x2e, note: "5130A0" },
    BytePatch { offset: 17, before: 0x00, after: 0x2e, note: "5130A1" },
    BytePatch { offset: 23, before: 0x00, after: 0x06, note: "5130A7" },
];
const P_4716_RARE: &[BytePatch] = &[
    BytePatch { offset: 32, before: 0x00, after: 0x2e, note: "4716R0" },
    BytePatch { offset: 35, before: 0x00, after: 0x06, note: "4716R3" },
];
const P_4716_KICK: &[BytePatch] = &[
    BytePatch { offset: 32, before: 0x00, after: 0x2e, note: "4716K0" },
    BytePatch { offset: 35, before: 0x00, after: 0x01, note: "4716K3" },
];
const P_5253: &[BytePatch] = &[
    BytePatch { offset: 40, before: 0x3d, after: 0xbd, note: "5253lo" },
    BytePatch { offset: 41, before: 0x80, after: 0x87, note: "5253hi" },
];

const MOCK_SPECS: &[HiddenPatchSpec] = &[
    HiddenPatchSpec {
        id: 5098, clip_key: "pack:5098", name: "ronaldo_fenomeno_03a", pack_path: "mock/5098",
        category: HiddenClipCategory::SkillRare, recommended: true, default_target_action_id: 6,
        default_target_action_name: "KICK_SKILL_RARE", record_start: 0, record_size: 16,
        slot88_file_off: 8, sample_count: 1, frames: &[71], default_patches: P_5098, alt_patches: &[],
        labels: LocalizedText::new("測試5098", "测试5098", "Mock 5098", "모의 5098", "モック 5098"),
        notes: LocalizedText::new("註解", "注解", "Note", "설명", "説明"),
    },
    HiddenPatchSpec {
        id: 5130, clip_key: "pack:5130", name: "skills_long_HEh", pack_path: "mock/5130",
        category: HiddenClipCategory::SkillRare, recommended: true, default_target_action_id: 6,
        default_target_action_name: "KICK_SKILL_RARE", record_start: 16, record_size: 16,
        slot88_file_off: 16, sample_count: 8, frames: &[29, 351], default_patches: P_5130_B, alt_patches: P_5130_A,
        labels: LocalizedText::new("測試5130", "测试5130", "Mock 5130", "모의 5130", "モック 5130"),
        notes: LocalizedText::new("註解", "注解", "Note", "설명", "説明"),
    },
    HiddenPatchSpec {
        id: 4716, clip_key: "pack:4716", name: "pass_skill_HEe", pack_path: "mock/4716",
        category: HiddenClipCategory::PassSkill, recommended: false, default_target_action_id: 6,
        default_target_action_name: "KICK_SKILL_RARE", record_start: 32, record_size: 8,
        slot88_file_off: 32, sample_count: 4, frames: &[35, 160], default_patches: P_4716_RARE, alt_patches: P_4716_KICK,
        labels: LocalizedText::new("測試4716", "测试4716", "Mock 4716", "모의 4716", "モック 4716"),
        notes: LocalizedText::new("註解", "注解", "Note", "설명", "説明"),
    },
    HiddenPatchSpec {
        id: 5253, clip_key: "pack:5253", name: "lunge_scissor_right_stand", pack_path: "mock/5253",
        category: HiddenClipCategory::TackleLunge, recommended: false, default_target_action_id: 30,
        default_target_action_name: "TACKLE_TWO_FOOTED_LUNGE", record_start: 40, record_size: 8,
        slot88_file_off: 40, sample_count: 1, frames: &[61], default_patches: P_5253, alt_patches: &[],
        labels: LocalizedText::new("測試5253", "测试5253", "Mock 5253", "모의 5253", "モック 5253"),
        notes: LocalizedText::new("註解", "注解", "Note", "설명", "説明"),
    },
];

struct TempFm27Install {
    root: PathBuf,
    vanilla_pack: Vec<u8>,
    vanilla_sha: String,
    vanilla_schemas: [String; 3],
}

impl TempFm27Install {
    fn new(tag: &str) -> Self {
        let seq = TEST_SEQ.fetch_add(1, Ordering::Relaxed);
        let root = std::env::temp_dir().join(format!("fm27_verifier_patch_{tag}_{}_{seq}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(pack_cat_path(&root).parent().unwrap()).unwrap();
        fs::create_dir_all(schemas_dir(&root)).unwrap();
        let mut vanilla_pack = vec![0u8; 64];
        vanilla_pack[8] = 0x80;
        vanilla_pack[40] = 0x3d;
        vanilla_pack[41] = 0x80;
        fs::write(pack_cat_path(&root), &vanilla_pack).unwrap();
        let vanilla_schemas = [
            format_fm27_schema_json(&builtin_vanilla_schema(SchemaTier::Basic)),
            format_fm27_schema_json(&builtin_vanilla_schema(SchemaTier::Flair)),
            format_fm27_schema_json(&builtin_vanilla_schema(SchemaTier::Rare)),
        ];
        for (tier, text) in SchemaTier::ALL.iter().zip(vanilla_schemas.iter()) {
            fs::write(schemas_dir(&root).join(tier.file_name()), text).unwrap();
        }
        let vanilla_sha = compute_bytes_sha256(&vanilla_pack);
        Self { root, vanilla_pack, vanilla_sha, vanilla_schemas }
    }

    fn baseline(&self) -> PackBaseline<'_> {
        PackBaseline {
            expected_sha256: &self.vanilla_sha,
            expected_size: self.vanilla_pack.len() as u64,
            specs: MOCK_SPECS,
        }
    }

    fn path(&self) -> &Path {
        &self.root
    }

    fn assert_no_temp_artifacts(&self) {
        for dir in [pack_cat_path(self.path()).parent().unwrap().to_path_buf(), schemas_dir(self.path())] {
            for entry in fs::read_dir(&dir).unwrap() {
                let name = entry.unwrap().file_name().to_string_lossy().to_string();
                assert!(!name.ends_with(".tmp"), "leftover temp file {name} in {}", dir.display());
            }
        }
    }
}

impl Drop for TempFm27Install {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.root);
    }
}

#[test]
fn vanilla_backup_created_once_and_never_overwritten_on_reapply() {
    let fx = TempFm27Install::new("backup_once");
    let base = fx.baseline();
    assert_eq!(inspect_backup_status_with_baseline(fx.path(), &base), BackupStatus::Absent);
    assert_eq!(inspect_sianim_disk_status_with_baseline(fx.path(), &base), SianimDiskStatus::Vanilla2720);

    let mut cfg = SianimPatchConfig { enabled_hidden_ids: vec![5098], ..Default::default() };
    cfg.rare.fallback_cost_threshold = Some(9999.0);
    let r1 = apply_sianim_patches_with_options(fx.path(), &cfg, &base, PatchFault::None, Lang::En).unwrap();
    assert!(r1.backup_created);
    assert_eq!(r1.byte_patch_count, 1);

    let bdir = backup_dir(fx.path());
    let bak_pack_before = fs::read(bdir.join("pack.cat")).unwrap();
    let bak_manifest_before = fs::read(bdir.join("manifest.json")).unwrap();
    let bak_rare_before = fs::read(bdir.join("kick_skill_rare.json")).unwrap();
    assert_eq!(bak_pack_before, fx.vanilla_pack);
    assert_eq!(compute_bytes_sha256(&bak_pack_before), fx.vanilla_sha);

    cfg.enabled_hidden_ids = vec![5098, 5253];
    cfg.rare.fallback_cost_threshold = Some(5000.0);
    let r2 = apply_sianim_patches_with_options(fx.path(), &cfg, &base, PatchFault::None, Lang::En).unwrap();
    assert!(!r2.backup_created);
    assert_eq!(r2.byte_patch_count, 3);
    assert_eq!(fs::read(bdir.join("pack.cat")).unwrap(), bak_pack_before);
    assert_eq!(fs::read(bdir.join("manifest.json")).unwrap(), bak_manifest_before);
    assert_eq!(fs::read(bdir.join("kick_skill_rare.json")).unwrap(), bak_rare_before);

    let status = ensure_vanilla_backup_with_baseline(fx.path(), &base, Lang::En).unwrap();
    assert!(status.is_valid());
    assert_eq!(fs::read(bdir.join("manifest.json")).unwrap(), bak_manifest_before);
}

#[test]
fn idempotent_clip_toggle_off_restores_exact_vanilla_bytes() {
    let fx = TempFm27Install::new("idempotent");
    let base = fx.baseline();
    let mut cfg = SianimPatchConfig {
        enabled_hidden_ids: vec![5098, 5130, 4716, 5253],
        skills_long_mode: SkillsLongMode::ModeA,
        pass_skill_target: PassSkillTarget::Kick,
        ..Default::default()
    };
    apply_sianim_patches_with_options(fx.path(), &cfg, &base, PatchFault::None, Lang::ZhTw).unwrap();
    let p1 = fs::read(pack_cat_path(fx.path())).unwrap();
    assert_eq!((p1[8], p1[16], p1[17], p1[23], p1[32], p1[35], p1[40], p1[41]),
               (0x83, 0x2e, 0x2e, 0x06, 0x2e, 0x01, 0xbd, 0x87));

    cfg.enabled_hidden_ids = vec![5130, 4716];
    cfg.skills_long_mode = SkillsLongMode::ModeB;
    cfg.pass_skill_target = PassSkillTarget::KickSkillRare;
    apply_sianim_patches_with_options(fx.path(), &cfg, &base, PatchFault::None, Lang::ZhTw).unwrap();
    let p2 = fs::read(pack_cat_path(fx.path())).unwrap();
    assert_eq!((p2[8], p2[16], p2[17], p2[23], p2[32], p2[35], p2[40], p2[41]),
               (0x80, 0x00, 0x00, 0x06, 0x2e, 0x06, 0x3d, 0x80));

    cfg.enabled_hidden_ids.clear();
    apply_sianim_patches_with_options(fx.path(), &cfg, &base, PatchFault::None, Lang::ZhTw).unwrap();
    assert_eq!(fs::read(pack_cat_path(fx.path())).unwrap(), fx.vanilla_pack);
    assert_eq!(compute_file_sha256(&pack_cat_path(fx.path())).unwrap(), fx.vanilla_sha);
    assert_eq!(inspect_sianim_disk_status_with_baseline(fx.path(), &base), SianimDiskStatus::Vanilla2720);
}

#[test]
fn sha256_mismatch_rejects_with_unsupported_version_locked() {
    let fx = TempFm27Install::new("sha_lock");
    let base = fx.baseline();
    let mut mutated = fx.vanilla_pack.clone();
    mutated[0] = 0xDE;
    mutated[1] = 0xAD;
    fs::write(pack_cat_path(fx.path()), &mutated).unwrap();
    let observed = compute_bytes_sha256(&mutated);

    assert_eq!(
        inspect_sianim_disk_status_with_baseline(fx.path(), &base),
        SianimDiskStatus::UnsupportedVersionLocked { observed_sha256: observed }
    );
    let cfg = SianimPatchConfig { enabled_hidden_ids: vec![5098], ..Default::default() };
    for lang in Lang::ALL {
        let err = apply_sianim_patches_with_options(fx.path(), &cfg, &base, PatchFault::None, lang)
            .unwrap_err()
            .to_string();
        assert!(!err.trim().is_empty(), "empty locked error for {lang:?}");
    }
    assert!(ensure_vanilla_backup_with_baseline(fx.path(), &base, Lang::En).is_err());
    assert_eq!(fs::read(pack_cat_path(fx.path())).unwrap(), mutated);
    assert_eq!(inspect_backup_status_with_baseline(fx.path(), &base), BackupStatus::Absent);
}

#[test]
fn mid_apply_write_faults_roll_back_all_files_cleanly() {
    let fx = TempFm27Install::new("rollback");
    let base = fx.baseline();
    let mut cfg = SianimPatchConfig { enabled_hidden_ids: vec![5098, 5253], ..Default::default() };
    cfg.basic.fallback_cost_threshold = Some(400.0);
    cfg.flair.fallback_cost_threshold = Some(800.0);
    cfg.rare.fallback_cost_threshold = Some(9999.0);

    for fault in [
        PatchFault::StageFile(0),
        PatchFault::StageFile(2),
        PatchFault::CommitFile(0),
        PatchFault::CommitFile(1),
        PatchFault::CommitFile(3),
    ] {
        let res = apply_sianim_patches_with_options(fx.path(), &cfg, &base, fault, Lang::En);
        assert!(res.is_err(), "expected failure for {fault:?}");
        assert_eq!(fs::read(pack_cat_path(fx.path())).unwrap(), fx.vanilla_pack, "pack.cat not rolled back for {fault:?}");
        for (tier, exp_json) in SchemaTier::ALL.iter().zip(fx.vanilla_schemas.iter()) {
            let live = fs::read_to_string(schemas_dir(fx.path()).join(tier.file_name())).unwrap();
            assert_eq!(&live, exp_json, "{} not rolled back for {fault:?}", tier.file_name());
        }
        fx.assert_no_temp_artifacts();
    }
}

#[test]
fn one_click_revert_restores_exact_vanilla_bytes_and_rejects_corrupt_backup() {
    let fx = TempFm27Install::new("revert");
    let base = fx.baseline();
    let mut cfg = SianimPatchConfig { enabled_hidden_ids: vec![5098, 5130, 5253], ..Default::default() };
    cfg.flair.fallback_cost_threshold = Some(500.0);
    cfg.rare.fallback_cost_threshold = Some(9999.0);
    cfg.rare.root_pos_dir_weight = Some(2.0);
    apply_sianim_patches_with_options(fx.path(), &cfg, &base, PatchFault::None, Lang::En).unwrap();
    let patched_pack = fs::read(pack_cat_path(fx.path())).unwrap();
    assert_ne!(patched_pack, fx.vanilla_pack);

    assert!(revert_sianim_to_vanilla_with_options(fx.path(), &base, PatchFault::CommitFile(2), Lang::En).is_err());
    assert_eq!(fs::read(pack_cat_path(fx.path())).unwrap(), patched_pack);
    fx.assert_no_temp_artifacts();

    let rep = revert_sianim_to_vanilla_with_options(fx.path(), &base, PatchFault::None, Lang::En).unwrap();
    assert_eq!(rep.files_restored, 4);
    assert_eq!(rep.verified_pack_sha256, fx.vanilla_sha);
    assert_eq!(fs::read(pack_cat_path(fx.path())).unwrap(), fx.vanilla_pack);
    for (tier, exp_json) in SchemaTier::ALL.iter().zip(fx.vanilla_schemas.iter()) {
        assert_eq!(&fs::read_to_string(schemas_dir(fx.path()).join(tier.file_name())).unwrap(), exp_json);
    }
    assert_eq!(inspect_sianim_disk_status_with_baseline(fx.path(), &base), SianimDiskStatus::Vanilla2720);

    let mut bad_bak = fx.vanilla_pack.clone();
    bad_bak[0] ^= 0xFF;
    fs::write(backup_dir(fx.path()).join("pack.cat"), &bad_bak).unwrap();
    assert!(matches!(inspect_backup_status_with_baseline(fx.path(), &base), BackupStatus::Corrupted { .. }));
    assert!(revert_sianim_to_vanilla_with_options(fx.path(), &base, PatchFault::None, Lang::En).is_err());
}

#[test]
fn zip_bundle_entries_and_renorm_paradox_guard_are_valid() {
    let mut cfg = SianimPatchConfig {
        enabled_hidden_ids: vec![5098, 5130, 4716, 5253],
        skills_long_mode: SkillsLongMode::ModeA,
        pass_skill_target: PassSkillTarget::Kick,
        ..Default::default()
    };
    cfg.rare.root_pos_dir_weight = Some(2.0);
    let warn = detect_renorm_paradox(&cfg).expect("lowering RPD without raising threshold triggers paradox");
    for lang in Lang::ALL {
        assert!(!warn.message(lang).trim().is_empty());
    }
    cfg.rare.fallback_cost_threshold = Some(9999.0);
    assert!(detect_renorm_paradox(&cfg).is_none());

    let entries = build_zip_sianim_entries(&cfg, None);
    let find = |suffix: &str| entries.iter().find(|(k, _)| k == suffix).map(|(_, v)| v.as_slice());
    let rare_raw = std::str::from_utf8(find("sianim_patches/schemas/kick_skill_rare.json").expect("rare json")).unwrap();
    assert!(rare_raw.contains("    \"fallback_cost_threshold\": 9999.0,\n"));
    assert!(rare_raw.contains("            \"weight\": 2.0\n"));
    let parsed_rare: SkillSchema = serde_json::from_str(rare_raw).unwrap();
    assert_eq!(parsed_rare.features.len(), 16);
    assert!(find("sianim_patches/schemas/kick_skill_basic.json").is_none());
    assert!(find("sianim_patches/schemas/kick_skill_flair.json").is_none());

    let manifest_raw = find("sianim_patches/pack_patch_manifest.json").expect("manifest");
    let manifest: serde_json::Value = serde_json::from_slice(manifest_raw).unwrap();
    assert_eq!(manifest["fm27_version"], FM27_TARGET_VERSION);
    assert_eq!(manifest["expected_pack_sha256"], EXPECTED_PACK_SHA256);
    assert_eq!(manifest["expected_pack_size"], EXPECTED_PACK_SIZE);
    assert_eq!(manifest["selected_clips"].as_array().unwrap().len(), 4);
    assert_eq!(manifest["byte_patches"].as_array().unwrap().len(), 15);

    let apply_ps1 = std::str::from_utf8(find("sianim_patches/apply_sianim_patches.ps1").expect("apply ps1")).unwrap();
    let revert_ps1 = std::str::from_utf8(find("sianim_patches/revert_sianim_patches.ps1").expect("revert ps1")).unwrap();
    assert!(apply_ps1.contains("Get-FileHash") && apply_ps1.contains("[switch]$DryRun"));
    assert!(revert_ps1.contains("Get-FileHash") && revert_ps1.contains("REVERT PASS"));
}
