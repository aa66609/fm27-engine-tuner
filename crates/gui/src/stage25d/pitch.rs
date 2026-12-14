//! Emerald Tactical Turf pitch stripes, DangerZone markings, horizon haze, and tactical ground overlays.

use super::camera::PaintCtx;
use crate::tokens::{FONT_MONO, c, ca, tok};
use fm27_sandbox::sim::DangerZone;
use gpui::{
    App, Bounds, Font, FontWeight, Hsla, PathBuilder, Pixels, Point, SharedString, TextRun, Window,
    point, px, quad,
};
use std::f32::consts::{PI, TAU};

/// Mutable frame counter enforcing the `<= 450` GPUI `paint_path` LOD budget.
#[derive(Debug, Clone, Copy)]
pub struct PathBudget {
    pub used: usize,
    pub limit: usize,
}

impl PathBudget {
    /// Creates a path budget capped at `limit` `paint_path` calls.
    pub const fn new(limit: usize) -> Self {
        Self { used: 0, limit }
    }

    /// Consumes `cost` paths if available within budget, returning `true` when granted.
    #[inline]
    pub fn spend(&mut self, cost: usize) -> bool {
        if self.used + cost <= self.limit {
            self.used += cost;
            true
        } else {
            false
        }
    }

    /// Remaining available `paint_path` calls in this frame.
    #[inline]
    pub const fn remaining(&self) -> usize {
        self.limit.saturating_sub(self.used)
    }
}

/// Tactical ground overlay inputs (cones, rear pursuit sector, pressure lines, exit arrow).
#[derive(Debug, Clone)]
pub struct TacticalOverlayView {
    pub origin_xz: [f32; 2],
    pub exit_angle_deg: f32,
    pub narrow_veto_active: bool,
    pub defenders_xz: Vec<[f32; 2]>,
    pub flash_gate: Option<u8>,
}

/// Styling options for a stage chip drawn on `STAGE_CHIP_A` or an explicit semantic background.
#[derive(Clone, Copy)]
pub(crate) struct ChipStyle {
    pub ink_hex: u32,
    pub bg_override: Option<u32>,
    pub border_hex: Option<u32>,
    pub font_family: &'static str,
}

/// Converts a radar/engine bearing (`0 deg = +Z`, `+90 deg = -X`) and distance into `[x, z]` meters.
#[inline]
pub fn bearing_to_xz(angle_deg: f32, dist_m: f32) -> [f32; 2] {
    let rad = angle_deg.to_radians();
    [-rad.sin() * dist_m, rad.cos() * dist_m]
}

/// Fills a near-clipped 3D world polygon if path budget permits.
pub(crate) fn paint_polygon_3d(window: &mut Window, pctx: PaintCtx<'_>, pts: &[[f32; 3]], color: Hsla, budget: &mut PathBudget) {
    if !budget.spend(1) {
        return;
    }
    let screen = pctx.basis.clip_project_polygon(pts, pctx.bounds);
    if screen.len() < 3 {
        return;
    }
    let mut pb = PathBuilder::fill();
    pb.add_polygon(&screen, true);
    if let Ok(path) = pb.build() {
        window.paint_path(path, color);
    }
}

/// Strokes a near-clipped 3D polyline with an optional dash pattern.
pub(crate) fn stroke_polyline_3d(
    window: &mut Window,
    pctx: PaintCtx<'_>,
    pts: &[[f32; 3]],
    width: f32,
    dash: Option<&[Pixels]>,
    color: Hsla,
    budget: &mut PathBudget,
) {
    if pts.len() < 2 || !budget.spend(1) {
        return;
    }
    let mut pb = PathBuilder::stroke(px(width.max(1.0)));
    if let Some(d) = dash {
        pb = pb.dash_array(d);
    }
    let mut drew = false;
    for pair in pts.windows(2) {
        if let Some((a, b)) = pctx.basis.clip_project_segment(pair[0], pair[1], pctx.bounds) {
            pb.move_to(a.pos);
            pb.line_to(b.pos);
            drew = true;
        }
    }
    if drew {
        if let Ok(path) = pb.build() {
            window.paint_path(path, color);
        }
    }
}

/// Paints a world-space horizontal ellipse or ring at `(cx, y, cz)` with radii `(rx, rz)`.
pub(crate) fn paint_ground_ellipse(
    window: &mut Window,
    pctx: PaintCtx<'_>,
    center: [f32; 3],
    radii: [f32; 2],
    stroke_w: Option<f32>,
    color: Hsla,
    budget: &mut PathBudget,
) {
    const SEGMENTS: usize = 20;
    let mut pts = Vec::with_capacity(SEGMENTS + 1);
    for i in 0..SEGMENTS {
        let a = (i as f32 / SEGMENTS as f32) * TAU;
        pts.push([center[0] + a.cos() * radii[0], center[1], center[2] + a.sin() * radii[1]]);
    }
    if let Some(w) = stroke_w {
        pts.push(pts[0]);
        stroke_polyline_3d(window, pctx, &pts, w, None, color, budget);
    } else {
        paint_polygon_3d(window, pctx, &pts, color, budget);
    }
}

/// Paints a WCAG-compliant text chip on `STAGE_CHIP_A` (or an explicit semantic background).
pub(crate) fn paint_stage_chip(
    window: &mut Window,
    cx: &mut App,
    center: Point<Pixels>,
    text: &str,
    style: ChipStyle,
    s: f32,
) {
    let (font_sz, line_h) = (10.5 * s, 14.0 * s);
    let shared: SharedString = text.to_string().into();
    let run = TextRun {
        len: shared.len(),
        font: Font {
            family: style.font_family.into(),
            features: Default::default(),
            fallbacks: None,
            weight: FontWeight::SEMIBOLD,
            style: Default::default(),
        },
        color: c(style.ink_hex),
        background_color: None,
        underline: None,
        strikethrough: None,
    };
    let shaped = window.text_system().shape_line(shared, px(font_sz), &[run], None);
    let (pad_x, pad_y) = (6.0 * s, 2.5 * s);
    let chip_w = f32::from(shaped.width) + pad_x * 2.0;
    let chip_h = line_h + pad_y * 2.0;
    let (x, y) = (f32::from(center.x) - chip_w * 0.5, f32::from(center.y) - chip_h * 0.5);
    let bg = style.bg_override.map(c).unwrap_or_else(|| ca(tok::STAGE_CHIP_A));
    let (bw, bc) = style
        .border_hex
        .map(|h| (px((1.0 * s).max(1.0)), c(h)))
        .unwrap_or((px(0.0), gpui::transparent_black()));
    window.paint_quad(quad(
        Bounds { origin: point(px(x), px(y)), size: gpui::size(px(chip_w), px(chip_h)) },
        px(chip_h * 0.5),
        bg,
        bw,
        bc,
        Default::default(),
    ));
    let _ = shaped.paint(point(px(x + pad_x), px(y + pad_y)), px(line_h), window, cx);
}

fn paint_rect_quad(window: &mut Window, x: f32, y: f32, w: f32, h: f32, color: Hsla) {
    window.paint_quad(quad(
        Bounds { origin: point(px(x), px(y)), size: gpui::size(px(w.max(0.0)), px(h.max(0.0))) },
        px(0.0),
        color,
        px(0.0),
        gpui::transparent_black(),
        Default::default(),
    ));
}

/// Paints the Emerald Tactical Turf stripes, 4-layer horizon haze, and `DangerZone` markings.
pub(crate) fn paint_pitch(
    window: &mut Window,
    pctx: PaintCtx<'_>,
    target_xz: [f32; 2],
    danger_zone: DangerZone,
    budget: &mut PathBudget,
) {
    let (ox, oy): (f32, f32) = (pctx.bounds.origin.x.into(), pctx.bounds.origin.y.into());
    let (bw, bh): (f32, f32) = (pctx.bounds.size.width.into(), pctx.bounds.size.height.into());
    let turf_top = pctx.basis.horizon_y(pctx.bounds).clamp(oy, oy + bh);

    paint_rect_quad(window, ox, oy, bw, bh, c(tok::BG));
    if turf_top < oy + bh {
        paint_rect_quad(window, ox, turf_top, bw, oy + bh - turf_top, c(tok::TURF_DARK));
    }

    let z_snap = (target_xz[1] / 8.0).floor() * 8.0;
    let (x0, x1) = (target_xz[0] - 28.0, target_xz[0] + 28.0);
    for band in -3..=4 {
        let z0 = z_snap + (band as f32) * 8.0;
        let z1 = z0 + 4.0;
        paint_polygon_3d(window, pctx, &[[x0, 0.0, z0], [x1, 0.0, z0], [x1, 0.0, z1], [x0, 0.0, z1]], c(tok::TURF_LIGHT), budget);
    }

    paint_danger_zone_lines(window, pctx, target_xz, danger_zone, budget);

    let haze_span = (bh * 0.18).min((oy + bh - turf_top).max(0.0));
    for frac in [0.25_f32, 0.50, 0.75, 1.0] {
        paint_rect_quad(window, ox, turf_top, bw, haze_span * frac, ca(tok::TURF_HAZE_A));
    }
}

fn paint_danger_zone_lines(window: &mut Window, pctx: PaintCtx<'_>, target_xz: [f32; 2], zone: DangerZone, budget: &mut PathBudget) {
    let (lw, gw) = ((1.5 * pctx.s).max(1.0), (1.0 * pctx.s).max(1.0));
    let (line_col, grid_col, y) = (ca(tok::PITCH_LINE_A), ca(tok::PITCH_GRID_A), 0.005);
    match zone {
        DangerZone::Open => paint_metric_grid(window, pctx, target_xz, (-15, 20), gw, grid_col, budget),
        DangerZone::TouchlineTrap => {
            stroke_polyline_3d(window, pctx, &[[-7.0, y, -16.0], [-7.0, y, 22.0]], lw, None, line_col, budget);
            let dash = [px(6.0 * pctx.s), px(6.0 * pctx.s)];
            stroke_polyline_3d(window, pctx, &[[-2.0, y, -16.0], [-2.0, y, 22.0]], lw, Some(&dash), line_col, budget);
        }
        DangerZone::BoxEdgePocket => {
            stroke_polyline_3d(window, pctx, &[[-20.16, y, 11.0], [20.16, y, 11.0]], lw, None, line_col, budget);
            stroke_polyline_3d(window, pctx, &[[-20.16, y, 11.0], [-20.16, y, 27.5]], lw, None, line_col, budget);
            stroke_polyline_3d(window, pctx, &[[20.16, y, 11.0], [20.16, y, 27.5]], lw, None, line_col, budget);
            let (spot_z, half) = (16.5_f32, (5.5_f32 / 9.15_f32).acos());
            let arc: Vec<[f32; 3]> = (0..=24)
                .map(|i| {
                    let a = -half + (i as f32 / 24.0) * (2.0 * half);
                    [a.sin() * 9.15, y, spot_z - a.cos() * 9.15]
                })
                .collect();
            stroke_polyline_3d(window, pctx, &arc, lw, None, line_col, budget);
            paint_ground_ellipse(window, pctx, [0.0, y, spot_z], [0.16, 0.16], None, line_col, budget);
        }
        DangerZone::CounterBreak => {
            stroke_polyline_3d(window, pctx, &[[-22.0, y, -6.0], [22.0, y, -6.0]], lw, None, line_col, budget);
            let arc: Vec<[f32; 3]> = (0..=24)
                .map(|i| {
                    let a = (i as f32 / 24.0) * PI;
                    [a.cos() * 9.15, y, -6.0 + a.sin() * 9.15]
                })
                .collect();
            stroke_polyline_3d(window, pctx, &arc, lw, None, line_col, budget);
            paint_metric_grid(window, pctx, [target_xz[0], 0.0], (0, 25), gw, grid_col, budget);
        }
    }
}

fn paint_metric_grid(window: &mut Window, pctx: PaintCtx<'_>, origin_xz: [f32; 2], z_range: (i32, i32), width: f32, color: Hsla, budget: &mut PathBudget) {
    let (xb, zb, y) = ((origin_xz[0] / 5.0).round() as i32 * 5, (origin_xz[1] / 5.0).round() as i32 * 5, 0.004);
    let (z0, z1) = ((zb + z_range.0) as f32, (zb + z_range.1) as f32);
    for dx in (-15..=15).step_by(5) {
        let x = (xb + dx) as f32;
        stroke_polyline_3d(window, pctx, &[[x, y, z0], [x, y, z1]], width, None, color, budget);
    }
    let (x0, x1) = ((xb - 15) as f32, (xb + 15) as f32);
    for dz in (z_range.0..=z_range.1).step_by(5) {
        let z = (zb + dz) as f32;
        stroke_polyline_3d(window, pctx, &[[x0, y, z], [x1, y, z]], width, None, color, budget);
    }
}

struct SectorSpec<'a> {
    origin: [f32; 2],
    center_deg: f32,
    half_deg: f32,
    radius: f32,
    fill: Hsla,
    edge: Hsla,
    dash: Option<&'a [Pixels]>,
    edge_w: f32,
}

fn paint_sector(window: &mut Window, pctx: PaintCtx<'_>, spec: &SectorSpec<'_>, budget: &mut PathBudget) {
    const STEPS: usize = 16;
    let y = 0.01;
    let mut poly = Vec::with_capacity(STEPS + 3);
    poly.push([spec.origin[0], y, spec.origin[1]]);
    for i in 0..=STEPS {
        let ang = spec.center_deg - spec.half_deg + (i as f32 / STEPS as f32) * (2.0 * spec.half_deg);
        let [dx, dz] = bearing_to_xz(ang, spec.radius);
        poly.push([spec.origin[0] + dx, y, spec.origin[1] + dz]);
    }
    paint_polygon_3d(window, pctx, &poly, spec.fill, budget);
    poly.push([spec.origin[0], y, spec.origin[1]]);
    stroke_polyline_3d(window, pctx, &poly, spec.edge_w, spec.dash, spec.edge, budget);
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct OverlayStrokeProfile {
    pub rear_w: f32,
    pub cone45_w: f32,
    pub veto_w: f32,
    pub arrow_w: f32,
    pub press_base: f32,
    pub press_gain: f32,
}

pub(crate) fn overlay_stroke_profile(flash_gate: Option<u8>, s: f32) -> OverlayStrokeProfile {
    let rear_w = if flash_gate == Some(5) { 1.9 * s } else { 1.3 * s };
    let cone45_w = match flash_gate {
        Some(3) => 2.2 * s,
        Some(4) => 1.9 * s,
        _ => 1.3 * s,
    };
    let veto_w = match flash_gate {
        Some(2) => 2.2 * s,
        Some(3) => 1.8 * s,
        _ => 1.4 * s,
    };
    let arrow_w = if matches!(flash_gate, Some(1 | 4)) { 3.0 * s } else { 2.2 * s };
    let (press_base, press_gain) = match flash_gate {
        Some(2) => (1.5, 2.0),
        Some(5) => (1.8, 2.2),
        _ => (1.0, 1.8),
    };
    OverlayStrokeProfile { rear_w, cone45_w, veto_w, arrow_w, press_base, press_gain }
}

/// Paints tactical cones (15/20 deg veto, 45 deg cone, 110 deg rear sector), 12m pressure lines, and exit arrow.
pub(crate) fn paint_tactical_overlays(
    window: &mut Window,
    cx: &mut App,
    pctx: PaintCtx<'_>,
    ov: &TacticalOverlayView,
    budget: &mut PathBudget,
) {
    let dash = [px(5.0 * pctx.s), px(4.0 * pctx.s)];
    let o = ov.origin_xz;
    let w = overlay_stroke_profile(ov.flash_gate, pctx.s);
    for spec in [
        SectorSpec { origin: o, center_deg: 180.0, half_deg: 70.0, radius: 6.0, fill: ca(tok::REAR110_FILL_A), edge: ca(tok::REAR110_EDGE_A), dash: Some(&dash), edge_w: w.rear_w },
        SectorSpec { origin: o, center_deg: ov.exit_angle_deg, half_deg: 45.0, radius: 8.5, fill: ca(tok::CONE45_FILL_A), edge: ca(tok::CONE45_EDGE_A), dash: Some(&dash), edge_w: w.cone45_w },
        SectorSpec { origin: o, center_deg: ov.exit_angle_deg, half_deg: 20.0, radius: 4.5, fill: ca(tok::VETO_FILL_A), edge: ca(tok::VETO_EDGE_A), dash: None, edge_w: w.veto_w },
    ] {
        paint_sector(window, pctx, &spec, budget);
    }
    for off in [-15.0_f32, 15.0] {
        let [dx, dz] = bearing_to_xz(ov.exit_angle_deg + off, 2.75);
        stroke_polyline_3d(window, pctx, &[[o[0], 0.012, o[1]], [o[0] + dx, 0.012, o[1] + dz]], 1.0 * pctx.s, Some(&dash), ca(tok::VETO_EDGE_A), budget);
    }

    for def in &ov.defenders_xz {
        let dist = (def[0] - o[0]).hypot(def[1] - o[1]);
        if dist < 12.0 && dist > 0.1 {
            let t = ((12.0 - dist) / 12.0).clamp(0.0, 1.0);
            let alpha = (0x40 as f32 + t * ((0xA6 - 0x40) as f32)).round() as u32;
            let col = ca((tok::PRESSURE_A & 0xFFFF_FF00) | (alpha & 0xFF));
            let pw = (w.press_base + w.press_gain * t) * pctx.s;
            stroke_polyline_3d(window, pctx, &[[o[0], 0.015, o[1]], [def[0], 0.015, def[1]]], pw, None, col, budget);
        }
    }

    let [ax, az] = bearing_to_xz(ov.exit_angle_deg, 3.4);
    let tip = [o[0] + ax, 0.02, o[1] + az];
    stroke_polyline_3d(window, pctx, &[[o[0], 0.02, o[1]], tip], w.arrow_w, None, c(tok::GOLD), budget);
    let [lx, lz] = bearing_to_xz(ov.exit_angle_deg - 16.0, 2.9);
    let [rx, rz] = bearing_to_xz(ov.exit_angle_deg + 16.0, 2.9);
    paint_polygon_3d(window, pctx, &[tip, [o[0] + lx, 0.02, o[1] + lz], [o[0] + rx, 0.02, o[1] + rz]], c(tok::GOLD), budget);

    if ov.narrow_veto_active {
        let [vx, vz] = bearing_to_xz(ov.exit_angle_deg, 4.7);
        if let Some(pt) = pctx.basis.project([o[0] + vx, 0.08, o[1] + vz], pctx.bounds) {
            paint_stage_chip(window, cx, pt.pos, "✕", ChipStyle { ink_hex: tok::DEF_INK, bg_override: None, border_hex: Some(tok::ERR), font_family: FONT_MONO }, pctx.s);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::overlay_stroke_profile;

    #[test]
    fn flash_gate_highlights_all_five_gates_distinctly() {
        let states = [None, Some(1), Some(2), Some(3), Some(4), Some(5)];
        let profiles: Vec<_> = states.iter().map(|&g| overlay_stroke_profile(g, 1.0)).collect();
        for i in 0..profiles.len() {
            for j in (i + 1)..profiles.len() {
                assert_ne!(profiles[i], profiles[j], "states {:?} and {:?} must differ", states[i], states[j]);
            }
        }
        let base = profiles[0];
        assert!(profiles[1].arrow_w > base.arrow_w);
        assert!(profiles[2].veto_w > base.veto_w && profiles[2].press_base > base.press_base);
        assert!(profiles[3].cone45_w > base.cone45_w && profiles[3].veto_w > base.veto_w);
        assert!(profiles[4].arrow_w > base.arrow_w && profiles[4].cone45_w > base.cone45_w);
        assert!(profiles[5].rear_w > base.rear_w && profiles[5].press_base > base.press_base && profiles[5].press_gain > base.press_gain);
    }
}
