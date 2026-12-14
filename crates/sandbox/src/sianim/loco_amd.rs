//! Locomotion `.amd` interval parser, pruned dead-void detector, and 5-language gait labels.

use super::bitreader::{TrackEntry, decode_track, read_u16_le, read_u32_le};
use fm27_tuner_core::Lang;
use std::collections::{BTreeMap, BTreeSet};

/// Inclusive-exclusive frame interval `[s, e)` used for `.amd` valid runs and pruned voids.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FrameRange {
    pub s: u32,
    pub e: u32,
}

/// Raw `.amd` entry binding a frame interval to a global locomotion clip ID and group (`A`/`B`/`C`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AmdInterval {
    pub s: u32,
    pub e: u32,
    pub group: char,
    pub set_idx: usize,
}

/// Parsed `.amd` clip classification and active intervals.
#[derive(Debug, Clone, Default)]
pub struct AmdClipInfo {
    pub gk_clips: BTreeSet<usize>,
    pub outfield_clips: BTreeSet<usize>,
    pub intervals_by_global_id: BTreeMap<usize, Vec<AmdInterval>>,
}

/// Semantic gait style assigned to a representative locomotion window.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LocoStyle {
    RefSprint,
    RefPatrol,
    GkSideShuffle,
    GkBoxAlert,
    GkReady,
    GkSharpTurn,
    HighSpeedCut,
    FullSprint,
    MediumJog,
    SlowAdjust,
    IdleAlert,
    SharpTurn,
    BasicMove,
}

impl LocoStyle {
    /// Localized 5-language gait label.
    pub fn label(self, lang: Lang) -> &'static str {
        let row = match self {
            Self::RefSprint => ["裁判高速跟進跑", "裁判高速跟进跑", "Referee Sprint", "심판 스프린트 주행", "審判スプリント追走"],
            Self::RefPatrol => ["裁判球場巡邏跑", "裁判球场巡逻跑", "Referee Patrol Jog", "심판 필드 조깅", "審判巡回ジョグ"],
            Self::GkSideShuffle => ["門將快速側移步", "门将快速侧移步", "GK Fast Side Shuffle", "골키퍼 빠른 측면 이동", "GK高速サイドステップ"],
            Self::GkBoxAlert => ["門將禁區滑步警戒", "门将禁区滑步警戒", "GK Box Alert Shuffle", "골키퍼 박스 경계 스텝", "GKエリア警戒ステップ"],
            Self::GkReady => ["門將準備步態", "门将准备步态", "GK Ready Stance", "골키퍼 준비 자세", "GK構えステップ"],
            Self::GkSharpTurn => ["門將急轉調整步", "门将急转调整步", "GK Sharp Turn", "골키퍼 급선회 스텝", "GK急ターン調整"],
            Self::HighSpeedCut => ["高速急停變向跑", "高速急停变向跑", "High-Speed Cut Run", "고속 급정지 방향 전환", "高速急停止ターン"],
            Self::FullSprint => ["全速衝刺跑動", "全速冲刺跑动", "Full-Speed Sprint", "전속력 스프린트", "全力スプリント"],
            Self::MediumJog => ["中速慢跑推進", "中速慢跑推进", "Medium-Pace Jog", "중속 조깅 전진", "中速ジョギング"],
            Self::SlowAdjust => ["低速走位與調整步", "低速走位与调整步", "Low-Speed Positioning", "저속 위치 조정 스텝", "低速ポジショニング"],
            Self::IdleAlert => ["原地警戒 / 小碎步", "原地警戒 / 小碎步", "Alert / Quick Feet", "제자리 경계 스텝", "待機・細かなステップ"],
            Self::SharpTurn => ["急轉變向跑動", "急转变向跑动", "Sharp Turn Run", "급선회 방향 전환", "急ターン方向転換"],
            Self::BasicMove => ["基礎移動步態", "基础移动步态", "Basic Movement", "기본 이동 모션", "基本移動モーション"],
        };
        match lang {
            Lang::ZhTw => row[0],
            Lang::ZhCn => row[1],
            Lang::En => row[2],
            Lang::Ko => row[3],
            Lang::Ja => row[4],
        }
    }
}

/// Representative showcase window picked inside a locomotion take.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct LocoWindow {
    pub start: u32,
    pub end: u32,
    pub avg_speed: f64,
    pub turn_deg: i32,
    pub style: LocoStyle,
}

/// Full locomotion analysis output for one take.
#[derive(Debug, Clone)]
pub struct PickedLocomotion {
    pub windows: Vec<LocoWindow>,
    pub amd_runs: Vec<FrameRange>,
    pub void_ranges: Vec<FrameRange>,
}

fn read_amd_block(
    amd_buf: &[u8],
    p: &mut usize,
    n: usize,
    group: char,
    set_idx: usize,
    info: &mut AmdClipInfo,
) -> bool {
    let is_gk_set = set_idx < 3;
    for _ in 0..n {
        if *p + 11 > amd_buf.len() {
            return false;
        }
        let s = read_u32_le(amd_buf, *p);
        let e = read_u32_le(amd_buf, *p + 4);
        let cid = amd_buf[*p + 8] as usize;
        *p += 11;
        if is_gk_set {
            info.gk_clips.insert(cid);
        } else {
            info.outfield_clips.insert(cid);
        }
        info.intervals_by_global_id
            .entry(cid)
            .or_default()
            .push(AmdInterval { s, e, group, set_idx });
    }
    true
}

/// Parses a locomotion `.amd` binary file into GK/Outfield sets and per-clip intervals.
pub fn parse_amd_clip_info(amd_buf: &[u8]) -> AmdClipInfo {
    let mut info = AmdClipInfo::default();
    if amd_buf.len() < 16 || amd_buf[0] != 4 {
        return info;
    }
    let mut p = 1usize;
    let mut set_idx = 0usize;
    while p + 2 <= amd_buf.len() {
        let n_a = read_u16_le(amd_buf, p) as usize;
        p += 2;
        if !read_amd_block(amd_buf, &mut p, n_a, 'A', set_idx, &mut info) {
            break;
        }
        if p + 2 > amd_buf.len() || read_u16_le(amd_buf, p) as usize != n_a {
            break;
        }
        p += 2 + n_a * 21 * 4;

        if p + 2 > amd_buf.len() {
            break;
        }
        let n_b = read_u16_le(amd_buf, p) as usize;
        p += 2;
        if !read_amd_block(amd_buf, &mut p, n_b, 'B', set_idx, &mut info) {
            break;
        }
        if p + 2 > amd_buf.len() || read_u16_le(amd_buf, p) as usize != n_b {
            break;
        }
        p += 2 + n_b * 21 * 4 + 7 * 4;

        if p + 2 > amd_buf.len() {
            break;
        }
        let n_c = read_u16_le(amd_buf, p) as usize;
        p += 2;
        if !read_amd_block(amd_buf, &mut p, n_c, 'C', set_idx, &mut info) {
            break;
        }
        if p + 2 > amd_buf.len() || read_u16_le(amd_buf, p) as usize != n_c {
            break;
        }
        p += 2 + n_c * 6 * 4 + 6 * 4;
        set_idx += 1;
    }
    info
}

/// Merges Pair A/B (or all groups) `.amd` intervals into sorted contiguous valid runs.
pub fn build_contiguous_amd_runs(
    intervals: &[AmdInterval],
    max_frame: u32,
    include_all_groups: bool,
) -> Vec<FrameRange> {
    if intervals.is_empty() {
        return Vec::new();
    }
    let mut src: Vec<AmdInterval> = if include_all_groups {
        intervals.to_vec()
    } else {
        let ab: Vec<AmdInterval> = intervals
            .iter()
            .copied()
            .filter(|iv| iv.group == 'A' || iv.group == 'B')
            .collect();
        if ab.is_empty() { intervals.to_vec() } else { ab }
    };
    src.sort_by_key(|iv| iv.s);

    let mut runs: Vec<FrameRange> = Vec::new();
    for iv in src {
        let s = iv.s;
        let e = if max_frame > 0 { iv.e.min(max_frame) } else { iv.e };
        if e <= s {
            continue;
        }
        if let Some(last) = runs.last_mut() {
            if s <= last.e.saturating_add(2) {
                if e > last.e {
                    last.e = e;
                }
                continue;
            }
        }
        runs.push(FrameRange { s, e });
    }
    runs
}

/// Returns true when `[s, e)` overlaps any range in a sorted `ranges` slice.
pub fn ranges_overlap(sorted_ranges: &[FrameRange], s: u32, e: u32) -> bool {
    if sorted_ranges.is_empty() {
        return false;
    }
    let idx = sorted_ranges.partition_point(|r| r.e <= s);
    idx < sorted_ranges.len() && sorted_ranges[idx].s < e
}

/// Detects pruned dead-void gaps (`span > 60f && disp > 0.5m`) on primary slots `9..=12`.
pub fn extract_locomotion_void_ranges(
    buf: &[u8],
    rec_start: usize,
    tracks: &[TrackEntry],
) -> Vec<FrameRange> {
    let mut voids = Vec::new();
    for slot in [9usize, 10, 11, 12] {
        let Some(d) = tracks.get(slot).and_then(|tr| decode_track(buf, rec_start, tr)) else {
            continue;
        };
        let (Some(times), Some((dim, vals))) = (
            d.first().and_then(|c| c.as_uint()),
            d.get(1).and_then(|c| c.as_float()),
        ) else {
            continue;
        };
        let stride = dim.max(2);
        for k in 0..times.len().saturating_sub(1) {
            if times[k + 1].saturating_sub(times[k]) <= 60 {
                continue;
            }
            let (b0, b1) = (k * stride, (k + 1) * stride);
            if b1 + 1 >= vals.len() {
                break;
            }
            let dx = vals[b1] - vals[b0];
            let dy = vals[b1 + 1] - vals[b0 + 1];
            let dz = if stride >= 3 && b1 + 2 < vals.len() { vals[b1 + 2] - vals[b0 + 2] } else { 0.0 };
            if (dx * dx + dy * dy + dz * dz).sqrt() > 0.5 {
                voids.push(FrameRange { s: times[k], e: times[k + 1] });
            }
        }
    }
    if voids.len() <= 1 {
        return voids;
    }
    voids.sort_by_key(|v| v.s);
    let mut merged = vec![voids[0]];
    for cur in voids.into_iter().skip(1) {
        let last = merged.last_mut().expect("non-empty merged list");
        if cur.s <= last.e {
            last.e = last.e.max(cur.e);
        } else {
            merged.push(cur);
        }
    }
    merged
}
