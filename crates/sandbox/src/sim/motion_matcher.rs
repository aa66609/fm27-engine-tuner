//! Native FM27 `27.2.0` 16-D `sianim` Motion-Matcher (`0x1808455b0`,
//! `0x180846670`, `0x180846f20`) executing fast Monte Carlo matching and
//! detailed demotion-cascade / 16-D cost breakdown.

use std::collections::BTreeMap;

use fm27_tuner_core::Lang;

use crate::patch::SCHEMA_FEATURE_NAMES;
use crate::sianim::action_enum_name;

pub use crate::patch::{RenormParadoxWarning, detect_renorm_paradox};
pub use super::matcher_features::{
    ANG_MASK, ActionSet, ActionSetConfig, EPS, FeatureCostItem, JITTER_SCALE, MatchQuery,
    MatcherCandidate, MatcherEntry, MotionEvent, QueryMeta, action_set_config, build_action_set,
    extract_features, generate_match_query, mirror_event,
};
pub use super::matcher_index::{ClipLabels, MotionMatcherBank};

use super::pcg32::{angle_diff, round_dec, wrap_pi};

/// Lightweight output of [`match_action_set_fast`] for parallel Monte Carlo loops.
#[derive(Debug, Clone, Copy)]
pub struct FastMatchResult<'a> {
    pub action_id: u32,
    pub entry: Option<&'a MatcherEntry>,
    pub cost: f64,
    pub start_cost: f64,
    pub threshold: f64,
    pub start_threshold: f64,
    pub demoted: bool,
}

/// Full diagnostic output of [`match_action_set_detailed`] for single-duel traces.
#[derive(Debug, Clone)]
pub struct DetailedMatchResult {
    pub action_id: u32,
    pub entry: Option<MatcherEntry>,
    pub cost: f64,
    pub final_cost: f64,
    pub threshold: f64,
    pub demoted: bool,
    pub demotion_path: Vec<String>,
    pub top_candidates: Vec<MatcherCandidate>,
    pub feature_breakdown: Vec<FeatureCostItem>,
}

#[inline]
fn scaled_query_weights(eff_w: &[f64; 16], q: &[f64; 16]) -> [f64; 16] {
    let mut w = *eff_w;
    w[2] *= q[1] * q[1];
    w[4] *= q[3] * q[3];
    w[5] *= q[3] * q[3];
    w[8] *= q[7] * q[7];
    w[11] *= q[10] * q[10];
    w[14] *= q[13] * q[13];
    w
}

#[inline]
fn compute_yaw_offset(aset: &ActionSet, w: &[f64; 16], q: &[f64; 16], c: &[f64]) -> f64 {
    if (aset.flag22 & 0x40) != 0 {
        angle_diff(c[2], q[2])
    } else if (aset.flag22 & 0x10) != 0 {
        0.0
    } else if (aset.flag22 & 0x20) != 0 {
        angle_diff(c[8], q[8])
    } else {
        let mut num = w[2] * angle_diff(c[2], q[2]) + w[4] * angle_diff(c[4], q[4]);
        let mut den = w[2] + w[4] + w[9];
        if (aset.flag21 & 0x10) == 0 { num += w[8] * angle_diff(c[8], q[8]); den += w[8]; }
        if (aset.flag21 & 0x40) == 0 { num += w[11] * angle_diff(c[11], q[11]); den += w[11]; }
        if (aset.flag21 & 0x80) == 0 { num += w[14] * angle_diff(c[14], q[14]); den += w[14]; }
        if den != 0.0 { num / den } else { 0.0 }
    }
}

#[inline]
fn feature_distance_sq(w: &[f64; 16], q: &[f64; 16], c: &[f64], yaw_off: f64) -> f64 {
    let mut sum = 0.0;
    for i in 0..16 {
        let d = if i < 15 && ((ANG_MASK >> i) & 1) != 0 {
            angle_diff(q[i], wrap_pi(c[i] + yaw_off))
        } else {
            q[i] - c[i]
        };
        sum += d * d * w[i];
    }
    sum
}

/// Computes the `(min_lead_in, min_follow_out)` floor propagated down the demotion chain to Action 1 (`1:KICK`).
pub(crate) fn action1_propagated_mins(
    sets: &BTreeMap<u32, ActionSet>,
    start_action_id: u32,
) -> (f64, f64) {
    let (mut cur, mut lead, mut follow, mut steps) = (start_action_id, 0.0_f64, 0.0_f64, 0u8);
    while cur != 1 && cur != 0 && steps < 8 {
        let Some(a) = sets.get(&cur) else { break };
        lead = lead.max(a.min_lead_in);
        follow = follow.max(a.min_follow_out);
        cur = a.fallback_id;
        steps += 1;
    }
    (lead, follow)
}

/// Fast inner motion-matcher loop for parallel Monte Carlo simulation (`0x1808455b0`).
pub fn match_action_set_fast<'a>(
    action_sets: &'a BTreeMap<u32, ActionSet>,
    start_action_id: u32,
    query: &MatchQuery,
    skip_action1_scan: bool,
) -> FastMatchResult<'a> {
    let mut cur_action = start_action_id;
    let (mut cur_p6, mut cur_p7) = (query.param6, query.param7);
    let (mut start_cost, mut start_threshold, mut demoted) = (0.0, f64::INFINITY, false);
    let lcg_init = u32::from(query.meta.seed_byte).wrapping_mul(0x41c6_4e6d).wrapping_add(0x3039);

    loop {
        if skip_action1_scan && cur_action == 1 {
            return FastMatchResult {
                action_id: 1, entry: None, cost: start_cost, start_cost,
                threshold: start_threshold, start_threshold, demoted,
            };
        }
        let Some(aset) = action_sets.get(&cur_action).filter(|a| !a.entries.is_empty()) else {
            return FastMatchResult {
                action_id: cur_action, entry: None, cost: f64::INFINITY, start_cost,
                threshold: start_threshold, start_threshold, demoted,
            };
        };

        let eff_lead = cur_p6.max(aset.min_lead_in);
        let eff_follow = cur_p7.max(aset.min_follow_out);
        let w = scaled_query_weights(&aset.eff_w, &query.feats);
        let check_side = (aset.flag21 & 8) != 0;
        let mut best_cost = 3.402_823_5e38_f64;
        let mut best_idx: Option<usize> = None;
        let mut lcg = lcg_init;

        for idx in 0..aset.entries.len() {
            if cur_p6 > 0.0 && eff_lead < aset.flat_lead_in[idx] { continue; }
            if cur_p7 > 0.0 && eff_follow < aset.flat_follow_out[idx] { continue; }
            if check_side {
                let es = aset.flat_side[idx];
                if (query.meta.side == 1 && es == -1) || (query.meta.side == -1 && es == 1) { continue; }
            }
            let c = &aset.flat_feats[idx * 16..(idx + 1) * 16];
            let yaw_off = compute_yaw_offset(aset, &w, &query.feats, c);
            let feat_cost = feature_distance_sq(&w, &query.feats, c, yaw_off);
            let u = lcg;
            lcg = lcg.wrapping_mul(0x41c6_4e6d).wrapping_add(0x3039);
            let mult = if query.meta.gender == aset.flat_gender[idx] { 1.0 } else { 2.0 };
            let total = f64::from(u) * 2.328_306_4e-10 * JITTER_SCALE + feat_cost * mult;
            if total < best_cost {
                best_cost = total;
                best_idx = Some(idx);
            }
        }

        let best_entry = best_idx.map(|i| &aset.entries[i]);
        let mult = best_entry.map(|e| if query.meta.gender == e.gender_byte { 1.0 } else { 2.0 }).unwrap_or(1.0);
        let norm_cost = best_cost / mult;
        if cur_action == start_action_id {
            start_cost = norm_cost;
            start_threshold = aset.fallback_thresh_sq;
        }
        if aset.fallback_id == 0 || norm_cost <= aset.fallback_thresh_sq {
            return FastMatchResult {
                action_id: cur_action, entry: best_entry, cost: norm_cost, start_cost,
                threshold: aset.fallback_thresh_sq, start_threshold, demoted,
            };
        }
        demoted = true;
        cur_p6 = eff_lead;
        cur_p7 = eff_follow;
        cur_action = aset.fallback_id;
    }
}

fn build_feature_breakdown(
    aset: &ActionSet,
    w: &[f64; 16],
    q: &[f64; 16],
    entry: &MatcherEntry,
    yaw_off: f64,
) -> Vec<FeatureCostItem> {
    (0..16)
        .map(|i| {
            let is_ang = i < 15 && ((ANG_MASK >> i) & 1) != 0;
            let clip_val = if is_ang { wrap_pi(entry.feats[i] + yaw_off) } else { entry.feats[i] };
            let delta = if is_ang { angle_diff(q[i], clip_val) } else { q[i] - clip_val };
            FeatureCostItem {
                index: i,
                name: SCHEMA_FEATURE_NAMES[i].to_string(),
                weight: round_dec(aset.raw_w[i], 4),
                normalized_weight: round_dec(aset.norm_w[i], 5),
                mad: round_dec(aset.mads[i], 4),
                query_val: round_dec(q[i], 4),
                clip_val: round_dec(clip_val, 4),
                delta: round_dec(delta, 4),
                cost: round_dec(delta * delta * w[i], 5),
            }
        })
        .collect()
}

fn score_action_set_entries(
    aset: &ActionSet,
    w: &[f64; 16],
    query: &MatchQuery,
    cur_p6: f64,
    cur_p7: f64,
    eff_lead: f64,
    eff_follow: f64,
    lcg_init: u32,
) -> Vec<(usize, f64, f64, f64)> {
    let check_side = (aset.flag21 & 8) != 0;
    let mut scored = Vec::with_capacity(aset.entries.len());
    let mut lcg = lcg_init;

    for (idx, e) in aset.entries.iter().enumerate() {
        if cur_p6 > 0.0 && eff_lead < aset.flat_lead_in[idx] { continue; }
        if cur_p7 > 0.0 && eff_follow < aset.flat_follow_out[idx] { continue; }
        if check_side && ((query.meta.side == 1 && e.side == -1) || (query.meta.side == -1 && e.side == 1)) {
            continue;
        }
        let yaw_off = compute_yaw_offset(aset, w, &query.feats, &e.feats);
        let feat_cost = feature_distance_sq(w, &query.feats, &e.feats, yaw_off);
        let u = lcg;
        lcg = lcg.wrapping_mul(0x41c6_4e6d).wrapping_add(0x3039);
        let mult = if query.meta.gender == e.gender_byte { 1.0 } else { 2.0 };
        let total = f64::from(u) * 2.328_306_4e-10 * JITTER_SCALE + feat_cost * mult;
        scored.push((idx, total, total / mult, yaw_off));
    }
    scored.sort_by(|a, b| a.1.total_cmp(&b.1));
    scored
}

/// Full diagnostic motion matcher returning demotion chain, top-5 candidates, and 16-D costs.
pub fn match_action_set_detailed(
    action_sets: &BTreeMap<u32, ActionSet>,
    start_action_id: u32,
    query: &MatchQuery,
    lang: Lang,
) -> DetailedMatchResult {
    let mut cur_action = start_action_id;
    let (mut cur_p6, mut cur_p7) = (query.param6, query.param7);
    let mut demotion_path = Vec::new();
    let lcg_init = u32::from(query.meta.seed_byte).wrapping_mul(0x41c6_4e6d).wrapping_add(0x3039);
    let mut first_report: Option<(f64, f64, Vec<MatcherCandidate>, Vec<FeatureCostItem>)> = None;
    let mut final_res: Option<(u32, Option<MatcherEntry>, f64, Vec<MatcherCandidate>, Vec<FeatureCostItem>)> = None;

    loop {
        let Some(aset) = action_sets.get(&cur_action).filter(|a| !a.entries.is_empty()) else {
            demotion_path.push(format!("{cur_action}:{}(empty)", action_enum_name(cur_action)));
            break;
        };
        let eff_lead = cur_p6.max(aset.min_lead_in);
        let eff_follow = cur_p7.max(aset.min_follow_out);
        let w = scaled_query_weights(&aset.eff_w, &query.feats);
        let scored = score_action_set_entries(aset, &w, query, cur_p6, cur_p7, eff_lead, eff_follow, lcg_init);
        let top = scored.first().copied();
        let norm_cost = top.map(|x| x.2).unwrap_or(f64::INFINITY);
        let passed = aset.fallback_id == 0 || norm_cost <= aset.fallback_thresh_sq;
        let thr_lbl = if aset.fallback_thresh_sq.is_finite() { format!("{:.2}", aset.fallback_thresh_sq) } else { "inf".into() };
        let cost_lbl = if norm_cost.is_finite() { format!("{norm_cost:.2}") } else { "inf".into() };
        demotion_path.push(format!("{cur_action}:{} (cost={cost_lbl} {} {thr_lbl})", action_enum_name(cur_action), if passed { "<=" } else { ">" }));

        let candidates: Vec<MatcherCandidate> = scored.iter().take(5).map(|&(idx, total, _, _)| {
            let e = &aset.entries[idx];
            MatcherCandidate {
                clip_key: format!("pack:{}", e.clip_id),
                label: e.labels.get(lang).to_string(),
                mirror: e.mirror,
                cost: round_dec(total, 4),
                is_hidden: e.is_hidden_unlock,
                action_id: cur_action,
            }
        }).collect();
        let breakdown = top
            .map(|(idx, _, _, yaw_off)| build_feature_breakdown(aset, &w, &query.feats, &aset.entries[idx], yaw_off))
            .unwrap_or_default();

        if first_report.is_none() {
            first_report = Some((norm_cost, aset.fallback_thresh_sq, candidates.clone(), breakdown.clone()));
        }
        if passed {
            final_res = Some((cur_action, top.map(|(idx, ..)| aset.entries[idx].clone()), norm_cost, candidates, breakdown));
            break;
        }
        cur_p6 = eff_lead;
        cur_p7 = eff_follow;
        cur_action = aset.fallback_id;
    }

    let (first_cost, first_thresh, first_cands, first_bd) =
        first_report.unwrap_or((0.0, f64::INFINITY, Vec::new(), Vec::new()));
    let (final_act, entry, final_cost, final_cands, final_bd) =
        final_res.unwrap_or((cur_action, None, 0.0, Vec::new(), Vec::new()));

    DetailedMatchResult {
        action_id: final_act,
        entry,
        cost: if first_cost.is_finite() { first_cost } else { final_cost },
        final_cost,
        threshold: first_thresh,
        demoted: final_act != start_action_id,
        demotion_path,
        top_candidates: if !final_cands.is_empty() { final_cands } else { first_cands },
        feature_breakdown: if !first_bd.is_empty() { first_bd } else { final_bd },
    }
}
