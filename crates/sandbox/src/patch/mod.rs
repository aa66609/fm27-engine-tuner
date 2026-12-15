//! Pure-Rust FM27 `27.2.0` `sianim` schema & `pack.cat` patch, backup, revert, and ZIP bundle engine.

pub mod apply;
pub mod diff;
mod ps1_scripts;
pub mod specs;
pub mod state;
pub mod zip_bundle;

pub use apply::{
    ApplyReport, BackupManifest, PatchFault, RevertReport, apply_recommended_sianim_patches,
    apply_recommended_sianim_patches_with_options, apply_sianim_patches, apply_sianim_patches_with_options,
    ensure_vanilla_backup, ensure_vanilla_backup_with_baseline,
    revert_sianim_to_vanilla, revert_sianim_to_vanilla_with_options,
};
pub use diff::{
    DiffLineKind, RenormParadoxWarning, SchemaDiffLine, SchemaFileDiff, build_schema_diffs,
    detect_renorm_paradox,
};
pub use specs::{
    BACKUP_SUBDIR_REL, BytePatch, EXPECTED_PACK_SHA256, EXPECTED_PACK_SIZE, FM27_TARGET_VERSION,
    HIDDEN_PATCH_SPECS, HiddenClipCategory, HiddenPatchSpec, LocalizedText, PassSkillTarget,
    ROOT_POS_DIR_FEATURE_INDEX, ROOT_POS_DIR_FEATURE_NAME, SCHEMA_FEATURE_COUNT,
    SCHEMA_FEATURE_NAMES, SIANIM_REL_DIR, SIANIM_REL_DIR_MACOS_APP, SIANIM_REL_DIR_MACOS_INNER,
    SchemaTier, SkillFeature, SkillSchema, SkillsLongMode,
    VANILLA_BASIC_WEIGHTS, VANILLA_FALLBACK_COST_THRESHOLD, VANILLA_FLAIR_WEIGHTS,
    VANILLA_RARE_WEIGHTS, builtin_vanilla_schema, format_fm27_schema_json, format_json_float,
    hidden_patch_spec,
};
pub use state::{
    BackupStatus, PackBaseline, ResolvedBytePatch, ResolvedHiddenClip, SchemaOverride,
    SianimDiskStatus, SianimPatchConfig, backup_dir, backup_dir_for_platform, compute_bytes_sha256, compute_file_sha256,
    inspect_backup_status, inspect_backup_status_with_baseline, inspect_live_sianim_patch,
    inspect_live_sianim_patch_with_baseline, inspect_sianim_disk_status,
    inspect_sianim_disk_status_with_baseline, is_code_signed_sianim, pack_cat_path, schemas_dir,
    schemas_numerically_differ, sianim_dir,
};
pub use zip_bundle::{
    KnownBytePatch, KnownClipPatchSpec, ManifestBytePatch, ManifestClipEntry, PackPatchManifest,
    VanillaSchemasSpec, build_zip_sianim_entries,
};

#[cfg(test)]
mod tests {
    use super::*;
    use crate::patch::apply::{CommittedWrite, read_optional_file, rollback_committed};
    use fm27_tuner_core::Lang;
    use std::fs;
    use std::path::{Path, PathBuf};
    use std::sync::atomic::{AtomicU64, Ordering};

    static DIR_SEQ: AtomicU64 = AtomicU64::new(1);

    const MOCK_P1: &[BytePatch] = &[BytePatch { offset: 4, before: 0x80, after: 0x83, note: "p1" }];
    const MOCK_P2_B: &[BytePatch] = &[BytePatch { offset: 12, before: 0x00, after: 0x06, note: "p2b" }];
    const MOCK_P2_A: &[BytePatch] = &[
        BytePatch { offset: 11, before: 0x00, after: 0x2e, note: "p2a0" },
        BytePatch { offset: 12, before: 0x00, after: 0x06, note: "p2a1" },
    ];
    const MOCK_SPECS: &[HiddenPatchSpec] = &[
        HiddenPatchSpec {
            id: 5098, clip_key: "pack:5098", name: "mock_fenomeno", pack_path: "mock/5098",
            category: HiddenClipCategory::SkillRare, recommended: true, default_target_action_id: 6,
            default_target_action_name: "KICK_SKILL_RARE", record_start: 0, record_size: 16,
            slot88_file_off: 4, sample_count: 1, frames: &[71], default_patches: MOCK_P1, alt_patches: &[],
            labels: LocalizedText::new("測試1", "测试1", "Mock 1", "모의 1", "モック 1"),
            notes: LocalizedText::new("說明1", "说明1", "Note 1", "설명 1", "説明 1"),
        },
        HiddenPatchSpec {
            id: 5130, clip_key: "pack:5130", name: "mock_long", pack_path: "mock/5130",
            category: HiddenClipCategory::SkillRare, recommended: true, default_target_action_id: 6,
            default_target_action_name: "KICK_SKILL_RARE", record_start: 8, record_size: 16,
            slot88_file_off: 10, sample_count: 2, frames: &[29, 351], default_patches: MOCK_P2_B, alt_patches: MOCK_P2_A,
            labels: LocalizedText::new("測試2", "测试2", "Mock 2", "모의 2", "モック 2"),
            notes: LocalizedText::new("說明2", "说明2", "Note 2", "설명 2", "説明 2"),
        },
    ];

    struct MockInstall { root: PathBuf, vanilla_pack: Vec<u8>, vanilla_sha: String }

    impl MockInstall {
        fn new(tag: &str) -> Self {
            let seq = DIR_SEQ.fetch_add(1, Ordering::Relaxed);
            let root = std::env::temp_dir().join(format!("fm27_patch_test_{tag}_{}_{seq}", std::process::id()));
            let _ = fs::remove_dir_all(&root);
            fs::create_dir_all(pack_cat_path(&root).parent().unwrap()).unwrap();
            fs::create_dir_all(schemas_dir(&root)).unwrap();
            let mut vanilla_pack = vec![0u8; 32];
            vanilla_pack[4] = 0x80;
            fs::write(pack_cat_path(&root), &vanilla_pack).unwrap();
            for tier in SchemaTier::ALL {
                fs::write(schemas_dir(&root).join(tier.file_name()), format_fm27_schema_json(&builtin_vanilla_schema(tier))).unwrap();
            }
            let vanilla_sha = compute_bytes_sha256(&vanilla_pack);
            Self { root, vanilla_pack, vanilla_sha }
        }

        fn move_into_app(&self) -> PathBuf {
            let bundled = self.root.join(SIANIM_REL_DIR_MACOS_APP);
            fs::create_dir_all(bundled.parent().unwrap()).unwrap();
            fs::rename(self.root.join(SIANIM_REL_DIR), &bundled).unwrap();
            bundled
        }

        fn baseline(&self) -> PackBaseline<'_> {
            PackBaseline { expected_sha256: &self.vanilla_sha, expected_size: self.vanilla_pack.len() as u64, specs: MOCK_SPECS }
        }

        fn path(&self) -> &Path { &self.root }
    }

    impl Drop for MockInstall {
        fn drop(&mut self) { let _ = fs::remove_dir_all(&self.root); }
    }

    fn assert_5lang(label: &str, f: impl Fn(Lang) -> String) {
        let en = f(Lang::En);
        for lang in Lang::ALL {
            let s = f(lang);
            assert!(!s.trim().is_empty(), "[{label}] empty {lang:?}");
            if matches!(lang, Lang::En | Lang::Ko) {
                assert!(!s.chars().any(|c| ('\u{4E00}'..='\u{9FFF}').contains(&c) || ('\u{3000}'..='\u{303F}').contains(&c) || ('\u{FF00}'..='\u{FFEF}').contains(&c)), "[{label}] CJK/fullwidth in {lang:?}: {s}");
            }
            if lang != Lang::En { assert_ne!(s, en, "[{label}] {lang:?} identical to En"); }
            if lang == Lang::ZhTw {
                for bad in fm27_tuner_core::vocab::ZH_TW_FORBIDDEN_SIMPLIFIED {
                    assert!(!s.contains(bad), "[{label}] simplified {bad} in ZhTw: {s}");
                }
            }
        }
    }

    #[test]
    fn specs_format_and_5lang_are_complete() {
        assert_eq!(HIDDEN_PATCH_SPECS.len(), 7);
        assert_eq!(EXPECTED_PACK_SIZE, 29_806_868);
        assert_eq!(EXPECTED_PACK_SHA256.len(), 64);
        let rare_json = format_fm27_schema_json(&builtin_vanilla_schema(SchemaTier::Rare));
        assert!(rare_json.contains("    \"fallback_cost_threshold\": 150.0,\n"));
        assert_eq!((format_json_float(2.0), format_json_float(9999.0)), ("2.0".to_string(), "9999.0".to_string()));
        let parsed: SkillSchema = serde_json::from_str(&rare_json).unwrap();
        assert_eq!(parsed.features.len(), 16);
        assert_eq!(parsed.features[ROOT_POS_DIR_FEATURE_INDEX].weight.to_bits(), VANILLA_RARE_WEIGHTS[ROOT_POS_DIR_FEATURE_INDEX].to_bits());
        for tier in SchemaTier::ALL { assert_5lang(tier.key(), |l| tier.label(l).to_string()); }
        for mode in [SkillsLongMode::ModeB, SkillsLongMode::ModeA] { assert_5lang(mode.as_str(), |l| mode.label(l).to_string()); }
        for tgt in [PassSkillTarget::KickSkillRare, PassSkillTarget::Kick] { assert_5lang(tgt.action_label(), |l| tgt.label(l).to_string()); }
        for spec in HIDDEN_PATCH_SPECS {
            assert_5lang(spec.name, |l| spec.label(l).to_string());
            assert_5lang(spec.name, |l| spec.note(l).to_string());
        }
        let mut cfg = SianimPatchConfig { enabled_hidden_ids: vec![5130, 4716, 5253], skills_long_mode: SkillsLongMode::ModeA, pass_skill_target: PassSkillTarget::Kick, ..Default::default() };
        assert_eq!(cfg.resolved_byte_patches().len(), 14);
        cfg.rare.root_pos_dir_weight = Some(2.0);
        let warn = detect_renorm_paradox(&cfg).expect("must detect renorm paradox");
        assert_5lang("renorm", |l| warn.message(l));
        cfg.rare.fallback_cost_threshold = Some(9999.0);
        assert!(detect_renorm_paradox(&cfg).is_none());
        let diffs = build_schema_diffs(&cfg, None);
        assert!(diffs[2].changed && diffs[2].lines.iter().any(|l| l.kind == DiffLineKind::Added && l.text.contains("9999.0")));
    }

    #[test]
    fn windows_backup_ignores_macos_launcher() {
        let fx = MockInstall::new("windows_backup");
        let root = fx.path();
        fs::create_dir_all(root.join("FM27-BepInEx/BepInEx")).unwrap();
        assert_eq!(backup_dir_for_platform(root, false), root.join(BACKUP_SUBDIR_REL));
    }

    #[test]
    fn macos_backup_follows_launcher_without_moving_sianim() {
        let fx = MockInstall::new("macos_backup");
        let bundled = fx.move_into_app();
        let root = fx.path();
        let launcher = root.join("FM27-BepInEx");
        let expected = launcher.join(BACKUP_SUBDIR_REL);
        assert_eq!(backup_dir_for_platform(root, true), root.join(BACKUP_SUBDIR_REL));
        fs::create_dir(&launcher).unwrap();
        assert_eq!(backup_dir_for_platform(root, true), expected);
        fs::create_dir(launcher.join("BepInEx")).unwrap();
        assert_eq!(backup_dir_for_platform(root, true), expected);
        assert_eq!(sianim_dir(root), bundled);
        assert!(is_code_signed_sianim(root));
        assert_eq!(backup_dir(root), if cfg!(target_os = "macos") { expected } else { root.join(BACKUP_SUBDIR_REL) });
    }

    fn snapshot_tree(root: &Path) -> std::collections::BTreeMap<PathBuf, Option<Vec<u8>>> {
        let mut files = std::collections::BTreeMap::new();
        for entry in fs::read_dir(root).unwrap() {
            let path = entry.unwrap().path();
            if path.is_dir() {
                files.extend(snapshot_tree(&path));
                files.insert(path, None);
            } else {
                let bytes = fs::read(&path).unwrap();
                files.insert(path, Some(bytes));
            }
        }
        files
    }

    #[test]
    fn signed_macos_sianim_rejects_all_writes_in_five_languages() {
        let fx = MockInstall::new("signed");
        let bundled = fx.move_into_app();
        let contents = fx.path().join("fm.app/Contents");
        for dir in [contents.clone(), contents.join("PlugIns/game_plugin.bundle/Contents")] {
            fs::create_dir(dir.join("_CodeSignature")).unwrap();
            fs::write(dir.join("_CodeSignature/CodeResources"), b"seal").unwrap();
        }
        fs::create_dir(fx.path().join("FM27-BepInEx")).unwrap();
        let before = snapshot_tree(fx.path());
        let mut cfg = SianimPatchConfig::default();
        cfg.apply_recommended(true, true);
        let app = fx.path().join("fm.app");
        for root in [fx.path(), app.as_path()] {
            assert_eq!(sianim_dir(root), bundled);
            assert!(is_code_signed_sianim(root));
            assert_eq!(inspect_sianim_disk_status(root), SianimDiskStatus::CodeSignedReadOnly);
            assert_eq!(inspect_sianim_disk_status_with_baseline(root, &fx.baseline()), SianimDiskStatus::CodeSignedReadOnly);
            assert_5lang("signed_sianim", |lang| {
                let msg = apply_sianim_patches(root, &cfg, lang).unwrap_err().to_string();
                assert!(msg.contains("Apple") && msg.contains("fm.app") && msg.contains("sianim"));
                assert_eq!(apply_recommended_sianim_patches(root, &cfg, true, true, lang).unwrap_err().to_string(), msg);
                assert_eq!(revert_sianim_to_vanilla(root, lang).unwrap_err().to_string(), msg);
                assert_eq!(ensure_vanilla_backup_with_baseline(root, &fx.baseline(), lang).unwrap_err().to_string(), msg);
                msg
            });
            assert!(!backup_dir_for_platform(root, false).exists());
            assert!(!backup_dir_for_platform(root, true).exists());
        }
        assert_eq!(snapshot_tree(fx.path()), before);
        fs::remove_file(pack_cat_path(fx.path())).unwrap();
        assert_eq!(inspect_sianim_disk_status(fx.path()), SianimDiskStatus::MissingSianim);
        assert!(revert_sianim_to_vanilla(fx.path(), Lang::En).unwrap_err().to_string().contains("Apple"));
    }

    #[test]
    fn loose_sianim_takes_priority_and_honors_signature_markers() {
        let fx = MockInstall::new("loose");
        let root = fx.path();
        fs::create_dir_all(root.join(SIANIM_REL_DIR_MACOS_APP)).unwrap();
        assert_eq!(sianim_dir(root), root.join(SIANIM_REL_DIR));
        assert!(!is_code_signed_sianim(root));
        for dir in [root.to_path_buf(), root.join("shared/data"), sianim_dir(root)] {
            let marker = dir.join("_CodeSignature/CodeResources");
            fs::create_dir(marker.parent().unwrap()).unwrap();
            fs::write(&marker, b"seal").unwrap();
            assert!(is_code_signed_sianim(root));
            assert_eq!(inspect_sianim_disk_status(root), SianimDiskStatus::CodeSignedReadOnly);
            fs::remove_file(marker).unwrap();
            assert!(!is_code_signed_sianim(root));
        }
    }

    #[cfg(unix)]
    #[test]
    fn loose_symlink_into_an_app_is_read_only() {
        let fx = MockInstall::new("linked");
        let bundled = fx.move_into_app();
        std::os::unix::fs::symlink(bundled, fx.path().join(SIANIM_REL_DIR)).unwrap();
        assert_eq!(sianim_dir(fx.path()), fx.path().join(SIANIM_REL_DIR));
        assert!(is_code_signed_sianim(fx.path()));
    }

    #[test]
    fn backup_apply_idempotent_toggle_and_revert_work() {
        let fx = MockInstall::new("lifecycle");
        let base = fx.baseline();
        assert_eq!(inspect_sianim_disk_status_with_baseline(fx.path(), &base), SianimDiskStatus::Vanilla2720);
        assert!(ensure_vanilla_backup_with_baseline(fx.path(), &base, Lang::En).unwrap().is_valid());
        let manifest_before = fs::read(backup_dir(fx.path()).join("manifest.json")).unwrap();
        assert!(ensure_vanilla_backup_with_baseline(fx.path(), &base, Lang::En).unwrap().is_valid());
        assert_eq!(fs::read(backup_dir(fx.path()).join("manifest.json")).unwrap(), manifest_before);

        let mut cfg = SianimPatchConfig { enabled_hidden_ids: vec![5098, 5130], skills_long_mode: SkillsLongMode::ModeA, ..Default::default() };
        cfg.rare.fallback_cost_threshold = Some(9999.0);
        let r1 = apply_sianim_patches_with_options(fx.path(), &cfg, &base, PatchFault::None, Lang::En).unwrap();
        assert!(!r1.backup_created && r1.byte_patch_count == 3);
        let live = fs::read(pack_cat_path(fx.path())).unwrap();
        assert_eq!((live[4], live[11], live[12]), (0x83, 0x2e, 0x06));

        cfg.enabled_hidden_ids = vec![5130];
        cfg.skills_long_mode = SkillsLongMode::ModeB;
        let r2 = apply_sianim_patches_with_options(fx.path(), &cfg, &base, PatchFault::None, Lang::En).unwrap();
        assert!(!r2.backup_created && fs::read(backup_dir(fx.path()).join("manifest.json")).unwrap() == manifest_before);
        let live_after = fs::read(pack_cat_path(fx.path())).unwrap();
        assert_eq!((live_after[4], live_after[11], live_after[12]), (0x80, 0x00, 0x06));

        let rev = revert_sianim_to_vanilla_with_options(fx.path(), &base, PatchFault::None, Lang::En).unwrap();
        assert_eq!(rev.verified_pack_sha256, fx.vanilla_sha);
        assert_eq!(fs::read(pack_cat_path(fx.path())).unwrap(), fx.vanilla_pack);
        assert_eq!(inspect_sianim_disk_status_with_baseline(fx.path(), &base), SianimDiskStatus::Vanilla2720);
    }

    #[test]
    fn recommended_9999_preserves_installed_clip_and_rare_weights_with_empty_draft() {
        let fx = MockInstall::new("keep_live");
        let base = fx.baseline();
        let mut installed = SianimPatchConfig { enabled_hidden_ids: vec![5098], ..Default::default() };
        installed.rare.root_pos_dir_weight = Some(2.5);
        installed.rare.feature_weights.insert(0, 1.25);
        apply_sianim_patches_with_options(fx.path(), &installed, &base, PatchFault::None, Lang::En).unwrap();

        let report = apply_recommended_sianim_patches_with_options(
            fx.path(), &SianimPatchConfig::default(), false, true, &base, PatchFault::None, Lang::En,
        ).unwrap();
        assert_eq!(report.patched_clips, [5098]);
        assert_eq!(fs::read(pack_cat_path(fx.path())).unwrap()[4], 0x83);
        let live = inspect_live_sianim_patch_with_baseline(fx.path(), &base).unwrap();
        assert_eq!(live.rare.root_pos_dir_weight, Some(2.5));
        assert_eq!(live.rare.feature_weights, installed.rare.feature_weights);
        assert_eq!(live.rare.fallback_cost_threshold, Some(9999.0));
    }

    #[test]
    fn recommended_9999_does_not_deploy_draft_clip_or_weights() {
        let fx = MockInstall::new("ignore_draft");
        let base = fx.baseline();
        let mut draft = SianimPatchConfig { enabled_hidden_ids: vec![5098], ..Default::default() };
        draft.rare.root_pos_dir_weight = Some(2.5);
        let report = apply_recommended_sianim_patches_with_options(
            fx.path(), &draft, false, true, &base, PatchFault::None, Lang::En,
        ).unwrap();
        assert!(report.patched_clips.is_empty());
        assert_eq!(fs::read(pack_cat_path(fx.path())).unwrap(), fx.vanilla_pack);
        let live = inspect_live_sianim_patch_with_baseline(fx.path(), &base).unwrap();
        assert_eq!(live.rare.root_pos_dir_weight, None);
        assert_eq!(live.rare.fallback_cost_threshold, Some(9999.0));
    }

    #[test]
    fn recommended_9999_only_raises_lower_thresholds() {
        let mut cfg = SianimPatchConfig::default();
        cfg.basic.fallback_cost_threshold = Some(12345.0);
        cfg.flair.fallback_cost_threshold = Some(500.0);
        cfg.apply_recommended(false, true);
        assert_eq!(cfg.basic.fallback_cost_threshold, Some(12345.0));
        assert_eq!(cfg.flair.fallback_cost_threshold, Some(9999.0));
        assert_eq!(cfg.rare.fallback_cost_threshold, Some(9999.0));
    }

    #[test]
    fn recommended_hidden_uses_draft_modes_only_for_new_clips() {
        let fx = MockInstall::new("hidden_modes");
        let pass = HiddenPatchSpec {
            id: 4716,
            default_patches: &[BytePatch { offset: 20, before: 0, after: 6, note: "rare" }],
            alt_patches: &[BytePatch { offset: 20, before: 0, after: 1, note: "kick" }],
            ..MOCK_SPECS[0]
        };
        let specs = [MOCK_SPECS[1], pass];
        let base = PackBaseline { specs: &specs, ..fx.baseline() };
        let draft = SianimPatchConfig {
            skills_long_mode: SkillsLongMode::ModeA, pass_skill_target: PassSkillTarget::Kick, ..Default::default()
        };
        apply_recommended_sianim_patches_with_options(
            fx.path(), &draft, true, false, &base, PatchFault::None, Lang::En,
        ).unwrap();
        let live = inspect_live_sianim_patch_with_baseline(fx.path(), &base).unwrap();
        assert_eq!(live.enabled_hidden_ids, [5130, 4716]);
        assert_eq!(live.skills_long_mode, SkillsLongMode::ModeA);
        assert_eq!(live.pass_skill_target, PassSkillTarget::Kick);
        let repeat = apply_recommended_sianim_patches_with_options(
            fx.path(), &SianimPatchConfig::default(), true, false, &base, PatchFault::None, Lang::En,
        ).unwrap();
        assert_eq!(repeat.files_written, 0);
    }

    #[test]
    fn recommendations_reject_reordered_or_missing_features_before_writing() {
        let fx = MockInstall::new("feature_layout");
        let base = fx.baseline();
        ensure_vanilla_backup_with_baseline(fx.path(), &base, Lang::En).unwrap();
        let path = schemas_dir(fx.path()).join(SchemaTier::Rare.file_name());
        let mut missing = builtin_vanilla_schema(SchemaTier::Rare);
        let mut reordered = missing.clone();
        reordered.features.swap(0, 1);
        missing.features.pop();
        for schema in [reordered, missing] {
            let raw = format_fm27_schema_json(&schema);
            fs::write(&path, &raw).unwrap();
            assert!(apply_recommended_sianim_patches_with_options(
                fx.path(), &SianimPatchConfig::default(), true, true, &base, PatchFault::None, Lang::En,
            ).is_err());
            assert_eq!(fs::read_to_string(&path).unwrap(), raw);
            assert_eq!(fs::read(pack_cat_path(fx.path())).unwrap(), fx.vanilla_pack);
        }
    }

    #[test]
    fn cb01_cb02_cm01_guards_enforce_version_schema_and_rollback_safety() {
        let fx = MockInstall::new("guards");
        let base = fx.baseline();
        let mut cfg = SianimPatchConfig { enabled_hidden_ids: vec![5098], ..Default::default() };
        cfg.rare.fallback_cost_threshold = Some(9999.0);

        let mut mod_rare = builtin_vanilla_schema(SchemaTier::Rare);
        mod_rare.fallback_cost_threshold = 9999.0;
        fs::write(schemas_dir(fx.path()).join("kick_skill_rare.json"), format_fm27_schema_json(&mod_rare)).unwrap();
        assert_eq!(
            inspect_sianim_disk_status_with_baseline(fx.path(), &base),
            SianimDiskStatus::PatchedByTuner { backup_valid: false, patched_clips: vec![] }
        );
        assert!(ensure_vanilla_backup_with_baseline(fx.path(), &base, Lang::En).is_err());
        assert!(apply_sianim_patches_with_options(fx.path(), &cfg, &base, PatchFault::None, Lang::En).is_err());

        fs::write(schemas_dir(fx.path()).join("kick_skill_rare.json"), format_fm27_schema_json(&builtin_vanilla_schema(SchemaTier::Rare))).unwrap();
        ensure_vanilla_backup_with_baseline(fx.path(), &base, Lang::En).unwrap();
        let mut foreign = fx.vanilla_pack.clone();
        foreign[0] = 0xAA;
        fs::write(pack_cat_path(fx.path()), &foreign).unwrap();
        assert!(matches!(inspect_sianim_disk_status_with_baseline(fx.path(), &base), SianimDiskStatus::UnsupportedVersionLocked { .. }));
        assert_5lang("revert_locked", |l| revert_sianim_to_vanilla_with_options(fx.path(), &base, PatchFault::None, l).unwrap_err().to_string());
        assert_eq!(fs::read(pack_cat_path(fx.path())).unwrap(), foreign);

        fs::write(pack_cat_path(fx.path()), &fx.vanilla_pack).unwrap();
        fs::write(backup_dir(fx.path()).join("kick_skill_rare.json"), r#"{"fallback_cost_threshold":9999.0,"features":[]}"#).unwrap();
        assert!(matches!(inspect_backup_status_with_baseline(fx.path(), &base), BackupStatus::Corrupted { .. }));
        let _ = fs::remove_file(backup_dir(fx.path()).join("pack.cat"));
        let _ = fs::remove_file(backup_dir(fx.path()).join("manifest.json"));
        assert!(matches!(inspect_backup_status_with_baseline(fx.path(), &base), BackupStatus::Corrupted { .. }));

        assert!(read_optional_file(schemas_dir(fx.path()).as_path()).is_err());
        let rec_path = fx.path().join("kept.orig.tmp");
        fs::write(&rec_path, b"orig").unwrap();
        let failed = rollback_committed(&[CommittedWrite {
            dst: schemas_dir(fx.path()),
            recovery: Some(rec_path.clone()),
            orig_bytes: Some(b"orig".to_vec()),
        }]);
        assert_eq!(failed.len(), 1);
        assert!(rec_path.exists());
    }

    #[test]
    fn fault_injection_and_zip_bundle_are_clean() {
        let fx = MockInstall::new("fault");
        let base = fx.baseline();
        let mut cfg = SianimPatchConfig { enabled_hidden_ids: vec![5098], ..Default::default() };
        cfg.rare.fallback_cost_threshold = Some(9999.0);
        assert!(apply_sianim_patches_with_options(fx.path(), &cfg, &base, PatchFault::StageFile(1), Lang::Ko).is_err());
        assert_5lang("lock_rollback", |l| apply_sianim_patches_with_options(fx.path(), &cfg, &base, PatchFault::CommitFile(1), l).unwrap_err().to_string());
        assert_eq!(fs::read(pack_cat_path(fx.path())).unwrap(), fx.vanilla_pack);
        assert!(fs::read_dir(pack_cat_path(fx.path()).parent().unwrap()).unwrap().all(|e| !e.unwrap().file_name().to_string_lossy().ends_with(".tmp")));

        cfg.enabled_hidden_ids = vec![5098, 5253];
        let entries = build_zip_sianim_entries(&cfg, None);
        let names: Vec<&str> = entries.iter().map(|(n, _)| n.as_str()).collect();
        assert_eq!(names.len(), 4);
        assert!(names.contains(&"sianim_patches/schemas/kick_skill_rare.json"));
        assert!(names.contains(&"sianim_patches/pack_patch_manifest.json"));
        let manifest_bytes = &entries.iter().find(|(n, _)| n.ends_with("manifest.json")).unwrap().1;
        let manifest: serde_json::Value = serde_json::from_slice(manifest_bytes).unwrap();
        assert_eq!(manifest["expected_pack_sha256"], EXPECTED_PACK_SHA256);
        assert_eq!(manifest["byte_patches"].as_array().unwrap().len(), 3);
        assert_eq!(manifest["known_clip_patches"].as_array().unwrap().len(), 7);
        assert_eq!(manifest["vanilla_schemas"]["weights"]["kick_skill_rare.json"].as_array().unwrap().len(), 16);
        let apply_ps1 = std::str::from_utf8(&entries.iter().find(|(n, _)| n.ends_with("apply_sianim_patches.ps1")).unwrap().1).unwrap();
        let revert_ps1 = std::str::from_utf8(&entries.iter().find(|(n, _)| n.ends_with("revert_sianim_patches.ps1")).unwrap().1).unwrap();
        let default_dir = r"C:\Program Files (x86)\Steam\steamapps\common\Football Manager 27";
        assert!(apply_ps1.contains(default_dir) && revert_ps1.contains(default_dir));
        assert!(!apply_ps1.contains("D:\\") && !revert_ps1.contains("D:\\"));
    }

    #[test]
    fn d9_ps1_recovery_cleanup_runs_after_rollback_catch_with_silently_continue() {
        for (name, script) in [
            ("apply", ps1_scripts::render_apply_ps1()),
            ("revert", ps1_scripts::render_revert_ps1()),
        ] {
            let rollback_pos = script
                .rfind("Invoke-RollbackOps $committed $ops")
                .unwrap_or_else(|| panic!("{name} script missing rollback call"));
            let cleanup = "foreach ($op in $committed) {\n    if (Test-Path -LiteralPath $op.Rec) { Remove-Item -LiteralPath $op.Rec -Force -ErrorAction SilentlyContinue }\n}";
            let cleanup_pos = script
                .find(cleanup)
                .unwrap_or_else(|| panic!("{name} script missing post-commit SilentlyContinue cleanup"));
            assert!(
                cleanup_pos > rollback_pos,
                "{name} script must clean up .Rec files AFTER rollback catch block"
            );
            assert!(
                script.contains("Remove-Item -LiteralPath $op.Tmp -Force -ErrorAction SilentlyContinue"),
                "{name} script Invoke-RollbackOps must ignore .Tmp cleanup errors"
            );
        }
    }
}
