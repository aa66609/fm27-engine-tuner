//! Hermite 2D locomotion speed/turn analysis and representative showcase window picker.

use super::bitreader::{ChannelData, decode_track, read_record_track_table, read_u32_le};
use super::loco_amd::{
    AmdInterval, FrameRange, LocoStyle, LocoWindow, PickedLocomotion, build_contiguous_amd_runs,
    extract_locomotion_void_ranges, ranges_overlap,
};
use super::types::AnimBankId;
use std::f64::consts::{PI, TAU};

struct RootSpline2D<'a> {
    times: &'a [u32],
    vals: &'a [f64],
    tans: Option<&'a [f64]>,
}

impl RootSpline2D<'_> {
    fn sample_xy(&self, f: u32) -> [f64; 2] {
        let n = self.times.len();
        if f <= self.times[0] {
            return [self.vals[0], self.vals[1]];
        }
        if f >= self.times[n - 1] {
            let b = (n - 1) * 2;
            return [self.vals[b], self.vals[b + 1]];
        }
        let mut lo = 0usize;
        let mut hi = n - 2;
        while lo < hi {
            let mid = (lo + hi).div_ceil(2);
            if self.times[mid] <= f {
                lo = mid;
            } else {
                hi = mid - 1;
            }
        }
        let span = f64::from(self.times[lo + 1].saturating_sub(self.times[lo])).max(1e-6);
        let u = f64::from(f.saturating_sub(self.times[lo])) / span;
        let (b0, b1) = (lo * 2, (lo + 1) * 2);
        let Some(tans) = self.tans else {
            return [
                self.vals[b0] + (self.vals[b1] - self.vals[b0]) * u,
                self.vals[b0 + 1] + (self.vals[b1 + 1] - self.vals[b0 + 1]) * u,
            ];
        };
        let dt = span / 60.0;
        let u2 = u * u;
        let u3 = u2 * u;
        let h01 = 3.0 * u2 - 2.0 * u3;
        let h00 = 1.0 - h01;
        let h10 = u3 - 2.0 * u2 + u;
        let h11 = u3 - u2;
        [
            self.vals[b0] * h00 + self.vals[b1] * h01 + tans[b0] * dt * h10 + tans[b1] * dt * h11,
            self.vals[b0 + 1] * h00 + self.vals[b1 + 1] * h01 + tans[b0 + 1] * dt * h10 + tans[b1 + 1] * dt * h11,
        ]
    }

    fn eval_window_stats(&self, t0: u32, t_end: u32) -> (f64, f64) {
        if t_end <= t0 {
            return (0.0, 0.0);
        }
        let mut path_len = 0.0;
        let mut prev_angle: Option<f64> = None;
        let mut total_turn = 0.0;
        let mut prev = self.sample_xy(t0);
        let mut f = t0.saturating_add(10);
        while f <= t_end {
            let cur = self.sample_xy(f);
            let (dx, dy) = (cur[0] - prev[0], cur[1] - prev[1]);
            let d = dx.hypot(dy);
            path_len += d;
            if d > 0.08 {
                let ang = dy.atan2(dx);
                if let Some(pa) = prev_angle {
                    let mut da = ang - pa;
                    while da > PI {
                        da -= TAU;
                    }
                    while da < -PI {
                        da += TAU;
                    }
                    total_turn += da.abs();
                }
                prev_angle = Some(ang);
            }
            prev = cur;
            let Some(next) = f.checked_add(10) else {
                break;
            };
            f = next;
        }
        let span_f = t_end.saturating_sub(t0);
        if span_f % 10 != 0 {
            let cur = self.sample_xy(t_end);
            path_len += (cur[0] - prev[0]).hypot(cur[1] - prev[1]);
        }
        let dt_sec = (f64::from(span_f) / 60.0).max(0.25);
        (path_len / dt_sec, total_turn.to_degrees())
    }
}

#[derive(Debug, Clone, Copy)]
struct WinCandidate {
    start: u32,
    end: u32,
    speed: f64,
    turn: f64,
    score_fast: f64,
}

#[derive(Default)]
struct ScanState {
    best_fast: Option<WinCandidate>,
    best_turn: Option<WinCandidate>,
}

fn scan_runs(
    spline: &RootSpline2D<'_>,
    voids: &[FrameRange],
    runs: &[FrameRange],
    min_len: u32,
    state: &mut ScanState,
    flags: (bool, bool),
) {
    let (update_fast, update_turn) = flags;
    for run in runs {
        let len = run.e.saturating_sub(run.s);
        if len < min_len {
            continue;
        }
        let win_len = len.min(240);
        let step = ((len - win_len) / 3).max(30);
        let mut t0 = run.s;
        while t0 <= run.e - win_len {
            let t_end = (t0 + win_len).min(run.e);
            if !ranges_overlap(voids, t0, t_end) {
                let (spd, turn_deg) = spline.eval_window_stats(t0, t_end);
                if update_fast {
                    let score_fast = spd + if win_len >= 180 { 2.0 } else { 0.0 };
                    if state.best_fast.is_none_or(|cur| score_fast > cur.score_fast) {
                        state.best_fast = Some(WinCandidate { start: t0, end: t_end, speed: spd, turn: turn_deg, score_fast });
                    }
                }
                if update_turn && spd >= 1.5 && state.best_turn.is_none_or(|cur| turn_deg > cur.turn) {
                    state.best_turn = Some(WinCandidate { start: t0, end: t_end, speed: spd, turn: turn_deg, score_fast: spd });
                }
            }
            t0 = t0.saturating_add(step);
        }
    }
}

fn subtract_voids(runs: &[FrameRange], voids: &[FrameRange]) -> Vec<FrameRange> {
    let mut clean = Vec::new();
    for run in runs {
        let mut cur_s = run.s;
        for vr in voids {
            if vr.e <= cur_s {
                continue;
            }
            if vr.s >= run.e {
                break;
            }
            if vr.s > cur_s {
                clean.push(FrameRange { s: cur_s, e: run.e.min(vr.s) });
            }
            cur_s = cur_s.max(vr.e);
        }
        if cur_s < run.e {
            clean.push(FrameRange { s: cur_s, e: run.e });
        }
    }
    clean
}

fn style_from_speed(bank_id: AnimBankId, is_gk: bool, spd: f64, turn_deg: f64) -> LocoStyle {
    if bank_id == AnimBankId::LocoOfficial {
        return if spd > 4.2 { LocoStyle::RefSprint } else { LocoStyle::RefPatrol };
    }
    if is_gk {
        return if spd > 3.2 { LocoStyle::GkSideShuffle } else { LocoStyle::GkBoxAlert };
    }
    if turn_deg > 110.0 && spd > 2.2 {
        LocoStyle::HighSpeedCut
    } else if spd >= 5.6 {
        LocoStyle::FullSprint
    } else if spd >= 3.2 {
        LocoStyle::MediumJog
    } else if spd >= 1.4 {
        LocoStyle::SlowAdjust
    } else {
        LocoStyle::IdleAlert
    }
}

fn fallback_picked(
    total_frames: u32,
    is_gk: bool,
    amd_runs: Vec<FrameRange>,
    void_ranges: Vec<FrameRange>,
) -> PickedLocomotion {
    let end = if total_frames > 0 { total_frames.min(240) } else { 240 };
    PickedLocomotion {
        windows: vec![LocoWindow {
            start: 0,
            end,
            avg_speed: 0.0,
            turn_deg: 0,
            style: if is_gk { LocoStyle::GkReady } else { LocoStyle::BasicMove },
        }],
        amd_runs,
        void_ranges,
    }
}

/// Picks void-free representative locomotion windows strictly within `.amd` runs.
pub fn pick_locomotion_windows(
    buf: &[u8],
    rec_start: usize,
    rec_end: usize,
    is_gk: bool,
    bank_id: AnimBankId,
    local_idx: usize,
    amd_intervals: &[AmdInterval],
) -> PickedLocomotion {
    let tracks = read_record_track_table(buf, rec_start, rec_end);
    let total_frames = tracks
        .get(91)
        .and_then(|t| {
            let s = rec_start.checked_add(t.channels_offset as usize)?;
            let e = s.checked_add(30)?;
            buf.get(s..e)
        })
        .map(|raw| read_u32_le(raw, 26))
        .unwrap_or(0);
    let all_amd_runs = build_contiguous_amd_runs(amd_intervals, total_frames, true);
    let void_ranges = extract_locomotion_void_ranges(buf, rec_start, &tracks);
    let t8 = tracks.get(8).and_then(|t| decode_track(buf, rec_start, t));

    let Some(t8_chans) = t8.as_deref() else {
        return fallback_picked(total_frames, is_gk, all_amd_runs, void_ranges);
    };
    let (Some(times), Some((_, vals))) = (
        t8_chans.first().and_then(ChannelData::as_uint),
        t8_chans.get(1).and_then(ChannelData::as_float),
    ) else {
        return fallback_picked(total_frames, is_gk, all_amd_runs, void_ranges);
    };
    if times.len() < 4 || vals.len() < times.len() * 2 {
        return fallback_picked(total_frames, is_gk, all_amd_runs, void_ranges);
    }

    let tans = t8_chans
        .get(2)
        .and_then(ChannelData::as_float)
        .map(|(_, d)| d)
        .filter(|d| d.len() >= times.len() * 2);
    let spline = RootSpline2D { times, vals, tans };
    let last_t = *times.last().unwrap_or(&240);
    let max_t = if total_frames > 0 { last_t.min(total_frames) } else { last_t.max(1) };
    let runs = build_contiguous_amd_runs(amd_intervals, max_t, false);

    let mut state = ScanState::default();
    scan_runs(&spline, &void_ranges, &runs, 180, &mut state, (true, true));
    if state.best_fast.is_none() {
        let want_turn = state.best_turn.is_none();
        scan_runs(&spline, &void_ranges, &runs, 60, &mut state, (true, want_turn));
    } else if state.best_turn.is_none() {
        scan_runs(&spline, &void_ranges, &runs, 120, &mut state, (false, true));
    }

    if state.best_fast.is_none() && !runs.is_empty() {
        let mut clean = subtract_voids(&runs, &void_ranges);
        scan_runs(&spline, &void_ranges, &clean, 180, &mut state, (true, true));
        if state.best_fast.is_none() {
            let want_turn = state.best_turn.is_none();
            scan_runs(&spline, &void_ranges, &clean, 60, &mut state, (true, want_turn));
        }
        if state.best_fast.is_none() && !clean.is_empty() {
            clean.sort_by_key(|r| std::cmp::Reverse(r.e.saturating_sub(r.s)));
            let top = clean[0];
            let t_end = top.e.min(top.s.saturating_add(240));
            let (speed, turn) = spline.eval_window_stats(top.s, t_end);
            state.best_fast = Some(WinCandidate { start: top.s, end: t_end, speed, turn, score_fast: speed });
        }
    }

    if state.best_fast.is_none() {
        let fallback_runs = subtract_voids(&[FrameRange { s: 0, e: max_t }], &void_ranges);
        scan_runs(&spline, &void_ranges, &fallback_runs, 60, &mut state, (true, true));
    }

    let chosen = state.best_fast.unwrap_or(WinCandidate {
        start: 0,
        end: max_t.min(240),
        speed: 0.0,
        turn: 0.0,
        score_fast: 0.0,
    });
    let mut windows = vec![LocoWindow {
        start: chosen.start,
        end: chosen.end,
        avg_speed: (chosen.speed * 10.0).round() / 10.0,
        turn_deg: chosen.turn.round() as i32,
        style: style_from_speed(bank_id, is_gk, chosen.speed, chosen.turn),
    }];

    if local_idx < 6 {
        if let Some(bt) = state.best_turn {
            if bt.turn > 110.0 && bt.start.abs_diff(chosen.start) > 120 {
                windows.push(LocoWindow {
                    start: bt.start,
                    end: bt.end,
                    avg_speed: (bt.speed * 10.0).round() / 10.0,
                    turn_deg: bt.turn.round() as i32,
                    style: if is_gk { LocoStyle::GkSharpTurn } else { LocoStyle::SharpTurn },
                });
            }
        }
    }
    PickedLocomotion { windows, amd_runs: all_amd_runs, void_ranges }
}
