//! Lightweight 8-scenario paired live preview evaluator for Theater quick-selector
//! and Sandbox cross-scenario comparison radar/bars.

use fm27_tuner_core::{BuiltinPreset, Lang, LeverConfig};
use serde::{Deserialize, Serialize};

use crate::patch::PassSkillTarget;

use super::choreography::ChoreographyPools;
use super::divergence::DuelRequest;
use super::duel::{DecisionBranch, TrialEnv, paired_seed_rngs};
use super::duel_gates::{attrs_differ, first_gate};
use super::monte_carlo::evaluate_fast_pair;
use super::motion_matcher::MotionMatcherBank;
use super::player_eval::{
    PlayerEvalInput, SandboxHeroEvalTarget, SandboxPlayerProfile, resolve_player_state,
};
use super::pod_layout::compute_pod_layout;
use super::presets::{SandboxScenarioConfig, SandboxScenarioPreset, ScenarioMode, scenario_presets};
use super::pressure::{DangerZone, build_defender_effective, compute_multi_defender_pressure};

/// Live paired outcome preview for one of the 8 built-in FM27 scenarios on a single seed.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ScenarioPreviewRow {
    pub id: String,
    pub label: String,
    pub subtitle: String,
    pub badge: String,
    pub defender_count: usize,
    pub danger_zone: DangerZone,
    pub divergent: bool,
    pub first_divergent_gate: Option<u8>,
    pub vanilla_branch: DecisionBranch,
    pub tuned_branch: DecisionBranch,
    pub vanilla_short: String,
    pub tuned_short: String,
    pub tuned_is_hidden: bool,
    pub vanilla_success_pct: f32,
    pub tuned_success_pct: f32,
}

/// Preserves the localized preset badge unless the live defender count has changed.
pub fn live_scenario_badge(sp: &SandboxScenarioPreset, defender_count: usize, lang: Lang) -> String {
    if defender_count != sp.scenario.defenders.len() {
        format!("1v{defender_count}")
    } else {
        sp.badge_for(lang).to_owned()
    }
}

fn branch_success_score(br: DecisionBranch, is_hidden: bool, beaten: bool) -> f32 {
    let base = match br {
        DecisionBranch::Rare => if is_hidden { 95.0 } else { 88.0 },
        DecisionBranch::Rabona | DecisionBranch::Overhead | DecisionBranch::Trivela => 86.0,
        DecisionBranch::Flair => 76.0,
        DecisionBranch::Basic => 62.0,
        DecisionBranch::EvasiveTurn => 54.0,
        DecisionBranch::PassEscape | DecisionBranch::BackheelEscape => 48.0,
        DecisionBranch::NormalDribble => 44.0,
        DecisionBranch::HoldUp => 38.0,
        DecisionBranch::Dispossessed => 12.0,
    };
    if beaten { (base + 5.0_f32).min(98.0) } else { base }
}

struct PreviewCtx<'a> {
    bank: &'a MotionMatcherBank,
    pools: &'a ChoreographyPools,
    van_p: &'a super::player_eval::ResolvedPlayerState,
    tun_p: &'a super::player_eval::ResolvedPlayerState,
    tun_sets: &'a std::collections::BTreeMap<u32, super::motion_matcher::ActionSet>,
    scan_action1: bool,
    allow_5253: bool,
    seed: u32,
    tid: u32,
    lang: Lang,
}

fn evaluate_one_scenario_preview(
    ctx: &PreviewCtx<'_>,
    sp: &SandboxScenarioPreset,
    sc: &SandboxScenarioConfig,
) -> ScenarioPreviewRow {
    let defenders: Vec<_> = sc.defenders.iter().map(build_defender_effective).collect();
    let pressure = compute_multi_defender_pressure(&sc.defenders, sc.exit_angle_deg, sc.danger_zone);
    let pod_layout = compute_pod_layout(
        sc.approach_sec, sc.carry_speed, sc.mode == ScenarioMode::OverheadShot, &defenders,
    );
    let env_v = TrialEnv {
        player: ctx.van_p, scenario: sc, defenders: &defenders, pressure: &pressure,
        pod_layout: &pod_layout, action_sets: ctx.bank.vanilla_sets(),
        female_scale: ctx.bank.female_scale(), detailed: false, lang: ctx.lang,
    };
    let env_t = TrialEnv {
        player: ctx.tun_p, scenario: sc, defenders: &defenders, pressure: &pressure,
        pod_layout: &pod_layout, action_sets: ctx.tun_sets,
        female_scale: ctx.bank.female_scale(), detailed: false, lang: ctx.lang,
    };
    let (rng, query, _) = paired_seed_rngs(ctx.seed);
    let (res_v, res_t, diffs) = evaluate_fast_pair(
        Some(ctx.pools), (&env_v, &env_t), ctx.seed, ctx.tid, (rng, query),
        ctx.scan_action1, ctx.allow_5253, attrs_differ(ctx.van_p, ctx.tun_p),
    );
    let first_divergent_gate = first_gate(&diffs);

    ScenarioPreviewRow {
        id: sp.id.to_owned(),
        label: sp.label_for(ctx.lang).to_owned(),
        subtitle: sp.subtitle_for(ctx.lang).to_owned(),
        badge: live_scenario_badge(sp, sc.defenders.len(), ctx.lang),
        defender_count: sc.defenders.len(),
        danger_zone: sc.danger_zone,
        divergent: first_divergent_gate.is_some(),
        first_divergent_gate,
        vanilla_branch: res_v.chosen_branch,
        tuned_branch: res_t.chosen_branch,
        vanilla_short: res_v.chosen_branch.short_label(ctx.lang).to_owned(),
        tuned_short: res_t.chosen_branch.short_label(ctx.lang).to_owned(),
        tuned_is_hidden: res_t.is_hidden_clip,
        vanilla_success_pct: branch_success_score(res_v.chosen_branch, res_v.is_hidden_clip, res_v.any_slip || res_v.any_dummy),
        tuned_success_pct: branch_success_score(res_t.chosen_branch, res_t.is_hidden_clip, res_t.any_slip || res_t.any_dummy),
    }
}

/// Evaluates all 8 official FM27 scenarios on `seed` with optional independent Tuned player profile.
pub fn evaluate_all_scenario_previews(
    bank: &MotionMatcherBank,
    pools: &ChoreographyPools,
    req: &DuelRequest<'_>,
    tuned_profile_override: Option<&SandboxPlayerProfile>,
    seed: u32,
) -> Vec<ScenarioPreviewRow> {
    let tuned_profile = tuned_profile_override.unwrap_or(req.profile);
    let van_levers = LeverConfig::from_preset(BuiltinPreset::VanillaOff);
    let no_hero = SandboxHeroEvalTarget::default();
    let van_p = resolve_player_state(&PlayerEvalInput {
        profile: req.profile, levers: &van_levers, hero: None,
        hero_target: &no_hero, is_watched_match: req.is_watched_match,
    });
    let tun_p = resolve_player_state(&PlayerEvalInput {
        profile: tuned_profile, levers: req.tuned_levers, hero: req.tuned_hero,
        hero_target: req.hero_target, is_watched_match: req.is_watched_match,
    });
    let tun_sets = bank.build_tuned_sets(req.patch_cfg);
    let scan_action1 = req.patch_cfg.is_hidden_enabled(4716)
        && req.patch_cfg.pass_skill_target == PassSkillTarget::Kick;
    let ctx = PreviewCtx {
        bank, pools, van_p: &van_p, tun_p: &tun_p, tun_sets: &tun_sets,
        scan_action1, allow_5253: req.patch_cfg.is_hidden_enabled(5253),
        seed, tid: seed % 100_000, lang: req.lang,
    };
    scenario_presets(req.lang).iter().map(|sp| {
        let sc = if req.scenario.preset_id == sp.id { req.scenario } else { &sp.scenario };
        evaluate_one_scenario_preview(&ctx, sp, sc)
    }).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::patch::SianimPatchConfig;
    use crate::sim::presets::{player_preset_by_id, scenario_preset_by_id};
    use crate::sim::SandboxEngine;
    use fm27_tuner_core::StarFlairMode;

    #[test]
    fn dual_player_pk_previews_cover_all_8_scenarios_and_diverge_avg_vs_superstar() {
        let eng = SandboxEngine::new_synthetic();
        let van = player_preset_by_id("avg", Lang::ZhTw).profile;
        let tun = player_preset_by_id("superstar", Lang::ZhTw).profile;
        let sc = scenario_preset_by_id("1v3_danger_pocket", Lang::ZhTw).scenario;
        let mut levers = LeverConfig::from_preset(BuiltinPreset::Balanced);
        levers.star_flair.mode = StarFlairMode::BeyondCap;
        let patch = SianimPatchConfig::default();
        let req = DuelRequest {
            profile: &van,
            scenario: &sc,
            tuned_levers: &levers,
            tuned_hero: None,
            hero_target: &SandboxHeroEvalTarget::default(),
            patch_cfg: &patch,
            is_watched_match: true,
            lang: Lang::ZhTw,
        };
        let rows = eng.preview_all_scenarios(&req, Some(&tun), 0x3F2A_91C4);
        assert_eq!(rows.len(), 8);
        assert!(rows.iter().any(|r| r.divergent));
        let duel = eng.generate_duel_paired(&req, Some(&tun), 0x3F2A_91C4);
        assert_ne!(duel.vanilla.trace.eff_flair, duel.tuned.trace.eff_flair);
        assert_eq!(duel.vanilla.actors[0].label, van.name);
        assert_eq!(duel.tuned.actors[0].label, tun.name);
    }

    #[test]
    fn cross_gender_same_profile_vanilla_rabona_and_5253_preview_match_stage() {
        let eng = SandboxEngine::new_synthetic();
        let van = player_preset_by_id("superstar", Lang::En).profile;
        let mut tun = van.clone();
        tun.gender = crate::sim::player_eval::PlayerGender::Female;
        let sc = scenario_preset_by_id("rabona_cross", Lang::En).scenario;
        let levers = LeverConfig::from_preset(BuiltinPreset::VanillaOff);
        let patch = SianimPatchConfig::default();
        let req = DuelRequest {
            profile: &van, scenario: &sc, tuned_levers: &levers, tuned_hero: None,
            hero_target: &SandboxHeroEvalTarget::default(), patch_cfg: &patch,
            is_watched_match: true, lang: Lang::En,
        };
        let duel = eng.generate_duel_paired(&req, Some(&tun), 1);
        assert_eq!(duel.divergent, duel.gate_chain.first_divergent_gate.is_some());

        let mut p5253 = SianimPatchConfig::default();
        p5253.toggle_hidden(5253);
        let avg = player_preset_by_id("avg", Lang::En).profile;
        let sc2 = scenario_preset_by_id("1v2_front_rear", Lang::En).scenario;
        let req2 = DuelRequest {
            profile: &avg, scenario: &sc2, tuned_levers: &levers, tuned_hero: None,
            hero_target: &SandboxHeroEvalTarget::default(), patch_cfg: &p5253,
            is_watched_match: true, lang: Lang::En,
        };
        for seed in 0..32u32 {
            let d = eng.generate_duel_paired(&req2, None, seed);
            let rows = eng.preview_all_scenarios(&req2, None, seed);
            let row = rows.iter().find(|r| r.id == "1v2_front_rear").unwrap();
            assert_eq!(row.divergent, d.divergent, "seed={seed}");
            assert_eq!(row.first_divergent_gate, d.gate_chain.first_divergent_gate, "seed={seed}");
        }
    }

    fn verify_preview(eng: &SandboxEngine, req: &DuelRequest<'_>, tun: &SandboxPlayerProfile, seed: u32) {
        let rows = eng.preview_all_scenarios(req, Some(tun), seed);
        assert_eq!(rows.len(), 8);
        for (sp, row) in scenario_presets(req.lang).iter().zip(rows) {
            assert_eq!(row.id, sp.id);
            let scenario = if req.scenario.preset_id == row.id { req.scenario } else { &sp.scenario };
            let stage_req = DuelRequest { scenario, ..*req };
            let duel = eng.generate_duel_paired(&stage_req, Some(tun), seed);
            let gate = duel.gate_chain.first_divergent_gate;
            assert_eq!(row.defender_count, scenario.defenders.len());
            if row.defender_count == sp.scenario.defenders.len() {
                assert_eq!(row.badge, sp.badge_for(req.lang));
            } else {
                assert_eq!(row.badge, format!("1v{}", row.defender_count));
            }
            assert_eq!(row.danger_zone, scenario.danger_zone);
            assert_eq!((row.vanilla_branch, row.tuned_branch), (duel.vanilla.trace.chosen_branch, duel.tuned.trace.chosen_branch));
            assert_eq!((row.divergent, row.first_divergent_gate), (duel.divergent, gate), "{} seed={seed}", row.id);
            assert_eq!(duel.divergent, gate.is_some());
        }
    }

    fn verify_scan_and_frequency(eng: &SandboxEngine, req: &DuelRequest<'_>, tun: &SandboxPlayerProfile) {
        let sim = eng.run_simulation_paired(&crate::sim::SimRequest {
            profile: req.profile, scenario: req.scenario, tuned_levers: req.tuned_levers,
            tuned_hero: req.tuned_hero, hero_target: req.hero_target, patch_cfg: req.patch_cfg,
            is_watched_match: req.is_watched_match, trials: 10_000, lang: req.lang,
        }, Some(tun));
        let expected = crate::sim::divergence::stage_divergence_pct_for_trials(eng, req, tun, sim.trials);
        assert_eq!(sim.single_duel_divergence_pct, expected, "{} vs {} on {}", req.profile.name, tun.name, req.scenario.preset_id);
        let found = eng.find_divergent_duel_paired(req, Some(tun), 0, 32);
        let any = (0..32).any(|seed| eng.generate_duel_paired(req, Some(tun), seed).divergent);
        assert_eq!(found.divergent, any);
    }

    fn cross_gender_previews(eng: &SandboxEngine) {
        let mut tun = player_preset_by_id("superstar", Lang::En).profile;
        tun.gender = crate::sim::PlayerGender::Female;
        for player in ["superstar", "avg"] {
            let van = player_preset_by_id(player, Lang::En).profile;
            let mut levers = LeverConfig::from_preset(BuiltinPreset::VanillaOff);
            if player == "avg" {
                levers = LeverConfig::from_preset(BuiltinPreset::Balanced);
                levers.star_flair.mode = StarFlairMode::BeyondCap;
            }
            let req = DuelRequest {
                profile: &van, scenario: &scenario_preset_by_id("1v1_front", Lang::En).scenario,
                tuned_levers: &levers, tuned_hero: None, hero_target: &SandboxHeroEvalTarget::default(),
                patch_cfg: &SianimPatchConfig::default(), is_watched_match: true, lang: Lang::En,
            };
            for seed in (0..32).chain([0x3F2A_91C4, u32::MAX]) {
                verify_preview(eng, &req, &tun, seed);
            }
            for sp in scenario_presets(req.lang) {
                let scenario_req = DuelRequest { scenario: &sp.scenario, ..req };
                verify_scan_and_frequency(eng, &scenario_req, &tun);
            }
        }
    }

    #[test]
    fn cross_gender_preview_matches_stage_on_synthetic_catalog() {
        cross_gender_previews(&SandboxEngine::new_synthetic());
    }

    fn live_engine() -> Option<SandboxEngine> {
        let dir = std::env::var_os("FM27_SIANIM_DIR")?;
        let catalog = crate::sianim::AnimCatalog::load_from_sianim_dir(std::path::Path::new(&dir));
        let eng = SandboxEngine::from_catalog(Some(&catalog));
        assert!(!eng.is_synthetic_fallback());
        Some(eng)
    }

    #[test]
    fn cross_gender_preview_matches_stage_on_live_catalog() {
        if let Some(eng) = live_engine() { cross_gender_previews(&eng); }
    }

    #[test]
    fn live_4716_kick_wing_cut_matches_stage_over_10k_trials() {
        let Some(eng) = live_engine() else { return };
        let profile = player_preset_by_id("superstar", Lang::En).profile;
        for enabled_hidden_ids in [vec![4716], vec![4716, 5253]] {
            let patch = SianimPatchConfig { enabled_hidden_ids, pass_skill_target: PassSkillTarget::Kick, ..Default::default() };
            let req = DuelRequest {
                profile: &profile, scenario: &scenario_preset_by_id("1v1_wing_cut", Lang::En).scenario,
                tuned_levers: &LeverConfig::from_preset(BuiltinPreset::VanillaOff), tuned_hero: None,
                hero_target: &SandboxHeroEvalTarget::default(), patch_cfg: &patch,
                is_watched_match: true, lang: Lang::En,
            };
            verify_scan_and_frequency(&eng, &req, &profile);
            verify_preview(&eng, &req, &profile, 142);
        }
    }

    #[test]
    fn active_preview_tracks_edits_and_preserves_other_presets() {
        let mut sc = scenario_preset_by_id("1v1_front", Lang::En).scenario;
        sc.carry_speed = 8.1;
        sc.exit_angle_deg = -73.0;
        sc.defenders = scenario_preset_by_id("1v3_danger_pocket", Lang::En).scenario.defenders;
        sc.danger_zone = DangerZone::CounterBreak;
        let req = DuelRequest {
            profile: &player_preset_by_id("avg", Lang::En).profile, scenario: &sc,
            tuned_levers: &LeverConfig::from_preset(BuiltinPreset::Balanced), tuned_hero: None,
            hero_target: &SandboxHeroEvalTarget::default(), patch_cfg: &SianimPatchConfig::default(),
            is_watched_match: true, lang: Lang::En,
        };
        let eng = SandboxEngine::new_synthetic();
        for seed in 0..12 {
            verify_preview(&eng, &req, &player_preset_by_id("superstar", Lang::En).profile, seed);
        }
    }

    #[test]
    fn hidden_5253_preserves_earliest_causal_gate_for_avg_vs_superstar() {
        let eng = SandboxEngine::new_synthetic();
        let mut patch = SianimPatchConfig::default();
        patch.toggle_hidden(5253);
        let tun = player_preset_by_id("superstar", Lang::En).profile;
        let req = DuelRequest {
            profile: &player_preset_by_id("avg", Lang::En).profile,
            scenario: &scenario_preset_by_id("1v2_front_rear", Lang::En).scenario,
            tuned_levers: &LeverConfig::from_preset(BuiltinPreset::VanillaOff),
            tuned_hero: None, hero_target: &SandboxHeroEvalTarget::default(),
            patch_cfg: &patch, is_watched_match: true, lang: Lang::En,
        };
        let mut hidden_hits = 0;
        for seed in 0..256 {
            let d = eng.generate_duel_paired(&req, Some(&tun), seed);
            if !d.tuned.trace.defender_outcomes.iter().any(|o| o.clip_key == "pack:5253") { continue; }
            hidden_hits += 1;
            let rows = eng.preview_all_scenarios(&req, Some(&tun), seed);
            let row = rows.iter().find(|r| r.id == req.scenario.preset_id).unwrap();
            assert_eq!(row.divergent, d.divergent);
            assert_eq!(row.first_divergent_gate, d.gate_chain.first_divergent_gate, "seed={seed}");
        }
        assert!(hidden_hits > 0);
        verify_scan_and_frequency(&eng, &req, &tun);
        let mut female = tun;
        female.gender = crate::sim::PlayerGender::Female;
        for seed in 0..64 {
            verify_preview(&eng, &req, &female, seed);
        }
        verify_scan_and_frequency(&eng, &req, &female);
    }
}
