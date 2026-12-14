//! Bounded LRU caches for contact points, GK punt drop plans, estimated-ball anchors, and held-ball math.

use super::math3d::{BALL_RADIUS, BallSpinStep, Vec3, v_len, v_sub};
use super::solver_rig::{SolvedPoseSi, SolverRig};
use super::spline::{eval_spline_vec2, smoothstep};
use super::types::AnimPlaybackOptions;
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
    pub root_delta: [f64; 2],
}

#[derive(Debug, Clone)]
pub(crate) struct GkPuntDropPlan {
    pub t_drop: f64,
    pub carry_hand: &'static str,
    pub p_drop_si: Vec3,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum EstimatedBallKind {
    FootDribble,
    HandHold,
    Header,
    GkDive,
}

#[derive(Debug, Clone, Copy)]
pub(crate) struct EstimatedBallMeta {
    pub kind: EstimatedBallKind,
    pub is_moving: bool,
    pub stationary_anchor_si: Vec3,
}

pub(crate) struct BoundedLru<V> {
    entries: VecDeque<(String, V)>,
}

impl<V> Default for BoundedLru<V> {
    fn default() -> Self {
        Self { entries: VecDeque::new() }
    }
}

impl<V: Clone> BoundedLru<V> {
    pub fn get(&mut self, key: &str) -> Option<V> {
        let pos = self.entries.iter().position(|(k, _)| k == key)?;
        let item = self.entries.remove(pos)?;
        let val = item.1.clone();
        self.entries.push_back(item);
        Some(val)
    }

    pub fn insert(&mut self, key: String, val: V) {
        if self.entries.len() >= MAX_CACHE_ENTRIES {
            self.entries.pop_front();
        }
        self.entries.push_back((key, val));
    }
}

#[derive(Default)]
pub(crate) struct PoseCaches {
    pub contacts: BoundedLru<Vec<CachedContactPoint>>,
    pub gk_punt: BoundedLru<GkPuntDropPlan>,
    pub estimated_ball: BoundedLru<EstimatedBallMeta>,
    pub solo_spin: BoundedLru<Vec<BallSpinStep>>,
}

pub(crate) fn clip_cache_key(clip: &AnimClipData, mirror: bool) -> String {
    format!("{}|{}:{}|{}", clip.key, clip.start_frame, clip.end_frame, u8::from(mirror))
}

pub(crate) fn clip_spin_cache_key(clip: &AnimClipData, opts: AnimPlaybackOptions) -> String {
    format!("{}|{}", clip_cache_key(clip, opts.mirror), u8::from(opts.root_motion))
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
        _ => {
            let t = smoothstep(-0.08, 0.08, v_len(v_sub(l_clip, anchor_si)) - v_len(v_sub(r_clip, anchor_si)));
            [
                l_clip[0] + (r_clip[0] - l_clip[0]) * t,
                l_clip[1] + (r_clip[1] - l_clip[1]) * t,
                (l_clip[2] + (r_clip[2] - l_clip[2]) * t).max(BALL_RADIUS),
            ]
        }
    };
    let w = smoothstep(0.28, 0.42, d);
    [
        mid[0] + (primary[0] - mid[0]) * w,
        mid[1] + (primary[1] - mid[1]) * w,
        (mid[2] + (primary[2] - mid[2]) * w).max(BALL_RADIUS),
    ]
}

pub(crate) fn classify_estimated_ball_kind(rel_path: &str) -> Option<EstimatedBallKind> {
    let low = rel_path.to_ascii_lowercase();
    if ["warm_up", "warmup", "cutscene", "off_ball", "/ref/", "referee", "linesman", "/gestures/", "celebrat"]
        .iter()
        .any(|kw| low.contains(kw))
    {
        return None;
    }
    if low.contains("hold_ball") || low.contains("catch_ball") || low.contains("save_catch") {
        return Some(EstimatedBallKind::HandHold);
    }
    if low.contains("header_") || low.contains("_header") {
        return Some(EstimatedBallKind::Header);
    }
    if low.contains("save_beaten") || low.contains("save_pulls_hands_back") {
        return Some(EstimatedBallKind::GkDive);
    }
    if [
        "dribbling/", "/skills/", "control_ball/", "/actions/kick/",
        "tackle_high_foot", "tackle_two_footed_lunge",
    ]
    .iter()
    .any(|kw| low.contains(kw))
    {
        return Some(EstimatedBallKind::FootDribble);
    }
    None
}

pub(crate) fn is_estimated_ball_clip_path(rel_path: &str) -> bool {
    classify_estimated_ball_kind(rel_path).is_some()
}

pub(crate) fn compute_estimated_ball_meta(rig: &SolverRig, clip: &AnimClipData, p0: &SolvedPoseSi) -> EstimatedBallMeta {
    let kind = classify_estimated_ball_kind(&clip.path).unwrap_or(EstimatedBallKind::FootDribble);
    let total_f = f64::from(clip.total_frames.max(1));
    let bk8 = rig.bk2(8);
    let r0 = eval_spline_vec2(clip.tracks.get(&8), 0.0, bk8);
    let mut max_disp = 0.0_f64;
    for step in 1..=8 {
        let f = total_f * (f64::from(step) / 8.0);
        let rc = eval_spline_vec2(clip.tracks.get(&8), f, bk8);
        max_disp = max_disp.max((rc[0] - r0[0]).hypot(rc[1] - r0[1]));
    }
    let lt = p0.si_pos.get("Character_LeftToeBase").copied().unwrap_or(p0.hips_pos);
    let rt = p0.si_pos.get("Character_RightToeBase").copied().unwrap_or(p0.hips_pos);
    let (sy0, cy0) = p0.root_yaw.sin_cos();
    let stationary_anchor_si = [
        0.5 * (lt[0] + rt[0]) - sy0 * 0.26,
        0.5 * (lt[1] + rt[1]) + cy0 * 0.26,
        BALL_RADIUS,
    ];
    EstimatedBallMeta { kind, is_moving: max_disp > 0.35, stationary_anchor_si }
}
