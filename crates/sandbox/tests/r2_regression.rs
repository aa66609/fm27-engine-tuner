//! Deterministic Round 2 Phase 1 regression tests covering converged fixes
//! `[CM2-01]` through `[CM2-07]` across `fm27_sandbox::{sianim, pose, sim}`.

use fm27_sandbox::patch::{PassSkillTarget, SianimPatchConfig};
use fm27_sandbox::pose::{eval_spline_scalar, wrap_angle_pi};
use fm27_sandbox::sianim::{
    AnimCatalog, CatalogLoadStatus, ChannelData, DecodedTrack, slice_spline_track,
};
use fm27_sandbox::sim::{
    DuelRequest, Pcg32, PlayerEvalInput, PlayerGender, SandboxEngine, SandboxHeroEvalTarget,
    SandboxWhatIfOverrides, SimRequest, generate_match_query, player_preset_by_id,
    resolve_player_state, scenario_preset_by_id, wrap_pi,
};
use fm27_tuner_core::hero_mode::{
    HeroArchetype, HeroConfig, HeroMode, HeroPlayerEntry, HeroPresetKind,
};
use fm27_tuner_core::{BuiltinPreset, Lang, LeverConfig, RemapRule};
use std::f64::consts::PI;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Instant;

static R2_SEQ: AtomicU64 = AtomicU64::new(1);

const DEFAULT_STEAM_SIANIM_DIR: &str =
    "C:/Program Files (x86)/Steam/steamapps/common/Football Manager 27/shared/data/sianim";

fn live_sianim_dir() -> Option<PathBuf> {
    let dir = std::env::var_os("FM27_SIANIM_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(|| Path::new(DEFAULT_STEAM_SIANIM_DIR).to_path_buf());
    dir.is_dir().then_some(dir)
}

#[test]
fn cm2_01_tackler_slot_and_gate_chain_divergence_invariant() {
    let synth = SandboxEngine::new_synthetic();
    let pocket = scenario_preset_by_id("1v3_danger_pocket", Lang::En).scenario;
    let avg_p = player_preset_by_id("avg", Lang::En).profile;
    let low_p = player_preset_by_id("low_ability_hero", Lang::En).profile;
    let no_hero = SandboxHeroEvalTarget::default();
    let empty_patch = SianimPatchConfig::default();

    let mut bal_str = LeverConfig::from_preset(BuiltinPreset::VanillaOff);
    bal_str.ensure_channel(57).remap = Some(RemapRule { a: 1.0, b: 45.0, lo: 1, hi: 100 });
    bal_str.ensure_channel(51).remap = Some(RemapRule { a: 1.0, b: 45.0, lo: 1, hi: 100 });
    let d92 = synth.generate_duel(&DuelRequest {
        profile: &avg_p, scenario: &pocket, tuned_levers: &bal_str, tuned_hero: None,
        hero_target: &no_hero, patch_cfg: &empty_patch, is_watched_match: true, lang: Lang::En,
    }, 92);
    assert_ne!(d92.vanilla.tackler_slot, d92.tuned.tackler_slot, "seed=92 tackler_slot transfer");
    assert!(d92.divergent, "seed=92 must be divergent");
    assert_eq!(d92.gate_chain.first_divergent_gate, Some(1));

    let balanced = LeverConfig::from_preset(BuiltinPreset::Balanced);
    let d5142 = synth.generate_duel(&DuelRequest {
        profile: &low_p, scenario: &pocket, tuned_levers: &balanced, tuned_hero: None,
        hero_target: &no_hero, patch_cfg: &empty_patch, is_watched_match: true, lang: Lang::En,
    }, 5142);
    assert_ne!(d5142.vanilla.tackler_slot, d5142.tuned.tackler_slot, "seed=5142 tackler_slot transfer");
    assert!(d5142.divergent, "seed=5142 synthetic must be divergent");
    assert_eq!(d5142.gate_chain.first_divergent_gate, Some(1));

    for seed in 1u32..=1024 {
        let d = synth.generate_duel(&DuelRequest {
            profile: &avg_p, scenario: &pocket, tuned_levers: &bal_str, tuned_hero: None,
            hero_target: &no_hero, patch_cfg: &empty_patch, is_watched_match: true, lang: Lang::En,
        }, seed);
        assert_eq!(d.divergent, d.gate_chain.first_divergent_gate.is_some(), "seed={seed}");
    }

    let Some(dir) = live_sianim_dir() else { return; };
    let cat = AnimCatalog::load_from_sianim_dir(&dir);
    let live = SandboxEngine::from_catalog(Some(&cat));
    let d5142_live = live.generate_duel(&DuelRequest {
        profile: &low_p, scenario: &pocket, tuned_levers: &balanced, tuned_hero: None,
        hero_target: &no_hero, patch_cfg: &empty_patch, is_watched_match: true, lang: Lang::En,
    }, 5142);
    assert_ne!(d5142_live.vanilla.tackler_slot, d5142_live.tuned.tackler_slot);
    assert!(d5142_live.divergent, "seed=5142 live must be divergent");
    assert_eq!(d5142_live.gate_chain.first_divergent_gate, Some(1));
}

#[test]
fn cm2_02_clip_4716_kick_target_fast_detailed_and_mc_parity() {
    let synth = SandboxEngine::new_synthetic();
    let profile = player_preset_by_id("superstar", Lang::En).profile;
    let scenario = scenario_preset_by_id("1v1_wing_cut", Lang::En).scenario;
    let van_levers = LeverConfig::from_preset(BuiltinPreset::VanillaOff);
    let no_hero = SandboxHeroEvalTarget::default();
    let patch = SianimPatchConfig {
        enabled_hidden_ids: vec![4716],
        pass_skill_target: PassSkillTarget::Kick,
        ..Default::default()
    };

    let duel = synth.find_divergent_duel(&DuelRequest {
        profile: &profile, scenario: &scenario, tuned_levers: &van_levers, tuned_hero: None,
        hero_target: &no_hero, patch_cfg: &patch, is_watched_match: true, lang: Lang::En,
    }, 1, 64);
    assert!(duel.divergent, "#4716 Kick target must find synthetic divergent duel");
    assert_eq!(duel.gate_chain.first_divergent_gate, Some(4));

    let sim = synth.run_simulation(&SimRequest {
        profile: &profile, scenario: &scenario, tuned_levers: &van_levers, tuned_hero: None,
        hero_target: &no_hero, patch_cfg: &patch, is_watched_match: true, trials: 1_000, lang: Lang::En,
    });
    assert!(
        sim.single_duel_divergence_pct > 0.0,
        "expected MC divergence > 0% for #4716 Kick target, got {}",
        sim.single_duel_divergence_pct
    );

    let Some(dir) = live_sianim_dir() else { return; };
    let cat = AnimCatalog::load_from_sianim_dir(&dir);
    let live = SandboxEngine::from_catalog(Some(&cat));
    let live_duel = live.find_divergent_duel(&DuelRequest {
        profile: &profile, scenario: &scenario, tuned_levers: &van_levers, tuned_hero: None,
        hero_target: &no_hero, patch_cfg: &patch, is_watched_match: true, lang: Lang::En,
    }, 595, 16);
    assert!(live_duel.divergent, "#4716 Kick target live scan must find divergent duel");
    assert_eq!(live_duel.seed, 596, "expected live #4716 Kick divergence at seed 596");
}

#[test]
fn cm2_03_what_if_default_archetype_clears_listed_uid_samba_ppms() {
    let mut profile = player_preset_by_id("low_ability_hero", Lang::En).profile;
    profile.uid = Some(424_242);
    profile.ppm_mask = 0;

    let mut entry = HeroPlayerEntry::new(424_242, HeroPresetKind::Steady);
    entry.archetype = HeroArchetype::Samba;
    let mut hero = HeroConfig { mode: HeroMode::On, ..HeroConfig::default() };
    hero.players.push(entry);

    let base_target = SandboxHeroEvalTarget {
        apply_to_sandbox_player: true,
        selected_uid: Some(424_242),
        ..Default::default()
    };
    let base_levers = LeverConfig::from_preset(BuiltinPreset::VanillaOff);
    let base_st = resolve_player_state(&PlayerEvalInput {
        profile: &profile, levers: &base_levers, hero: Some(&hero),
        hero_target: &base_target, is_watched_match: true,
    });
    assert_ne!(base_st.ppm, 0, "baseline Samba archetype must grant PPMs");

    let what_if = SandboxWhatIfOverrides {
        hero_archetype: Some(HeroArchetype::Default),
        ..Default::default()
    };
    let (eff_l, eff_h, eff_t) = what_if.resolve_effective(&base_levers, &hero, &base_target);
    let st = resolve_player_state(&PlayerEvalInput {
        profile: &profile, levers: &eff_l, hero: Some(&eff_h),
        hero_target: &eff_t, is_watched_match: true,
    });
    assert!(st.hero_mode_applied);
    assert_eq!(st.ppm, 0, "HeroArchetype::Default override must restore Steady default ppm=0");
}

fn build_record_u32_times(times: &[u32], total_frames: u32, with_kick_slot88: bool) -> Vec<u8> {
    let sc = times.len();
    let mut rec = Vec::new();
    let t8_off = rec.len() as u32;
    rec.extend_from_slice(&[4u8, 32]);
    rec.extend_from_slice(&[6u8, 8]);
    rec.extend_from_slice(&0.0f32.to_le_bytes());
    rec.extend_from_slice(&10.0f32.to_le_bytes());
    rec.extend_from_slice(&[6u8, 8]);
    rec.extend_from_slice(&(-1.0f32).to_le_bytes());
    rec.extend_from_slice(&1.0f32.to_le_bytes());
    for &t in times {
        rec.extend_from_slice(&t.to_le_bytes());
    }
    rec.extend(std::iter::repeat_n(128u8, sc * 2 * 2));

    let t47_off = rec.len() as u32;
    rec.extend_from_slice(&[4u8, 32]);
    rec.extend_from_slice(&[5u8, 8]);
    rec.extend_from_slice(&(-1.0f32).to_le_bytes());
    rec.extend_from_slice(&1.0f32.to_le_bytes());
    rec.extend_from_slice(&[5u8, 8]);
    rec.extend_from_slice(&(-1.0f32).to_le_bytes());
    rec.extend_from_slice(&1.0f32.to_le_bytes());
    for &t in times {
        rec.extend_from_slice(&t.to_le_bytes());
    }
    rec.extend(std::iter::repeat_n(128u8, sc * 2));

    let t88_off = rec.len() as u32;
    if with_kick_slot88 {
        rec.extend_from_slice(&[2u8, 8, 2u8, 8, 4u8, 32]);
        rec.extend_from_slice(&[1u8, 1u8]);
        rec.extend_from_slice(&0x8000_0001u32.to_le_bytes());
    }

    let t91_off = rec.len() as u32;
    let mut raw91 = [0u8; 33];
    raw91[26..30].copy_from_slice(&total_frames.to_le_bytes());
    rec.extend_from_slice(&raw91);

    let track_count: u8 = 92;
    for slot in 0..track_count as usize {
        if slot == 8 {
            rec.extend_from_slice(&(sc as u32).to_le_bytes());
            rec.extend_from_slice(&t8_off.to_le_bytes());
            rec.push(3);
        } else if slot == 47 {
            rec.extend_from_slice(&(sc as u32).to_le_bytes());
            rec.extend_from_slice(&t47_off.to_le_bytes());
            rec.push(3);
        } else if slot == 88 && with_kick_slot88 {
            rec.extend_from_slice(&1u32.to_le_bytes());
            rec.extend_from_slice(&t88_off.to_le_bytes());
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
    let sz = (rec.len() + 4) as u32;
    rec.extend_from_slice(&sz.to_le_bytes());
    rec
}

fn build_pack_cat_from_records(records: &[(&str, Vec<u8>)]) -> Vec<u8> {
    let mut buf = Vec::new();
    let mut stab = b"STAB".to_vec();
    for (name, rec) in records {
        buf.extend_from_slice(rec);
        stab.extend_from_slice(name.as_bytes());
        stab.push(0);
    }
    let stab_sz = (stab.len() + 4) as u32;
    buf.extend_from_slice(&stab);
    buf.extend_from_slice(&stab_sz.to_le_bytes());
    buf
}

fn append_empty_amd_set(amd: &mut Vec<u8>) {
    amd.extend_from_slice(&0u16.to_le_bytes());
    amd.extend_from_slice(&0u16.to_le_bytes());
    amd.extend_from_slice(&0u16.to_le_bytes());
    amd.extend_from_slice(&0u16.to_le_bytes());
    amd.extend(std::iter::repeat_n(0u8, 7 * 4));
    amd.extend_from_slice(&0u16.to_le_bytes());
    amd.extend_from_slice(&0u16.to_le_bytes());
    amd.extend(std::iter::repeat_n(0u8, 6 * 4));
}

fn build_outfield_amd(intervals: &[(u32, u32, u8)]) -> Vec<u8> {
    let mut amd = vec![4u8];
    for _ in 0..3 {
        append_empty_amd_set(&mut amd);
    }
    let n = intervals.len() as u16;
    amd.extend_from_slice(&n.to_le_bytes());
    for &(s, e, cid) in intervals {
        amd.extend_from_slice(&s.to_le_bytes());
        amd.extend_from_slice(&e.to_le_bytes());
        amd.push(cid);
        amd.extend_from_slice(&[0u8, 0u8]);
    }
    amd.extend_from_slice(&n.to_le_bytes());
    amd.extend(std::iter::repeat_n(0u8, usize::from(n) * 21 * 4));
    amd.extend_from_slice(&0u16.to_le_bytes());
    amd.extend_from_slice(&0u16.to_le_bytes());
    amd.extend(std::iter::repeat_n(0u8, 7 * 4));
    amd.extend_from_slice(&0u16.to_le_bytes());
    amd.extend_from_slice(&0u16.to_le_bytes());
    amd.extend(std::iter::repeat_n(0u8, 6 * 4));
    amd
}

#[test]
fn cm2_04_05_06_malformed_binary_bounds_never_panic() {
    let bad_chans = vec![
        ChannelData::Uint(vec![0, 0x8000_0000]),
        ChannelData::Float { dim: 1, data: vec![0.0, 1.0] },
        ChannelData::Float { dim: 1, data: vec![0.0, 0.0] },
    ];
    assert!(slice_spline_track(47, &bad_chans, 0, 2, false).is_none());
    assert!(slice_spline_track(47, &bad_chans, 1, 2, true).is_none());

    let valid_chans = vec![
        ChannelData::Uint(vec![0, 60]),
        ChannelData::Float { dim: 1, data: vec![0.0, 1.0] },
        ChannelData::Float { dim: 1, data: vec![0.0, 0.0] },
    ];
    let exact_i64 = slice_spline_track(47, &valid_chans, 0x8000_0001, 0x8000_0002, true)
        .expect("60 - 0x8000_0001 fits in i32 via i64 subtraction without overflow");
    assert_eq!(exact_i64.times, vec![-2_147_483_589]);
    assert!(
        slice_spline_track(47, &valid_chans, 0x8000_003D, 0x8000_003E, true).is_none(),
        "60 - 0x8000_003D < i32::MIN must return None cleanly via i64 subtraction"
    );

    let seq_a = R2_SEQ.fetch_add(1, Ordering::Relaxed);
    let tmp_a = std::env::temp_dir().join(format!("fm27_r2_fixa_{}_{seq_a}", std::process::id()));
    let anim_a = tmp_a.join("animations");
    fs::create_dir_all(&anim_a).expect("mkdir anim A");
    let rec_high_ts = build_record_u32_times(&[0, 0x8000_0000], 10, false);
    let rec_short_3f = build_record_u32_times(&[0, 3], 3, true);
    let pack = build_pack_cat_from_records(&[
        ("male/actions/kick/high_ts", rec_high_ts),
        ("male/actions/dribbling/short_3f", rec_short_3f),
    ]);
    fs::write(anim_a.join("pack.cat"), &pack).expect("write pack A");
    let loco_a = build_record_u32_times(&[0, 60, 120, u32::MAX], u32::MAX, false);
    fs::write(anim_a.join("locomotion_male.cat"), &loco_a).expect("write loco A");
    fs::write(anim_a.join("locomotion_male.amd"), build_outfield_amd(&[(u32::MAX - 20, u32::MAX, 12)])).expect("write amd A");

    let cat_a = AnimCatalog::load_from_sianim_dir(&tmp_a);
    let _ = fs::remove_dir_all(&tmp_a);
    assert_eq!(cat_a.status(), CatalogLoadStatus::Loaded);
    let loco_clip_a = cat_a.clips().iter().find(|c| c.key.starts_with("loco_male:0:")).expect("loco clip A");
    assert_eq!(loco_clip_a.start_frame, u32::MAX - 20);
    assert_eq!(loco_clip_a.end_frame, u32::MAX);
    let sliced = cat_a.decode_clip_by_key("pack:0:1-2").expect("decode pack:0:1-2 safely");
    assert!(!sliced.tracks.contains_key(&8), "out-of-range u32 timestamp track must drop to None");
    let eng_a = SandboxEngine::from_catalog(Some(&cat_a));
    assert!(eng_a.pools().kinematics_for("pack:1", false).is_some_and(|k| k.total_frames == 3));

    let seq_b = R2_SEQ.fetch_add(1, Ordering::Relaxed);
    let tmp_b = std::env::temp_dir().join(format!("fm27_r2_fixb_{}_{seq_b}", std::process::id()));
    let anim_b = tmp_b.join("animations");
    fs::create_dir_all(&anim_b).expect("mkdir anim B");
    fs::write(anim_b.join("pack.cat"), &pack).expect("write pack B");
    let loco_b = build_record_u32_times(&[0, 60, 120, 240], u32::MAX, false);
    fs::write(anim_b.join("locomotion_male.cat"), &loco_b).expect("write loco B");
    fs::write(anim_b.join("locomotion_male.amd"), build_outfield_amd(&[(u32::MAX - 100, u32::MAX, 12)])).expect("write amd B");

    let cat_b = AnimCatalog::load_from_sianim_dir(&tmp_b);
    let _ = fs::remove_dir_all(&tmp_b);
    assert_eq!(cat_b.status(), CatalogLoadStatus::Loaded);
    let eng_b = SandboxEngine::from_catalog(Some(&cat_b));
    let picked = eng_b.pools().pick_loco(PlayerGender::Male, 0.0, true);
    assert_eq!(picked.key, format!("loco_male:0:{}-{}", u32::MAX - 100, u32::MAX));
}

#[test]
fn cm2_07_extreme_angles_and_non_finite_values_stay_bounded_o1() {
    let t0 = Instant::now();
    for val in [1e20_f64, -1e20, 1e21, f64::NAN, f64::INFINITY, f64::NEG_INFINITY] {
        let a = wrap_angle_pi(val);
        let b = wrap_pi(val);
        assert!(a.is_finite() && (-PI..=PI).contains(&a), "wrap_angle_pi({val})={a}");
        assert!(b.is_finite() && (-PI..=PI).contains(&b), "wrap_pi({val})={b}");
    }
    assert_eq!(wrap_pi(PI), PI);
    assert_eq!(wrap_pi(-PI), -PI);
    assert_eq!(wrap_angle_pi(PI), PI);
    assert_eq!(wrap_angle_pi(-PI), -PI);

    let tr = DecodedTrack {
        slot: 47,
        dim: 1,
        times: vec![0, 60],
        values: vec![1e20_f64, -1e20_f64],
        tangents: vec![0.0, 0.0],
    };
    let mid = eval_spline_scalar(Some(&tr), 30.0, 0.0, true);
    assert!(mid.is_finite() && (-PI..=PI).contains(&mid));

    let mut sc = scenario_preset_by_id("1v1_front", Lang::En).scenario;
    sc.exit_angle_deg = 1e21;
    let mut rng = Pcg32::new(7, 54);
    let q = generate_match_query(&mut rng, &sc, 0, 1.0);
    assert!(q.feats.iter().all(|v| v.is_finite()));
    assert!(t0.elapsed().as_millis() < 50, "CM2-07 angle wrapping took {:?}", t0.elapsed());
}
