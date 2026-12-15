//! Regression suite covering converged Phase 1 `sim` defects:
//! `[CB-04]` patched disk isolation & tuned deduplication,
//! `[CB-05]` dispossessed attacker victim clip & false-divergence suppression,
//! `[CM-07]` pre-match Star Gate before Hero, GK `PMro` strip, floor clamps & `ca > pa` rejection,
//! `[CM-08]` listed Hero UID What-If overrides, target-aware write-back & Hero Arena label,
//! `[CM-09]` Gate 4 vs Gate 3 attribution, non-Flair Gate 1 remap & matched-seed guard,
//! `[CM-10]` `#5253` phase-2 velocity-matched `TackleLunge` pool parity, and
//! `[CM-11]` $C^0$ continuous `overhead_shot` aerial ball trajectory at `contact_sec`.

use fm27_sandbox::patch::{
    ROOT_POS_DIR_FEATURE_INDEX, SianimPatchConfig, hidden_patch_spec,
};
use fm27_sandbox::sianim::{AnimCatalog, CatalogLoadStatus};
use fm27_sandbox::sim::{
    ActorSlot, DecisionBranch, DefenderOutcomeKind, DuelRequest, EffectiveStarPlan, GateStatus,
    MotionMatcherBank, Pcg32, PlayerEvalInput, PlayerGender, PodBuildInput, PodVariant,
    SandboxEngine, SandboxHeroEvalTarget, SandboxWhatIfOverrides, SimRequest, TrialEnv,
    apply_what_if_to_workbench_for_target, build_defender_effective, build_pod_choreography,
    compute_multi_defender_pressure, compute_pod_layout, evaluate_trial, is_eval_pair_divergent,
    player_preset_by_id, resolve_player_state, scenario_preset_by_id,
};
use fm27_tuner_core::hero_mode::{
    HERO_PPM_PMRO, HERO_PPM_PMTT, HeroConfig, HeroMode, HeroPlayerEntry, HeroPresetKind,
    HeroPresetSpec,
};
use fm27_tuner_core::star_flair::StarTier;
use fm27_tuner_core::{BuiltinPreset, Lang, LeverConfig, RemapRule, StarFlairMode};
use std::path::{Path, PathBuf};

const DEFAULT_STEAM_SIANIM_DIR: &str =
    "C:/Program Files (x86)/Steam/steamapps/common/Football Manager 27/shared/data/sianim";

fn live_sianim_dir() -> Option<PathBuf> {
    let dir = std::env::var_os("FM27_SIANIM_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(|| Path::new(DEFAULT_STEAM_SIANIM_DIR).to_path_buf());
    dir.is_dir().then_some(dir)
}

#[test]
fn cb04_patched_live_sianim_isolates_vanilla_and_dedups_tuned_hidden_clips() {
    let Some(dir) = live_sianim_dir() else { return; };
    let cat = AnimCatalog::load_from_sianim_dir(&dir);
    assert_eq!(cat.status(), CatalogLoadStatus::Loaded);
    let engine = SandboxEngine::from_catalog(Some(&cat));
    let bank = engine.bank();
    let van_rare = bank.vanilla_sets().get(&6).expect("vanilla RARE action set");

    assert!(
        (van_rare.fallback_thresh_sq - 2.25).abs() < 1e-6,
        "vanilla RARE thresh_sq contaminated: {}",
        van_rare.fallback_thresh_sq
    );
    assert!(
        (van_rare.raw_w[ROOT_POS_DIR_FEATURE_INDEX] - 9.806_469).abs() < 1e-3,
        "vanilla RARE RPD weight contaminated: {}",
        van_rare.raw_w[ROOT_POS_DIR_FEATURE_INDEX]
    );
    let hidden_in_van = van_rare.entries.iter().filter(|e| hidden_patch_spec(e.clip_id).is_some()).count();
    assert_eq!(hidden_in_van, 0, "hidden clips leaked into vanilla RARE set");

    let cfg = SianimPatchConfig {
        enabled_hidden_ids: vec![5098, 5099, 5170, 5171, 5130],
        ..Default::default()
    };
    let tuned_sets = bank.build_tuned_sets(&cfg);
    let tun_rare = tuned_sets.get(&6).expect("tuned RARE action set");
    for cid in [5098u32, 5099, 5170, 5171] {
        let cnt = tun_rare.entries.iter().filter(|e| e.clip_id == cid).count();
        assert_eq!(cnt, 2, "hidden clip #{cid} expected 2 entries (orig+mirror), got {cnt}");
    }

    let mut rng = Pcg32::new(12345, 54);
    for _ in 0..200 {
        let (key, is_hid) = engine.pools().pick_defender_clip(
            DefenderOutcomeKind::TackleLunge, None, PlayerGender::Male, 3.5, false, &mut rng,
        );
        assert_ne!(key, "pack:5253", "#5253 leaked into vanilla tackle_lunge pool");
        assert!(!is_hid);
    }

    let synthetic = MotionMatcherBank::from_catalog(None);
    assert!((synthetic.vanilla_sets()[&6].fallback_thresh_sq - 2.25).abs() < 1e-6);
}

#[test]
fn cb05_dispossessed_skill_clears_clip_uses_victim_anim_and_avoids_false_divergence() {
    let engine = SandboxEngine::new_synthetic();
    let profile = player_preset_by_id("winger", Lang::En).profile;
    let scenario = scenario_preset_by_id("1v1_rear_chase", Lang::En).scenario;
    let levers = LeverConfig::from_preset(BuiltinPreset::VanillaOff);
    let no_hero = SandboxHeroEvalTarget::default();
    let player = resolve_player_state(&PlayerEvalInput {
        profile: &profile, levers: &levers, hero: None, hero_target: &no_hero, is_watched_match: true,
    });
    let defs: Vec<_> = scenario.defenders.iter().map(build_defender_effective).collect();
    let pressure = compute_multi_defender_pressure(&scenario.defenders, scenario.exit_angle_deg, scenario.danger_zone);
    let layout = compute_pod_layout(scenario.approach_sec, scenario.carry_speed, false, &defs);
    let env = TrialEnv {
        player: &player, scenario: &scenario, defenders: &defs, pressure: &pressure,
        pod_layout: &layout, action_sets: engine.bank().vanilla_sets(),
        female_scale: engine.bank().female_scale(), detailed: true, lang: Lang::En,
    };

    let mut found = None;
    for seed in 1u32..=2000 {
        let mut r = Pcg32::new(seed as u64, 54);
        let mut q = Pcg32::new(seed as u64 + 0x9e37_79b9, 108);
        let res = evaluate_trial(&env, &mut r, &mut q, seed);
        if res.chosen_branch == DecisionBranch::Dispossessed && matches!(res.requested_action_id, 4..=6) {
            found = Some((seed, res));
            break;
        }
    }
    let (seed, mut res) = found.expect("must find dispossessed skill trial on 1v1_rear_chase");
    assert_eq!(res.matched_clip_id, None);
    assert!(res.chosen_clip_key.is_empty());
    assert!(!res.chosen_mirror);
    assert!(matches!(res.final_action_id, 33 | 34 | 35));

    let mut vis_rng = Pcg32::new(seed as u64 + 777, 54);
    let pod = build_pod_choreography(
        engine.pools(),
        &PodBuildInput {
            variant: PodVariant::Vanilla, seed, profile: &profile, scenario: &scenario,
            player_state: &player, defenders: &defs, pressure: &pressure, pod_layout: &layout,
            allow_hidden_5253: false, lang: Lang::En,
        },
        &mut res,
        &mut vis_rng,
    );
    let att_actor = pod.actors.iter().find(|a| a.slot == ActorSlot::Attacker).expect("attacker plan");
    let att_clip = &att_actor.segments[1].clip_key;
    assert!(!att_clip.is_empty() && att_clip != "pack:5091" && att_clip != "pack:5098");

    let mut other = res.clone();
    other.requested_action_id = if res.requested_action_id == 6 { 4 } else { 6 };
    assert!(!is_eval_pair_divergent(&res, &other));
}

#[test]
fn cm07_star_prematch_before_hero_gk_pmro_strip_floor_clamps_and_ca_gt_pa() {
    let mut star = player_preset_by_id("fenomeno", Lang::En).profile;
    star.ppm_mask = 0;
    star.flair = 18;
    star.ca = 185;
    star.pa = 190;
    star.reputation = 9200;

    let mut levers = LeverConfig::from_preset(BuiltinPreset::VanillaOff);
    levers.star_flair.mode = StarFlairMode::BeyondCap;
    let hero = HeroConfig { mode: HeroMode::On, ..HeroConfig::default() };
    let target = SandboxHeroEvalTarget {
        apply_to_sandbox_player: true,
        fallback_preset: HeroPresetKind::Steady,
        ..Default::default()
    };

    let st = resolve_player_state(&PlayerEvalInput {
        profile: &star, levers: &levers, hero: Some(&hero), hero_target: &target, is_watched_match: true,
    });
    assert!(st.star_gate_applied, "pre-match Star Gate must run before Hero");
    assert_eq!(st.matched_tier, StarTier::T3);
    assert!(st.has_ppm_bit(35), "pre-match Star Gate PMtt must survive when Hero active");
    assert_eq!(st.raw_flair, 98);
    assert!(st.hero_mode_applied);
    assert_eq!(st.effective_plan, EffectiveStarPlan::Hero);

    let mut gk = player_preset_by_id("gk_sweeper", Lang::En).profile;
    gk.is_goalkeeper = true;
    let mut extreme_spec = HeroPresetSpec::DEFAULT_SHOWMAN;
    extreme_spec.ppm_mask = HERO_PPM_PMRO | HERO_PPM_PMTT;
    extreme_spec.drib_rolled_floor = 99;
    extreme_spec.ft_rolled_floor = 99;
    let gk_target = SandboxHeroEvalTarget {
        apply_to_sandbox_player: true,
        allow_gk: true,
        carry: true,
        custom_spec: Some(extreme_spec),
        ..Default::default()
    };
    let gk_st = resolve_player_state(&PlayerEvalInput {
        profile: &gk, levers: &levers, hero: Some(&hero), hero_target: &gk_target, is_watched_match: true,
    });
    assert!(gk_st.hero_mode_applied);
    assert_eq!(gk_st.ppm & HERO_PPM_PMRO, 0, "PMro must be stripped from GK custom_spec");
    assert_eq!(gk_st.hero_drib_floor, 30);
    assert_eq!(gk_st.hero_ft_floor, 12);

    let mut bad_ca = star.clone();
    bad_ca.ca = 188;
    bad_ca.pa = 100;
    let bad_st = resolve_player_state(&PlayerEvalInput {
        profile: &bad_ca, levers: &levers, hero: None,
        hero_target: &SandboxHeroEvalTarget::default(), is_watched_match: true,
    });
    assert!(!bad_st.star_gate_applied, "ca > pa must fail Star Gate eligibility");
    assert_eq!(bad_st.matched_tier, StarTier::None);
}

#[test]
fn cm08_what_if_respects_listed_uid_commits_to_target_preset_and_labels_arena() {
    let mut profile = player_preset_by_id("low_ability_hero", Lang::En).profile;
    profile.uid = Some(424_242);
    let mut hero = HeroConfig { mode: HeroMode::On, ..HeroConfig::default() };
    hero.players.push(HeroPlayerEntry::new(424_242, HeroPresetKind::Steady));
    let base_target = SandboxHeroEvalTarget {
        apply_to_sandbox_player: true,
        selected_uid: Some(424_242),
        fallback_preset: HeroPresetKind::Showman,
        ..Default::default()
    };
    let base_levers = LeverConfig::from_preset(BuiltinPreset::VanillaOff);

    let wi_ov = SandboxWhatIfOverrides {
        hero_preset: Some(HeroPresetKind::Overload),
        hero_carry: Some(true),
        ..Default::default()
    };
    let (eff_l, eff_h, eff_t) = wi_ov.resolve_effective(&base_levers, &hero, &base_target);
    let st = resolve_player_state(&PlayerEvalInput {
        profile: &profile, levers: &eff_l, hero: Some(&eff_h), hero_target: &eff_t, is_watched_match: true,
    });
    assert!(st.hero_mode_applied);
    assert_eq!(st.hero_preset, Some(HeroPresetKind::Overload));
    assert_ne!(st.ppm & HERO_PPM_PMRO, 0);

    let mut custom_steady = HeroPresetSpec::DEFAULT_STEADY;
    custom_steady.drib_rolled_floor = 21;
    let wi_spec = SandboxWhatIfOverrides { hero_spec_override: Some(custom_steady), ..Default::default() };
    let mut wb_levers = base_levers.clone();
    let mut wb_hero = hero.clone();
    let orig_showman = wb_hero.showman;
    apply_what_if_to_workbench_for_target(&wi_spec, &base_target, &mut wb_levers, &mut wb_hero);
    assert_eq!(wb_hero.steady.drib_rolled_floor, 21, "must commit spec to listed Steady preset");
    assert_eq!(wb_hero.showman, orig_showman, "must not overwrite unrelated Showman preset");

    let engine = SandboxEngine::new_synthetic();
    let scenario = scenario_preset_by_id("1v1_front", Lang::En).scenario;
    let sim = engine.run_simulation(&SimRequest {
        profile: &profile, scenario: &scenario, tuned_levers: &base_levers, tuned_hero: Some(&hero),
        hero_target: &base_target, patch_cfg: &SianimPatchConfig::default(),
        is_watched_match: true, trials: 400, lang: Lang::En,
    });
    assert_eq!(sim.hero_arena_comparison.hero_preset, "steady");
    let hero_row = sim.hero_arena_comparison.rows.iter().find(|r| r.id == "hero").expect("hero row");
    let expected_preset_lbl = fm27_tuner_core::vocab::hero_preset_name(HeroPresetKind::Steady, Lang::En);
    assert!(
        hero_row.label.contains(expected_preset_lbl),
        "expected hero row label to contain '{expected_preset_lbl}', got '{}'",
        hero_row.label
    );
}

#[test]
fn cm09_gate_chain_attributes_gate4_non_flair_gate1_and_matched_seeds() {
    let engine = SandboxEngine::new_synthetic();
    let profile = player_preset_by_id("superstar", Lang::En).profile;
    let scenario = scenario_preset_by_id("1v1_wing_cut", Lang::En).scenario;
    let van_levers = LeverConfig::from_preset(BuiltinPreset::VanillaOff);
    let no_hero = SandboxHeroEvalTarget::default();

    let mut rare_only = SianimPatchConfig::default();
    rare_only.rare.fallback_cost_threshold = Some(9999.0);
    let g4 = engine.find_divergent_duel(&DuelRequest {
        profile: &profile, scenario: &scenario, tuned_levers: &van_levers, tuned_hero: None,
        hero_target: &no_hero, patch_cfg: &rare_only, is_watched_match: true, lang: Lang::En,
    }, 1, 512);
    assert!(g4.divergent);
    assert_eq!(g4.gate_chain.first_divergent_gate, Some(4));
    assert_eq!(g4.gate_chain.gates[2].status, GateStatus::Match);
    assert_eq!(g4.gate_chain.gates[3].status, GateStatus::FirstDivergence);

    let pocket = scenario_preset_by_id("1v3_danger_pocket", Lang::En).scenario;
    let avg_p = player_preset_by_id("avg", Lang::En).profile;
    let mut bal_str = van_levers.clone();
    bal_str.ensure_channel(57).remap = Some(RemapRule { a: 1.0, b: 45.0, lo: 1, hi: 100 });
    bal_str.ensure_channel(51).remap = Some(RemapRule { a: 1.0, b: 45.0, lo: 1, hi: 100 });
    let mut g1_found = false;
    for seed in 1u32..=1024 {
        let d = engine.generate_duel(&DuelRequest {
            profile: &avg_p, scenario: &pocket, tuned_levers: &bal_str, tuned_hero: None,
            hero_target: &no_hero, patch_cfg: &SianimPatchConfig::default(),
            is_watched_match: true, lang: Lang::En,
        }, seed);
        if d.divergent {
            assert_eq!(d.gate_chain.first_divergent_gate, Some(1));
            assert_eq!(d.gate_chain.gates[0].status, GateStatus::FirstDivergence);
            g1_found = true;
            break;
        }
    }
    assert!(g1_found, "Balance/Strength remap must trigger Gate 1 divergence");

    let bal_levers = LeverConfig::from_preset(BuiltinPreset::Balanced);
    let mut matched_found = false;
    for seed in 1u32..=512 {
        let d = engine.generate_duel(&DuelRequest {
            profile: &profile, scenario: &scenario, tuned_levers: &bal_levers, tuned_hero: None,
            hero_target: &no_hero, patch_cfg: &SianimPatchConfig::default(),
            is_watched_match: true, lang: Lang::En,
        }, seed);
        if !d.divergent {
            assert_eq!(d.gate_chain.first_divergent_gate, None);
            assert!(d.gate_chain.gates.iter().all(|g| g.status == GateStatus::Match));
            matched_found = true;
            break;
        }
    }
    assert!(matched_found, "must find a non-divergent Balanced seed with None gate");
}

#[test]
fn cm10_cm11_hidden_5253_phase2_lunge_and_overhead_ball_continuity() {
    let engine = SandboxEngine::new_synthetic();
    let profile = player_preset_by_id("fenomeno", Lang::En).profile;
    let scenario = scenario_preset_by_id("overhead_shot", Lang::En).scenario;
    let levers = LeverConfig::from_preset(BuiltinPreset::Balanced);
    let duel = engine.generate_duel(&DuelRequest {
        profile: &profile, scenario: &scenario, tuned_levers: &levers, tuned_hero: None,
        hero_target: &SandboxHeroEvalTarget::default(), patch_cfg: &SianimPatchConfig::default(),
        is_watched_match: true, lang: Lang::En,
    }, 42);
    for pod in [&duel.vanilla, &duel.tuned] {
        let bp = &pod.ball_plan;
        assert!(bp.use_aerial_cross_in);
        let pre = bp.sample_pos_gltf(bp.contact_sec - 1e-6);
        let at = bp.sample_pos_gltf(bp.contact_sec);
        assert!(
            (pre[1] - at[1]).abs() < 1e-3,
            "overhead ball discontinuity at contact: pre={:.4} at={:.4}",
            pre[1], at[1]
        );
        assert!(at[1] > 1.0, "overhead contact must remain aerial, got {:.4}", at[1]);
    }

    let mut synth_rng = Pcg32::new(2026, 54);
    let mut synth_hits = 0u32;
    let total = 1000u32;
    for _ in 0..total {
        let (key, is_hid) = engine.pools().pick_defender_clip(
            DefenderOutcomeKind::TackleLunge, None, PlayerGender::Male, 3.5, true, &mut synth_rng,
        );
        assert_eq!(is_hid, key == "pack:5253", "is_hidden flag must match pack:5253");
        if is_hid {
            synth_hits += 1;
        }
    }
    let synth_rate = f64::from(synth_hits) / f64::from(total);
    assert!(
        (0.60..=0.73).contains(&synth_rate),
        "expected synthetic #5253 phase-1+phase-2 TackleLunge rate in [0.60..0.73], got {synth_rate:.3}"
    );

    let Some(dir) = live_sianim_dir() else { return; };
    let cat = AnimCatalog::load_from_sianim_dir(&dir);
    let live_eng = SandboxEngine::from_catalog(Some(&cat));
    let mut rng = Pcg32::new(2026, 54);
    let mut hits_5253 = 0u32;
    for _ in 0..total {
        let (key, is_hid) = live_eng.pools().pick_defender_clip(
            DefenderOutcomeKind::TackleLunge, None, PlayerGender::Male, 3.5, true, &mut rng,
        );
        assert_eq!(is_hid, key == "pack:5253", "is_hidden flag must match pack:5253");
        if is_hid {
            hits_5253 += 1;
        }
    }
    assert_eq!(hits_5253, 331, "live #5253 TackleLunge count must match JS oracle bit-for-bit (331/1000)");
}
