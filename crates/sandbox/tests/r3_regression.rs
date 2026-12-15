//! Round 3 regression verification for `[M3-01]`: symmetric `Action 1` scanning
//! in public `evaluate_paired_seed` when `#4716` targets `PassSkillTarget::Kick`.

use fm27_sandbox::patch::{PassSkillTarget, SianimPatchConfig};
use fm27_sandbox::sianim::AnimCatalog;
use fm27_sandbox::sim::{
    PlayerEvalInput, SandboxEngine, SandboxHeroEvalTarget, TrialEnv, build_defender_effective,
    compute_multi_defender_pressure, compute_pod_layout, evaluate_paired_seed,
    is_eval_pair_divergent, player_preset_by_id, resolve_player_state, scenario_preset_by_id,
};
use fm27_tuner_core::{BuiltinPreset, Lang, LeverConfig};
use std::path::{Path, PathBuf};

const DEFAULT_STEAM_SIANIM_DIR: &str =
    "C:/Program Files (x86)/Steam/steamapps/common/Football Manager 27/shared/data/sianim";

fn live_sianim_dir() -> Option<PathBuf> {
    let dir = std::env::var_os("FM27_SIANIM_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(|| Path::new(DEFAULT_STEAM_SIANIM_DIR).to_path_buf());
    dir.is_dir().then_some(dir)
}

fn assert_paired_fast_vs_detailed_parity(engine: &SandboxEngine, label: &str, spot_seeds: &[u32]) {
    let profile = player_preset_by_id("superstar", Lang::En).profile;
    let scenario = scenario_preset_by_id("1v1_wing_cut", Lang::En).scenario;
    let van_levers = LeverConfig::from_preset(BuiltinPreset::VanillaOff);
    let no_hero = SandboxHeroEvalTarget::default();
    let player = resolve_player_state(&PlayerEvalInput {
        profile: &profile,
        levers: &van_levers,
        hero: None,
        hero_target: &no_hero,
        is_watched_match: true,
    });
    let defs: Vec<_> = scenario.defenders.iter().map(build_defender_effective).collect();
    let pressure = compute_multi_defender_pressure(
        &scenario.defenders,
        scenario.exit_angle_deg,
        scenario.danger_zone,
    );
    let layout = compute_pod_layout(scenario.approach_sec, scenario.carry_speed, false, &defs);
    let patch_4716 = SianimPatchConfig {
        enabled_hidden_ids: vec![4716],
        pass_skill_target: PassSkillTarget::Kick,
        ..Default::default()
    };
    let van_sets = engine.bank().vanilla_sets();
    let tun_sets = engine.bank().build_tuned_sets(&patch_4716);
    let fscale = engine.bank().female_scale();

    let mk_env = |sets, detailed| TrialEnv {
        player: &player,
        scenario: &scenario,
        defenders: &defs,
        pressure: &pressure,
        pod_layout: &layout,
        action_sets: sets,
        female_scale: fscale,
        detailed,
        lang: Lang::En,
    };

    let (vf, tf) = (mk_env(van_sets, false), mk_env(&tun_sets, false));
    let (vd, td) = (mk_env(van_sets, true), mk_env(&tun_sets, true));

    let check_seed = |seed: u32| {
        let (rv_f, rt_f, gc_f) = evaluate_paired_seed(seed, &vf, &tf);
        let (rv_d, rt_d, gc_d) = evaluate_paired_seed(seed, &vd, &td);
        let fast_pair = (is_eval_pair_divergent(&rv_f, &rt_f), gc_f.first_divergent_gate);
        let det_pair = (is_eval_pair_divergent(&rv_d, &rt_d), gc_d.first_divergent_gate);
        assert_eq!(
            fast_pair, det_pair,
            "{label} seed={seed} fast/detailed mismatch: fast={fast_pair:?} det={det_pair:?}"
        );
        assert_eq!(rv_f.matched_clip_id, rv_d.matched_clip_id, "{label} seed={seed} vanilla clip");
        assert_eq!(rt_f.matched_clip_id, rt_d.matched_clip_id, "{label} seed={seed} tuned clip");
    };

    for &seed in spot_seeds {
        check_seed(seed);
    }
    for seed in 1u32..=100 {
        check_seed(seed);
    }
}

#[test]
fn m3_01_evaluate_paired_seed_fast_and_detailed_match_for_clip_4716_kick() {
    let synth = SandboxEngine::new_synthetic();
    assert_paired_fast_vs_detailed_parity(&synth, "synthetic", &[2]);

    let Some(dir) = live_sianim_dir() else {
        return;
    };
    let cat = AnimCatalog::load_from_sianim_dir(&dir);
    let live = SandboxEngine::from_catalog(Some(&cat));
    assert_paired_fast_vs_detailed_parity(&live, "live", &[5, 700]);
}
