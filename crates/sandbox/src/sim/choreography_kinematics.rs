//! Pack-clip yaw-aligned kinematics extractor (`_getPackKinematics`) and
//! straight-line locomotion window scanner (`_scanStraightLocoPool`).

use std::collections::BTreeMap;

use crate::pose::{eval_spline_scalar, eval_spline_vec2, eval_spline_vec3};
use crate::sianim::{
    AnimBankId, AnimCatalog, AnimClipMeta, AnimGender, DecodedTrack, decode_spline_track,
    parse_slot91_meta, read_record_track_table,
};

use super::pcg32::{ClipLabels, angle_diff, angle_from_dir, round_dec, wrap_pi};

/// Verified straight-line locomotion slice used for Segment 0 approach and Segment 2 recovery.
#[derive(Debug, Clone, PartialEq)]
pub struct LocoClipEntry {
    pub key: String,
    pub speed: f64,
    pub duration_sec: f64,
}

/// Compact reference to one selectable `pack:*` animation clip.
#[derive(Debug, Clone, PartialEq)]
pub struct ClipRef {
    pub id: u32,
    pub key: String,
    pub labels: ClipLabels,
    pub duration_sec: f64,
    pub contact_frame: u32,
}

/// Yaw-aligned root trajectory summary for one `pack:*` clip (`mirror=false|true`).
#[derive(Debug, Clone, PartialEq)]
pub struct ClipKinematics {
    pub total_frames: u32,
    pub duration_sec: f64,
    pub entry_speed: f64,
    pub total_disp: f64,
    pub end_speed: f64,
    pub peak_sec: f64,
    pub peak_local_xz: [f64; 2],
    pub peak_disp: f64,
    pub end_local_xz: [f64; 2],
    pub end_yaw_delta_deg: f64,
    samples_xz: Vec<[f64; 2]>,
}

impl ClipKinematics {
    /// Samples aligned local `[x, z]` position at `t_sec` via linear interpolation.
    pub fn sample_pos_xz(&self, t_sec: f64) -> [f64; 2] {
        if self.samples_xz.is_empty() || self.duration_sec <= 1e-6 {
            return [0.0, 0.0];
        }
        let u = (t_sec / self.duration_sec).clamp(0.0, 1.0);
        let f_idx = u * (self.samples_xz.len() - 1) as f64;
        let i0 = (f_idx.floor() as usize).min(self.samples_xz.len() - 1);
        let i1 = (i0 + 1).min(self.samples_xz.len() - 1);
        let frac = f_idx - i0 as f64;
        let (a, b) = (self.samples_xz[i0], self.samples_xz[i1]);
        [a[0] + (b[0] - a[0]) * frac, a[1] + (b[1] - a[1]) * frac]
    }
}

/// Builds a [`ClipRef`] from an indexed [`AnimClipMeta`].
pub fn clip_ref_from_meta(c: &AnimClipMeta) -> ClipRef {
    ClipRef {
        id: c.id as u32,
        key: c.key.clone(),
        labels: ClipLabels::new(&c.label_zh_tw, &c.label_zh_cn, &c.label_en, &c.label_ko, &c.label_ja),
        duration_sec: c.duration_sec,
        contact_frame: c.contact_frames.first().copied().unwrap_or(30),
    }
}

/// Constructs a synthetic [`ClipRef`] when on-disk `sianim` is absent.
pub fn synth_clip(id: u32, dur: f64, cf: u32, labels: (&str, &str, &str, &str, &str)) -> ClipRef {
    ClipRef {
        id,
        key: format!("pack:{id}"),
        labels: ClipLabels::new(labels.0, labels.1, labels.2, labels.3, labels.4),
        duration_sec: dur,
        contact_frame: cf,
    }
}

/// Computes yaw-aligned root kinematics for a single `pack.cat` record.
pub fn compute_pack_kinematics(catalog: &AnimCatalog, clip_id: u32, mirror: bool) -> Option<ClipKinematics> {
    let buf = catalog.bank_buf(AnimBankId::Pack)?;
    let &rec = catalog.bank_records(AnimBankId::Pack)?.get(clip_id as usize)?;
    let tracks = read_record_track_table(buf, rec.start, rec.end);
    let meta91 = parse_slot91_meta(buf, rec.start, tracks.get(91));
    let total_frames = meta91.total_frames.max(2);
    let last_f = f64::from(total_frames - 1);
    let duration_sec = f64::from(total_frames) / 60.0;
    let skel = catalog
        .skeleton(if meta91.gender_byte == 1 { AnimGender::Female } else { AnimGender::Male })
        .or_else(|| catalog.skeleton(AnimGender::Male));
    let bk8 = skel.and_then(|s| s.bind_keys.get(8)).map(|v| [v.first().copied().unwrap_or(0.0), v.get(1).copied().unwrap_or(0.0)]).unwrap_or([0.0, 0.0]);
    let bk47 = skel.and_then(|s| s.bind_keys.get(47)).and_then(|v| v.first().copied()).unwrap_or(0.0);
    let bk9 = skel.and_then(|s| s.bind_keys.get(9)).map(|v| [v.first().copied().unwrap_or(0.0), v.get(1).copied().unwrap_or(0.0), v.get(2).copied().unwrap_or(0.95)]).unwrap_or([0.0, 0.0, 0.95]);

    let t8: Option<DecodedTrack> = tracks.get(8).and_then(|te| decode_spline_track(buf, rec.start, te, 8));
    let t47: Option<DecodedTrack> = tracks.get(47).and_then(|te| decode_spline_track(buf, rec.start, te, 47));
    let t9: Option<DecodedTrack> = tracks.get(9).and_then(|te| decode_spline_track(buf, rec.start, te, 9));

    let r0 = eval_spline_vec2(t8.as_ref(), 0.0, bk8);
    let (r0x, r0y) = (if mirror { -r0[0] } else { r0[0] }, r0[1]);
    let raw_y0 = eval_spline_scalar(t47.as_ref(), 0.0, bk47, true);
    let baked_y0 = if mirror { -raw_y0 } else { raw_y0 };
    let (cb, sb) = ((-baked_y0).cos(), (-baked_y0).sin());

    let eval_f = |f_in: f64| -> (f64, f64, f64) {
        let f = f_in.clamp(0.0, last_f);
        let rc = eval_spline_vec2(t8.as_ref(), f, bk8);
        let rcx = if mirror { -rc[0] } else { rc[0] };
        let (gx, gz) = (-(rcx - r0x), rc[1] - r0y);
        let ry = eval_spline_scalar(t47.as_ref(), f, bk47, true);
        let yg = if mirror { -ry } else { ry };
        (gx * cb + gz * sb, -gx * sb + gz * cb, wrap_pi(yg - baked_y0))
    };

    let f12 = last_f.min(12.0);
    let p12 = eval_f(f12);
    let entry_speed = p12.0.hypot(p12.1) / (f12 / 60.0).max(1.0 / 60.0);
    let p_end = eval_f(last_f);
    let f_prev = (last_f - 12.0).max(0.0);
    let p_prev = eval_f(f_prev);
    let end_speed = (p_end.0 - p_prev.0).hypot(p_end.1 - p_prev.1) / ((last_f - f_prev) / 60.0).max(1.0 / 60.0);

    let meta = catalog.clip_meta(&format!("pack:{clip_id}"));
    let mut peak_f = meta.and_then(|m| m.contact_frames.first().copied()).unwrap_or((f64::from(total_frames) * 0.35).round() as u32);
    if meta.is_none_or(|m| m.contact_frames.is_empty()) && t9.is_some() {
        let mut min_z = f64::INFINITY;
        let scan_end = (total_frames - 1).min(120);
        let mut f = 6u32;
        while f <= scan_end {
            let h = eval_spline_vec3(t9.as_ref(), f64::from(f), bk9, false);
            if h[2] < min_z { min_z = h[2]; peak_f = f; }
            f += 3;
        }
    }
    let peak_f_clamped = f64::from(peak_f).clamp(4.0_f64.min(last_f), last_f);
    let p_peak = eval_f(peak_f_clamped);
    let samples_xz = (0..=16).map(|k| { let p = eval_f((k as f64 / 16.0) * last_f); [p.0, p.1] }).collect();

    Some(ClipKinematics {
        total_frames, duration_sec, entry_speed, total_disp: p_end.0.hypot(p_end.1), end_speed,
        peak_sec: peak_f_clamped / 60.0, peak_local_xz: [p_peak.0, p_peak.1], peak_disp: p_peak.0.hypot(p_peak.1),
        end_local_xz: [p_end.0, p_end.1], end_yaw_delta_deg: p_end.2.to_degrees(), samples_xz,
    })
}

fn score_loco_window(t8: &DecodedTrack, t47: &DecodedTrack, s: u32, win_len: u32) -> Option<(i32, f64, f64, f64)> {
    let p0 = eval_spline_vec2(Some(t8), f64::from(s), [0.0, 0.0]);
    let y0 = eval_spline_scalar(Some(t47), f64::from(s), 0.0, true);
    let (mut prev_p, mut prev_y) = (p0, y0);
    let (mut path_len, mut yaw_acc, mut max_dev, mut tot_turn) = (0.0, 0.0, 0.0_f64, 0.0);
    let (mut min_s, mut max_s) = (f64::INFINITY, 0.0_f64);
    let df = f64::from(win_len) / 12.0;
    for k in 1..=12 {
        let f = f64::from(s) + f64::from(k) * df;
        let p = eval_spline_vec2(Some(t8), f, [0.0, 0.0]);
        let y = eval_spline_scalar(Some(t47), f, 0.0, true);
        let seg_d = (p[0] - prev_p[0]).hypot(p[1] - prev_p[1]);
        let seg_s = seg_d / (df / 60.0);
        min_s = min_s.min(seg_s);
        max_s = max_s.max(seg_s);
        path_len += seg_d;
        let dy = angle_diff(prev_y, y);
        yaw_acc += dy;
        tot_turn += dy.abs();
        max_dev = max_dev.max(yaw_acc.abs());
        prev_p = p;
        prev_y = y;
    }
    let net_disp = (prev_p[0] - p0[0]).hypot(prev_p[1] - p0[1]);
    let dur = f64::from(win_len) / 60.0;
    let avg_spd = net_disp / dur;
    let (net_deg, dev_deg, turn_deg) = (yaw_acc.to_degrees().abs(), max_dev.to_degrees(), tot_turn.to_degrees());
    let crab_deg = if net_disp > 0.35 {
        angle_diff(y0, angle_from_dir(prev_p[0] - p0[0], prev_p[1] - p0[1])).to_degrees().abs()
    } else {
        0.0
    };
    let straight = if path_len > 0.1 { net_disp / path_len } else { 1.0 };
    if net_deg < 12.0 && dev_deg < 14.5 && turn_deg < 24.0 && crab_deg < 25.0 && (net_disp <= 0.3 || straight >= 0.96) {
        let bkey = (avg_spd * 2.0).round() as i32;
        let score = dev_deg + turn_deg * 0.5 + crab_deg * 0.5 + (max_s - min_s) * 4.0;
        Some((bkey, score, avg_spd, dur))
    } else {
        None
    }
}

/// Scans a locomotion bank for strictly straight-line stride windows grouped by 0.5 m/s buckets.
pub fn scan_straight_loco_pool(catalog: &AnimCatalog, bank_id: AnimBankId) -> Vec<LocoClipEntry> {
    let Some(buf) = catalog.bank_buf(bank_id) else { return Vec::new(); };
    let Some(records) = catalog.bank_records(bank_id) else { return Vec::new(); };
    let mut buckets: BTreeMap<i32, (f64, LocoClipEntry)> = BTreeMap::new();

    for (i, &rec) in records.iter().enumerate() {
        if catalog.clips().iter().any(|c| c.bank == bank_id && c.id == i && c.sub_category == "gk_locomotion") {
            continue;
        }
        let runs = catalog.bank_amd_runs(bank_id, i);
        if runs.is_empty() { continue; }
        let voids = catalog.bank_void_ranges(bank_id, i);
        let tracks = read_record_track_table(buf, rec.start, rec.end);
        let (Some(t8), Some(t47)) = (
            tracks.get(8).and_then(|te| decode_spline_track(buf, rec.start, te, 8)),
            tracks.get(47).and_then(|te| decode_spline_track(buf, rec.start, te, 47)),
        ) else { continue; };

        for run in runs {
            if run.e.saturating_sub(run.s) < 72 { continue; }
            let len = run.e - run.s;
            let win_len = len.min(120);
            let step = ((len - win_len) / 10).max(30);
            let mut s = run.s;
            while let Some(e) = s.checked_add(win_len).filter(|&e| e <= run.e) {
                if !voids.iter().any(|v| v.s < e && v.e > s) {
                    if let Some((bkey, score, avg_spd, dur)) = score_loco_window(&t8, &t47, s, win_len) {
                        if buckets.get(&bkey).is_none_or(|(cs, _)| score < *cs) {
                            buckets.insert(bkey, (score, LocoClipEntry {
                                key: format!("{}:{i}:{s}-{e}", bank_id.as_str()),
                                speed: round_dec(avg_spd, 3), duration_sec: round_dec(dur, 2),
                            }));
                        }
                    }
                }
                let Some(next_s) = s.checked_add(step) else { break; };
                s = next_s;
            }
        }
    }
    let mut out: Vec<LocoClipEntry> = buckets.into_values().map(|(_, v)| v).collect();
    out.sort_by(|a, b| a.speed.total_cmp(&b.speed));
    out
}
