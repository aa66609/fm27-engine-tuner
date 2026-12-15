//! Shared DTO types and ball trajectory planning for dual-pod 2.5D choreography.

use fm27_tuner_core::Lang;
use serde::{Deserialize, Serialize};

use crate::pose::BALL_RADIUS;

use super::duel::{DecisionBranch, DecisionTrace, DivergenceGateChain, GateTelemetry, TrialEvalResult};
use super::pcg32::round_dec;
use super::player_eval::{PlayerGender, ResolvedPlayerState, SandboxPlayerProfile};
use super::pod_layout::PodLayout;
use super::presets::{SandboxScenarioConfig, ScenarioMode};
use super::pressure::{DangerZone, DefenderEffective, MultiDefenderPressure};

/// Actor slot inside each duel pod.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ActorSlot {
    Attacker,
    Def1,
    Def2,
    Def3,
}

/// Pod side tag distinguishing Vanilla (left) from Tuned (right).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PodVariant {
    Vanilla,
    Tuned,
}

/// Dispossession visual ball handover classification.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DispossessionKind {
    Steal,
    FoulLoose,
}

/// Duel selection mode (`random` single seed or `divergent` scanner match).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum DuelMode {
    #[default]
    Random,
    Divergent,
}

/// One time-bounded choreography clip segment for an actor.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ActorSegment {
    pub clip_key: String,
    pub start_sec: f64,
    pub duration_sec: f64,
    pub mirror: bool,
    pub root_motion: bool,
    pub start_pos: [f64; 2],
    pub start_yaw_deg: f64,
    pub velocity_xz: Option<[f64; 2]>,
    pub hide_ball: bool,
    pub role_tag: String,
    pub playback_rate: f64,
    pub clip_speed_mps: Option<f64>,
    pub align_yaw: bool,
    pub dynamic_track_attacker: bool,
    pub stop_radius_m: Option<f64>,
    pub loop_crossfade_sec: Option<f64>,
}

/// Complete segmented motion timeline for one actor inside a pod.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DuelActorPlan {
    pub slot: ActorSlot,
    pub label: String,
    pub badge: String,
    pub segments: Vec<ActorSegment>,
}

/// High-level phase of the ball trajectory after contact.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BallFlightPhase {
    CarryThrough,
    ReleasePassOrShot,
    AerialOverhead,
    StealTakeover,
    FoulLooseBall,
}

/// Precomputed ball trajectory plan ready for 60fps 2.5D stage evaluation.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct BallTrajectoryPlan {
    pub use_aerial_cross_in: bool,
    pub phase: BallFlightPhase,
    pub approach_start_xz: [f64; 2],
    pub contact_sec: f64,
    pub contact_xz: [f64; 2],
    pub release_end_sec: f64,
    pub end_xz: [f64; 2],
    pub peak_height_m: f64,
    pub owner_after_contact: Option<ActorSlot>,
}

impl BallTrajectoryPlan {
    /// Evaluates approximate ball `[x, y, z]` in Y-up glTF meters at timeline `t_sec`.
    pub fn sample_pos_gltf(&self, t_sec: f64) -> [f64; 3] {
        let t = t_sec.max(0.0);
        let contact_lift = if self.use_aerial_cross_in {
            if self.phase == BallFlightPhase::AerialOverhead {
                self.peak_height_m.max(1.35)
            } else {
                self.peak_height_m.max(0.95)
            }
        } else {
            0.0
        };
        if self.contact_sec > 0.01 && t < self.contact_sec {
            let u = (t / self.contact_sec).clamp(0.0, 1.0);
            let x = self.approach_start_xz[0] + (self.contact_xz[0] - self.approach_start_xz[0]) * u;
            let z = self.approach_start_xz[1] + (self.contact_xz[1] - self.approach_start_xz[1]) * u;
            let y = if self.use_aerial_cross_in {
                BALL_RADIUS + contact_lift * (std::f64::consts::FRAC_PI_2 * u).sin().max(0.0)
            } else {
                BALL_RADIUS
            };
            return [x, y, z];
        }
        let span = (self.release_end_sec - self.contact_sec).max(0.25);
        let u = ((t - self.contact_sec) / span).clamp(0.0, 1.0);
        let x = self.contact_xz[0] + (self.end_xz[0] - self.contact_xz[0]) * u;
        let z = self.contact_xz[1] + (self.end_xz[1] - self.contact_xz[1]) * u;
        let arc = 4.0 * u * (1.0 - u);
        let y = if self.use_aerial_cross_in {
            let extra = match self.phase {
                BallFlightPhase::ReleasePassOrShot | BallFlightPhase::AerialOverhead => 0.35 * arc,
                BallFlightPhase::FoulLooseBall => 0.25 * arc,
                BallFlightPhase::CarryThrough | BallFlightPhase::StealTakeover => 0.0,
            };
            BALL_RADIUS + contact_lift * (1.0 - u) + extra
        } else {
            match self.phase {
                BallFlightPhase::ReleasePassOrShot | BallFlightPhase::AerialOverhead => BALL_RADIUS + self.peak_height_m * arc,
                BallFlightPhase::FoulLooseBall => BALL_RADIUS + 0.35 * arc,
                BallFlightPhase::CarryThrough | BallFlightPhase::StealTakeover => BALL_RADIUS,
            }
        };
        [x, y, z]
    }
}

/// Complete single-side choreography pod (Vanilla or Tuned).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DuelPod {
    pub variant: PodVariant,
    pub title: String,
    pub subtitle: String,
    pub total_sec: f64,
    pub contact_sec: f64,
    pub trace: DecisionTrace,
    pub telemetry: GateTelemetry,
    pub actors: Vec<DuelActorPlan>,
    pub ball_plan: BallTrajectoryPlan,
    pub is_dispossessed: bool,
    pub dispossession_kind: Option<DispossessionKind>,
    pub tackler_slot: Option<ActorSlot>,
    pub tackle_contact_sec: Option<f64>,
    pub use_aerial_cross_in: bool,
}

/// Paired `(Vanilla, Tuned)` duel payload with 5-gate causal chain and clip manifest.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DuelPayload {
    pub seed: u32,
    pub scenario_label: String,
    pub danger_zone: DangerZone,
    pub total_sec: f64,
    pub vanilla: DuelPod,
    pub tuned: DuelPod,
    pub gate_chain: DivergenceGateChain,
    pub clip_keys_needed: Vec<String>,
    pub divergent: bool,
    pub scanned_trials: u32,
    pub divergence_summary: String,
    pub mode: DuelMode,
}

/// Type alias matching the choreography planner naming in the v2.3 plan.
pub type DualPodChoreography = DuelPayload;

/// Bundled context for building one side's pod choreography.
pub struct PodBuildInput<'a> {
    pub variant: PodVariant,
    pub seed: u32,
    pub profile: &'a SandboxPlayerProfile,
    pub scenario: &'a SandboxScenarioConfig,
    pub player_state: &'a ResolvedPlayerState,
    pub defenders: &'a [DefenderEffective],
    pub pressure: &'a MultiDefenderPressure,
    pub pod_layout: &'a PodLayout,
    pub allow_hidden_5253: bool,
    pub lang: Lang,
}

/// Metadata passed into [`super::choreography::assemble_duel_payload`].
pub struct PayloadMeta<'a> {
    pub scenario: &'a SandboxScenarioConfig,
    pub gender: PlayerGender,
    pub seed: u32,
    pub mode: DuelMode,
    pub scanned_trials: u32,
    pub lang: Lang,
}

/// Builds a [`BallTrajectoryPlan`] synchronized with the contact and release timeline.
pub fn build_ball_trajectory_plan(
    scenario: &SandboxScenarioConfig,
    pod_layout: &PodLayout,
    eval: &TrialEvalResult,
    contact_sec: f64,
    total_sec: f64,
    tackler_slot: Option<ActorSlot>,
    disp_kind: Option<DispossessionKind>,
) -> BallTrajectoryPlan {
    let use_aerial = scenario.mode == ScenarioMode::OverheadShot || scenario.ball_height_m > 0.65;
    let exit_rad = scenario.exit_angle_deg.to_radians();
    let (phase, dist, peak_h, owner) = if eval.chosen_branch == DecisionBranch::Dispossessed {
        match disp_kind {
            Some(DispossessionKind::FoulLoose) => (BallFlightPhase::FoulLooseBall, 2.4, 0.35, None),
            _ => (BallFlightPhase::StealTakeover, 1.4, 0.0, tackler_slot),
        }
    } else if eval.chosen_branch == DecisionBranch::Overhead {
        (BallFlightPhase::AerialOverhead, 7.5, scenario.ball_height_m.max(1.8), None)
    } else if eval.chosen_branch.releases_ball() {
        let h = if eval.chosen_branch == DecisionBranch::Rabona { 1.45 } else { 0.75 };
        (BallFlightPhase::ReleasePassOrShot, 6.2, h, None)
    } else {
        (BallFlightPhase::CarryThrough, (scenario.carry_speed * 0.55).clamp(1.2, 3.8), 0.0, Some(ActorSlot::Attacker))
    };
    let end_xz = [round_dec(-exit_rad.sin() * dist, 3), round_dec(exit_rad.cos() * dist, 3)];
    BallTrajectoryPlan {
        use_aerial_cross_in: use_aerial,
        phase,
        approach_start_xz: [if use_aerial { 3.6 } else { 0.0 }, round_dec(if use_aerial { 2.0 } else { pod_layout.att_start_z + 0.35 }, 3)],
        contact_sec,
        contact_xz: [0.0, 0.3],
        release_end_sec: total_sec,
        end_xz,
        peak_height_m: round_dec(peak_h, 2),
        owner_after_contact: owner,
    }
}
