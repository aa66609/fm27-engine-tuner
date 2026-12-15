use std::ffi::CStr;
use std::fs;
use std::path::PathBuf;
use std::sync::Mutex;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use fm27_tuner_core::{
    HeroFileError, HeroFileIoError, HeroFileIoStep, HeroMode, HeroSaltLockMode, Lang, LeverConfig,
    MatchScope, StarFlairMode, vocab,
};

use super::ops::{
    FingerprintStore, apply_op_for, hook_state_for, read_snapshot_for, replace_if_unchanged_for,
    resolve_targets_for, strings_json,
};
use super::{
    PANEL_API_VERSION, decode_input_utf8, fm27_panel_api_version, fm27_panel_apply_op,
    fm27_panel_free_string, fm27_panel_strings,
};
use crate::hot_reload::HotHeroConfig;
use crate::panel_codec::{HookRuntimeSnapshot, encode_hero_file_error};
use crate::panel_json::{JsonVal, parse_json};

static TEST_SEQ: AtomicU64 = AtomicU64::new(0);

fn temp_dir(tag: &str) -> PathBuf {
    let id = TEST_SEQ.fetch_add(1, Ordering::Relaxed);
    let dir = std::env::temp_dir().join(format!(
        "fm27_panel_api_{}_{}_{}",
        std::process::id(),
        id,
        tag
    ));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).expect("create temp dir");
    dir
}

fn parse_obj(raw: &str) -> std::collections::BTreeMap<String, JsonVal> {
    parse_json(raw)
        .unwrap_or_else(|e| panic!("invalid JSON: {e}\nraw={raw}"))
        .as_obj()
        .expect("root JSON object")
        .clone()
}

unsafe fn take_c_json(ptr: *mut std::ffi::c_char) -> String {
    assert!(!ptr.is_null(), "C API must never return null JSON");
    let s = unsafe { CStr::from_ptr(ptr) }
        .to_str()
        .expect("valid UTF-8 C string")
        .to_string();
    unsafe { fm27_panel_free_string(ptr) };
    s
}

#[test]
fn api_version_null_free_and_strings_export() {
    assert_eq!(unsafe { fm27_panel_api_version() }, PANEL_API_VERSION);
    assert_eq!(PANEL_API_VERSION, 1);
    unsafe { fm27_panel_free_string(std::ptr::null_mut()) };

    for (code, expected_lang) in [(0, "zh-TW"), (1, "zh-CN"), (2, "en"), (3, "ko"), (4, "ja"), (99, "en")] {
        let raw = unsafe { take_c_json(fm27_panel_strings(code)) };
        let obj = parse_obj(&raw);
        assert_eq!(obj["ok"].as_bool(), Some(true));
        assert_eq!(obj["lang"].as_str(), Some(expected_lang));
        let dict = obj["strings"].as_obj().expect("strings object");
        assert!(dict.len() >= 140, "expected full panel dictionary, got {}", dict.len());
        assert!(dict["panel.subtitle"].as_str().is_some());
    }
}

#[test]
fn c_abi_decode_bounds_and_null_guards() {
    assert!(unsafe { decode_input_utf8(std::ptr::null(), 10) }.is_err());
    assert!(unsafe { decode_input_utf8(b"{}".as_ptr(), 0) }.is_err());
    let oversized = vec![b' '; 256 * 1024 + 1];
    assert!(unsafe { decode_input_utf8(oversized.as_ptr(), oversized.len()) }.is_err());
    let bad_utf8 = [0xFFu8, 0xFE];
    assert!(unsafe { decode_input_utf8(bad_utf8.as_ptr(), bad_utf8.len()) }.is_err());

    let ok_slice = b"{\"op\":\"set_mode\",\"mode\":\"on\"}";
    assert_eq!(
        unsafe { decode_input_utf8(ok_slice.as_ptr(), ok_slice.len()) },
        Ok("{\"op\":\"set_mode\",\"mode\":\"on\"}")
    );

    let raw = unsafe { take_c_json(fm27_panel_apply_op(std::ptr::null(), 0, 2, 100)) };
    let obj = parse_obj(&raw);
    assert_eq!(obj["ok"].as_bool(), Some(false));
    let kind = obj["error_kind"].as_str().unwrap();
    assert!(matches!(kind, "not_ready" | "bad_request"));
}

#[test]
fn snapshot_states_and_fingerprint_store_dedup_and_eviction() {
    let dir = temp_dir("snapshot");
    let hero_path = dir.join("heroes.cfg");
    let store = Mutex::new(FingerprintStore::new());

    let m1 = parse_obj(&read_snapshot_for(&hero_path, Lang::En, &store));
    assert_eq!(m1["ok"].as_bool(), Some(true));
    assert_eq!(m1["state"].as_str(), Some("missing"));
    assert!(m1["config"].is_null());
    let fp_missing = m1["fingerprint_id"].as_u64().unwrap();

    let m2 = parse_obj(&read_snapshot_for(&hero_path, Lang::En, &store));
    assert_eq!(m2["fingerprint_id"].as_u64(), Some(fp_missing));

    fs::write(&hero_path, "hero_mode on\nhero_player 1001 showman\n").unwrap();
    let v1 = parse_obj(&read_snapshot_for(&hero_path, Lang::En, &store));
    assert_eq!(v1["state"].as_str(), Some("valid"));
    let fp_valid = v1["fingerprint_id"].as_u64().unwrap();
    assert_ne!(fp_valid, fp_missing);
    let cfg = v1["config"].as_obj().unwrap();
    assert_eq!(cfg["mode"].as_str(), Some("on"));
    assert_eq!(cfg["players"].as_arr().unwrap().len(), 1);

    fs::write(&hero_path, [0xFFu8, 0xFE, 0x00]).unwrap();
    let inv_utf8 = parse_obj(&read_snapshot_for(&hero_path, Lang::En, &store));
    assert_eq!(inv_utf8["state"].as_str(), Some("invalid"));
    assert_eq!(inv_utf8["invalid_kind"].as_str(), Some("not_utf8"));

    fs::write(&hero_path, "hero_mode on\rhero_player 1001 showman\n").unwrap();
    let inv_cr = parse_obj(&read_snapshot_for(&hero_path, Lang::En, &store));
    assert_eq!(inv_cr["state"].as_str(), Some("invalid"));
    assert_eq!(inv_cr["invalid_kind"].as_str(), Some("lone_cr"));

    fs::write(&hero_path, "hero_mode bogus_mode\n").unwrap();
    let inv_parse_en = parse_obj(&read_snapshot_for(&hero_path, Lang::En, &store));
    assert_eq!(inv_parse_en["state"].as_str(), Some("invalid"));
    assert_eq!(inv_parse_en["invalid_kind"].as_str(), Some("parse"));
    assert!(inv_parse_en["first_error"].as_str().unwrap().contains("line 1"));

    let inv_parse_zh = parse_obj(&read_snapshot_for(&hero_path, Lang::ZhTw, &store));
    assert!(inv_parse_zh["first_error"].as_str().unwrap().contains("第 1 行"));

    let mut evict_ids = Vec::new();
    for i in 0..70u32 {
        fs::write(&hero_path, format!("hero_mode on\nhero_player {} showman\n", 2000 + i)).unwrap();
        let snap = parse_obj(&read_snapshot_for(&hero_path, Lang::En, &store));
        evict_ids.push(snap["fingerprint_id"].as_u64().unwrap());
    }
    let guard = store.lock().unwrap();
    assert!(guard.get(fp_missing, &hero_path).is_none());
    assert!(guard.get(evict_ids[0], &hero_path).is_none());
    assert!(guard.get(*evict_ids.last().unwrap(), &hero_path).is_some());
    drop(guard);

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn apply_op_immediate_hot_install_and_error_kinds() {
    let dir = temp_dir("apply_op");
    let hero_path = dir.join("heroes.cfg");
    let (hot, _) = HotHeroConfig::load_initial_with_interval(
        hero_path.clone(),
        Duration::from_secs(3600),
        None,
    );
    let timeout = Duration::from_secs(2);

    let r1 = parse_obj(&apply_op_for(
        &hero_path,
        Some(&hot),
        r#"{"op":"set_preset","uid":1001,"preset":"showman","note":"AAA","create_mode":"observe"}"#,
        Lang::En,
        timeout,
    ));
    assert_eq!(r1["ok"].as_bool(), Some(true));
    assert_eq!(r1["created"].as_bool(), Some(true));
    assert_eq!(r1["changed"].as_bool(), Some(true));
    let st1 = hot.status();
    assert_eq!(st1.mode, HeroMode::Observe);
    assert_eq!(st1.player_count, 1);
    assert!(!st1.stale_invalid);
    assert_eq!(hot.get_active().players[0].note.as_deref(), Some("AAA"));

    let r2 = parse_obj(&apply_op_for(
        &hero_path,
        Some(&hot),
        r#"{"op":"set_preset","uid":1001,"preset":"showman","note":"BBB"}"#,
        Lang::En,
        timeout,
    ));
    assert_eq!(r2["ok"].as_bool(), Some(true));
    assert_eq!(r2["changed"].as_bool(), Some(true));
    assert_eq!(hot.get_active().players[0].note.as_deref(), Some("BBB"));

    let r3 = parse_obj(&apply_op_for(
        &hero_path,
        Some(&hot),
        r#"{"op":"set_mode","mode":"on"}"#,
        Lang::En,
        timeout,
    ));
    assert_eq!(r3["ok"].as_bool(), Some(true));
    assert_eq!(hot.status().mode, HeroMode::On);

    let r_reserved = parse_obj(&apply_op_for(
        &hero_path,
        Some(&hot),
        r#"{"op":"set_preset","uid":0,"preset":"showman"}"#,
        Lang::En,
        timeout,
    ));
    assert_eq!(r_reserved["ok"].as_bool(), Some(false));
    assert_eq!(r_reserved["error_kind"].as_str(), Some("reserved_uid"));
    assert_eq!(r_reserved["uid"].as_u64(), Some(0));

    let r_bad = parse_obj(&apply_op_for(
        &hero_path,
        Some(&hot),
        r#"{"op":"unknown_op"}"#,
        Lang::En,
        timeout,
    ));
    assert_eq!(r_bad["ok"].as_bool(), Some(false));
    assert_eq!(r_bad["error_kind"].as_str(), Some("bad_request"));

    let r_rm = parse_obj(&apply_op_for(
        &hero_path,
        Some(&hot),
        r#"{"op":"remove","uid":1001}"#,
        Lang::En,
        timeout,
    ));
    assert_eq!(r_rm["ok"].as_bool(), Some(true));
    assert_eq!(r_rm["changed"].as_bool(), Some(true));
    assert_eq!(hot.status().player_count, 0);

    let mut full_cfg = String::from("hero_mode on\n");
    for i in 1..=64u32 {
        full_cfg.push_str(&format!("hero_player {} steady\n", 5000 + i));
    }
    fs::write(&hero_path, full_cfg).unwrap();
    let r_full = parse_obj(&apply_op_for(
        &hero_path,
        Some(&hot),
        r#"{"op":"set_preset","uid":9999,"preset":"showman"}"#,
        Lang::En,
        timeout,
    ));
    assert_eq!(r_full["ok"].as_bool(), Some(false));
    assert_eq!(r_full["error_kind"].as_str(), Some("full"));

    fs::write(&hero_path, "not_a_valid_directive 123\n").unwrap();
    let r_inv = parse_obj(&apply_op_for(
        &hero_path,
        Some(&hot),
        r#"{"op":"set_mode","mode":"on"}"#,
        Lang::En,
        timeout,
    ));
    assert_eq!(r_inv["ok"].as_bool(), Some(false));
    assert_eq!(r_inv["error_kind"].as_str(), Some("existing_invalid"));
    assert_eq!(r_inv["invalid_kind"].as_str(), Some("parse"));

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn replace_if_unchanged_edit_a_overrides_conflict_and_validation() {
    let dir = temp_dir("replace");
    let hero_path = dir.join("heroes.cfg");
    let store = Mutex::new(FingerprintStore::new());
    let (hot, _) = HotHeroConfig::load_initial_with_interval(
        hero_path.clone(),
        Duration::from_secs(3600),
        None,
    );
    let timeout = Duration::from_secs(2);

    let snap0 = parse_obj(&read_snapshot_for(&hero_path, Lang::En, &store));
    let fp0 = snap0["fingerprint_id"].as_u64().unwrap();

    let cfg_json = r#"{
        "mode": "on",
        "players": [
            {
                "uid": 2002,
                "preset": "showman",
                "archetype": "default",
                "allow_gk": false,
                "carry": true,
                "raw_flair_override": 99,
                "flair_band_override": [90, 104],
                "drib_floor_override": 28,
                "ft_floor_override": 12,
                "salt_lock_override": "on_ball_mod3",
                "rare_prob_override": 80,
                "zone_mask_override": 7,
                "ppm_override": null,
                "note": "Messi #10"
            }
        ]
    }"#;

    let res = parse_obj(&replace_if_unchanged_for(
        &hero_path,
        Some(&hot),
        fp0,
        cfg_json,
        Lang::En,
        timeout,
        &store,
    ));
    assert_eq!(res["ok"].as_bool(), Some(true), "unexpected error: {res:?}");
    assert_eq!(res["created"].as_bool(), Some(true));
    assert_eq!(res["changed"].as_bool(), Some(true));

    let active = hot.get_active();
    assert_eq!(active.mode, HeroMode::On);
    assert_eq!(active.players.len(), 1);
    let p = &active.players[0];
    assert_eq!(p.uid, 2002);
    assert!(p.carry);
    assert_eq!(p.raw_flair_override, Some(99));
    assert_eq!(p.flair_band_override, Some((90, 104)));
    assert_eq!(p.drib_floor_override, Some(28));
    assert_eq!(p.ft_floor_override, Some(12));
    assert_eq!(p.salt_lock_override, Some(HeroSaltLockMode::OnBallMod3));
    assert_eq!(p.rare_prob_override, Some(80));
    assert_eq!(p.zone_mask_override, Some(7));
    assert_eq!(p.note.as_deref(), Some("Messi #10"));

    let conflict_stale = parse_obj(&replace_if_unchanged_for(
        &hero_path,
        Some(&hot),
        fp0,
        cfg_json,
        Lang::En,
        timeout,
        &store,
    ));
    assert_eq!(conflict_stale["ok"].as_bool(), Some(false));
    assert_eq!(conflict_stale["error_kind"].as_str(), Some("conflict"));

    let conflict_unknown = parse_obj(&replace_if_unchanged_for(
        &hero_path,
        Some(&hot),
        999_999,
        cfg_json,
        Lang::En,
        timeout,
        &store,
    ));
    assert_eq!(conflict_unknown["ok"].as_bool(), Some(false));
    assert_eq!(conflict_unknown["error_kind"].as_str(), Some("conflict"));

    let snap1 = parse_obj(&read_snapshot_for(&hero_path, Lang::En, &store));
    let fp1 = snap1["fingerprint_id"].as_u64().unwrap();
    let bad_band = r#"{
        "mode": "on",
        "players": [{"uid": 2002, "preset": "showman", "flair_band_override": [100, 120]}]
    }"#;
    let rejected = parse_obj(&replace_if_unchanged_for(
        &hero_path,
        Some(&hot),
        fp1,
        bad_band,
        Lang::En,
        timeout,
        &store,
    ));
    assert_eq!(rejected["ok"].as_bool(), Some(false));
    assert_eq!(rejected["error_kind"].as_str(), Some("rejected"));
    assert!(rejected["first_error"].as_str().is_some());

    let bad_ppm = r#"{
        "mode": "on",
        "players": [{"uid": 2002, "preset": "overload", "ppm_override": 1}]
    }"#;
    let ppm_err = parse_obj(&replace_if_unchanged_for(
        &hero_path,
        Some(&hot),
        fp1,
        bad_ppm,
        Lang::En,
        timeout,
        &store,
    ));
    assert_eq!(ppm_err["ok"].as_bool(), Some(false));
    assert_eq!(ppm_err["error_kind"].as_str(), Some("bad_request"));

    let dir_b = temp_dir("replace_other_path");
    let hero_path_b = dir_b.join("heroes.cfg");
    fs::copy(&hero_path, &hero_path_b).unwrap();
    let cross_path = parse_obj(&replace_if_unchanged_for(
        &hero_path_b,
        None,
        fp1,
        r#"{"mode":"off","players":[]}"#,
        Lang::En,
        timeout,
        &store,
    ));
    assert_eq!(cross_path["ok"].as_bool(), Some(false));
    assert_eq!(cross_path["error_kind"].as_str(), Some("conflict"));
    let _ = fs::remove_dir_all(&dir_b);

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn resolve_targets_projects_bands_clutch_and_safe_caps() {
    let dir = temp_dir("targets");
    let hero_path = dir.join("heroes.cfg");

    let missing = parse_obj(&resolve_targets_for(&hero_path, Lang::En));
    assert_eq!(missing["ok"].as_bool(), Some(true));
    assert_eq!(missing["state"].as_str(), Some("missing"));
    assert_eq!(missing["players"].as_arr().unwrap().len(), 0);

    let cfg_text = "\
hero_mode observe
hero_player 101 steady
hero_player 102 overload flair=102..105 rare=90 carry=on
hero_player 103 showman rare=98
";
    fs::write(&hero_path, cfg_text).unwrap();
    let valid = parse_obj(&resolve_targets_for(&hero_path, Lang::En));
    assert_eq!(valid["ok"].as_bool(), Some(true));
    assert_eq!(valid["state"].as_str(), Some("valid"));
    assert_eq!(valid["mode"].as_str(), Some("observe"));
    let players = valid["players"].as_arr().unwrap();
    assert_eq!(players.len(), 3);

    let p1 = players[0].as_obj().unwrap();
    assert_eq!(p1["uid"].as_u64(), Some(101));
    assert_eq!(p1["custom_count"].as_u64(), Some(0));
    assert_eq!(p1["flair_min"].as_i64(), Some(64));
    assert_eq!(p1["flair_max"].as_i64(), Some(80));
    assert_eq!(p1["clutch_flair_min"].as_i64(), Some(69));
    assert_eq!(p1["clutch_flair_max"].as_i64(), Some(85));
    assert_eq!(p1["rare_prob_pct"].as_u64(), Some(33));
    assert_eq!(p1["clutch_rare_prob_pct"].as_u64(), Some(48));

    let p2 = players[1].as_obj().unwrap();
    assert_eq!(p2["uid"].as_u64(), Some(102));
    assert_eq!(p2["custom_count"].as_u64(), Some(3));
    assert_eq!(p2["flair_min"].as_i64(), Some(102));
    assert_eq!(p2["flair_max"].as_i64(), Some(105));
    assert_eq!(p2["clutch_flair_min"].as_i64(), Some(105));
    assert_eq!(p2["clutch_flair_max"].as_i64(), Some(105));
    assert_eq!(p2["rare_prob_pct"].as_u64(), Some(90));
    assert_eq!(p2["clutch_rare_prob_pct"].as_u64(), Some(95));
    assert_eq!(p2["carry"].as_bool(), Some(true));

    let p3 = players[2].as_obj().unwrap();
    assert_eq!(p3["rare_prob_pct"].as_u64(), Some(98));
    assert_eq!(p3["clutch_rare_prob_pct"].as_u64(), Some(98));

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn hook_state_reports_disabled_when_vt20_installed_without_extended_layout() {
    let mut levers = LeverConfig::balanced();
    levers.star_flair.mode = StarFlairMode::PressingOnly;
    levers.star_flair.t1.min_ca = 149;
    levers.scope = MatchScope::WatchedOnly;

    for (hooks, hook_disabled, ext_supported, expected_disabled) in [
        ((false, false, false), false, false, false), // Startup before vtable[20]
        ((true, false, false), false, false, true),   // Unsupported layout
        ((true, true, true), false, true, false),     // Supported layout
        ((true, true, true), true, true, true),       // Explicitly disabled
    ] {
        let rt = super::snapshot_for_panel(true, 0, hook_disabled, hooks, ext_supported);
        let state = parse_obj(&hook_state_for(rt, None, Some(&levers), Lang::ZhTw));
        assert_eq!(state["disabled"].as_bool(), Some(expected_disabled), "{rt:?}");
        let installed = state["hooks"].as_obj().unwrap();
        assert_eq!(installed["vtable20"].as_bool(), Some(hooks.0));
        assert_eq!(installed["pressing"].as_bool(), Some(hooks.1));
        assert_eq!(installed["commentary"].as_bool(), Some(hooks.2));

        let sb = state["star_boost"].as_obj().unwrap();
        assert_eq!(sb["enabled"].as_bool(), Some(!expected_disabled), "{rt:?}");
        for tier in ["t1", "t2", "t3"] {
            let rule = sb[tier].as_obj().unwrap();
            assert_eq!(rule["active"].as_bool(), Some(!expected_disabled), "{tier}: {rt:?}");
        }
        assert_eq!(sb["mode"].as_str(), Some("pressing"));
        assert_eq!(
            sb["mode_label"].as_str(),
            vocab::star_flair_mode_name(StarFlairMode::BeyondCap, Lang::ZhTw)
        );
        assert_eq!(sb["scope"].as_str(), Some("watched_only"));
        assert_eq!(
            sb["scope_label"].as_str(),
            Some(vocab::match_scope_name(MatchScope::WatchedOnly, Lang::ZhTw))
        );
        assert_eq!(sb["t1"].as_obj().unwrap()["min_ca"].as_u64(), Some(149));
    }
}

#[test]
fn hook_state_and_force_reload_stale_invalid_lifecycle() {
    let dir = temp_dir("reload_state");
    let hero_path = dir.join("heroes.cfg");
    fs::write(&hero_path, "hero_mode on\nhero_player 77 showman\n").unwrap();
    let (hot, summary) = HotHeroConfig::load_initial_with_interval(
        hero_path.clone(),
        Duration::from_secs(3600),
        None,
    );
    assert!(!summary.had_parse_error);
    assert!(!hot.status().stale_invalid);

    fs::write(&hero_path, "hero_mode broken\n").unwrap();
    assert!(hot.force_reload_now().is_err());
    let st_err = hot.status();
    assert!(st_err.stale_invalid);
    assert_eq!(st_err.mode, HeroMode::On);
    assert_eq!(st_err.player_count, 1);

    let mut levers = LeverConfig::balanced();
    levers.star_flair.mode = StarFlairMode::PressingOnly;
    levers.star_flair.t1.min_ca = 149;
    levers.star_flair.t3.live_eff_flair = 93;
    levers.scope = MatchScope::WatchedOnly;
    let rt = HookRuntimeSnapshot {
        api_version: PANEL_API_VERSION,
        started: true,
        start_code: 0,
        disabled: false,
        hooks: (true, true, true),
    };
    let hs_json = parse_obj(&hook_state_for(rt, Some(&st_err), Some(&levers), Lang::ZhTw));
    assert_eq!(hs_json["ok"].as_bool(), Some(true));
    assert_eq!(hs_json["started"].as_bool(), Some(true));
    assert_eq!(hs_json["hero_loaded"].as_obj().unwrap()["stale_invalid"].as_bool(), Some(true));
    let sb = hs_json["star_boost"].as_obj().unwrap();
    assert_eq!(sb["mode"].as_str(), Some("pressing"));
    assert_eq!(
        sb["mode_label"].as_str(),
        vocab::star_flair_mode_name(StarFlairMode::BeyondCap, Lang::ZhTw)
    );
    assert_eq!(sb["scope"].as_str(), Some("watched_only"));
    assert_eq!(
        sb["scope_label"].as_str(),
        Some(vocab::match_scope_name(MatchScope::WatchedOnly, Lang::ZhTw))
    );
    let t1 = sb["t1"].as_obj().expect("star_boost.t1");
    let t2 = sb["t2"].as_obj().expect("star_boost.t2");
    let t3 = sb["t3"].as_obj().expect("star_boost.t3");
    assert_eq!(t1["active"].as_bool(), Some(true));
    assert_eq!(t1["min_ca"].as_u64(), Some(149));
    assert_eq!(t2["active"].as_bool(), Some(true));
    assert_eq!(t3["active"].as_bool(), Some(true));
    assert_eq!(t3["live_eff_flair"].as_i64(), Some(93));
    assert_eq!(
        t3["label"].as_str(),
        vocab::star_tier_label(fm27_tuner_core::StarTier::T3, Lang::ZhTw)
    );

    fs::write(&hero_path, "hero_mode on\rhero_player 77 showman\n").unwrap();
    assert!(hot.force_reload_now().is_err());
    assert!(hot.status().stale_invalid);

    fs::remove_file(&hero_path).unwrap();
    assert!(hot.force_reload_now().is_ok());
    let st_missing = hot.status();
    assert!(!st_missing.stale_invalid);
    assert_eq!(st_missing.mode, HeroMode::Off);
    assert_eq!(st_missing.player_count, 0);

    let s_json = parse_obj(&strings_json(Lang::ZhCn));
    assert_eq!(s_json["lang"].as_str(), Some("zh-CN"));

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn encodes_all_hero_file_error_variants() {
    let busy = parse_obj(&encode_hero_file_error(&HeroFileError::Busy, Lang::En));
    assert_eq!(busy["ok"].as_bool(), Some(false));
    assert_eq!(busy["error_kind"].as_str(), Some("busy"));
    assert!(!busy["message"].as_str().unwrap().is_empty());

    let cdw = parse_obj(&encode_hero_file_error(&HeroFileError::ChangedDuringWrite, Lang::ZhTw));
    assert_eq!(cdw["error_kind"].as_str(), Some("changed_during_write"));
    assert!(!cdw["message"].as_str().unwrap().is_empty());

    let io_ro = parse_obj(&encode_hero_file_error(
        &HeroFileError::Io(HeroFileIoError {
            step: HeroFileIoStep::TargetReadOnly,
            kind: std::io::ErrorKind::PermissionDenied,
            os_code: Some(5),
        }),
        Lang::En,
    ));
    assert_eq!(io_ro["error_kind"].as_str(), Some("io"));
    assert_eq!(io_ro["io_step"].as_str(), Some("target_read_only"));
    assert_eq!(io_ro["os_code"].as_i64(), Some(5));
}

#[test]
fn hot_reload_polling_matches_hero_file_on_lone_cr_non_utf8_delete_and_force_reload() {
    let dir = temp_dir("hot_parity");
    let hero_path = dir.join("heroes.cfg");

    fs::write(&hero_path, "# header\rhero_mode on\rhero_player 77 showman\r").unwrap();
    let (hot_cr_start, sum_cr) = HotHeroConfig::load_initial_with_interval(
        hero_path.clone(),
        Duration::ZERO,
        None,
    );
    assert!(sum_cr.had_parse_error);
    assert!(hot_cr_start.status().stale_invalid);
    fs::remove_file(&hero_path).unwrap();
    let _ = hot_cr_start.get_active();
    assert!(!hot_cr_start.status().stale_invalid);

    fs::write(&hero_path, [0xFFu8, 0xFE, 0x00]).unwrap();
    let (hot_utf8_start, sum_utf8) = HotHeroConfig::load_initial_with_interval(
        hero_path.clone(),
        Duration::ZERO,
        None,
    );
    assert!(sum_utf8.had_parse_error);
    assert!(hot_utf8_start.status().stale_invalid);
    fs::remove_file(&hero_path).unwrap();
    let _ = hot_utf8_start.get_active();
    assert!(!hot_utf8_start.status().stale_invalid);

    fs::write(&hero_path, "hero_mode on\nhero_player 77 showman\n").unwrap();
    let (hot, sum_ok) = HotHeroConfig::load_initial_with_interval(
        hero_path.clone(),
        Duration::ZERO,
        None,
    );
    assert!(!sum_ok.had_parse_error);
    assert_eq!(hot.status().mode, HeroMode::On);
    assert_eq!(hot.status().player_count, 1);

    std::thread::sleep(Duration::from_millis(35));
    fs::write(&hero_path, "# header\rhero_mode on\rhero_player 77 showman\r").unwrap();
    let after_cr = hot.get_active();
    assert_eq!(after_cr.mode, HeroMode::On);
    assert_eq!(after_cr.players.len(), 1);
    assert!(hot.status().stale_invalid);

    std::thread::sleep(Duration::from_millis(35));
    fs::write(&hero_path, [0xFFu8, 0xFE, 0x01]).unwrap();
    let after_utf8 = hot.get_active();
    assert_eq!(after_utf8.mode, HeroMode::On);
    assert_eq!(after_utf8.players.len(), 1);
    assert!(hot.status().stale_invalid);

    std::thread::sleep(Duration::from_millis(35));
    fs::write(&hero_path, "hero_mode observe\nhero_player 77 showman\nhero_player 88 steady\n").unwrap();
    assert!(hot.force_reload_now().is_ok());
    assert_eq!(hot.status().mode, HeroMode::Observe);
    assert_eq!(hot.status().player_count, 2);
    assert!(!hot.status().stale_invalid);

    fs::write(&hero_path, "hero_mode off\n").unwrap();
    let converged = hot.get_active();
    assert_eq!(converged.mode, HeroMode::Off);
    assert_eq!(converged.players.len(), 0);
    assert!(!hot.status().stale_invalid);

    let _ = fs::remove_dir_all(&dir);
}

#[cfg(windows)]
#[test]
fn transient_sharing_violation_during_force_reload_clears_cache_and_recovers_on_next_poll() {
    use std::os::windows::fs::OpenOptionsExt;

    let dir = temp_dir("share_violation");
    let hero_path = dir.join("heroes.cfg");
    fs::write(&hero_path, "hero_mode on\nhero_player 77 showman\n").unwrap();
    let (hot, _) = HotHeroConfig::load_initial_with_interval(
        hero_path.clone(),
        Duration::ZERO,
        None,
    );
    assert_eq!(hot.status().player_count, 1);
    assert!(!hot.status().stale_invalid);

    {
        let _exclusive = fs::OpenOptions::new()
            .read(true)
            .share_mode(0)
            .open(&hero_path)
            .expect("lock file exclusively");
        assert!(hot.force_reload_now().is_err());
        assert!(hot.status().stale_invalid);
    }

    let recovered = hot.get_active();
    assert_eq!(recovered.mode, HeroMode::On);
    assert_eq!(recovered.players.len(), 1);
    assert!(!hot.status().stale_invalid);

    let _ = fs::remove_dir_all(&dir);
}
