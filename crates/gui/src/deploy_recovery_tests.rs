use crate::app::export_selected_cfg;
use crate::i18n::HookRefusal;
use crate::packager::{
    FILE_CSHARP_DLL, FILE_LEVERS_CFG, FILE_NATIVE_DLL, ModAssetOrigin, REL_CSHARP_DLL,
    REL_LEVERS_CFG, REL_NATIVE_DLL, deploy_to_fm27_folder, export_levers_to_path,
    export_share_json,
};
use fm27_tuner_core::{Lang, LeverConfig, MatchScope, StarFlairMode};
use std::fs::{self, File};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

static NEXT_ID: AtomicU64 = AtomicU64::new(1);

struct TempFixture {
    root: PathBuf,
    game: PathBuf,
    origin: ModAssetOrigin,
}

impl TempFixture {
    fn new(tag: &str) -> Self {
        let id = NEXT_ID.fetch_add(1, Ordering::Relaxed);
        let root = std::env::temp_dir().join(format!(
            "fm27_r3_{tag}_{}_{id}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&root);
        let source = root.join("source");
        let src_plugin = source.join("BepInEx").join("plugins").join("FM27EngineTuner");
        fs::create_dir_all(&src_plugin).unwrap();
        fs::write(src_plugin.join(FILE_CSHARP_DLL), b"MZ_NEW_CSHARP_V23").unwrap();
        fs::write(
            src_plugin.join(FILE_NATIVE_DLL),
            synthetic_pe(&[
                "fm27_hook_start",
                "fm27_hook_players_skipped_scope",
                "fm27_hook_star_players_gated",
                "fm27_hook_live_flair_boosts",
                "fm27_hook_hero_boosts",
            ]),
        )
        .unwrap();
        let game = root.join("game");
        fs::create_dir_all(&game).unwrap();
        fs::write(game.join("fm.exe"), b"").unwrap();
        Self {
            origin: ModAssetOrigin::External(source),
            root,
            game,
        }
    }
}

impl Drop for TempFixture {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.root);
    }
}

fn synthetic_pe(exports: &[&str]) -> Vec<u8> {
    let pe_off = 0x40usize;
    let sec_off = pe_off + 24 + 240;
    let raw_off = 0x200usize;
    let rva_base = 0x1000u32;
    let mut edata = vec![0u8; 40];
    let n = exports.len() as u32;
    let names_arr_rva = rva_base + 40;
    let mut name_rvas = Vec::new();
    let mut str_blob = Vec::new();
    let strings_start_rva = names_arr_rva + n * 4;
    for name in exports {
        name_rvas.push(strings_start_rva + str_blob.len() as u32);
        str_blob.extend_from_slice(name.as_bytes());
        str_blob.push(0);
    }
    edata[24..28].copy_from_slice(&n.to_le_bytes());
    edata[32..36].copy_from_slice(&names_arr_rva.to_le_bytes());
    for rva in &name_rvas {
        edata.extend_from_slice(&rva.to_le_bytes());
    }
    edata.extend_from_slice(&str_blob);
    let mut img = vec![0u8; raw_off + edata.len()];
    img[0..2].copy_from_slice(b"MZ");
    img[0x3c..0x40].copy_from_slice(&(pe_off as u32).to_le_bytes());
    img[pe_off..pe_off + 4].copy_from_slice(b"PE\0\0");
    img[pe_off + 6..pe_off + 8].copy_from_slice(&1u16.to_le_bytes());
    img[pe_off + 20..pe_off + 22].copy_from_slice(&240u16.to_le_bytes());
    let opt = pe_off + 24;
    img[opt..opt + 2].copy_from_slice(&0x020bu16.to_le_bytes());
    img[opt + 108..opt + 112].copy_from_slice(&16u32.to_le_bytes());
    img[opt + 112..opt + 116].copy_from_slice(&rva_base.to_le_bytes());
    img[opt + 116..opt + 120].copy_from_slice(&(edata.len() as u32).to_le_bytes());
    img[sec_off + 8..sec_off + 12].copy_from_slice(&(edata.len() as u32).to_le_bytes());
    img[sec_off + 12..sec_off + 16].copy_from_slice(&rva_base.to_le_bytes());
    img[sec_off + 16..sec_off + 20].copy_from_slice(&(edata.len() as u32).to_le_bytes());
    img[sec_off + 20..sec_off + 24].copy_from_slice(&(raw_off as u32).to_le_bytes());
    img[raw_off..].copy_from_slice(&edata);
    img
}

fn set_readonly(path: &Path, readonly: bool) {
    let mut perms = fs::metadata(path).unwrap().permissions();
    perms.set_readonly(readonly);
    fs::set_permissions(path, perms).unwrap();
}

#[test]
fn d1_locked_native_hook_leaves_loader_untouched_while_hot_reloading_compatible_cfg() {
    let f = TempFixture::new("d1");
    let plugin = f.game.join("BepInEx").join("plugins").join("FM27EngineTuner");
    fs::create_dir_all(&plugin).unwrap();
    let old_cs = b"OLD_LOADER_V22";
    let old_nat = synthetic_pe(&["fm27_hook_start", "fm27_hook_players_skipped_scope"]);
    let cs_path = plugin.join(FILE_CSHARP_DLL);
    let nat_path = plugin.join(FILE_NATIVE_DLL);
    fs::write(&cs_path, old_cs).unwrap();
    fs::write(&nat_path, &old_nat).unwrap();
    set_readonly(&nat_path, true);

    let cfg = LeverConfig::balanced().serialize();
    let out = deploy_to_fm27_folder(&f.origin, &cfg, &f.game).unwrap();
    set_readonly(&nat_path, false);

    assert!(out.skipped_locked_dlls);
    assert!(!out.wrote_dlls);
    assert_eq!(fs::read(&cs_path).unwrap(), old_cs);
    assert_eq!(fs::read(&nat_path).unwrap(), old_nat);
    assert_eq!(fs::read_to_string(f.game.join(REL_LEVERS_CFG)).unwrap(), cfg);
}

#[test]
fn d2_locked_loader_leaves_native_hook_untouched_while_hot_reloading_compatible_cfg() {
    let f = TempFixture::new("d2");
    let plugin = f.game.join("BepInEx").join("plugins").join("FM27EngineTuner");
    fs::create_dir_all(&plugin).unwrap();
    let old_cs = b"OLD_LOADER_V22";
    let old_nat = synthetic_pe(&["fm27_hook_start", "fm27_hook_players_skipped_scope"]);
    let cs_path = plugin.join(FILE_CSHARP_DLL);
    let nat_path = plugin.join(FILE_NATIVE_DLL);
    fs::write(&cs_path, old_cs).unwrap();
    fs::write(&nat_path, &old_nat).unwrap();
    set_readonly(&cs_path, true);

    let cfg = LeverConfig::balanced().serialize();
    let out = deploy_to_fm27_folder(&f.origin, &cfg, &f.game).unwrap();
    set_readonly(&cs_path, false);

    assert!(out.skipped_locked_dlls);
    assert!(!out.wrote_dlls);
    assert_eq!(fs::read(&cs_path).unwrap(), old_cs);
    assert_eq!(fs::read(&nat_path).unwrap(), old_nat);
    assert_eq!(fs::read_to_string(f.game.join(REL_LEVERS_CFG)).unwrap(), cfg);
}

#[test]
fn d4_locked_incomplete_install_refuses_and_never_creates_missing_counterpart() {
    let f = TempFixture::new("d4");
    let plugin = f.game.join("BepInEx").join("plugins").join("FM27EngineTuner");
    fs::create_dir_all(&plugin).unwrap();
    let old_nat = synthetic_pe(&["fm27_hook_start"]);
    let cs_path = plugin.join(FILE_CSHARP_DLL);
    let nat_path = plugin.join(FILE_NATIVE_DLL);
    let cfg_path = plugin.join(FILE_LEVERS_CFG);
    fs::write(&nat_path, &old_nat).unwrap();
    set_readonly(&nat_path, true);

    let res = deploy_to_fm27_folder(&f.origin, &LeverConfig::balanced().serialize(), &f.game);
    set_readonly(&nat_path, false);

    assert!(res.is_err());
    assert!(!cs_path.exists());
    assert!(!cfg_path.exists());
    assert_eq!(fs::read(&nat_path).unwrap(), old_nat);
}

#[test]
fn d5_incompatible_supplied_hook_refuses_before_modifying_either_dll() {
    let f = TempFixture::new("d5");
    let plugin = f.game.join("BepInEx").join("plugins").join("FM27EngineTuner");
    fs::create_dir_all(&plugin).unwrap();
    let old_cs = b"OLD_LOADER";
    let old_nat = synthetic_pe(&["fm27_hook_start", "fm27_hook_players_remapped"]);
    let old_cfg = LeverConfig::balanced().serialize();
    fs::write(plugin.join(FILE_CSHARP_DLL), old_cs).unwrap();
    fs::write(plugin.join(FILE_NATIVE_DLL), &old_nat).unwrap();
    fs::write(plugin.join(FILE_LEVERS_CFG), &old_cfg).unwrap();
    fs::write(f.root.join("source").join(REL_NATIVE_DLL), synthetic_pe(&["fm27_hook_start"])).unwrap();

    let mut cfg = LeverConfig::balanced();
    cfg.scope = MatchScope::WatchedOnly;
    cfg.star_flair.mode = StarFlairMode::VanillaCap;
    let out = deploy_to_fm27_folder(&f.origin, &cfg.serialize(), &f.game).unwrap();

    assert!(!out.hook_missing_features.is_empty());
    assert!(!out.wrote_dlls);
    assert_eq!(fs::read(plugin.join(FILE_CSHARP_DLL)).unwrap(), old_cs);
    assert_eq!(fs::read(plugin.join(FILE_NATIVE_DLL)).unwrap(), old_nat);
    assert_eq!(fs::read_to_string(plugin.join(FILE_LEVERS_CFG)).unwrap(), old_cfg);
}

#[test]
fn c1_c2_invalid_existing_levers_blocks_deploy_before_touching_dlls() {
    let f = TempFixture::new("c1c2");
    let plugin = f.game.join("BepInEx").join("plugins").join("FM27EngineTuner");
    fs::create_dir_all(&plugin).unwrap();
    let old_cs = b"OLD_LOADER";
    let old_nat = synthetic_pe(&["fm27_hook_start"]);
    let broken = b"remap 22 1.5 -30.0 1 100\nbogus_directive 1 2 3\n";
    fs::write(plugin.join(FILE_CSHARP_DLL), old_cs).unwrap();
    fs::write(plugin.join(FILE_NATIVE_DLL), &old_nat).unwrap();
    fs::write(plugin.join(FILE_LEVERS_CFG), broken).unwrap();

    let res = deploy_to_fm27_folder(&f.origin, &LeverConfig::balanced().serialize(), &f.game);
    assert!(res.is_err());
    assert_eq!(fs::read(plugin.join(FILE_CSHARP_DLL)).unwrap(), old_cs);
    assert_eq!(fs::read(plugin.join(FILE_NATIVE_DLL)).unwrap(), old_nat);
    assert_eq!(fs::read(plugin.join(FILE_LEVERS_CFG)).unwrap(), broken);

    let bad_utf8 = &[0xff, 0xfe, 0x00, 0x80];
    fs::write(plugin.join(FILE_LEVERS_CFG), bad_utf8).unwrap();
    let res2 = deploy_to_fm27_folder(&f.origin, &LeverConfig::balanced().serialize(), &f.game);
    assert!(res2.is_err());
    assert_eq!(fs::read(plugin.join(FILE_CSHARP_DLL)).unwrap(), old_cs);
    assert_eq!(fs::read(plugin.join(FILE_NATIVE_DLL)).unwrap(), old_nat);
    assert_eq!(fs::read(plugin.join(FILE_LEVERS_CFG)).unwrap(), bad_utf8);
}

#[test]
fn c3_c5_valid_empty_bom_and_repaired_levers_allow_deploy() {
    let f = TempFixture::new("c3c5");
    let plugin = f.game.join("BepInEx").join("plugins").join("FM27EngineTuner");
    fs::create_dir_all(&plugin).unwrap();
    let cfg_path = plugin.join(FILE_LEVERS_CFG);
    let new_cfg = LeverConfig::balanced().serialize();
    for initial in ["", "   \r\n", "\u{feff}# comment only\n"] {
        fs::write(&cfg_path, initial).unwrap();
        let out = deploy_to_fm27_folder(&f.origin, &new_cfg, &f.game).unwrap();
        assert!(out.hook_missing_features.is_empty());
        assert_eq!(fs::read_to_string(&cfg_path).unwrap(), new_cfg);
    }

    fs::write(&cfg_path, "unknown_keyword 42\n").unwrap();
    assert!(deploy_to_fm27_folder(&f.origin, &new_cfg, &f.game).is_err());
    assert_eq!(fs::read_to_string(&cfg_path).unwrap(), "unknown_keyword 42\n");

    fs::write(&cfg_path, "# repaired\n").unwrap();
    deploy_to_fm27_folder(&f.origin, &new_cfg, &f.game).unwrap();
    assert_eq!(fs::read_to_string(&cfg_path).unwrap(), new_cfg);
}

#[test]
fn c7_direct_exports_and_share_json_protect_invalid_levers_cfg() {
    let f = TempFixture::new("c7");
    let bad = "bogus_line 123\n";
    let cfg_path = f.root.join("LEVERS.CFG");
    fs::write(&cfg_path, bad).unwrap();
    let valid_text = LeverConfig::balanced().serialize();

    assert!(export_levers_to_path(&cfg_path, &valid_text).is_err());
    assert_eq!(fs::read_to_string(&cfg_path).unwrap(), bad);

    for at in [HookRefusal::ExportLevers, HookRefusal::ExportProfileCfg] {
        assert!(export_selected_cfg(&cfg_path, &valid_text, Lang::En, at).is_err());
        assert_eq!(fs::read_to_string(&cfg_path).unwrap(), bad);
    }

    assert!(export_share_json(&cfg_path, "{}", Lang::En).is_err());
    assert_eq!(fs::read_to_string(&cfg_path).unwrap(), bad);

    fs::write(&cfg_path, &valid_text).unwrap();
    assert!(export_share_json(&cfg_path, "{}", Lang::En).is_err());
    assert_eq!(fs::read_to_string(&cfg_path).unwrap(), valid_text);

    let missing_levers = f.root.join("sub").join("levers.cfg");
    assert!(export_share_json(&missing_levers, "{}", Lang::En).is_err());
    assert!(!missing_levers.exists());

    let share_ok = f.root.join("preset.rfpreset.json");
    export_share_json(&share_ok, "{}", Lang::En).unwrap();
    assert_eq!(fs::read_to_string(&share_ok).unwrap(), "{}");

    assert!(export_selected_cfg(&cfg_path, "bogus 1\n", Lang::En, HookRefusal::ExportProfileCfg).is_err());
    assert!(export_levers_to_path(&cfg_path, "# h\rremap 22 1 0 1 100\n").is_err());
    assert_eq!(fs::read_to_string(&cfg_path).unwrap(), valid_text);

    let other_cfg = f.root.join("custom_preset.cfg");
    fs::write(&other_cfg, bad).unwrap();
    export_selected_cfg(&other_cfg, &valid_text, Lang::En, HookRefusal::ExportProfileCfg).unwrap();
    assert_eq!(fs::read_to_string(&other_cfg).unwrap(), valid_text);
}

#[cfg(windows)]
#[test]
fn d3_identical_locked_dlls_hot_reload_without_touching_timestamps() {
    use std::os::windows::fs::OpenOptionsExt;
    let f = TempFixture::new("d3");
    let cfg1 = LeverConfig::balanced().serialize();
    deploy_to_fm27_folder(&f.origin, &cfg1, &f.game).unwrap();
    let cs_path = f.game.join(REL_CSHARP_DLL);
    let nat_path = f.game.join(REL_NATIVE_DLL);
    let cs_m1 = fs::metadata(&cs_path).unwrap().modified().unwrap();
    let nat_m1 = fs::metadata(&nat_path).unwrap().modified().unwrap();

    let _l1 = File::options().read(true).share_mode(1).open(&cs_path).unwrap();
    let _l2 = File::options().read(true).share_mode(1).open(&nat_path).unwrap();
    let cfg2 = LeverConfig::from_preset(fm27_tuner_core::BuiltinPreset::VanillaOff).serialize();
    let out = deploy_to_fm27_folder(&f.origin, &cfg2, &f.game).unwrap();

    assert!(!out.skipped_locked_dlls);
    assert_eq!(fs::metadata(&cs_path).unwrap().modified().unwrap(), cs_m1);
    assert_eq!(fs::metadata(&nat_path).unwrap().modified().unwrap(), nat_m1);
    assert_eq!(fs::read_to_string(f.game.join(REL_LEVERS_CFG)).unwrap(), cfg2);
}

#[cfg(windows)]
#[test]
fn d9_levers_rename_failure_leaves_existing_file_unchanged() {
    use std::os::windows::fs::OpenOptionsExt;
    let f = TempFixture::new("d9");
    let cfg_path = f.root.join("levers.cfg");
    let orig = LeverConfig::balanced().serialize();
    fs::write(&cfg_path, &orig).unwrap();
    let _lock = File::options().read(true).share_mode(3).open(&cfg_path).unwrap();

    let next = LeverConfig::from_preset(fm27_tuner_core::BuiltinPreset::Gentle50).serialize();
    let res = export_levers_to_path(&cfg_path, &next);
    assert!(res.is_err());
    assert_eq!(fs::read_to_string(&cfg_path).unwrap(), orig);
}

#[test]
fn d6_staging_failures_leave_all_destinations_untouched() {
    use crate::deploy_commit::{CommitFault, DeployTarget, DllRole, DllSpec, commit_coordinated_deploy};
    for fault in [CommitFault::StageDll(0), CommitFault::StageDll(1), CommitFault::StageCfg] {
        let f = TempFixture::new("d6");
        let plugin = f.game.join("BepInEx").join("plugins").join("FM27EngineTuner");
        fs::create_dir_all(&plugin).unwrap();
        let old_nat = synthetic_pe(&["fm27_hook_start"]);
        let old_cs = b"OLD_LOADER";
        let old_cfg = LeverConfig::balanced().serialize();
        fs::write(plugin.join(FILE_NATIVE_DLL), &old_nat).unwrap();
        fs::write(plugin.join(FILE_CSHARP_DLL), old_cs).unwrap();
        fs::write(plugin.join(FILE_LEVERS_CFG), &old_cfg).unwrap();
        let new_nat = synthetic_pe(&["fm27_hook_start", "fm27_hook_players_skipped_scope"]);
        let new_cs = b"NEW_LOADER";
        let new_cfg = LeverConfig::from_preset(fm27_tuner_core::BuiltinPreset::Gentle50).serialize();
        let specs = [
            DllSpec { file_name: FILE_NATIVE_DLL, bytes: &new_nat, role: DllRole::NativeHook },
            DllSpec { file_name: FILE_CSHARP_DLL, bytes: new_cs, role: DllRole::RequiredLoader },
        ];
        let dest_cfg = plugin.join(FILE_LEVERS_CFG);
        let target = DeployTarget {
            dest_dir: &plugin,
            dest_cfg: &dest_cfg,
            native_hook_name: FILE_NATIVE_DLL,
            cfg_text: &new_cfg,
            lang: Lang::En,
        };
        let res = commit_coordinated_deploy(
            &target,
            Some(&specs),
            &[] as &[crate::packager::HookFeature],
            |_| Vec::new(),
            fault,
        );
        assert!(res.is_err(), "{fault:?}");
        assert_eq!(fs::read(plugin.join(FILE_NATIVE_DLL)).unwrap(), old_nat);
        assert_eq!(fs::read(plugin.join(FILE_CSHARP_DLL)).unwrap(), old_cs);
        assert_eq!(fs::read_to_string(plugin.join(FILE_LEVERS_CFG)).unwrap(), old_cfg);
        let leftovers: Vec<_> = fs::read_dir(&plugin).unwrap().filter_map(|e| e.ok()).collect();
        assert_eq!(leftovers.len(), 3, "{fault:?}");
    }
}

#[test]
fn d7_commit_failures_roll_back_replaced_and_newly_created_dlls() {
    use crate::deploy_commit::{CommitFault, DeployTarget, DllRole, DllSpec, commit_coordinated_deploy};
    for fault in [CommitFault::CommitDll(0), CommitFault::CommitDll(1), CommitFault::CommitCfg] {
        let f = TempFixture::new("d7_existing");
        let plugin = f.game.join("BepInEx").join("plugins").join("FM27EngineTuner");
        fs::create_dir_all(&plugin).unwrap();
        let old_nat = synthetic_pe(&["fm27_hook_start"]);
        let old_cs = b"OLD_LOADER";
        let old_cfg = LeverConfig::balanced().serialize();
        fs::write(plugin.join(FILE_NATIVE_DLL), &old_nat).unwrap();
        fs::write(plugin.join(FILE_CSHARP_DLL), old_cs).unwrap();
        fs::write(plugin.join(FILE_LEVERS_CFG), &old_cfg).unwrap();
        let new_nat = synthetic_pe(&["fm27_hook_start", "fm27_hook_players_skipped_scope"]);
        let new_cs = b"NEW_LOADER";
        let new_cfg = LeverConfig::from_preset(fm27_tuner_core::BuiltinPreset::Gentle50).serialize();
        let specs = [
            DllSpec { file_name: FILE_NATIVE_DLL, bytes: &new_nat, role: DllRole::NativeHook },
            DllSpec { file_name: FILE_CSHARP_DLL, bytes: new_cs, role: DllRole::RequiredLoader },
        ];
        let dest_cfg = plugin.join(FILE_LEVERS_CFG);
        let t1 = DeployTarget {
            dest_dir: &plugin,
            dest_cfg: &dest_cfg,
            native_hook_name: FILE_NATIVE_DLL,
            cfg_text: &new_cfg,
            lang: Lang::En,
        };
        assert!(commit_coordinated_deploy(
            &t1,
            Some(&specs),
            &[] as &[crate::packager::HookFeature],
            |_| Vec::new(),
            fault,
        ).is_err());
        assert_eq!(fs::read(plugin.join(FILE_NATIVE_DLL)).unwrap(), old_nat);
        assert_eq!(fs::read(plugin.join(FILE_CSHARP_DLL)).unwrap(), old_cs);
        assert_eq!(fs::read_to_string(plugin.join(FILE_LEVERS_CFG)).unwrap(), old_cfg);

        let f2 = TempFixture::new("d7_fresh");
        let plugin2 = f2.game.join("BepInEx").join("plugins").join("FM27EngineTuner");
        fs::create_dir_all(&plugin2).unwrap();
        let dest_cfg2 = plugin2.join(FILE_LEVERS_CFG);
        let t2 = DeployTarget {
            dest_dir: &plugin2,
            dest_cfg: &dest_cfg2,
            native_hook_name: FILE_NATIVE_DLL,
            cfg_text: &new_cfg,
            lang: Lang::En,
        };
        assert!(commit_coordinated_deploy(
            &t2,
            Some(&specs),
            &[] as &[crate::packager::HookFeature],
            |_| Vec::new(),
            fault,
        ).is_err());
        assert!(!plugin2.join(FILE_NATIVE_DLL).exists());
        assert!(!plugin2.join(FILE_CSHARP_DLL).exists());
        assert!(!plugin2.join(FILE_LEVERS_CFG).exists());
    }
}

#[test]
fn d8_rollback_failure_preserves_recovery_copy_and_reports_incomplete_recovery() {
    use crate::deploy_commit::{CommitFault, DeployTarget, DllRole, DllSpec, commit_coordinated_deploy};
    let old_nat = synthetic_pe(&["fm27_hook_start"]);
    let old_cs = b"OLD_LOADER";
    let new_nat = synthetic_pe(&["fm27_hook_start", "fm27_hook_players_skipped_scope"]);
    let new_cs = b"NEW_LOADER";
    let specs = [
        DllSpec { file_name: FILE_NATIVE_DLL, bytes: &new_nat, role: DllRole::NativeHook },
        DllSpec { file_name: FILE_CSHARP_DLL, bytes: new_cs, role: DllRole::RequiredLoader },
    ];
    let g50_s = LeverConfig::from_preset(fm27_tuner_core::BuiltinPreset::Gentle50).serialize();
    for lang in Lang::ALL {
        let f2 = TempFixture::new("d8_cross");
        let plugin2 = f2.game.join("BepInEx").join("plugins").join("FM27EngineTuner");
        fs::create_dir_all(&plugin2).unwrap();
        fs::write(plugin2.join(FILE_NATIVE_DLL), &old_nat).unwrap();
        fs::write(plugin2.join(FILE_CSHARP_DLL), old_cs).unwrap();
        fs::write(plugin2.join(FILE_LEVERS_CFG), LeverConfig::balanced().serialize()).unwrap();
        let cfg_path = plugin2.join(FILE_LEVERS_CFG);
        let t2 = DeployTarget {
            dest_dir: &plugin2,
            dest_cfg: &cfg_path,
            native_hook_name: FILE_NATIVE_DLL,
            cfg_text: &g50_s,
            lang,
        };
        let res = commit_coordinated_deploy(
            &t2,
            Some(&specs),
            &[] as &[crate::packager::HookFeature],
            |_| Vec::new(),
            CommitFault::CommitCfgAndRollbackDll(0),
        );
        let msg = res.unwrap_err().to_string();
        assert!(!msg.is_empty());
        if matches!(lang, Lang::En) {
            assert!(msg.contains("incomplete recovery"), "{msg}");
        }
        let rec_files: Vec<_> = fs::read_dir(&plugin2)
            .unwrap()
            .filter_map(|e| e.ok())
            .filter(|e| e.file_name().to_string_lossy().starts_with("orig."))
            .collect();
        assert!(!rec_files.is_empty());
        assert_eq!(fs::read(rec_files[0].path()).unwrap(), old_nat);
    }
}

#[test]
fn c4_c6_startup_warning_appends_and_lone_cr_and_snapshot_mismatch_are_rejected() {
    use crate::app::append_warning;
    use crate::deploy_commit::{CommitFault, DeployTarget, DllRole, DllSpec, commit_coordinated_deploy};
    use crate::levers_file::{LeversReadError, read_existing_levers};

    let mut warn = Some("profile warning".to_string());
    let f = TempFixture::new("c4c6");
    let cfg_path = f.root.join("levers.cfg");
    fs::write(&cfg_path, b"# comment\rremap 22 1.5 -30 1 100\n").unwrap();
    let err = read_existing_levers(&cfg_path, Lang::En).unwrap_err();
    append_warning(&mut warn, err.startup_warning(Lang::En));
    let combined = warn.unwrap();
    assert!(combined.contains("profile warning"));
    assert!(combined.contains("carriage-return"));

    let utf16_crlf = [0xFF, 0xFE, b'#', 0x00, b'\r', 0x00, b'\n', 0x00];
    fs::write(&cfg_path, utf16_crlf).unwrap();
    assert!(matches!(
        read_existing_levers(&cfg_path, Lang::En).unwrap_err(),
        LeversReadError::InvalidUtf8 { .. }
    ));

    assert!(crate::profiles::parse_import_text_lang(
        "# My setup\rremap 22 1.5 -30.0 1 100\r",
        "levers.cfg",
        "levers",
        "File",
        Lang::En,
    ).is_err());
    assert!(crate::profiles::parse_import_text_lang(
        r##"{"name":"bad","cfgText":"# note\rremap 22 1.5 -30 1 100"}"##,
        "bad.rfpreset.json",
        "bad",
        "Share",
        Lang::En,
    ).is_err());

    for mode in 0..3 {
        let fm = TempFixture::new("c6_live");
        let plugin = fm.game.join("BepInEx").join("plugins").join("FM27EngineTuner");
        fs::create_dir_all(&plugin).unwrap();
        let old_nat = synthetic_pe(&["fm27_hook_start"]);
        let old_cs = b"OLD_LOADER";
        let old_cfg = LeverConfig::balanced().serialize();
        fs::write(plugin.join(FILE_NATIVE_DLL), &old_nat).unwrap();
        fs::write(plugin.join(FILE_CSHARP_DLL), old_cs).unwrap();
        let dest_cfg = plugin.join(FILE_LEVERS_CFG);
        if mode != 2 {
            fs::write(&dest_cfg, &old_cfg).unwrap();
        }
        let new_nat = synthetic_pe(&["fm27_hook_start", "fm27_hook_players_skipped_scope"]);
        let new_cs = b"NEW_LOADER";
        let new_cfg = LeverConfig::from_preset(fm27_tuner_core::BuiltinPreset::Gentle50).serialize();
        let specs = [
            DllSpec { file_name: FILE_NATIVE_DLL, bytes: &new_nat, role: DllRole::NativeHook },
            DllSpec { file_name: FILE_CSHARP_DLL, bytes: new_cs, role: DllRole::RequiredLoader },
        ];
        let target = DeployTarget {
            dest_dir: &plugin,
            dest_cfg: &dest_cfg,
            native_hook_name: FILE_NATIVE_DLL,
            cfg_text: &new_cfg,
            lang: Lang::En,
        };
        let mutated_cfg = dest_cfg.clone();
        let res = commit_coordinated_deploy(
            &target,
            Some(&specs),
            &[crate::packager::HookFeature::MatchScope],
            move |_| {
                match mode {
                    0 => { fs::write(&mutated_cfg, "# external edit\n").unwrap(); }
                    1 => { fs::remove_file(&mutated_cfg).unwrap(); }
                    _ => { fs::write(&mutated_cfg, "# created externally\n").unwrap(); }
                }
                Vec::new()
            },
            CommitFault::None,
        );
        assert!(res.is_err(), "mode {mode}");
        assert_eq!(fs::read(plugin.join(FILE_NATIVE_DLL)).unwrap(), old_nat, "mode {mode}");
        assert_eq!(fs::read(plugin.join(FILE_CSHARP_DLL)).unwrap(), old_cs, "mode {mode}");
        match mode {
            0 => assert_eq!(fs::read_to_string(&dest_cfg).unwrap(), "# external edit\n"),
            1 => assert!(!dest_cfg.exists()),
            _ => assert_eq!(fs::read_to_string(&dest_cfg).unwrap(), "# created externally\n"),
        }
    }

    for lang in Lang::ALL {
        let errs = [
            LeversReadError::Io { path: cfg_path.clone(), reason: "denied".into() },
            LeversReadError::InvalidUtf8 { path: cfg_path.clone() },
            LeversReadError::LoneCarriageReturn { path: cfg_path.clone() },
            LeversReadError::InvalidSyntax { path: cfg_path.clone(), first_error: "bad".into() },
        ];
        for err in &errs {
            let sw = err.folder_switch_warning(lang);
            assert!(!sw.contains("Balanced") && !sw.contains("預設方案") && !sw.contains("默认方案"), "{lang:?}: {sw}");
            for s in [err.startup_warning(lang), sw, err.refuse_overwrite_message(lang)] {
                if matches!(lang, Lang::ZhCn) {
                    assert!(!s.contains('「') && !s.contains('」') && !s.contains("模组"), "{s}");
                }
                if matches!(lang, Lang::En | Lang::Ko) {
                    assert!(!s.chars().any(|c| ('\u{4E00}'..='\u{9FFF}').contains(&c)), "{lang:?}: {s}");
                }
            }
        }
    }
}

#[cfg(windows)]
#[test]
fn f1_windows_delete_sharing_dll_locks_trigger_skipped_locked_or_incomplete_refusal() {
    use std::os::windows::fs::OpenOptionsExt;
    for lock_loader in [false, true] {
        let f = TempFixture::new("f1_share3");
        let plugin = f.game.join("BepInEx").join("plugins").join("FM27EngineTuner");
        fs::create_dir_all(&plugin).unwrap();
        let old_cs = b"OLD_LOADER";
        let old_nat = synthetic_pe(&["fm27_hook_start"]);
        let cs_path = plugin.join(FILE_CSHARP_DLL);
        let nat_path = plugin.join(FILE_NATIVE_DLL);
        fs::write(&cs_path, old_cs).unwrap();
        fs::write(&nat_path, &old_nat).unwrap();
        let locked_path = if lock_loader { &cs_path } else { &nat_path };
        let _lock = File::options().read(true).share_mode(3).open(locked_path).unwrap();

        let cfg = LeverConfig::balanced().serialize();
        let out = deploy_to_fm27_folder(&f.origin, &cfg, &f.game).unwrap();
        assert!(out.skipped_locked_dlls);
        assert!(!out.wrote_dlls);
        assert_eq!(fs::read(&cs_path).unwrap(), old_cs);
        assert_eq!(fs::read(&nat_path).unwrap(), old_nat);
        assert_eq!(fs::read_to_string(f.game.join(REL_LEVERS_CFG)).unwrap(), cfg);
    }

    let f_inc = TempFixture::new("f1_share3_inc");
    let plugin_inc = f_inc.game.join("BepInEx").join("plugins").join("FM27EngineTuner");
    fs::create_dir_all(&plugin_inc).unwrap();
    let old_nat = synthetic_pe(&["fm27_hook_start"]);
    let nat_path = plugin_inc.join(FILE_NATIVE_DLL);
    fs::write(&nat_path, &old_nat).unwrap();
    let _lock = File::options().read(true).share_mode(3).open(&nat_path).unwrap();
    assert!(deploy_to_fm27_folder(&f_inc.origin, &LeverConfig::balanced().serialize(), &f_inc.game).is_err());
    assert!(!plugin_inc.join(FILE_CSHARP_DLL).exists());
}

#[cfg(windows)]
#[test]
fn f2_windows_unreadable_newly_created_dll_during_rollback_reports_incomplete_recovery() {
    use crate::deploy_commit::check_fresh_rollback_failure_for_test;
    use std::os::windows::fs::OpenOptionsExt;
    let f = TempFixture::new("f2_win");
    let dst = f.root.join("new_hook.dll");
    let bytes = b"NEW_HOOK_BYTES";
    fs::write(&dst, bytes).unwrap();
    let _lock = File::options().read(true).share_mode(0).open(&dst).unwrap();
    let failures = check_fresh_rollback_failure_for_test(&dst, bytes).unwrap_err();
    assert_eq!(failures.len(), 1);
    assert_eq!(failures[0].0, dst);
}

#[cfg(windows)]
#[test]
fn c2_windows_read_denied_levers_is_not_treated_as_missing() {
    use std::os::windows::fs::OpenOptionsExt;
    let f = TempFixture::new("c2_win");
    let plugin = f.game.join("BepInEx").join("plugins").join("FM27EngineTuner");
    fs::create_dir_all(&plugin).unwrap();
    let cfg_path = plugin.join(FILE_LEVERS_CFG);
    let orig = LeverConfig::balanced().serialize();
    fs::write(&cfg_path, &orig).unwrap();
    let _lock = File::options().read(true).share_mode(0).open(&cfg_path).unwrap();

    let err = crate::levers_file::read_existing_levers(&cfg_path, Lang::En).unwrap_err();
    assert!(matches!(err, crate::levers_file::LeversReadError::Io { .. }));
    let res = deploy_to_fm27_folder(&f.origin, &orig, &f.game);
    assert!(res.is_err());
    assert!(!plugin.join(FILE_NATIVE_DLL).exists());
    assert!(!plugin.join(FILE_CSHARP_DLL).exists());
}
