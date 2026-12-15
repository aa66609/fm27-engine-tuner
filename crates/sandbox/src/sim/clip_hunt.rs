//! Scenario-specific clip sources shared by eligibility queries and paired seed hunts.

use std::collections::BTreeMap;

use crate::patch::SianimPatchConfig;

use super::choreography::{ChoreographyPools, DuelPod, PodVariant};
use super::duel::{DecisionBranch, TrialEvalResult};
use super::motion_matcher::{ActionSet, MotionMatcherBank};
use super::player_eval::{PlayerGender, SandboxPlayerProfile};
use super::presets::{SandboxScenarioConfig, ScenarioMode};

pub(super) struct ClipHuntTarget<'a> {
    pub scenario: &'a SandboxScenarioConfig,
    pub patch_cfg: &'a SianimPatchConfig,
    pub profile: &'a SandboxPlayerProfile,
    pub side: PodVariant,
    pub clip_id: u32,
}

#[derive(Clone, Copy)]
pub(super) enum ClipHunt {
    Ineligible,
    Lunge,
    Matcher { kick: bool },
    Special(DecisionBranch, PlayerGender),
}

impl ClipHunt {
    pub(super) fn resolve(
        bank: &MotionMatcherBank,
        pools: &ChoreographyPools,
        target: ClipHuntTarget<'_>,
        tuned_sets: Option<&BTreeMap<u32, ActionSet>>,
    ) -> Self {
        let ClipHuntTarget { scenario, patch_cfg, profile, side, clip_id } = target;
        if clip_id == 5253 {
            return if scenario.mode == ScenarioMode::DribbleDuel
                && side == PodVariant::Tuned && patch_cfg.is_hidden_enabled(5253)
            {
                Self::Lunge
            } else {
                Self::Ineligible
            };
        }
        let branch = match scenario.mode {
            ScenarioMode::RabonaCross => DecisionBranch::Rabona,
            ScenarioMode::OverheadShot => DecisionBranch::Overhead,
            ScenarioMode::TrivelaPass => DecisionBranch::Trivela,
            ScenarioMode::DribbleDuel => {
                let built;
                let sets = match (side, tuned_sets) {
                    (PodVariant::Vanilla, _) => bank.vanilla_sets(),
                    (PodVariant::Tuned, Some(sets)) => sets,
                    (PodVariant::Tuned, None) => {
                        built = bank.build_tuned_sets(patch_cfg);
                        &built
                    }
                };
                let contains_target = |set: &ActionSet| set.entries.iter().any(|e| e.clip_id == clip_id);
                let kick = sets.get(&1).is_some_and(contains_target);
                return if kick || sets.range(4..=6).any(|(_, set)| contains_target(set)) {
                    Self::Matcher { kick }
                } else {
                    Self::Ineligible
                };
            }
        };
        let gender = profile.gender;
        if pools.contains_branch_clip(branch, gender, clip_id) {
            Self::Special(branch, gender)
        } else {
            Self::Ineligible
        }
    }

    pub(super) fn is_eligible(self) -> bool {
        !matches!(self, Self::Ineligible)
    }

    pub(super) fn is_candidate(self, target: &TrialEvalResult, clip_id: u32) -> bool {
        match self {
            Self::Ineligible => false,
            Self::Lunge => target.had_tackle_lunge,
            Self::Matcher { .. } => target.matched_clip_id == Some(clip_id),
            Self::Special(branch, _) => target.chosen_branch == branch,
        }
    }

    pub(super) fn is_visible(self, pod: &DuelPod, clip_id: u32, key: &str) -> bool {
        match self {
            Self::Ineligible => false,
            Self::Lunge => pod.trace.defender_outcomes.iter().any(|def| def.clip_key == key),
            Self::Matcher { .. } => pod.telemetry.matched_clip_id == Some(clip_id) && pod.trace.chosen_clip_key == key,
            Self::Special(branch, _) => pod.trace.chosen_branch == branch && pod.trace.chosen_clip_key == key,
        }
    }
}
