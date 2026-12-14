//! Pure-Rust FM27 `27.2.0` 1vN Simulation, Live Config Evaluator, 5-Gate Causal Divergence,
//! `rayon`-Parallel Monte Carlo, and Dual-Pod Choreography Engine.

pub mod choreography;
mod choreography_kinematics;
mod choreography_pools;
mod choreography_types;
pub mod divergence;
pub mod duel;
mod duel_attack;
mod duel_defenders;
mod duel_gates;
mod matcher_features;
mod matcher_index;
pub mod monte_carlo;
mod monte_carlo_tables;
pub mod motion_matcher;
pub mod pcg32;
pub mod player_eval;
mod pod_layout;
pub mod presets;
mod presets_ref;
pub mod pressure;
mod what_if;

pub use choreography::{
    ActorSegment, ActorSlot, BallFlightPhase, BallTrajectoryPlan, ChoreographyPools,
    ClipKinematics, ClipRef, DefenderApproachPlan, DispossessionKind, DualPodChoreography,
    DuelActorPlan, DuelMode, DuelPayload, DuelPod, LocoClipEntry, PayloadMeta, PodBuildInput,
    PodLayout, PodVariant, append_post_recovery_segments, assemble_duel_payload,
    build_ball_trajectory_plan, build_pod_choreography, compute_pod_layout, is_pod_pair_divergent,
};
pub use divergence::{
    DivergentReelPayload, DuelRequest, find_divergent_duel, generate_divergent_reel,
    generate_duel_choreography, score_divergence_quality,
};
pub use duel::{
    DecisionBranch, DecisionTrace, DefenderOutcome, DefenderOutcomeKind, DivergenceGateChain,
    DuelGate, FoulKind, GateStatus, GateTelemetry, TrialEnv, TrialEvalResult,
    build_divergence_gate_chain, evaluate_paired_seed, evaluate_trial, is_eval_pair_divergent,
};
pub use monte_carlo::{
    HeroArenaComparison, HeroArenaRow, SimBucketStats, SimMultipliers, SimRequest, SimResult,
    TierComparisonRow, run_simulation,
};
pub use motion_matcher::{
    ActionSet, ActionSetConfig, ClipLabels, DetailedMatchResult, FastMatchResult, FeatureCostItem,
    MatchQuery, MatcherCandidate, MatcherEntry, MotionEvent, MotionMatcherBank, QueryMeta,
    RenormParadoxWarning, detect_renorm_paradox, extract_features, generate_match_query,
    match_action_set_detailed, match_action_set_fast,
};
pub use pcg32::{
    DEFAULT_INC, DEFAULT_SEED, LocText, PCG_MULT, Pcg32, angle_diff, angle_from_dir,
    format_ppm_hex, parse_ppm_hex, pick_lang, round_a, round_dec, shortest_angle_deg,
    wrap_angle_deg, wrap_pi,
};
pub use player_eval::{
    EffectiveStarPlan, EvalNoOpReason, PlayerEvalInput, PlayerGender, ResolvedPlayerState,
    SandboxHeroEvalTarget, SandboxPlayerProfile, SandboxWhatIfOverrides, Stage1Category,
    apply_what_if_to_workbench, apply_what_if_to_workbench_for_target, assemble_attr_block,
    calc_vanilla_eff_flair, eval_fm27_curve8, resolve_player_state, to_raw_100,
};
pub use presets::{
    RVA_REFERENCE_NOTES, RvaFidelity, RvaReferenceNote, SANDBOX_PPM_DEFS, SandboxPlayerPreset,
    SandboxPpmDef, SandboxScenarioConfig, SandboxScenarioPreset, ScenarioMode, player_preset_by_id,
    player_presets, scenario_preset_by_id, scenario_presets, skill_beat_weight,
    skill_cooldown_ticks,
};
pub use pressure::{
    DangerZone, DefenderEffective, DefenderProfileKind, DefenderRole, DefenderSlot,
    MultiDefenderPressure, REAR_SECTOR_MIN_DEG, build_defender_effective,
    compute_multi_defender_pressure, count_opps_in_cone,
};

use crate::sianim::AnimCatalog;

/// Stateful simulation & choreography engine facade backed by either a live
/// FM27 `AnimCatalog` (`pack.cat`) or built-in calibrated synthetic fallback pools.
pub struct SandboxEngine {
    bank: MotionMatcherBank,
    pools: ChoreographyPools,
}

impl SandboxEngine {
    /// Initializes the simulation engine from an optional loaded [`AnimCatalog`].
    pub fn from_catalog(catalog: Option<&AnimCatalog>) -> Self {
        Self {
            bank: MotionMatcherBank::from_catalog(catalog),
            pools: ChoreographyPools::from_catalog(catalog),
        }
    }

    /// Initializes the simulation engine purely with built-in synthetic fallback pools.
    pub fn new_synthetic() -> Self {
        Self::from_catalog(None)
    }

    /// Returns `true` when operating on built-in synthetic fallback pools.
    pub fn is_synthetic_fallback(&self) -> bool {
        self.bank.is_synthetic_fallback()
    }

    /// Borrows the indexed 16-D Motion-Matcher bank.
    pub fn bank(&self) -> &MotionMatcherBank {
        &self.bank
    }

    /// Borrows the curated choreography clip pools.
    pub fn pools(&self) -> &ChoreographyPools {
        &self.pools
    }

    /// Runs `rayon`-parallel Monte Carlo simulation plus 4-tier and Hero Arena tables.
    pub fn run_simulation(&self, req: &SimRequest<'_>) -> SimResult {
        run_simulation(&self.bank, req)
    }

    /// Generates one synchronized `(Vanilla, Tuned)` duel on an explicit PCG32 `seed`.
    pub fn generate_duel(&self, req: &DuelRequest<'_>, seed: u32) -> DuelPayload {
        generate_duel_choreography(&self.bank, &self.pools, req, seed, DuelMode::Random, 1)
    }

    /// Scans up to `max_trials` sequential PCG32 seeds for the highest-clarity genuine divergence.
    pub fn find_divergent_duel(
        &self,
        req: &DuelRequest<'_>,
        base_seed: u32,
        max_trials: u32,
    ) -> DuelPayload {
        find_divergent_duel(&self.bank, &self.pools, req, base_seed, max_trials)
    }

    /// Generates a multi-seed duel reel (`count` clamped to `1..=20`, stride `+10_007`).
    pub fn generate_divergent_reel(
        &self,
        req: &DuelRequest<'_>,
        base_seed: u32,
        count: usize,
        mode: DuelMode,
    ) -> DivergentReelPayload {
        generate_divergent_reel(&self.bank, &self.pools, req, base_seed, count, mode)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::patch::SianimPatchConfig;
    use fm27_tuner_core::hero_mode::{HeroConfig, HeroMode, HeroPresetKind};
    use fm27_tuner_core::{BuiltinPreset, Lang, LeverConfig, StarFlairMode};
    use std::path::Path;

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

    #[test]
    fn live_readonly_sianim_engine_indexes_and_runs_10k_simulation() {
        let dir = std::env::var_os("FM27_SIANIM_DIR")
            .map(std::path::PathBuf::from)
            .unwrap_or_else(|| Path::new("C:/Program Files (x86)/Steam/steamapps/common/Football Manager 27/shared/data/sianim").to_path_buf());
        if !dir.is_dir() { return; }
        let cat = AnimCatalog::load_from_sianim_dir(&dir);
        let engine = SandboxEngine::from_catalog(Some(&cat));
        assert!(!engine.is_synthetic_fallback() && engine.bank().base_entry_count(6) >= 10);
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
            HERO_PPM_PMRO, HeroPlayerEntry, MAX_SAFE_HERO_DRIB_FLOOR, MAX_SAFE_HERO_FT_FLOOR,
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

        use fm27_tuner_core::hero_mode::HeroArchetype;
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
}
