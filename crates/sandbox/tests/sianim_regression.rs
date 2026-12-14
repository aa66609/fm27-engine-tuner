//! Regression suite covering converged Phase 1 `sianim` defects:
//! `[CM-02]` actions `1..=6` vanilla schemas & disk isolation,
//! `[CM-03]` malformed `.cat`/track/locomotion bounds hardening,
//! `[CM-04]` featured rule 21 tautology fix,
//! `[CM-05]` full TC->SC / fullwidth / Latin Extended-A search folding, and
//! `[CM-06]` 5-language `AnimClipMeta::ppm_hint_for(lang)` zero-cross-script checks.

use fm27_sandbox::patch::{
    ROOT_POS_DIR_FEATURE_INDEX, SchemaTier, builtin_vanilla_schema as patch_vanilla_schema,
    format_fm27_schema_json,
};
use fm27_sandbox::sianim::{
    AnimBankId, AnimCatalog, AnimSearchFilter, CatalogLoadStatus, PpmHintKind, TrackEntry,
    build_search_fold, builtin_vanilla_schema, decode_track, fold_trad_to_simp,
    load_vanilla_schemas, loco_ppm_hint, match_featured_pattern, matches_search_fold,
    pick_locomotion_windows,
};
use fm27_tuner_core::Lang;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

static SIANIM_REG_SEQ: AtomicU64 = AtomicU64::new(1);

const DEFAULT_STEAM_SIANIM_DIR: &str =
    "C:/Program Files (x86)/Steam/steamapps/common/Football Manager 27/shared/data/sianim";

fn live_sianim_dir() -> Option<PathBuf> {
    let dir = std::env::var_os("FM27_SIANIM_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(|| Path::new(DEFAULT_STEAM_SIANIM_DIR).to_path_buf());
    dir.is_dir().then_some(dir)
}

fn has_cjk_or_fullwidth(s: &str) -> bool {
    s.chars().any(|c| {
        ('\u{4E00}'..='\u{9FFF}').contains(&c)
            || ('\u{3000}'..='\u{303F}').contains(&c)
            || ('\u{FF00}'..='\u{FFEF}').contains(&c)
    })
}

fn assert_5lang_hint_clean<'a>(label: &str, f: impl Fn(Lang) -> &'a str) {
    for lang in Lang::ALL {
        let s = f(lang);
        assert!(!s.trim().is_empty(), "[{label}] empty {lang:?}");
        assert!(!s.contains("PMoh"), "[{label}] invalid trait code PMoh in {lang:?}: {s}");
        if matches!(lang, Lang::En | Lang::Ko) {
            assert!(!has_cjk_or_fullwidth(s), "[{label}] CJK/fullwidth in {lang:?}: {s}");
        }
    }
    let tw = f(Lang::ZhTw);
    for bad in fm27_tuner_core::vocab::ZH_TW_FORBIDDEN_SIMPLIFIED {
        assert!(!tw.contains(bad), "[{label}] simplified '{bad}' leaked in ZhTw: {tw}");
    }
    let cn = f(Lang::ZhCn);
    for ch in cn.chars() {
        assert_eq!(fold_trad_to_simp(ch), ch, "[{label}] traditional '{ch}' leaked in ZhCn: {cn}");
    }
}

#[test]
fn cm02_vanilla_schemas_cover_actions_1_to_6_and_isolate_patched_disk() {
    let expected_1_to_3 = [(1u32, 0.984_968), (2u32, 3.061_877), (3u32, 6.827_766)];
    for (aid, exp_rpd) in expected_1_to_3 {
        let sc = builtin_vanilla_schema(aid).expect("built-in kick schema");
        assert_eq!(sc.features.len(), 16);
        assert!(sc.fallback_cost_threshold.is_infinite(), "action {aid} must default to +inf");
        let rpd = sc.features[ROOT_POS_DIR_FEATURE_INDEX].weight;
        assert!((rpd - exp_rpd).abs() < 1e-3, "action {aid} RPD got={rpd} exp={exp_rpd}");
    }
    for aid in 4u32..=6 {
        let sc = builtin_vanilla_schema(aid).expect("built-in skill schema");
        assert_eq!(sc.features.len(), 16);
        assert!((sc.fallback_cost_threshold - 150.0).abs() < 1e-9);
    }

    let seq = SIANIM_REG_SEQ.fetch_add(1, Ordering::Relaxed);
    let tmp = std::env::temp_dir().join(format!("fm27_cm02_{}_{seq}", std::process::id()));
    let sdir = tmp.join("schemas");
    fs::create_dir_all(&sdir).expect("mkdir schemas");
    fs::write(
        sdir.join("kick.json"),
        r#"{"features":[{"name":"Ball Height","weight":1.0},{"name":"Ball Incoming Speed","weight":1.0},{"name":"Ball Incoming Direction","weight":1.0},{"name":"Ball Outgoing Speed","weight":1.0},{"name":"Ball Outgoing Direction","weight":1.0},{"name":"Ball Outgoing Elevation","weight":1.0},{"name":"Ball Outgoing Side Spin","weight":1.0},{"name":"Root Position Distance","weight":1.0},{"name":"Root Position Direction","weight":0.985},{"name":"Root Orientation","weight":1.0},{"name":"Root Incoming Speed","weight":1.0},{"name":"Root Incoming Direction","weight":1.0},{"name":"Root Incoming Angular Speed","weight":1.0},{"name":"Root Outgoing Speed","weight":1.0},{"name":"Root Outgoing Direction","weight":1.0},{"name":"Root Outgoing Angular Speed","weight":1.0}]}"#,
    )
    .expect("write kick.json");
    for tier in SchemaTier::ALL {
        let mut polluted = patch_vanilla_schema(tier);
        polluted.fallback_cost_threshold = 9999.0;
        polluted.features[ROOT_POS_DIR_FEATURE_INDEX].weight = 2.0;
        fs::write(sdir.join(tier.file_name()), format_fm27_schema_json(&polluted)).expect("write polluted");
    }

    let loaded = load_vanilla_schemas(Some(&tmp));
    let _ = fs::remove_dir_all(&tmp);
    assert_eq!(loaded.len(), 6);
    assert!(loaded[&1].fallback_cost_threshold.is_infinite());
    assert!((loaded[&1].features[ROOT_POS_DIR_FEATURE_INDEX].weight - 0.985).abs() < 1e-6);
    for (aid, tier) in [(4u32, SchemaTier::Basic), (5, SchemaTier::Flair), (6, SchemaTier::Rare)] {
        let want = patch_vanilla_schema(tier);
        assert!(
            (loaded[&aid].fallback_cost_threshold - 150.0).abs() < 1e-9,
            "action {aid} must ignore polluted live disk threshold"
        );
        assert!(
            (loaded[&aid].features[ROOT_POS_DIR_FEATURE_INDEX].weight - want.features[ROOT_POS_DIR_FEATURE_INDEX].weight).abs() < 1e-9,
            "action {aid} must ignore polluted live disk weights"
        );
    }
}

fn build_crafted_loco_record_with_short_tangents() -> Vec<u8> {
    let mut rec = Vec::new();
    let mut chan_data = Vec::new();
    chan_data.extend_from_slice(&[2u8, 8]);
    chan_data.extend_from_slice(&[6u8, 8]);
    chan_data.extend_from_slice(&0.0f32.to_le_bytes());
    chan_data.extend_from_slice(&10.0f32.to_le_bytes());
    chan_data.extend_from_slice(&[5u8, 8]);
    chan_data.extend_from_slice(&(-1.0f32).to_le_bytes());
    chan_data.extend_from_slice(&1.0f32.to_le_bytes());
    chan_data.extend_from_slice(&[0u8, 60, 120, 240]);
    chan_data.extend_from_slice(&[0u8, 0, 50, 50, 100, 100, 200, 200]);
    chan_data.extend_from_slice(&[128u8, 128, 128, 128]);
    let t8_off = rec.len() as u32;
    rec.extend_from_slice(&chan_data);

    let t91_off = rec.len() as u32;
    let mut raw91 = [0u8; 30];
    raw91[26..30].copy_from_slice(&240u32.to_le_bytes());
    rec.extend_from_slice(&raw91);

    let track_count: u8 = 92;
    for slot in 0..track_count as usize {
        if slot == 8 {
            rec.extend_from_slice(&4u32.to_le_bytes());
            rec.extend_from_slice(&t8_off.to_le_bytes());
            rec.push(3);
        } else if slot == 91 {
            rec.extend_from_slice(&1u32.to_le_bytes());
            rec.extend_from_slice(&t91_off.to_le_bytes());
            rec.push(1);
        } else {
            rec.extend_from_slice(&0u32.to_le_bytes());
            rec.extend_from_slice(&0u32.to_le_bytes());
            rec.push(0);
        }
    }
    rec.push(track_count);
    let total_sz = (rec.len() + 4) as u32;
    rec.extend_from_slice(&total_sz.to_le_bytes());
    rec
}

#[test]
fn cm03_malformed_tracks_and_short_loco_tangents_never_panic_or_oom() {
    let tr_one = TrackEntry { sample_count: 1, channels_offset: 0, channel_count: 1 };

    let bits64 = [5u8, 64, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0];
    assert!(decode_track(&bits64, 0, &tr_one).is_none());

    let bits33_uint = [2u8, 33, 0, 0, 0, 0, 0, 0];
    assert!(decode_track(&bits33_uint, 0, &tr_one).is_none());

    let bits33_float = [5u8, 33, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0];
    assert!(decode_track(&bits33_float, 0, &tr_one).is_none());

    let oom_buf = {
        let mut b = vec![0u8; 875];
        b[0] = 7;
        b[1] = 8;
        b
    };
    let tr_oom = TrackEntry { sample_count: u32::MAX, channels_offset: 0, channel_count: 1 };
    assert!(decode_track(&oom_buf, 0, &tr_oom).is_none());

    let truncated = [2u8, 8];
    assert!(decode_track(&truncated, 0, &tr_one).is_none());

    let rec = build_crafted_loco_record_with_short_tangents();
    let picked = pick_locomotion_windows(&rec, 0, rec.len(), false, AnimBankId::LocoMale, 0, &[]);
    assert!(!picked.windows.is_empty());
    assert!(picked.windows[0].end >= picked.windows[0].start);
}

#[test]
fn cm04_cm05_cm06_featured_rule21_search_fold_and_5lang_ppm_hints() {
    let mut claimed = [false; 33];
    assert!(!match_featured_pattern("male/actions/tackle/stand/block_left_01a", &mut claimed));
    assert!(!claimed[21]);
    assert!(match_featured_pattern("male/actions/tackle/stand/stand_tackle_front_01a", &mut claimed));
    assert!(claimed[21]);

    let fold = build_search_fold(&[
        "門將沒收",
        "主帥指揮",
        "魚躍抱球",
        "大力手榴彈",
        "Rainbow Flick",
        "Rabona Cross",
    ]);
    for q in ["没收", "主帅", "鱼跃抱球", "手榴弹", "ｒａｉｎｂｏｗ", "rabōna"] {
        assert!(matches_search_fold(&fold, q), "expected fold hit for '{q}'");
    }

    for hint in PpmHintKind::ALL {
        assert_5lang_hint_clean(&format!("{hint:?}"), |lang| hint.text(lang));
    }
    let loco_vals: Vec<String> = Lang::ALL.iter().map(|&l| loco_ppm_hint(3, 5.1, 30, l)).collect();
    assert_5lang_hint_clean("loco_ppm_hint", |lang| {
        let idx = Lang::ALL.iter().position(|&l| l == lang).expect("lang idx");
        &loco_vals[idx]
    });

    let Some(dir) = live_sianim_dir() else { return; };
    let cat = AnimCatalog::load_from_sianim_dir(&dir);
    assert_eq!(cat.status(), CatalogLoadStatus::Loaded);
    assert!(!cat.clip_meta("pack:5247").expect("pack:5247").is_featured);
    assert!(cat.clip_meta("pack:5267").expect("pack:5267").is_featured);
    for q in ["没收", "主帅", "鱼跃抱球", "手榴弹", "ｒａｉｎｂｏｗ", "rabōna"] {
        let hits = cat.search_and_filter(&AnimSearchFilter { query: q.to_string(), ..Default::default() });
        assert!(!hits.is_empty(), "live catalog search returned 0 hits for '{q}'");
    }
    for clip in cat.clips() {
        assert_5lang_hint_clean(&clip.key, |lang| clip.ppm_hint_for(lang));
    }
}
