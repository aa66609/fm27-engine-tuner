//! Bounded LRU caches for contact points and GK punt drop plans plus held-ball palm cradle math.

use super::math3d::{BALL_RADIUS, Vec3, v_len, v_sub};
use super::solver_rig::{SolvedPoseSi, SolverRig};
use super::spline::smoothstep;
use crate::sianim::{AnimClipData, is_genuine_ball_contact};
use std::collections::VecDeque;

const MAX_CACHE_ENTRIES: usize = 32;

#[derive(Debug, Clone)]
pub(crate) struct CachedContactPoint {
    pub frame: u32,
    pub t: f64,
    pub action_id: u32,
    pub action_name: String,
    pub node_name: String,
    pub pos_si: Vec3,
}

#[derive(Debug, Clone)]
pub(crate) struct GkPuntDropPlan {
    pub t_drop: f64,
    pub carry_hand: &'static str,
    pub p_drop_si: Vec3,
}

#[derive(Default)]
pub(crate) struct PoseCaches {
    contacts: VecDeque<(String, Vec<CachedContactPoint>)>,
    gk_punt: VecDeque<(String, GkPuntDropPlan)>,
}

impl PoseCaches {
    pub fn get_contacts(&mut self, key: &str) -> Option<Vec<CachedContactPoint>> {
        let pos = self.contacts.iter().position(|(k, _)| k == key)?;
        let item = self.contacts.remove(pos)?;
        let cloned = item.1.clone();
        self.contacts.push_back(item);
        Some(cloned)
    }

    pub fn insert_contacts(&mut self, key: String, val: Vec<CachedContactPoint>) {
        if self.contacts.len() >= MAX_CACHE_ENTRIES {
            self.contacts.pop_front();
        }
        self.contacts.push_back((key, val));
    }

    pub fn get_gk_punt(&mut self, key: &str) -> Option<GkPuntDropPlan> {
        let pos = self.gk_punt.iter().position(|(k, _)| k == key)?;
        let item = self.gk_punt.remove(pos)?;
        let cloned = item.1.clone();
        self.gk_punt.push_back(item);
        Some(cloned)
    }

    pub fn insert_gk_punt(&mut self, key: String, val: GkPuntDropPlan) {
        if self.gk_punt.len() >= MAX_CACHE_ENTRIES {
            self.gk_punt.pop_front();
        }
        self.gk_punt.push_back((key, val));
    }
}

pub(crate) fn clip_cache_key(clip: &AnimClipData, mirror: bool) -> String {
    format!("{}|{}:{}|{}", clip.key, clip.start_frame, clip.end_frame, u8::from(mirror))
}

pub(crate) fn filter_valid_contacts(clip: &AnimClipData) -> Vec<usize> {
    let ball_zero = clip.ball.is_zero();
    let mut idxs: Vec<usize> = clip
        .contacts
        .iter()
        .enumerate()
        .filter(|(_, c)| is_genuine_ball_contact(c.action_id, c.node_hash, &c.node_name, &clip.path, ball_zero))
        .map(|(i, _)| i)
        .collect();
    idxs.sort_by_key(|&i| clip.contacts[i].frame);
    idxs
}

pub(crate) fn resolve_held_ball_for_pose(
    rig: &SolverRig,
    pose: &SolvedPoseSi,
    mirror: bool,
    preferred_hand: Option<&str>,
    anchor_si: Vec3,
    clip_off: [f64; 2],
) -> Vec3 {
    let root = (pose.root_cur_si_pos, pose.root_cur_si_q);
    let lh = rig
        .resolve_contact_world_si("left_hand", mirror, &pose.si_pos, &pose.si_rot, root)
        .or_else(|| pose.si_pos.get("Character_LeftHand").copied());
    let rh = rig
        .resolve_contact_world_si("right_hand_temp", mirror, &pose.si_pos, &pose.si_rot, root)
        .or_else(|| pose.si_pos.get("Character_RightHand").copied());
    let to_clip = |p: Vec3| [p[0] + clip_off[0], p[1] + clip_off[1], p[2].max(BALL_RADIUS)];
    let (l_raw, r_raw) = match (lh, rh) {
        (None, None) => return anchor_si,
        (Some(l), None) => return to_clip(l),
        (None, Some(r)) => return to_clip(r),
        (Some(l), Some(r)) => (l, r),
    };
    let (l_clip, r_clip) = (to_clip(l_raw), to_clip(r_raw));
    let d = v_len(v_sub(l_raw, r_raw));
    let mid = [
        (l_clip[0] + r_clip[0]) * 0.5,
        (l_clip[1] + r_clip[1]) * 0.5,
        ((l_clip[2] + r_clip[2]) * 0.5).max(BALL_RADIUS),
    ];
    if d <= 0.28 {
        return mid;
    }
    let primary = match preferred_hand {
        Some("left_hand") => l_clip,
        Some("right_hand_temp") => r_clip,
        _ => if v_len(v_sub(l_clip, anchor_si)) <= v_len(v_sub(r_clip, anchor_si)) { l_clip } else { r_clip },
    };
    let w = smoothstep(0.28, 0.42, d);
    [
        mid[0] + (primary[0] - mid[0]) * w,
        mid[1] + (primary[1] - mid[1]) * w,
        (mid[2] + (primary[2] - mid[2]) * w).max(BALL_RADIUS),
    ]
}
