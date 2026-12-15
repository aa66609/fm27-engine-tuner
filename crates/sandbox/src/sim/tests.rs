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

    let (skipped, found) = hunt(4, PodVariant::Vanilla, 2802, 0);
    assert!(!found);
    assert_eq!(skipped, engine.find_divergent_duel_paired(&req, Some(&tuned), 4, 512));
    let (first, found) = hunt(4, PodVariant::Vanilla, 2802, 1);
    assert!(found && !first.divergent && first.seed == 4);
    let (better, found) = hunt(4, PodVariant::Vanilla, 2802, 2048);
    assert!(found && better.divergent);
    assert_eq!((better.seed, better.scanned_trials), (5, 2));
    assert_eq!(better.vanilla.telemetry.matched_clip_id, Some(2802));
    assert_ne!(better.tuned.telemetry.matched_clip_id, Some(2802));
    let (fallback, found) = hunt(5, PodVariant::Tuned, 2802, 1);
    assert!(!found);
    assert_eq!(fallback, engine.find_divergent_duel_paired(&req, Some(&tuned), 5, 512));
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
            assert!(!ppm.effect.get(lang).is_empty());
        }
        for bad in fm27_tuner_core::vocab::ZH_TW_FORBIDDEN_SIMPLIFIED {
            assert!(!ppm.label.zh_tw.contains(bad), "simplified {bad} in {}", ppm.label.zh_tw);
            assert!(!ppm.effect.zh_tw.contains(bad), "simplified {bad} in {}", ppm.effect.zh_tw);
        }
        assert!(!has_cjk(ppm.label.en));
        assert!(!has_cjk(ppm.label.ko));
        assert!(!has_cjk(ppm.effect.en));
        assert!(!has_cjk(ppm.effect.ko));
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

#[test]
fn sandbox_ppm_defs_and_duel_pass_hold_bits_match_hub_61_ppm_table() {
    use super::duel_attack::{PeriodicRolls, TrialEnv, eval_dribble_duel};
    use std::collections::BTreeMap;

    const EXPECTED: [(&str, u32, &str); 18] = [
        ("PMtt", 35, "Tries Tricks"),
        ("PMok", 23, "Attempts Overhead Kicks"),
        ("PMoo", 14, "Uses Outside Of Foot"),
        ("PMpo", 27, "Knocks Ball Past Opponent"),
        ("PMro", 51, "Runs With Ball Often"),
        ("PMbr", 52, "Runs With Ball Rarely"),
        ("PMBM", 46, "Likes To Beat Opponent Repeatedly"),
        ("PMdt", 37, "Dives Into Tackles"),
        ("PMnd", 38, "Does Not Dive Into Tackles"),
        ("PMst", 26, "Stops Play"),
        ("PMdb", 30, "Dwells On Ball"),
        ("PMbg", 18, "Plays With Back To Goal"),
        ("PMaw", 34, "Avoids Using Weaker Foot"),
        ("PMcb", 11, "Curls Ball"),
        ("PMlk", 21, "Likes To Lob Keeper"),
        ("PMft", 42, "Tries First Time Shots"),
        ("PMss", 6, "Plays Short Simple Passes"),
        ("PMkb", 7, "Tries Killer Balls Often"),
    ];
    let actual: Vec<(&str, u32, &str)> = SANDBOX_PPM_DEFS.iter().map(|p| (p.code, p.bit, p.label.en)).collect();
    assert_eq!(actual.as_slice(), &EXPECTED);
    let union_mask = SANDBOX_PPM_DEFS.iter().fold(0u64, |acc, p| acc | p.mask());
    assert_eq!(union_mask.count_ones(), 18, "all 18 SANDBOX_PPM_DEFS bits must be unique");

    let van_levers = LeverConfig::from_preset(BuiltinPreset::VanillaOff);
    let empty_sets = BTreeMap::new();
    let run_case = |base_profile: &SandboxPlayerProfile, scenario: &SandboxScenarioConfig, ppm_mask: u64, rolls: &PeriodicRolls| {
        let mut prof = base_profile.clone();
        prof.ppm_mask = ppm_mask;
        let resolved = resolve_player_state(&PlayerEvalInput {
            profile: &prof, levers: &van_levers, hero: None, hero_target: &Default::default(), is_watched_match: true,
        });
        let defs: Vec<DefenderEffective> = scenario.defenders.iter().map(build_defender_effective).collect();
        let pressure = compute_multi_defender_pressure(&scenario.defenders, scenario.exit_angle_deg, scenario.danger_zone);
        let pod_layout = compute_pod_layout(scenario.approach_sec, scenario.carry_speed, false, &defs);
        let env = TrialEnv {
            player: &resolved, scenario, defenders: &defs, pressure: &pressure, pod_layout: &pod_layout,
            action_sets: &empty_sets, female_scale: 1.0, detailed: false, lang: Lang::En,
        };
        let mut qrng = Pcg32::new(1, 1);
        eval_dribble_duel(&env, rolls, &mut qrng, 0, false)
    };

    let base_rolls = PeriodicRolls {
        cached_rng: 42, drib_r: 20, flair_r: 20, tech_r: 20, dec_r: 20, tier_roll: 50,
        l707_passed: false, l2815_passed: false, lob_coeff_pct: 33.3, salt_lock_roll: 0.9,
        rab_roll: 50, pass_lane_roll: 0.90, pref_pass_compare_roll: 0.99,
    };

    // Branch 1 (duel_attack.rs:188): prefer_pass == true -> bits 6 (PMss) & 7 (PMkb) add +0.10; bits 9/10 do not.
    let avg = player_preset_by_id("avg", Lang::En).profile;
    let sc_1v2 = scenario_preset_by_id("1v2_front_rear", Lang::En).scenario;
    let d_none = run_case(&avg, &sc_1v2, 0, &base_rolls);
    assert!(d_none.prefer_pass);
    let d_pmss = run_case(&avg, &sc_1v2, 1 << 6, &base_rolls);
    let d_pmkb = run_case(&avg, &sc_1v2, 1 << 7, &base_rolls);
    let d_both = run_case(&avg, &sc_1v2, (1 << 6) | (1 << 7), &base_rolls);
    let d_pmsp = run_case(&avg, &sc_1v2, 1 << 9, &base_rolls);
    let d_pmps = run_case(&avg, &sc_1v2, 1 << 10, &base_rolls);
    assert!((d_pmss.pass_bias - (d_none.pass_bias + 0.10)).abs() < 1e-12);
    assert!((d_pmkb.pass_bias - (d_none.pass_bias + 0.10)).abs() < 1e-12);
    assert!((d_both.pass_bias - (d_none.pass_bias + 0.10)).abs() < 1e-12);
    assert_eq!(d_pmsp.pass_bias, d_none.pass_bias);
    assert_eq!(d_pmps.pass_bias, d_none.pass_bias);

    // Branch 2 (duel_attack.rs:192): moderate pressure escape -> bit 6 (PMss) sets 0.16; bit 9 (PMsp) stays 0.0.
    let winger = player_preset_by_id("winger", Lang::En).profile;
    let sc_1v1 = scenario_preset_by_id("1v1_front", Lang::En).scenario;
    let m_none = run_case(&winger, &sc_1v1, 0, &base_rolls);
    let m_pmss = run_case(&winger, &sc_1v1, 1 << 6, &base_rolls);
    let m_pmsp = run_case(&winger, &sc_1v1, 1 << 9, &base_rolls);
    assert!(!m_none.prefer_pass);
    assert_eq!(m_none.pass_bias, 0.0);
    assert_eq!(m_pmss.pass_bias, 0.16);
    assert_eq!(m_pmsp.pass_bias, 0.0);

    // Branch 3 (duel_attack.rs:201): hold_tend -> bit 30 (PMdb) enters HoldUp (8); bit 22 (PMdi) / 0 stays EvasiveTurn.
    let mut escape_rolls = base_rolls;
    escape_rolls.pref_pass_compare_roll = 0.01;
    let h_none = run_case(&avg, &sc_1v2, 0, &escape_rolls);
    let h_pmdb = run_case(&avg, &sc_1v2, 1 << 30, &escape_rolls);
    let h_pmdi = run_case(&avg, &sc_1v2, 1 << 22, &escape_rolls);
    assert_eq!(h_pmdb.branch, DecisionBranch::HoldUp);
    assert_eq!(h_pmdb.req_action, 8);
    assert_eq!(h_none.branch, DecisionBranch::EvasiveTurn);
    assert!(h_none.is_supplement, "pressure-escape EvasiveTurn must be tagged as supplement");
    assert!(h_none.rva_tag.contains("supplement"), "unexpected rva_tag: {}", h_none.rva_tag);
    assert_eq!(h_pmdi.branch, DecisionBranch::EvasiveTurn);
}

#[test]
fn a5_what_if_hero_preset_preview_preserves_player_overrides_and_recomputes_pmro() {
    use fm27_tuner_core::hero_mode::{
        HERO_PPM_PMOK, HERO_PPM_PMRO, HeroArchetype, HeroConfig, HeroMode, HeroPlayerEntry,
        HeroPresetKind,
    };
    use fm27_tuner_core::{HeroFileOp, apply_to_config};

    let mut cfg = HeroConfig { mode: HeroMode::On, ..HeroConfig::default() };
    let mut p7 = HeroPlayerEntry::new(7, HeroPresetKind::Steady);
    p7.archetype = HeroArchetype::Street;
    p7.raw_flair_override = Some(88);
    p7.flair_band_override = Some((71, 89));
    p7.drib_floor_override = Some(10);
    p7.ft_floor_override = Some(9);
    p7.rare_prob_override = Some(42);
    p7.ppm_override = Some(HERO_PPM_PMOK);
    cfg.players.push(p7);

    let mut prof = player_preset_by_id("avg", Lang::En).profile;
    prof.uid = Some(7);
    let levers = LeverConfig::from_preset(BuiltinPreset::VanillaOff);
    let target = SandboxHeroEvalTarget {
        apply_to_sandbox_player: true,
        selected_uid: Some(7),
        preset_override: Some(HeroPresetKind::Overload),
        ..Default::default()
    };
    let preview = resolve_player_state(&PlayerEvalInput {
        profile: &prof, levers: &levers, hero: Some(&cfg), hero_target: &target, is_watched_match: true,
    });

    let mut persisted = cfg.clone();
    apply_to_config(
        &mut persisted,
        &HeroFileOp::SetPreset { uid: 7, preset: HeroPresetKind::Overload, note: None },
        Lang::En,
    )
    .unwrap();
    let after_write = resolve_player_state(&PlayerEvalInput {
        profile: &prof,
        levers: &levers,
        hero: Some(&persisted),
        hero_target: &SandboxHeroEvalTarget {
            apply_to_sandbox_player: true,
            selected_uid: Some(7),
            ..Default::default()
        },
        is_watched_match: true,
    });
    assert_eq!(preview.hero_preset, Some(HeroPresetKind::Overload));
    assert_eq!(preview.raw_flair, after_write.raw_flair);
    assert_eq!(preview.hero_flair_min, after_write.hero_flair_min);
    assert_eq!(preview.hero_flair_max, after_write.hero_flair_max);
    assert_eq!(preview.hero_drib_floor, after_write.hero_drib_floor);
    assert_eq!(preview.hero_ft_floor, after_write.hero_ft_floor);
    assert_eq!(preview.ppm, after_write.ppm);
    assert_eq!(preview.hero_drib_floor, 10);
    assert_eq!(preview.ppm & HERO_PPM_PMOK, HERO_PPM_PMOK);

    // Switching away from a custom preset carrying PMro must not leak request_carry_pmro.
    let mut cfg_pmro = HeroConfig { mode: HeroMode::On, ..HeroConfig::default() };
    cfg_pmro.steady.ppm_mask = HERO_PPM_PMRO;
    cfg_pmro.players.push(HeroPlayerEntry::new(9, HeroPresetKind::Steady));
    let mut p9 = player_preset_by_id("avg", Lang::En).profile;
    p9.uid = Some(9);
    let switched = resolve_player_state(&PlayerEvalInput {
        profile: &p9,
        levers: &levers,
        hero: Some(&cfg_pmro),
        hero_target: &SandboxHeroEvalTarget {
            apply_to_sandbox_player: true,
            selected_uid: Some(9),
            preset_override: Some(HeroPresetKind::Showman),
            ..Default::default()
        },
        is_watched_match: true,
    });
    assert_eq!(switched.ppm & HERO_PPM_PMRO, 0, "PMro from old preset must not leak on preset switch");
}

#[test]
fn a6_star_gate_effective_delta_uses_post_remap_flair_baseline() {
    let mut prof = player_preset_by_id("winger", Lang::En).profile;
    prof.flair = 16; // raw 80
    prof.technique = 15; // raw 75
    prof.ca = 155;
    prof.pa = 165;
    prof.reputation = 7500;
    prof.ppm_mask = 0;

    // Direction A: negative remap drops Flair 80 -> 70, T1 VanillaCap rescues it back to 80 (+10 delta).
    let mut neg_levers = LeverConfig::parse_strict("remap 41 1.0 -10.0 1 100\n").unwrap();
    neg_levers.star_flair.mode = StarFlairMode::VanillaCap;
    neg_levers.star_flair.t1.flair_floor = 80;
    neg_levers.star_flair.t1.ppm_mask = 0;
    let st_rescued = resolve_player_state(&PlayerEvalInput {
        profile: &prof, levers: &neg_levers, hero: None,
        hero_target: &SandboxHeroEvalTarget::default(), is_watched_match: true,
    });
    assert!(st_rescued.star_gate_applied);
    assert_eq!(st_rescued.raw_flair, 80);
    assert!(st_rescued.star_gate_effective_delta, "rescuing post-remap 70 -> 80 is a real Star Gate delta");
    assert_eq!(st_rescued.no_op_reason, None);

    // Direction B: positive remap lifts Flair 80 -> 85 with PMtt already present; T1 floor 80 does nothing.
    prof.ppm_mask = 1u64 << 35;
    let mut pos_levers = LeverConfig::parse_strict("remap 41 1.0 5.0 1 100\n").unwrap();
    pos_levers.star_flair.mode = StarFlairMode::VanillaCap;
    pos_levers.star_flair.t1.flair_floor = 80;
    pos_levers.star_flair.t1.ppm_mask = 0;
    let st_maxed = resolve_player_state(&PlayerEvalInput {
        profile: &prof, levers: &pos_levers, hero: None,
        hero_target: &SandboxHeroEvalTarget::default(), is_watched_match: true,
    });
    assert!(st_maxed.star_gate_applied);
    assert!(!st_maxed.star_gate_effective_delta, "post-remap 85 >= floor 80 with no PPM grant is a no-op");
    assert!(matches!(st_maxed.no_op_reason, Some(EvalNoOpReason::StarVanillaCapMaxed { .. })));
}

#[test]
fn a10_motion_matcher_propagates_effective_time_bounds_on_demotion() {
    use std::collections::BTreeMap;
    use super::matcher_features::{
        ActionSetConfig, MatcherEntry, MatchQuery, QueryMeta, build_action_set,
    };
    use super::motion_matcher::{match_action_set_detailed, match_action_set_fast};
    use super::pcg32::ClipLabels;
    use crate::patch::{SchemaTier, builtin_vanilla_schema};

    let make_entry = |clip_id: u32, action_id: u32, feat0: f64, follow_dur: f64| MatcherEntry {
        clip_id,
        base_name: format!("clip_{clip_id}"),
        action_id,
        frame: 60,
        total_frames: 120,
        mirror: false,
        gender_byte: 0,
        side: 0,
        t_blend_in: 0.7,
        t_contact: 1.0,
        t_blend_out: 1.0 + follow_dur,
        feats: [feat0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0],
        labels: ClipLabels::new("test", "test", "test", "test", "test"),
        is_hidden_unlock: false,
        duration_sec: 2.0,
    };

    // Tier 6 (RARE) has min_follow_out = 0.35 + 0.25 = 0.60 and forces demotion via huge cost.
    let mut s6 = builtin_vanilla_schema(SchemaTier::Rare);
    s6.fallback_cost_threshold = 0.01;
    let mut s5 = builtin_vanilla_schema(SchemaTier::Flair);
    s5.fallback_cost_threshold = 9999.0;

    let set6 = build_action_set(
        6,
        vec![make_entry(6001, 6, 100.0, 0.35), make_entry(6002, 6, 102.0, 0.45)],
        &s6,
        ActionSetConfig { fallback_id: 5, flag21: 0, flag22: 0x40 },
    );
    // Tier 5 (FLAIR) has clip 5001 (exact feature match, follow_dur 0.90 > 0.60 -> MUST be rejected!)
    // and clip 5002 (higher feature cost, follow_dur 0.40 <= 0.60 -> MUST be selected!).
    let set5 = build_action_set(
        5,
        vec![make_entry(5001, 5, 0.0, 0.90), make_entry(5002, 5, 2.0, 0.40)],
        &s5,
        ActionSetConfig { fallback_id: 0, flag21: 0, flag22: 0x40 },
    );
    let mut sets = BTreeMap::new();
    sets.insert(6, set6);
    sets.insert(5, set5);

    let q = MatchQuery {
        feats: [0.0; 16],
        meta: QueryMeta { gender: 0, side: 1, seed_byte: 7 },
        param6: 0.5,
        param7: 0.0, // Initially disabled on tier 6; propagated eff_follow=0.60 enables filtering on tier 5!
    };
    let fast = match_action_set_fast(&sets, 6, &q, false);
    let det = match_action_set_detailed(&sets, 6, &q, Lang::En);
    assert!(fast.demoted && det.demoted);
    assert_eq!(fast.action_id, 5);
    assert_eq!(det.action_id, 5);
    assert_eq!(fast.entry.unwrap().clip_id, 5002);
    assert_eq!(det.entry.unwrap().clip_id, 5002);
}

#[test]
fn a13_ratio_mult_returns_none_on_zero_vanilla_with_positive_tuned() {
    use super::monte_carlo_tables::ratio_mult;
    assert_eq!(ratio_mult(0.0, 0.5), None);
    assert_eq!(ratio_mult(0.0, 12.0), None);
    assert_eq!(ratio_mult(0.0, 0.0), Some(1.0));
    assert_eq!(ratio_mult(2.0, 5.0), Some(2.5));

    let engine = SandboxEngine::new_synthetic();
    let prof = player_preset_by_id("low_ability_hero", Lang::En).profile;
    let sc = scenario_preset_by_id("1v1_front", Lang::En).scenario;
    let levers = LeverConfig::from_preset(BuiltinPreset::VanillaOff);
    let hero = fm27_tuner_core::hero_mode::HeroConfig {
        mode: fm27_tuner_core::hero_mode::HeroMode::On,
        ..Default::default()
    };
    let sim = engine.run_simulation(&SimRequest {
        profile: &prof,
        scenario: &sc,
        tuned_levers: &levers,
        tuned_hero: Some(&hero),
        hero_target: &SandboxHeroEvalTarget {
            apply_to_sandbox_player: true,
            fallback_preset: fm27_tuner_core::hero_mode::HeroPresetKind::Overload,
            ..Default::default()
        },
        patch_cfg: &SianimPatchConfig::default(),
        is_watched_match: true,
        trials: 400,
        lang: Lang::En,
    });
    assert_eq!(sim.vanilla.rare_pct, 0.0);
    assert!(sim.tuned.rare_pct > 0.0);
    assert_eq!(sim.multipliers.rare, None, "0% -> +x% must not emit a bogus raw-percent multiplier");
    let json = serde_json::to_string(&sim).unwrap();
    let back: SimResult = serde_json::from_str(&json).unwrap();
    assert_eq!(back.multipliers.rare, None);
}

#[test]
fn a14_dispossession_preserves_pre_disp_clip_and_mirror_in_g4_telemetry() {
    use super::duel_gates::gate_differences;
    let engine = SandboxEngine::new_synthetic();
    let sc = scenario_preset_by_id("1v2_front_rear", Lang::En).scenario;
    let prof = player_preset_by_id("superstar", Lang::En).profile;
    let levers = LeverConfig::from_preset(BuiltinPreset::VanillaOff);
    let p_state = resolve_player_state(&PlayerEvalInput {
        profile: &prof, levers: &levers, hero: None,
        hero_target: &SandboxHeroEvalTarget::default(), is_watched_match: true,
    });
    let defenders: Vec<_> = sc.defenders.iter().map(build_defender_effective).collect();
    let pressure = compute_multi_defender_pressure(&sc.defenders, sc.exit_angle_deg, sc.danger_zone);
    let pod = compute_pod_layout(sc.approach_sec, sc.carry_speed, false, &defenders);
    let sets = engine.bank().vanilla_sets();
    let env = TrialEnv {
        player: &p_state, scenario: &sc, defenders: &defenders, pressure: &pressure,
        pod_layout: &pod, action_sets: sets, female_scale: engine.bank().female_scale(),
        detailed: false, lang: Lang::En,
    };
    let mut found = None;
    for t in 0..2000u32 {
        let (mut r, mut q) = (Pcg32::new(t as u64 + 1, 7), Pcg32::new(t as u64 + 999, 13));
        let res = evaluate_trial(&env, &mut r, &mut q, t);
        if res.chosen_branch == DecisionBranch::Dispossessed && res.telemetry.matched_clip_id.is_some() {
            found = Some(res);
            break;
        }
    }
    let disp = found.expect("expected a dispossessed trial that matched a skill clip before dispossession");
    assert_eq!(disp.matched_clip_id, None, "playback clip stays cleared on dispossession");
    assert!(disp.telemetry.matched_clip_id.is_some(), "G4 telemetry must retain pre-dispossession clip");

    let mut undisp_t = disp.telemetry.clone();
    undisp_t.final_branch = undisp_t.pre_disp_branch;
    undisp_t.dispossessing_def_id = None;
    let diffs = gate_differences(false, true, &disp.telemetry, &undisp_t);
    assert!(!diffs[3], "G4 must NOT diverge when only G5 dispossession differs");
    assert!(diffs[4], "G5 must attribute the dispossession divergence");

    // F4: Dispossessed Tuned side with pre-dispossession hidden clip must NOT emit [Hidden] in summary.
    let mut hidden_disp = disp.telemetry.clone();
    hidden_disp.is_hidden_clip = true;
    hidden_disp.final_branch = DecisionBranch::Dispossessed;
    for lang in [Lang::En, Lang::ZhTw] {
        let chain = super::duel_gates::build_divergence_gate_chain(&p_state, &p_state, &undisp_t, &hidden_disp, lang);
        assert!(
            !chain.summary.contains("[Hidden]") && !chain.summary.contains("[隱藏解封]"),
            "dispossessed tuned side must not emit hidden tag in summary ({lang:?}): {}",
            chain.summary
        );
    }
}

#[test]
fn a18_push_foul_uses_32_push_label_across_five_languages() {
    use super::duel_defenders::{DefenderContestCtx, FoulKind, evaluate_defenders};
    let mut sc = scenario_preset_by_id("1v1_wing_cut", Lang::En).scenario;
    sc.carry_speed = 3.0; // triggers TouchlineTrap tackle_flags |= 0x20 Push branch deterministically
    let prof = player_preset_by_id("avg", Lang::En).profile;
    let levers = LeverConfig::from_preset(BuiltinPreset::VanillaOff);
    let p_state = resolve_player_state(&PlayerEvalInput {
        profile: &prof, levers: &levers, hero: None,
        hero_target: &SandboxHeroEvalTarget::default(), is_watched_match: true,
    });
    let defenders: Vec<_> = sc.defenders.iter().map(build_defender_effective).collect();
    let pressure = compute_multi_defender_pressure(&sc.defenders, sc.exit_angle_deg, sc.danger_zone);
    let pod = compute_pod_layout(sc.approach_sec, sc.carry_speed, false, &defenders);

    let mut push_seed = None;
    for seed in 1..4000u64 {
        let ctx = DefenderContestCtx {
            player: &p_state, defenders: &defenders, pressure: &pressure, pod_layout: &pod,
            danger_zone: sc.danger_zone, carry_speed: sc.carry_speed, exit_angle_deg: sc.exit_angle_deg,
            is_aerial: false, cached_rng: seed as u32, drib_r: 10, skill_sim_code: 0,
            skill_target_idx: None, attacker_released_ball: false, is_hold_up: false, skill_dodge_bonus: 0,
        };
        let mut rng = Pcg32::new(seed, 1);
        let out = evaluate_defenders(&ctx, &mut rng, Lang::En);
        if out.outcomes.iter().any(|o| o.foul_kind == Some(FoulKind::Push)) {
            push_seed = Some(seed);
            break;
        }
    }
    let seed = push_seed.expect("expected a FoulKind::Push outcome on touchline_trap");
    for lang in Lang::ALL {
        let ctx = DefenderContestCtx {
            player: &p_state, defenders: &defenders, pressure: &pressure, pod_layout: &pod,
            danger_zone: sc.danger_zone, carry_speed: sc.carry_speed, exit_angle_deg: sc.exit_angle_deg,
            is_aerial: false, cached_rng: seed as u32, drib_r: 10, skill_sim_code: 0,
            skill_target_idx: None, attacker_released_ball: false, is_hold_up: false, skill_dodge_bonus: 0,
        };
        let mut rng = Pcg32::new(seed, 1);
        let out = evaluate_defenders(&ctx, &mut rng, lang);
        let push = out.outcomes.iter().find(|o| o.foul_kind == Some(FoulKind::Push)).unwrap();
        assert_eq!(push.outcome_label, FoulKind::push_label(lang));
        assert!(push.outcome_label.contains("32"), "{lang:?}: {}", push.outcome_label);
        assert!(!push.outcome_label.contains("28"), "{lang:?}: {}", push.outcome_label);
    }
}

#[test]
fn a20_exit_angle_sign_matches_stage_gltf_minus_x_and_round_trips_clip_hint() {
    use super::matcher_features::{MatcherEntry, MotionEvent, extract_features, generate_match_query};
    use super::matcher_index::ClipTriggerHint;
    use super::pcg32::ClipLabels;

    // 1. Query direction: +90 deg on Stage/Radar = attacker-RIGHT = glTF -X = SI +X.
    //    In extract_features, angle_from_dir(x, y) = atan2(-x, y), so SI +X has NEGATIVE angle f[4].
    let mut sc = scenario_preset_by_id("1v1_front", Lang::En).scenario;
    sc.exit_angle_deg = 90.0;
    let mut rng = Pcg32::new(42, 7);
    let mut sum_f4 = 0.0;
    let n = 500;
    for _ in 0..n {
        let q = generate_match_query(&mut rng, &sc, 0, 1.0);
        sum_f4 += q.feats[4];
    }
    let mean_f4 = sum_f4 / f64::from(n);
    assert!(
        mean_f4 < -0.25,
        "exit_angle_deg=+90 (glTF -X = SI +X) must yield negative SI heading f[4], got {mean_f4}"
    );

    // 2. ClipTriggerHint round-trip: a clip moving straight in and exiting toward SI +X (glTF -X, RIGHT)
    //    must report positive exit_angle_deg.
    let ev_right = MotionEvent {
        t_contact: 1.0, t_in: 0.25, t_out: 1.75,
        root_c: [0.0, 0.0, 0.0],
        root_in: [0.0, -2.5, 0.0],
        root_out: [2.0, 2.0, -0.5], // SI +X = attacker RIGHT = glTF -X
        ball_pos: [0.0, 0.35, 0.11],
        ball_vel_in: [0.0, 3.0, 0.0],
        ball_vel_out: [3.0, 3.0, 0.0],
        side_spin: 0.0, side: 1,
    };
    let entry = MatcherEntry {
        clip_id: 9999,
        base_name: "right_cut".to_string(),
        action_id: 6,
        frame: 60,
        total_frames: 120,
        mirror: false,
        gender_byte: 0,
        side: 1,
        t_blend_in: 0.25,
        t_contact: 1.0,
        t_blend_out: 1.75,
        feats: extract_features(&ev_right, 1.0),
        labels: ClipLabels::new("right_cut", "right_cut", "right_cut", "right_cut", "right_cut"),
        is_hidden_unlock: false,
        duration_sec: 2.0,
    };
    let hint = ClipTriggerHint::from_entry(&entry);
    assert!(
        hint.exit_angle_deg > 10.0,
        "SI +X (glTF -X RIGHT) clip must produce positive Stage exit_angle_deg, got {}",
        hint.exit_angle_deg
    );
}

#[test]
fn f3_fast_and_detailed_match_identically_on_60fps_ieee754_boundaries() {
    use std::collections::BTreeMap;
    use super::matcher_features::{
        ActionSetConfig, MatcherEntry, MatchQuery, QueryMeta, build_action_set,
    };
    use super::motion_matcher::{match_action_set_detailed, match_action_set_fast};
    use super::pcg32::ClipLabels;
    use crate::patch::{SchemaTier, builtin_vanilla_schema};

    let make = |clip_id: u32, action_id: u32, feat0: f64, t_in: f64, t_c: f64, t_out: f64| MatcherEntry {
        clip_id,
        base_name: format!("clip_{clip_id}"),
        action_id,
        frame: 60,
        total_frames: 120,
        mirror: false,
        gender_byte: 0,
        side: 0,
        t_blend_in: t_in,
        t_contact: t_c,
        t_blend_out: t_out,
        feats: [feat0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0],
        labels: ClipLabels::new("t", "t", "t", "t", "t"),
        is_hidden_unlock: false,
        duration_sec: 2.0,
    };

    // Case 1: follow_out boundary (62/60 - 17/60 = 0.7500000000000001 > 0.75).
    // Before F3, flat_follow_out stored (dur + 0.25) = 1.0 and subtracted 0.25 -> 0.75, accepting 1001 in fast only.
    let mut s6 = builtin_vanilla_schema(SchemaTier::Rare);
    s6.fallback_cost_threshold = 0.01;
    let mut s5 = builtin_vanilla_schema(SchemaTier::Flair);
    s5.fallback_cost_threshold = 9999.0;
    let mut sets = BTreeMap::new();
    sets.insert(
        6,
        build_action_set(
            6,
            vec![make(6001, 6, 100.0, 0.0, 1.0, 1.50)], // min_follow_out = 0.50 + 0.25 = 0.75 exact
            &s6,
            ActionSetConfig { fallback_id: 5, flag21: 0, flag22: 0x40 },
        ),
    );
    sets.insert(
        5,
        build_action_set(
            5,
            vec![
                make(5001, 5, 0.0, 0.0, 17.0 / 60.0, 62.0 / 60.0), // fd = 0.7500000000000001 > 0.75 -> rejected
                make(5002, 5, 2.0, 0.0, 1.0, 1.40),                // fd = 0.40 <= 0.75 -> accepted
            ],
            &s5,
            ActionSetConfig { fallback_id: 0, flag21: 0, flag22: 0x40 },
        ),
    );
    let q_follow = MatchQuery {
        feats: [0.0; 16],
        meta: QueryMeta { gender: 0, side: 1, seed_byte: 3 },
        param6: 0.0,
        param7: 0.0,
    };
    let fast_f = match_action_set_fast(&sets, 6, &q_follow, false);
    let det_f = match_action_set_detailed(&sets, 6, &q_follow, Lang::En);
    assert_eq!(fast_f.entry.map(|e| e.clip_id), Some(5002));
    assert_eq!(det_f.entry.map(|e| e.clip_id), Some(5002));

    // Case 2: lead_in boundary (37/60 - 17/60 vs 17/60 + 20/60 < 37/60).
    let mut sets_l = BTreeMap::new();
    sets_l.insert(
        5,
        build_action_set(
            5,
            vec![
                make(5101, 5, 0.0, 17.0 / 60.0, 37.0 / 60.0, 1.5),
                make(5102, 5, 2.0, 0.4, 0.5, 1.5),
            ],
            &s5,
            ActionSetConfig { fallback_id: 0, flag21: 0, flag22: 0x40 },
        ),
    );
    let q_lead = MatchQuery {
        feats: [0.0; 16],
        meta: QueryMeta { gender: 0, side: 1, seed_byte: 3 },
        param6: 20.0 / 60.0,
        param7: 0.0,
    };
    let fast_l = match_action_set_fast(&sets_l, 5, &q_lead, false);
    let det_l = match_action_set_detailed(&sets_l, 5, &q_lead, Lang::En);
    assert_eq!(fast_l.entry.map(|e| e.clip_id), det_l.entry.map(|e| e.clip_id));
}

#[test]
fn f2_both_skipped_action1_bounds_preserve_mc_and_paired_seed_parity() {
    use std::collections::BTreeMap;
    use super::matcher_features::{ActionSetConfig, MatcherEntry, build_action_set};
    use super::motion_matcher::action1_propagated_mins;
    use super::pcg32::ClipLabels;
    use crate::patch::{SchemaTier, builtin_vanilla_schema};

    let make = |clip_id: u32, action_id: u32, feat0: f64, follow_dur: f64| MatcherEntry {
        clip_id,
        base_name: format!("clip_{clip_id}"),
        action_id,
        frame: 60,
        total_frames: 120,
        mirror: false,
        gender_byte: 0,
        side: 0,
        t_blend_in: 0.7,
        t_contact: 1.0,
        t_blend_out: 1.0 + follow_dur,
        feats: [feat0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0],
        labels: ClipLabels::new("t", "t", "t", "t", "t"),
        is_hidden_unlock: false,
        duration_sec: 2.0,
    };

    // Tier 5 propagates eff_follow=0.90 to Action 1; Tier 4 propagates eff_follow=0.50.
    // Both force demotion to Action 1, where 1001 (fd=0.75) passes only under 5->4->1, while 1002 (fd=0.25) is fallback under 4->1.
    let mut s_fail = builtin_vanilla_schema(SchemaTier::Flair);
    s_fail.fallback_cost_threshold = 0.0;
    let mut s1 = builtin_vanilla_schema(SchemaTier::Basic);
    s1.fallback_cost_threshold = 9999.0;

    let mut sets = BTreeMap::new();
    sets.insert(
        6,
        build_action_set(
            6,
            vec![make(6001, 6, 100.0, 0.65)],
            &s_fail,
            ActionSetConfig { fallback_id: 5, flag21: 0, flag22: 0x40 },
        ),
    );
    sets.insert(
        5,
        build_action_set(
            5,
            vec![make(5001, 5, 100.0, 0.65)], // min_follow_out = 0.90
            &s_fail,
            ActionSetConfig { fallback_id: 4, flag21: 0, flag22: 0x40 },
        ),
    );
    sets.insert(
        4,
        build_action_set(
            4,
            vec![make(4001, 4, 100.0, 0.25)], // min_follow_out = 0.50
            &s_fail,
            ActionSetConfig { fallback_id: 1, flag21: 0, flag22: 0x40 },
        ),
    );
    sets.insert(
        1,
        build_action_set(
            1,
            vec![make(1001, 1, 0.0, 0.75), make(1002, 1, 3.0, 0.25)],
            &s1,
            ActionSetConfig { fallback_id: 0, flag21: 0, flag22: 0x40 },
        ),
    );

    assert_ne!(action1_propagated_mins(&sets, 5), action1_propagated_mins(&sets, 4));
    assert!((action1_propagated_mins(&sets, 5).1 - 0.90).abs() < 1e-12);
    assert!((action1_propagated_mins(&sets, 4).1 - 0.50).abs() < 1e-12);

    // Pair an avg (often req=4) vs superstar (often req=5/6) with pools=None and verify fast pair == detailed pair.
    let sc = scenario_preset_by_id("1v1_wing_cut", Lang::En).scenario;
    let avg = player_preset_by_id("avg", Lang::En).profile;
    let sup = player_preset_by_id("superstar", Lang::En).profile;
    let van_lev = LeverConfig::from_preset(BuiltinPreset::VanillaOff);
    let bal_lev = LeverConfig::from_preset(BuiltinPreset::Balanced);
    let van_p = resolve_player_state(&PlayerEvalInput {
        profile: &avg, levers: &van_lev, hero: None,
        hero_target: &SandboxHeroEvalTarget::default(), is_watched_match: true,
    });
    let tun_p = resolve_player_state(&PlayerEvalInput {
        profile: &sup, levers: &bal_lev, hero: None,
        hero_target: &SandboxHeroEvalTarget::default(), is_watched_match: true,
    });
    let defenders: Vec<_> = sc.defenders.iter().map(build_defender_effective).collect();
    let pressure = compute_multi_defender_pressure(&sc.defenders, sc.exit_angle_deg, sc.danger_zone);
    let pod = compute_pod_layout(sc.approach_sec, sc.carry_speed, false, &defenders);
    let van_env = TrialEnv {
        player: &van_p, scenario: &sc, defenders: &defenders, pressure: &pressure,
        pod_layout: &pod, action_sets: &sets, female_scale: 1.0, detailed: false, lang: Lang::En,
    };
    let tun_env = TrialEnv {
        player: &tun_p, scenario: &sc, defenders: &defenders, pressure: &pressure,
        pod_layout: &pod, action_sets: &sets, female_scale: 1.0, detailed: false, lang: Lang::En,
    };
    let mut hits = 0usize;
    for seed in 0..400u32 {
        let streams = super::monte_carlo_tables::trial_rngs(seed);
        let (vf, tf, fast_diffs) = super::monte_carlo::evaluate_fast_pair(
            None, (&van_env, &tun_env), seed, seed, streams, false, false, true,
        );
        let (mut rv, mut qv) = streams;
        let (mut rt, mut qt) = streams;
        let vd = super::duel::evaluate_trial_with_kick1(&van_env, &mut rv, &mut qv, seed, true);
        let td = super::duel::evaluate_trial_with_kick1(&tun_env, &mut rt, &mut qt, seed, true);
        let det_div = super::duel::is_eval_pair_divergent_for_genders(&vd, &td, true);
        let det_diffs = if det_div {
            super::duel_gates::gate_differences(true, true, &vd.telemetry, &td.telemetry)
        } else {
            [false; 5]
        };
        assert_eq!(fast_diffs, det_diffs, "seed {seed}: fast vs detailed diffs mismatch");
        if vd.requested_action_id == 4 && td.requested_action_id >= 5
            && vd.final_action_id == 1 && td.final_action_id == 1
            && vd.matched_clip_id != td.matched_clip_id
        {
            hits += 1;
            assert_eq!(vf.matched_clip_id, vd.matched_clip_id);
            assert_eq!(tf.matched_clip_id, td.matched_clip_id);
            // Also verify evaluate_paired_seed catches the same divergence.
            let (vp, tp, chain) = super::duel::evaluate_paired_seed(seed, &van_env, &tun_env);
            if vp.requested_action_id == 4 && tp.requested_action_id >= 5
                && vp.final_action_id == 1 && tp.final_action_id == 1
            {
                assert_ne!(vp.matched_clip_id, tp.matched_clip_id);
                assert!(chain.first_divergent_gate.is_some());
            }
        }
    }
    assert!(hits > 0, "expected >= 1 synthetic both-skip Action-1 bound divergence hit");
}
