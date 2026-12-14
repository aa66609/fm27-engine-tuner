//! Unit and live read-only integration tests for the `sim` module.

use super::*;
use crate::patch::SianimPatchConfig;
use fm27_tuner_core::hero_mode::{HeroConfig, HeroMode, HeroPresetKind};
use fm27_tuner_core::{BuiltinPreset, Lang, LeverConfig, StarFlairMode};
use std::path::Path;

fn check_clip_hunt(engine: &SandboxEngine, id: u32, action: u32) {
    let hidden = crate::patch::hidden_patch_spec(id).is_some();
    let mut patch = SianimPatchConfig::default();
    if action == 1 { patch.pass_skill_target = crate::patch::PassSkillTarget::Kick; }
    if hidden {
        assert_eq!(engine.clip_trigger_hint(id, &patch), None);
        patch.enabled_hidden_ids.push(id);
    }
    let hint = engine.clip_trigger_hint(id, &patch).unwrap();
    assert_eq!(hint.action_id, action);
    let preset = if id == 5253 { "1v2_front_rear" } else { "1v1_front" };
    let mut scenario = scenario_preset_by_id(preset, Lang::En).scenario;
    scenario.carry_speed = hint.dribble_speed_mps.into();
    scenario.exit_angle_deg = hint.exit_angle_deg.into();
    scenario.ball_height_m = hint.ball_height_m.into();
    let req = DuelRequest {
        profile: &player_preset_by_id("superstar", Lang::En).profile, scenario: &scenario,
        tuned_levers: &LeverConfig::from_preset(BuiltinPreset::Balanced), tuned_hero: None,
        hero_target: &Default::default(), patch_cfg: &patch, is_watched_match: true, lang: Lang::En,
    };
    assert!(engine.is_clip_hunt_eligible(&req, None, PodVariant::Tuned, id));
    if hidden { assert!(!engine.is_clip_hunt_eligible(&req, None, PodVariant::Vanilla, id)); }
    let (duel, found) = engine.find_duel_for_clip_paired(&req, None, 42, PodVariant::Tuned, id, 2048);
    eprintln!("#{id} {hint:?} found={found} trial={} seed={}", duel.scanned_trials, duel.seed);
    assert!(found, "clip #{id} never reached the stage");
    assert_eq!(duel.seed, 42 + duel.scanned_trials - 1);
    assert_eq!(duel.tuned, engine.generate_duel(&req, duel.seed).tuned);
    if id == 5253 {
        assert!(duel.tuned.trace.defender_outcomes.iter().any(|d| d.clip_key == "pack:5253"));
    } else {
        assert_eq!(duel.tuned.trace.final_action_id, action);
        assert_eq!(duel.tuned.telemetry.matched_clip_id, Some(id));
        assert_eq!(duel.tuned.trace.chosen_clip_key, format!("pack:{id}"));
        assert_eq!(duel.tuned.trace.is_hidden_clip, hidden);
    }
    if hidden { assert!(duel.divergent); }
}

fn check_hidden_hunts(engine: &SandboxEngine) {
    for id in [5098, 5099, 5170, 5171, 5130, 4716] {
        check_clip_hunt(engine, id, 6);
    }
    check_clip_hunt(engine, 5253, 30);
}

fn check_special_hunt(
    engine: &SandboxEngine, preset: &str, branch: DecisionBranch, side: PodVariant, gender: PlayerGender, id: u32,
) {
    let mut vanilla = player_preset_by_id("superstar", Lang::En).profile;
    let mut tuned = vanilla.clone();
    let other = if gender == PlayerGender::Female { PlayerGender::Male } else { PlayerGender::Female };
    (vanilla.gender, tuned.gender) = match side {
        PodVariant::Vanilla => (gender, other),
        PodVariant::Tuned => (other, gender),
    };
    let req = DuelRequest {
        profile: &vanilla, scenario: &scenario_preset_by_id(preset, Lang::En).scenario,
        tuned_levers: &LeverConfig::from_preset(BuiltinPreset::Balanced), tuned_hero: None,
        hero_target: &Default::default(), patch_cfg: &SianimPatchConfig { enabled_hidden_ids: vec![5253], ..Default::default() },
        is_watched_match: true, lang: Lang::En,
    };
    let eligible = |side, id| engine.is_clip_hunt_eligible(&req, Some(&tuned), side, id);
    assert!(eligible(side, id), "{preset} #{id} on {side:?}");
    assert!(!eligible(PodVariant::Tuned, 5253));
    if !engine.is_synthetic_fallback() && branch != DecisionBranch::Rabona {
        let opposite = if side == PodVariant::Tuned { PodVariant::Vanilla } else { PodVariant::Tuned };
        assert!(!eligible(opposite, id), "#{id} eligible for both genders");
    }
    let (duel, found) = engine.find_duel_for_clip_paired(&req, Some(&tuned), 42, side, id, 4096);
    assert!(found, "{preset} #{id} on {side:?}");
    let pod = if side == PodVariant::Tuned { &duel.tuned } else { &duel.vanilla };
    let key = format!("pack:{id}");
    assert_eq!(pod.trace.chosen_branch, branch);
    assert_eq!(pod.trace.chosen_clip_key, key);
    assert_eq!(pod.telemetry.matched_clip_id, None);
    assert!(pod.actors.iter().any(|a| a.slot == ActorSlot::Attacker && a.segments.iter().any(|s| s.clip_key == key)));
    let replay = engine.generate_duel_paired(&req, Some(&tuned), duel.seed);
    assert_eq!(duel.vanilla, replay.vanilla);
    assert_eq!(duel.tuned, replay.tuned);
    assert_eq!(duel.gate_chain, replay.gate_chain);
}

fn check_scenario_hunts(engine: &SandboxEngine) {
    use DecisionBranch::{Overhead, Rabona, Trivela};
    use PlayerGender::{Female, Male};
    use PodVariant::{Tuned, Vanilla};
    let req = DuelRequest {
        profile: &player_preset_by_id("superstar", Lang::En).profile,
        scenario: &scenario_preset_by_id("1v1_front", Lang::En).scenario,
        tuned_levers: &LeverConfig::from_preset(BuiltinPreset::Balanced), tuned_hero: None,
        hero_target: &Default::default(), patch_cfg: &Default::default(), is_watched_match: true, lang: Lang::En,
    };
    for side in [Vanilla, Tuned] {
        for id in [3881, 3973, 5213, 2949, 5253] {
            assert!(!engine.is_clip_hunt_eligible(&req, None, side, id), "DribbleDuel #{id} on {side:?}");
        }
    }
    check_special_hunt(engine, "rabona_cross", Rabona, Tuned, Male, 3881);
    check_special_hunt(engine, "overhead_shot", Overhead, Vanilla, Male, 3973);
    check_special_hunt(engine, "trivela_pass", Trivela, Vanilla, Male, 4106);
    if !engine.is_synthetic_fallback() {
        check_special_hunt(engine, "overhead_shot", Overhead, Tuned, Male, 3975);
        check_special_hunt(engine, "overhead_shot", Overhead, Tuned, Female, 1779);
        check_special_hunt(engine, "trivela_pass", Trivela, Tuned, Female, 1756);
    }
}

fn check_kick_not_rare(engine: &SandboxEngine) {
    let patch = SianimPatchConfig {
        enabled_hidden_ids: vec![4716], pass_skill_target: crate::patch::PassSkillTarget::Kick, ..Default::default()
    };
    let mut scenario = scenario_preset_by_id("1v1_wing_cut", Lang::En).scenario;
    if !engine.is_synthetic_fallback() {
        let hint = engine.clip_trigger_hint(4716, &patch).unwrap();
        scenario.carry_speed = hint.dribble_speed_mps.into();
        scenario.exit_angle_deg = hint.exit_angle_deg.into();
        scenario.ball_height_m = hint.ball_height_m.into();
    }
    let profile = SandboxPlayerProfile { dribbling: 19, ..player_preset_by_id("avg", Lang::En).profile };
    let req = DuelRequest {
        profile: &profile, scenario: &scenario,
        tuned_levers: &LeverConfig::from_preset(BuiltinPreset::VanillaOff), tuned_hero: None,
        hero_target: &Default::default(), patch_cfg: &patch, is_watched_match: true, lang: Lang::En,
    };
    let (duel, found) = engine.find_duel_for_clip_paired(&req, None, 1, PodVariant::Tuned, 4716, 4096);
    assert!(found && duel.tuned.trace.is_hidden_clip);
    assert_eq!(duel.tuned.trace.final_action_id, 1);
    let sim = engine.run_simulation(&SimRequest {
        profile: req.profile, scenario: req.scenario, tuned_levers: req.tuned_levers, tuned_hero: None,
        hero_target: req.hero_target, patch_cfg: &patch, is_watched_match: true, trials: 10_000, lang: Lang::En,
    });
    assert!(sim.first_gate_counts[3] > 0);
    assert_eq!(sim.tuned.rare_pct, 0.0);
    assert_eq!(sim.tuned_rare_count, 0);
}

#[test]
fn live_clip_hunt() {
    let Some(dir) = std::env::var_os("FM27_SIANIM_DIR") else { return; };
    let cat = AnimCatalog::load_from_sianim_dir(Path::new(&dir));
    let engine = SandboxEngine::from_catalog(Some(&cat));
    assert!(!engine.is_synthetic_fallback());
    check_hidden_hunts(&engine);
    check_clip_hunt(&engine, 4716, 1);
    check_clip_hunt(&engine, 5076, 6);
    check_scenario_hunts(&engine);
    check_kick_not_rare(&engine);
}

#[test]
fn synthetic_clip_hunt() {
    let engine = SandboxEngine::new_synthetic();
    check_hidden_hunts(&engine);
    check_clip_hunt(&engine, 5090, 6);
    check_scenario_hunts(&engine);
    check_kick_not_rare(&engine);
}

#[test]
fn synthetic_clip_hunt_kick() {
    let engine = SandboxEngine::new_synthetic();
    let req = DuelRequest {
        profile: &player_preset_by_id("superstar", Lang::En).profile,
        scenario: &scenario_preset_by_id("1v1_wing_cut", Lang::En).scenario,
        tuned_levers: &LeverConfig::from_preset(BuiltinPreset::VanillaOff), tuned_hero: None,
        hero_target: &Default::default(), patch_cfg: &Default::default(), is_watched_match: true, lang: Lang::En,
    };
    let tuned = player_preset_by_id("avg", Lang::En).profile;
    let hunt = |seed, side, id, limit| engine.find_duel_for_clip_paired(&req, Some(&tuned), seed, side, id, limit);
    let (wrapped, found) = hunt(u32::MAX, PodVariant::Tuned, 2804, 4);
    assert!(found && !wrapped.divergent);
    assert_eq!((wrapped.seed, wrapped.scanned_trials), (2, 4));
    assert_eq!(wrapped.tuned.trace.chosen_clip_key, "pack:2804");
    assert_eq!(wrapped.tuned.trace.final_action_id, 1);

    let (skipped, found) = hunt(8, PodVariant::Vanilla, 2802, 0);
    assert!(!found);
    assert_eq!(skipped, engine.find_divergent_duel_paired(&req, Some(&tuned), 8, 512));
    let (first, found) = hunt(8, PodVariant::Vanilla, 2802, 1);
    assert!(found && !first.divergent && first.seed == 8);
    let (better, found) = hunt(8, PodVariant::Vanilla, 2802, 2048);
    assert!(found && better.divergent);
    assert_eq!((better.seed, better.scanned_trials), (10, 3));
    assert_eq!(better.vanilla.telemetry.matched_clip_id, Some(2802));
    assert_ne!(better.tuned.telemetry.matched_clip_id, Some(2802));
    let (fallback, found) = hunt(10, PodVariant::Tuned, 2802, 1);
    assert!(!found);
    assert_eq!(fallback, engine.find_divergent_duel_paired(&req, Some(&tuned), 10, 512));
}

#[test]
fn clip_hints_follow_patch_modes_and_stay_in_bounds() {
    let engine = SandboxEngine::new_synthetic();
    let mut cfg = SianimPatchConfig { enabled_hidden_ids: vec![4716], ..Default::default() };
    assert_eq!(engine.clip_trigger_hint(4716, &cfg).unwrap().action_id, 6);
    cfg.pass_skill_target = crate::patch::PassSkillTarget::Kick;
    assert_eq!(engine.clip_trigger_hint(4716, &cfg).unwrap().action_id, 1);
    assert_eq!(engine.clip_trigger_hint(u32::MAX, &cfg), None);
    for (id, action) in [(2800, 1), (3880, 2), (3970, 3), (5010, 4), (5050, 5), (5090, 6)] {
        let hint = engine.clip_trigger_hint(id, &cfg).unwrap();
        assert_eq!(hint.action_id, action);
        assert!((1.5..=8.5).contains(&hint.dribble_speed_mps));
        assert!((-180.0..=180.0).contains(&hint.exit_angle_deg));
        assert!((0.11..=1.80).contains(&hint.ball_height_m));
    }
}

fn has_cjk(s: &str) -> bool {
    s.chars().any(|c| ('\u{4E00}'..='\u{9FFF}').contains(&c))
}

#[test]
fn presets_ppms_and_rva_notes_have_complete_five_language_coverage() {
    let players = player_presets(Lang::ZhTw);
    let scenarios = scenario_presets(Lang::ZhTw);
    assert_eq!(players.len(), 7);
    assert_eq!(scenarios.len(), 8);
    assert_eq!(SANDBOX_PPM_DEFS.len(), 18);
    assert!(RVA_REFERENCE_NOTES.len() >= 12);

    for dz in [DangerZone::Open, DangerZone::TouchlineTrap, DangerZone::BoxEdgePocket, DangerZone::CounterBreak] {
        assert!(scenarios.iter().any(|s| s.scenario.danger_zone == dz), "missing danger zone {dz:?}");
        for lang in Lang::ALL {
            assert!(!dz.label(lang).is_empty());
        }
    }
    for ppm in SANDBOX_PPM_DEFS {
        for lang in Lang::ALL {
            assert!(!ppm.label.get(lang).is_empty());
        }
        for bad in fm27_tuner_core::vocab::ZH_TW_FORBIDDEN_SIMPLIFIED {
            assert!(!ppm.label.zh_tw.contains(bad), "simplified {bad} in {}", ppm.label.zh_tw);
        }
        assert!(!has_cjk(ppm.label.en));
        assert!(!has_cjk(ppm.label.ko));
    }
    for note in RVA_REFERENCE_NOTES {
        assert!(!note.rva.is_empty());
        for lang in Lang::ALL {
            assert!(!note.topic.get(lang).is_empty());
        }
    }
}

fn showman_target() -> SandboxHeroEvalTarget {
    SandboxHeroEvalTarget {
        apply_to_sandbox_player: true,
        fallback_preset: HeroPresetKind::Showman,
        ..Default::default()
    }
}

#[test]
fn live_config_what_if_and_star_flair_resolution_work_end_to_end() {
    let profile = player_preset_by_id("superstar", Lang::En).profile;
    let van_levers = LeverConfig::from_preset(BuiltinPreset::VanillaOff);
    let mut tun_levers = LeverConfig::from_preset(BuiltinPreset::Balanced);
    tun_levers.star_flair.mode = StarFlairMode::BeyondCap;
    let no_hero = SandboxHeroEvalTarget::default();
    let van = resolve_player_state(&PlayerEvalInput { profile: &profile, levers: &van_levers, hero: None, hero_target: &no_hero, is_watched_match: true });
    let tun = resolve_player_state(&PlayerEvalInput { profile: &profile, levers: &tun_levers, hero: None, hero_target: &no_hero, is_watched_match: true });
    assert!(tun.eff_flair > van.eff_flair && tun.effective_plan == EffectiveStarPlan::BeyondCap);

    let hero = HeroConfig { mode: HeroMode::On, ..HeroConfig::default() };
    let what_if = SandboxWhatIfOverrides { star_mode: Some(StarFlairMode::BeyondCap), hero_mode: Some(HeroMode::On), ..Default::default() };
    let (mut wb_levers, mut wb_hero) = (van_levers.clone(), HeroConfig::default());
    apply_what_if_to_workbench(&what_if, &mut wb_levers, &mut wb_hero);
    assert_eq!(wb_levers.star_flair.mode, StarFlairMode::BeyondCap);
    assert_eq!(wb_hero.mode, HeroMode::On);

    let hero_state = resolve_player_state(&PlayerEvalInput {
        profile: &profile, levers: &tun_levers, hero: Some(&hero), hero_target: &showman_target(), is_watched_match: true,
    });
    assert!(hero_state.hero_mode_applied && hero_state.effective_plan == EffectiveStarPlan::Hero);
}

#[test]
fn synthetic_engine_runs_monte_carlo_divergence_and_reel_cleanly() {
    let engine = SandboxEngine::new_synthetic();
    assert!(engine.is_synthetic_fallback());
    let profile = player_preset_by_id("superstar", Lang::ZhTw).profile;
    let scenario = scenario_preset_by_id("1v1_front", Lang::ZhTw).scenario;
    let mut levers = LeverConfig::from_preset(BuiltinPreset::Balanced);
    levers.star_flair.mode = StarFlairMode::BeyondCap;
    let hero = HeroConfig { mode: HeroMode::On, ..HeroConfig::default() };
    let hero_target = showman_target();
    let mut patch = SianimPatchConfig::default();
    patch.enabled_hidden_ids.push(5098);

    let sim = engine.run_simulation(&SimRequest {
        profile: &profile, scenario: &scenario, tuned_levers: &levers, tuned_hero: Some(&hero),
        hero_target: &hero_target, patch_cfg: &patch, is_watched_match: true, trials: 400, lang: Lang::ZhTw,
    });
    assert_eq!((sim.trials, sim.tier_comparison.len(), sim.hero_arena_comparison.rows.len()), (400, 4, 4));
    assert!(sim.tuned.rare_pct >= sim.vanilla.rare_pct);

    let duel_req = DuelRequest {
        profile: &profile, scenario: &scenario, tuned_levers: &levers, tuned_hero: Some(&hero),
        hero_target: &hero_target, patch_cfg: &patch, is_watched_match: true, lang: Lang::ZhTw,
    };
    let duel = engine.find_divergent_duel(&duel_req, 42, 128);
    assert!(duel.divergent && duel.gate_chain.first_divergent_gate.is_some() && !duel.clip_keys_needed.is_empty());
    assert!(duel.tuned.ball_plan.sample_pos_gltf(duel.tuned.contact_sec).iter().all(|v| v.is_finite()));

    let reel = engine.generate_divergent_reel(&duel_req, 100, 3, DuelMode::Divergent);
    assert_eq!((reel.count, reel.duels.len()), (3, 3));
    assert!(!reel.clip_keys_needed.is_empty());
}

fn check_pool_shares(engine: &SandboxEngine, catalog: Option<&AnimCatalog>) {
    use crate::patch::{HIDDEN_PATCH_SPECS, PassSkillTarget, SkillsLongMode};
    let mut cfg = SianimPatchConfig::default();
    assert!(compute_hidden_move_pool_shares(&cfg, catalog).iter().all(|&(_, pct)| pct == 0.0));
    cfg.enabled_hidden_ids.extend(HIDDEN_PATCH_SPECS.iter().map(|s| s.id));
    cfg.enabled_hidden_ids.push(5098);
    for (target, mode) in [(PassSkillTarget::KickSkillRare, SkillsLongMode::ModeB), (PassSkillTarget::Kick, SkillsLongMode::ModeA)] {
        cfg.pass_skill_target = target;
        cfg.skills_long_mode = mode;
        let sets = engine.bank().build_tuned_sets(&cfg);
        let shares = crate::compute_hidden_move_pool_shares(&cfg, catalog);
        for ((id, pct), spec) in shares.into_iter().zip(HIDDEN_PATCH_SPECS) {
            assert_eq!(id, spec.id);
            let action = u32::from(spec.target_action_id(target));
            let expected = if action == 30 {
                let n = catalog.map_or(1, |c| c.clips().iter().filter(|m| crate::sianim::action_pools::is_base_lunge(m)).count());
                100.0 / (n.max(1) + 1) as f32
            } else {
                let entries = &sets[&action].entries;
                100.0 * entries.iter().filter(|e| e.clip_id == id).count() as f32 / entries.len() as f32
            };
            assert!(pct > 0.0 && (pct - expected).abs() < 1e-5, "{id}: {pct} vs {expected}");
        }
    }
}

#[test]
fn synthetic_pool_shares_follow_action_sets() {
    check_pool_shares(&SandboxEngine::new_synthetic(), None);
}

#[test]
fn live_readonly_sianim_engine_indexes_and_runs_10k_simulation() {
    let dir = std::env::var_os("FM27_SIANIM_DIR")
        .map(std::path::PathBuf::from)
        .unwrap_or_else(|| Path::new("C:/Program Files (x86)/Steam/steamapps/common/Football Manager 27/shared/data/sianim").to_path_buf());
    if !dir.is_dir() { return; }
    let cat = AnimCatalog::load_from_sianim_dir(&dir);
    let engine = SandboxEngine::from_catalog(Some(&cat));
    assert!(!engine.is_synthetic_fallback() && engine.bank().base_entry_count(6) >= 10);
    check_pool_shares(&engine, Some(&cat));
    let profile = player_preset_by_id("superstar", Lang::ZhTw).profile;
    let scenario = scenario_preset_by_id("1v1_front", Lang::ZhTw).scenario;
    let mut levers = LeverConfig::from_preset(BuiltinPreset::Balanced);
    levers.star_flair.mode = StarFlairMode::BeyondCap;
    let hero = HeroConfig { mode: HeroMode::On, ..HeroConfig::default() };
    let hero_target = showman_target();
    let mut patch = SianimPatchConfig::default();
    patch.enabled_hidden_ids.extend([5098, 5099, 5253]);

    let sim = engine.run_simulation(&SimRequest {
        profile: &profile, scenario: &scenario, tuned_levers: &levers, tuned_hero: Some(&hero),
        hero_target: &hero_target, patch_cfg: &patch, is_watched_match: true, trials: 10_000, lang: Lang::ZhTw,
    });
    assert_eq!(sim.trials, 10_000);
    assert!(sim.tuned.rare_pct > sim.vanilla.rare_pct);
    let duel = engine.find_divergent_duel(&DuelRequest {
        profile: &profile, scenario: &scenario, tuned_levers: &levers, tuned_hero: Some(&hero),
        hero_target: &hero_target, patch_cfg: &patch, is_watched_match: true, lang: Lang::ZhTw,
    }, 777, 256);
    assert!(duel.divergent && duel.gate_chain.first_divergent_gate.is_some());
}

#[test]
fn regression_fixes_cover_cb05_and_cm07_to_cm11() {
    use fm27_tuner_core::hero_mode::{
        HERO_PPM_PMRO, HeroArchetype, HeroPlayerEntry, MAX_SAFE_HERO_DRIB_FLOOR,
        MAX_SAFE_HERO_FT_FLOOR,
    };

    let mut hero = HeroConfig { mode: HeroMode::On, ..HeroConfig::default() };
    let mut entry = HeroPlayerEntry::new(4242, HeroPresetKind::Steady);
    entry.allow_gk = true;
    hero.players.push(entry);
    let base_target = SandboxHeroEvalTarget { selected_uid: Some(4242), ..Default::default() };
    let mut gk_prof = player_preset_by_id("gk_sweeper", Lang::En).profile;
    gk_prof.uid = Some(4242);
    let mut custom_spec = hero.preset_spec(HeroPresetKind::Overload);
    custom_spec.drib_rolled_floor = 99;
    custom_spec.ft_rolled_floor = 99;
    custom_spec.ppm_mask |= HERO_PPM_PMRO;
    let what_if = SandboxWhatIfOverrides {
        hero_preset: Some(HeroPresetKind::Overload),
        hero_spec_override: Some(custom_spec),
        ..Default::default()
    };
    let van_levers = LeverConfig::from_preset(BuiltinPreset::VanillaOff);
    let (eff_l, eff_h, eff_t) = what_if.resolve_effective(&van_levers, &hero, &base_target);
    let st = resolve_player_state(&PlayerEvalInput {
        profile: &gk_prof, levers: &eff_l, hero: Some(&eff_h), hero_target: &eff_t, is_watched_match: true,
    });
    assert_eq!(st.hero_preset, Some(HeroPresetKind::Overload));
    assert_eq!(st.ppm & HERO_PPM_PMRO, 0, "PMro must never leak onto GK");
    assert_eq!(st.hero_drib_floor, MAX_SAFE_HERO_DRIB_FLOOR);
    assert_eq!(st.hero_ft_floor, MAX_SAFE_HERO_FT_FLOOR);

    let mut wb_l = van_levers.clone();
    let mut wb_h = hero.clone();
    apply_what_if_to_workbench_for_target(&what_if, &base_target, &mut wb_l, &mut wb_h);
    assert_eq!(wb_h.preset_spec(HeroPresetKind::Overload).drib_rolled_floor, 99);

    let mut star_levers = van_levers.clone();
    star_levers.star_flair.mode = StarFlairMode::BeyondCap;
    let star_prof = player_preset_by_id("superstar", Lang::En).profile;
    let hero_on_star = resolve_player_state(&PlayerEvalInput {
        profile: &star_prof, levers: &star_levers, hero: Some(&hero),
        hero_target: &SandboxHeroEvalTarget { apply_to_sandbox_player: true, ..Default::default() },
        is_watched_match: true,
    });
    assert!(hero_on_star.star_gate_applied && hero_on_star.hero_mode_applied);

    let mut bad_ca_prof = star_prof;
    bad_ca_prof.ca = 190;
    bad_ca_prof.pa = 150;
    let bad_ca_st = resolve_player_state(&PlayerEvalInput {
        profile: &bad_ca_prof, levers: &star_levers, hero: None, hero_target: &Default::default(), is_watched_match: true,
    });
    assert!(!bad_ca_st.star_gate_applied, "ca > pa must fail Star eligibility");

    let plan = BallTrajectoryPlan {
        use_aerial_cross_in: true, phase: BallFlightPhase::AerialOverhead,
        approach_start_xz: [3.6, 2.0], contact_sec: 1.5, contact_xz: [0.0, 0.3],
        release_end_sec: 3.0, end_xz: [0.0, -7.2], peak_height_m: 1.8, owner_after_contact: None,
    };
    assert!((plan.sample_pos_gltf(1.5 - 1e-6)[1] - plan.sample_pos_gltf(1.5)[1]).abs() < 1e-4);

    let eng = SandboxEngine::new_synthetic();
    let sc = scenario_preset_by_id("1v1_rear_chase", Lang::En).scenario;
    let p = player_preset_by_id("avg", Lang::En).profile;
    let req = DuelRequest {
        profile: &p, scenario: &sc, tuned_levers: &van_levers, tuned_hero: None,
        hero_target: &Default::default(), patch_cfg: &SianimPatchConfig::default(), is_watched_match: true, lang: Lang::En,
    };
    let disp = (1..200u32).map(|s| eng.generate_duel(&req, s)).find(|d| d.vanilla.is_dispossessed).expect("dispossessed sample");
    assert!(matches!(disp.vanilla.trace.chosen_clip_key.as_str(), "pack:2949" | "pack:2937" | "pack:2952" | "pack:2973"));

    let mut p4716 = SianimPatchConfig { pass_skill_target: crate::patch::PassSkillTarget::Kick, ..Default::default() };
    p4716.enabled_hidden_ids.push(4716);
    let (sup, wing) = (player_preset_by_id("superstar", Lang::En).profile, scenario_preset_by_id("1v1_wing_cut", Lang::En).scenario);
    let div4716 = eng.find_divergent_duel(&DuelRequest {
        profile: &sup, scenario: &wing, tuned_levers: &van_levers, tuned_hero: None,
        hero_target: &Default::default(), patch_cfg: &p4716, is_watched_match: true, lang: Lang::En,
    }, 1, 256);
    assert!(div4716.divergent && div4716.gate_chain.first_divergent_gate == Some(4));

    let mut arch_h = HeroConfig { mode: HeroMode::On, ..Default::default() };
    let mut ae = HeroPlayerEntry::new(9001, HeroPresetKind::Showman);
    ae.archetype = HeroArchetype::Acrobat;
    arch_h.players.push(ae);
    let at = SandboxHeroEvalTarget { selected_uid: Some(9001), ..Default::default() };
    let (_, eh2, et2) = SandboxWhatIfOverrides { hero_archetype: Some(HeroArchetype::Default), ..Default::default() }
        .resolve_effective(&van_levers, &arch_h, &at);
    let mut sp = player_preset_by_id("avg", Lang::En).profile;
    sp.uid = Some(9001);
    let rs2 = resolve_player_state(&PlayerEvalInput { profile: &sp, levers: &van_levers, hero: Some(&eh2), hero_target: &et2, is_watched_match: true });
    assert_eq!(rs2.ppm, arch_h.preset_spec(HeroPresetKind::Showman).ppm_mask & !HERO_PPM_PMRO);
}
