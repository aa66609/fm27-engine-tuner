//! Pure-Rust FM27 `27.2.0` 1vN Simulation, Live Config Evaluator, 5-Gate Causal Divergence,
//! `rayon`-Parallel Monte Carlo, Dual-Pod Choreography, and 60Hz Deterministic Stage Runtime.

pub mod choreography;
mod choreography_defenders;
mod choreography_kinematics;
mod choreography_pools;
mod choreography_types;
mod clip_hunt;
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
pub mod scenario_preview;
pub mod stage_ball;
mod stage_ball_plan;
pub mod stage_physics;
mod stage_physics_resolve;
pub mod stage_pose;
pub mod stage_runtime;
mod stage_runtime_bake;
mod what_if;

pub use choreography::{
    ActorSegment, ActorSlot, BallFlightPhase, BallTrajectoryPlan, ChoreographyPools,
    ClipKinematics, ClipRef, DefenderApproachPlan, DispossessionKind, DualPodChoreography,
    DuelActorPlan, DuelMode, DuelPayload, DuelPod, LocoClipEntry, PayloadMeta, PodBuildInput,
    PodLayout, PodVariant, append_post_recovery_segments, assemble_duel_payload,
    assemble_duel_payload_with_genders, build_ball_trajectory_plan, build_pod_choreography,
    compute_pod_layout, is_pod_pair_divergent,
};
pub use divergence::{
    DivergentReelPayload, DuelRequest, decorate_duel_summary, find_divergent_duel,
    find_divergent_duel_paired, generate_divergent_reel, generate_divergent_reel_paired,
    generate_duel_choreography, generate_duel_choreography_paired, score_divergence_quality,
};
pub use duel::{
    DecisionBranch, DecisionTrace, DefenderOutcome, DefenderOutcomeKind, DivergenceGateChain,
    DuelGate, FoulKind, GateStatus, GateTelemetry, TrialEnv, TrialEvalResult,
    build_divergence_gate_chain, evaluate_paired_seed, evaluate_trial, is_eval_pair_divergent,
    is_eval_pair_divergent_for_genders,
};
pub use matcher_index::{ClipTriggerHint, compute_hidden_move_pool_shares};
pub use monte_carlo::{
    HeroArenaComparison, HeroArenaRow, SimBucketStats, SimMultipliers, SimRequest, SimResult,
    TierComparisonRow, run_simulation, run_simulation_paired, run_simulation_with_pools,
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
pub use scenario_preview::{ScenarioPreviewRow, evaluate_all_scenario_previews, live_scenario_badge};
pub use stage_ball::{
    AerialCrossPlan, ApproachDribblePlan, DispossessionBallPlan, HermiteSeg, PodBallEval,
    PodBallMode, PodBallPlan, PostSeg1BallPlan, eval_post_seg1_ball, evaluate_approach_dribble,
    evaluate_ball_opacity, evaluate_hermite_seg, evaluate_pod_ball, make_optimal_arrival_hermite,
    step_ball_spin_quat,
};
pub use stage_ball_plan::{build_approach_dribble_plan, build_pod_ball_plan};
pub use stage_physics::{
    AttackerTrackSample, BlendedActorEval, CylinderActorEntry, EvaluatedSegment, IncomingBallPlan,
    PursuitSample, ResolvedActor, ResolvedSegment, STAGE_BALL_FADE_END_R, STAGE_BALL_FADE_START_R,
    STAGE_BLEND_SEC, STAGE_FPS, STAGE_POST_RECOVERY_BLEND_SEC, STAGE_TURF_DECEL, active_seg_index,
    evaluate_actor_blended, evaluate_incoming_ball, evaluate_segment,
};
pub use stage_physics_resolve::{
    measure_clip_natural_speed, resolve_actor_segments, solve_pod_cylinder_separation,
};
pub use stage_pose::{
    LoopCrossfadeReq, LoopingPoseEval, WorldSkeletonInput, blend_bone_poses,
    build_synthetic_world_skeleton, build_world_skeleton_from_bones,
    eval_looping_pose_with_crossfade, q_slerp, rotate_xz, smoothstep01,
};
pub use stage_runtime::{
    EvaluatedActorFrame, EvaluatedBallFrame, EvaluatedPodFrame, ResolvedDuelRuntime,
};

use crate::patch::SianimPatchConfig;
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

    /// Suggests scenario settings for an indexed contact in the active patch configuration.
    pub fn clip_trigger_hint(&self, clip_id: u32, patch_cfg: &SianimPatchConfig) -> Option<ClipTriggerHint> {
        self.bank.clip_trigger_hint(clip_id, patch_cfg)
    }

    /// Borrows the curated choreography clip pools.
    pub fn pools(&self) -> &ChoreographyPools {
        &self.pools
    }

    /// Runs `rayon`-parallel Monte Carlo simulation plus 4-tier and Hero Arena tables.
    pub fn run_simulation(&self, req: &SimRequest<'_>) -> SimResult {
        run_simulation_with_pools(&self.bank, Some(&self.pools), req)
    }

    /// Runs `rayon`-parallel Monte Carlo simulation supporting Dual-Player PK.
    pub fn run_simulation_paired(
        &self,
        req: &SimRequest<'_>,
        tuned_profile: Option<&SandboxPlayerProfile>,
    ) -> SimResult {
        run_simulation_paired(&self.bank, Some(&self.pools), req, tuned_profile)
    }

    /// Generates one synchronized `(Vanilla, Tuned)` duel on an explicit PCG32 `seed`.
    pub fn generate_duel(&self, req: &DuelRequest<'_>, seed: u32) -> DuelPayload {
        generate_duel_choreography(&self.bank, &self.pools, req, seed, DuelMode::Random, 1)
    }

    /// Generates one synchronized `(Vanilla, Tuned)` duel supporting Dual-Player PK.
    pub fn generate_duel_paired(
        &self,
        req: &DuelRequest<'_>,
        tuned_profile: Option<&SandboxPlayerProfile>,
        seed: u32,
    ) -> DuelPayload {
        generate_duel_choreography_paired(
            &self.bank, &self.pools, req, tuned_profile, seed, DuelMode::Random, 1,
        )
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

    /// Scans sequential PCG32 seeds supporting Dual-Player PK.
    pub fn find_divergent_duel_paired(
        &self,
        req: &DuelRequest<'_>,
        tuned_profile: Option<&SandboxPlayerProfile>,
        base_seed: u32,
        max_trials: u32,
    ) -> DuelPayload {
        find_divergent_duel_paired(
            &self.bank, &self.pools, req, tuned_profile, base_seed, max_trials,
        )
    }

    /// Reports whether `target_clip_id` can legitimately trigger on `target_side` in `req.scenario.mode`.
    pub fn is_clip_hunt_eligible(
        &self,
        req: &DuelRequest<'_>,
        tuned_profile: Option<&SandboxPlayerProfile>,
        target_side: PodVariant,
        target_clip_id: u32,
    ) -> bool {
        let target = req.clip_hunt_target(tuned_profile, target_side, target_clip_id);
        clip_hunt::ClipHunt::resolve(&self.bank, &self.pools, target, None).is_eligible()
    }

    /// Scans up to 4096 seeds for the requested clip on one side. After the first
    /// exact hit, searches up to 128 more seeds for a divergent hit. Returns `false`
    /// only when returning a normal divergence search instead of an exact hit.
    pub fn find_duel_for_clip_paired(
        &self,
        req: &DuelRequest<'_>,
        tuned_profile: Option<&SandboxPlayerProfile>,
        base_seed: u32,
        target_side: PodVariant,
        target_clip_id: u32,
        max_trials: u32,
    ) -> (DuelPayload, bool) {
        divergence::find_duel_for_clip_paired(
            &self.bank, &self.pools, req, tuned_profile, base_seed, target_side, target_clip_id, max_trials,
        )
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

    /// Generates a multi-seed duel reel supporting Dual-Player PK.
    pub fn generate_divergent_reel_paired(
        &self,
        req: &DuelRequest<'_>,
        tuned_profile: Option<&SandboxPlayerProfile>,
        base_seed: u32,
        count: usize,
        mode: DuelMode,
    ) -> DivergentReelPayload {
        generate_divergent_reel_paired(
            &self.bank, &self.pools, req, tuned_profile, base_seed, count, mode,
        )
    }

    /// Evaluates live single-seed previews across all 8 official FM27 scenarios.
    pub fn preview_all_scenarios(
        &self,
        req: &DuelRequest<'_>,
        tuned_profile: Option<&SandboxPlayerProfile>,
        seed: u32,
    ) -> Vec<ScenarioPreviewRow> {
        evaluate_all_scenario_previews(&self.bank, &self.pools, req, tuned_profile, seed)
    }
}

#[cfg(test)]
mod stage_tests;
#[cfg(test)]
mod tests;
