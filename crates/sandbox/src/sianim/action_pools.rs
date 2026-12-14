use std::collections::BTreeSet;

use super::types::{AnimBankId, AnimClipMeta, AnimGender};

pub(crate) fn matcher_frame_limit(clip: &AnimClipMeta) -> Option<u32> {
    if clip.bank != AnimBankId::Pack || clip.is_unlockable_hidden
        || clip.path.starts_with("male/contexts/") || clip.path.starts_with("female/contexts/")
        || clip.path.starts_with("male/gestures/") || clip.path.starts_with("female/gestures/")
    {
        return None;
    }
    if clip.action_ids.iter().any(|a| matches!(a, 2..=6)) {
        return Some(u32::MAX);
    }
    let useful_kick = clip.action_ids.contains(&1) && clip.duration_sec <= 4.5
        && (clip.path.contains("/dribbling/") || clip.path.contains("/kick/pass/move/")
            || clip.path.contains("outstep") || clip.path.contains("_heel_"));
    useful_kick.then_some(180)
}

pub(crate) fn is_base_lunge(clip: &AnimClipMeta) -> bool {
    clip.bank == AnimBankId::Pack && !clip.is_unlockable_hidden && clip.rig_gender == AnimGender::Male
        && clip.action_ids.contains(&30) && clip.duration_sec <= 4.0
}

#[derive(Default, Clone, Copy)]
pub(crate) struct BasePoolSizes {
    pub kick: usize,
    pub rare: usize,
    pub lunge: usize,
}

impl BasePoolSizes {
    pub fn index_clip(&mut self, clip: &AnimClipMeta, frames: &[u32]) {
        self.lunge += usize::from(is_base_lunge(clip));
        let Some(limit) = matcher_frame_limit(clip) else { return };
        let mut seen = BTreeSet::new();
        for (&action, &frame) in clip.action_ids.iter().zip(frames) {
            if !matches!(action, 1 | 6) || frame > limit || !seen.insert((action, frame)) { continue; }
            if action == 1 { self.kick += 1; } else { self.rare += 1; }
        }
    }
}
