//! Pure 220x220 GPUI interactive 360-degree defender and exit-angle radar pad.

#![allow(dead_code)]

use crate::tokens::{FONT_MONO, c, ca, rem_scale, tok, u};
use fm27_sandbox::sim::{DangerZone, DefenderSlot, REAR_SECTOR_MIN_DEG};
use fm27_tuner_core::Lang;
use gpui::{
    AnyElement, App, Bounds, CursorStyle, Font, FontWeight, Hsla, MouseButton, MouseDownEvent,
    MouseMoveEvent, PathBuilder, Pixels, Point, SharedString, TextRun, Window, canvas, div, point,
    prelude::*, px, quad,
};
use std::cell::Cell;
use std::rc::Rc;

/// Maximum displayed range of the 360-degree radar pad in meters.
pub const RADAR_MAX_M: f64 = 10.0;
/// Minimum allowed defender radial distance in meters.
pub const RADAR_MIN_M: f64 = 0.5;
const EXIT_HANDLE_M: f64 = 7.4;

/// Currently dragged handle inside [`render_radar_pad`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RadarDragTarget {
    Defender(usize),
    ExitHandle,
}

/// Persistent interior-mutable drag and bounds state stored by the radar owner.
#[derive(Debug, Clone, Default)]
pub struct RadarPadState {
    pub dragging: Rc<Cell<Option<RadarDragTarget>>>,
    pub bounds: Rc<Cell<Option<Bounds<Pixels>>>>,
}

/// Interactive events emitted when clicking or dragging handles on the 360-degree radar.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum RadarEvent {
    SelectDefender(usize),
    MoveDefender { index: usize, angle_deg: f64, dist_m: f64 },
    MoveExitAngle { exit_angle_deg: f64 },
    DragEnd,
}

/// Immutable view-model passed into [`render_radar_pad`].
#[derive(Debug, Clone)]
pub struct RadarPadView {
    pub id: SharedString,
    pub defenders: Vec<DefenderSlot>,
    pub exit_angle_deg: f64,
    pub danger_zone: DangerZone,
    pub narrow_veto_active: bool,
    pub selected_defender: Option<usize>,
    pub lang: Lang,
}

/// Converts polar radar coordinates (`0 deg = top`, `+90 deg = right`, `0..10m`) into canvas pixels.
pub fn polar_to_radar_px(angle_deg: f64, dist_m: f64, cx: f32, cy: f32, max_r_px: f32) -> (f32, f32) {
    let rad = (angle_deg as f32).to_radians();
    let r = ((dist_m / RADAR_MAX_M) as f32).clamp(0.0, 1.0) * max_r_px;
    (cx + rad.sin() * r, cy - rad.cos() * r)
}

/// Converts a canvas pixel point into snapped `(angle_deg, dist_m)` (`1 deg` and `0.1 m` snap, `0.5..10m`).
pub fn radar_px_to_polar_snapped(px_x: f32, px_y: f32, cx: f32, cy: f32, max_r_px: f32) -> (f64, f64) {
    let (dx, dy) = (f64::from(px_x - cx), f64::from(cy - px_y));
    let mut angle = dx.atan2(dy).to_degrees().round();
    if angle <= -180.0 {
        angle = 180.0;
    } else if angle > 180.0 {
        angle -= 360.0;
    }
    let raw_m = (dx.hypot(dy) / f64::from(max_r_px.max(1.0))) * RADAR_MAX_M;
    (angle, (raw_m.clamp(RADAR_MIN_M, RADAR_MAX_M) * 10.0).round() / 10.0)
}

fn radar_geom(bounds: Bounds<Pixels>, s: f32) -> (f32, f32, f32) {
    let (ox, oy): (f32, f32) = (bounds.origin.x.into(), bounds.origin.y.into());
    let (bw, bh): (f32, f32) = (bounds.size.width.into(), bounds.size.height.into());
    (ox + bw * 0.5, oy + bh * 0.5, (bw.min(bh) * 0.5 - 14.0 * s).max(20.0))
}

fn hit_test_radar(pos: Point<Pixels>, bounds: Bounds<Pixels>, defenders: &[DefenderSlot], exit_deg: f64, s: f32) -> Option<RadarDragTarget> {
    let (cx, cy, max_r) = radar_geom(bounds, s);
    let (mx, my, hit_r): (f32, f32, f32) = (pos.x.into(), pos.y.into(), 14.0 * s);
    let mut best: Option<(f32, RadarDragTarget)> = None;
    for (i, d) in defenders.iter().take(3).enumerate() {
        let (dx, dy) = polar_to_radar_px(d.angle_deg, d.dist_m, cx, cy, max_r);
        let dist = (mx - dx).hypot(my - dy);
        if dist <= hit_r && best.is_none_or(|(b, _)| dist < b) {
            best = Some((dist, RadarDragTarget::Defender(i)));
        }
    }
    let (ex, ey) = polar_to_radar_px(exit_deg, EXIT_HANDLE_M, cx, cy, max_r);
    let edist = (mx - ex).hypot(my - ey);
    if edist <= hit_r && best.is_none_or(|(b, _)| edist < b) {
        best = Some((edist, RadarDragTarget::ExitHandle));
    }
    best.map(|(_, t)| t)
}

fn paint_circle_2d(window: &mut Window, cx: f32, cy: f32, r: f32, fill: Option<Hsla>, stroke: Option<(f32, Hsla)>) {
    let rp = px(r.max(0.5));
    let build = |mut pb: PathBuilder, close: bool| {
        pb.move_to(point(px(cx + r), px(cy)));
        pb.arc_to(point(rp, rp), px(0.0), false, false, point(px(cx - r), px(cy)));
        pb.arc_to(point(rp, rp), px(0.0), false, false, point(px(cx + r), px(cy)));
        if close { pb.close(); }
        pb.build().ok()
    };
    if let Some(col) = fill {
        if let Some(p) = build(PathBuilder::fill(), true) { window.paint_path(p, col); }
    }
    if let Some((w, col)) = stroke {
        if let Some(p) = build(PathBuilder::stroke(px(w.max(1.0))), false) { window.paint_path(p, col); }
    }
}

fn paint_radar_sector(window: &mut Window, center: (f32, f32), r_px: f32, angles: (f64, f64), colors: (Hsla, Hsla), dash: Option<&[Pixels]>, s: f32) {
    const STEPS: usize = 20;
    let ((cx, cy), (center_deg, half_deg)) = (center, angles);
    let mut pts = Vec::with_capacity(STEPS + 3);
    pts.push(point(px(cx), px(cy)));
    for i in 0..=STEPS {
        let rad = (((center_deg - half_deg) + (i as f64 / STEPS as f64) * (2.0 * half_deg)) as f32).to_radians();
        pts.push(point(px(cx + rad.sin() * r_px), px(cy - rad.cos() * r_px)));
    }
    let mut fb = PathBuilder::fill();
    fb.add_polygon(&pts, true);
    if let Ok(p) = fb.build() { window.paint_path(p, colors.0); }
    let mut sb = PathBuilder::stroke(px((1.2 * s).max(1.0)));
    if let Some(d) = dash { sb = sb.dash_array(d); }
    sb.add_polygon(&pts, true);
    if let Ok(p) = sb.build() { window.paint_path(p, colors.1); }
}

fn paint_radar_text(window: &mut Window, cx_app: &mut App, text: &str, pos: Point<Pixels>, sz: f32, color: u32, bold: bool) {
    let shared: SharedString = text.to_string().into();
    let run = TextRun {
        len: shared.len(),
        font: Font {
            family: FONT_MONO.into(),
            features: Default::default(),
            fallbacks: None,
            weight: if bold { FontWeight::BOLD } else { FontWeight::MEDIUM },
            style: Default::default(),
        },
        color: c(color),
        background_color: None,
        underline: None,
        strikethrough: None,
    };
    let shaped = window.text_system().shape_line(shared, px(sz), &[run], None);
    let _ = shaped.paint(point(pos.x - shaped.width * 0.5, pos.y - px(sz * 0.6)), px(sz + 3.0), window, cx_app);
}

fn paint_radar_contents(window: &mut Window, cx_app: &mut App, bounds: Bounds<Pixels>, view: &RadarPadView) {
    let s = rem_scale(window);
    let (cx, cy, max_r) = radar_geom(bounds, s);
    let dash = [px(4.0 * s), px(3.0 * s)];

    window.paint_quad(quad(bounds, px(8.0 * s), c(tok::SURFACE), px(1.0), c(tok::LINE), Default::default()));
    let press_r = match view.danger_zone {
        DangerZone::BoxEdgePocket => 7.5,
        DangerZone::TouchlineTrap => 8.5,
        DangerZone::Open | DangerZone::CounterBreak => 10.0,
    };
    paint_circle_2d(window, cx, cy, ((press_r / RADAR_MAX_M) as f32) * max_r, Some(ca(0xE3F0_E855)), None);
    paint_radar_sector(window, (cx, cy), max_r * 0.72, (180.0, 180.0 - REAR_SECTOR_MIN_DEG), (ca(tok::REAR110_FILL_A), ca(tok::REAR110_EDGE_A)), Some(&dash), s);
    paint_radar_sector(window, (cx, cy), max_r, (view.exit_angle_deg, 45.0), (ca(tok::CONE45_FILL_A), ca(tok::CONE45_EDGE_A)), Some(&dash), s);
    paint_radar_sector(window, (cx, cy), max_r * 0.45, (view.exit_angle_deg, 20.0), (ca(tok::VETO_FILL_A), ca(tok::VETO_EDGE_A)), None, s);

    for off in [-15.0_f64, 15.0] {
        let (tx, ty) = polar_to_radar_px(view.exit_angle_deg + off, 2.75, cx, cy, max_r);
        let mut pb = PathBuilder::stroke(px((1.0 * s).max(1.0))).dash_array(&dash);
        pb.move_to(point(px(cx), px(cy)));
        pb.line_to(point(px(tx), px(ty)));
        if let Ok(p) = pb.build() { window.paint_path(p, ca(tok::VETO_EDGE_A)); }
    }
    for ring_m in [2.0_f64, 4.0, 6.0, 8.0, 10.0] {
        let col = if (ring_m - 10.0).abs() < 0.1 { c(tok::LINE_STRONG) } else { c(tok::LINE) };
        paint_circle_2d(window, cx, cy, ((ring_m / RADAR_MAX_M) as f32) * max_r, None, Some((1.0 * s, col)));
    }
    for (dx, dy) in [(0.0, -max_r), (max_r, 0.0)] {
        let mut pb = PathBuilder::stroke(px((1.0 * s).max(1.0)));
        pb.move_to(point(px(cx - dx), px(cy - dy)));
        pb.line_to(point(px(cx + dx), px(cy + dy)));
        if let Ok(p) = pb.build() { window.paint_path(p, c(tok::GRID)); }
    }
    for (m, lbl) in [(2.0, "2m"), (6.0, "6m"), (10.0, "10m")] {
        let y = cy - ((m / RADAR_MAX_M) as f32) * max_r + 6.0 * s;
        paint_radar_text(window, cx_app, lbl, point(px(cx + 12.0 * s), px(y)), 9.5 * s, tok::MUTED, false);
    }
    paint_radar_text(window, cx_app, "0°", point(px(cx), px(cy - max_r - 6.0 * s)), 9.5 * s, tok::MUTED, true);

    let (ex, ey) = polar_to_radar_px(view.exit_angle_deg, EXIT_HANDLE_M, cx, cy, max_r);
    let mut eb = PathBuilder::stroke(px((2.2 * s).max(1.2)));
    eb.move_to(point(px(cx), px(cy)));
    eb.line_to(point(px(ex), px(ey)));
    if let Ok(p) = eb.build() { window.paint_path(p, c(tok::GOLD)); }
    let dr = 6.5 * s;
    let diamond = [point(px(ex), px(ey - dr)), point(px(ex + dr), px(ey)), point(px(ex), px(ey + dr)), point(px(ex - dr), px(ey))];
    let mut df = PathBuilder::fill();
    df.add_polygon(&diamond, true);
    if let Ok(p) = df.build() { window.paint_path(p, c(tok::GOLD)); }
    let mut ds = PathBuilder::stroke(px((1.25 * s).max(1.0)));
    ds.add_polygon(&diamond, true);
    if let Ok(p) = ds.build() { window.paint_path(p, c(tok::KIT_OUTLINE)); }

    paint_circle_2d(window, cx, cy, 5.0 * s, Some(c(tok::PRIMARY)), Some((1.5 * s, c(tok::SURFACE))));
    for (i, d) in view.defenders.iter().take(3).enumerate() {
        let (dx, dy) = polar_to_radar_px(d.angle_deg, d.dist_m, cx, cy, max_r);
        if view.selected_defender == Some(i) {
            paint_circle_2d(window, dx, dy, 11.5 * s, None, Some((1.8 * s, c(tok::GOLD))));
        }
        paint_circle_2d(window, dx, dy, 8.5 * s, Some(c(tok::KIT_DEF_JERSEY)), Some((1.25 * s, c(tok::KIT_OUTLINE))));
        paint_radar_text(window, cx_app, &(i + 1).to_string(), point(px(dx), px(dy + 0.5 * s)), 10.0 * s, tok::SURFACE, true);
    }
    if view.narrow_veto_active {
        let (vx, vy) = polar_to_radar_px(view.exit_angle_deg, 4.9, cx, cy, max_r);
        paint_circle_2d(window, vx, vy, 7.0 * s, Some(ca(tok::STAGE_CHIP_A)), Some((1.0 * s, c(tok::ERR))));
        paint_radar_text(window, cx_app, "✕", point(px(vx), px(vy)), 9.5 * s, tok::DEF_INK, true);
    }
}

/// Renders the pure 220x220 interactive 360-degree radar pad (`1 deg` / `0.1 m` snap, `0.5..10m`).
pub fn render_radar_pad(
    view: RadarPadView,
    state: RadarPadState,
    on_event: Rc<dyn Fn(RadarEvent, &mut Window, &mut App)>,
) -> AnyElement {
    let id = view.id.clone();
    let (b_cap, d_down, b_down) = (state.bounds.clone(), state.dragging.clone(), state.bounds.clone());
    let (defs_down, exit_down, cb_down) = (view.defenders.clone(), view.exit_angle_deg, on_event.clone());
    let (d_move, b_move, cb_move) = (state.dragging.clone(), state.bounds.clone(), on_event.clone());
    let (d_up, cb_up, d_out) = (state.dragging.clone(), on_event.clone(), state.dragging);

    div()
        .id(id).flex_none().w(u(220.)).h(u(220.)).cursor(CursorStyle::PointingHand)
        .on_mouse_down(MouseButton::Left, move |ev: &MouseDownEvent, window, cx| {
            let Some(bounds) = b_down.get() else { return; };
            if let Some(target) = hit_test_radar(ev.position, bounds, &defs_down, exit_down, rem_scale(window)) {
                d_down.set(Some(target));
                if let RadarDragTarget::Defender(idx) = target {
                    cb_down(RadarEvent::SelectDefender(idx), window, cx);
                }
            }
        })
        .on_mouse_move(move |ev: &MouseMoveEvent, window, cx| {
            let Some(target) = d_move.get() else { return; };
            if ev.pressed_button != Some(MouseButton::Left) {
                d_move.set(None);
                cb_move(RadarEvent::DragEnd, window, cx);
                return;
            }
            let Some(bounds) = b_move.get() else { return; };
            let (rcx, rcy, max_r) = radar_geom(bounds, rem_scale(window));
            let (angle_deg, dist_m) = radar_px_to_polar_snapped(ev.position.x.into(), ev.position.y.into(), rcx, rcy, max_r);
            match target {
                RadarDragTarget::Defender(index) => cb_move(RadarEvent::MoveDefender { index, angle_deg, dist_m }, window, cx),
                RadarDragTarget::ExitHandle => cb_move(RadarEvent::MoveExitAngle { exit_angle_deg: angle_deg }, window, cx),
            }
        })
        .on_mouse_up(MouseButton::Left, move |_, window, cx| {
            if d_up.replace(None).is_some() { cb_up(RadarEvent::DragEnd, window, cx); }
        })
        .on_mouse_up_out(MouseButton::Left, move |_, window, cx| {
            if d_out.replace(None).is_some() { on_event(RadarEvent::DragEnd, window, cx); }
        })
        .child(
            canvas(
                move |bounds, _, _| { b_cap.set(Some(bounds)); bounds },
                move |_, bounds, window, cx| paint_radar_contents(window, cx, bounds, &view),
            )
            .size_full(),
        )
        .into_any_element()
}

#[cfg(test)]
mod tests {
    use super::{polar_to_radar_px, radar_px_to_polar_snapped};

    #[test]
    fn radar_polar_round_trip_snaps_to_1deg_and_01m_within_bounds() {
        let (cx, cy, max_r) = (110.0, 110.0, 96.0);
        for &(ang, dist) in &[(0.0, 3.5), (45.0, 6.2), (-90.0, 2.0), (180.0, 8.8)] {
            let (x, y) = polar_to_radar_px(ang, dist, cx, cy, max_r);
            let (a2, d2) = radar_px_to_polar_snapped(x, y, cx, cy, max_r);
            assert!((a2 - ang).abs() <= 1.0, "angle mismatch: got {a2} exp {ang}");
            assert!((d2 - dist).abs() <= 0.1 + 1e-6, "dist mismatch: got {d2} exp {dist}");
        }
        assert!((radar_px_to_polar_snapped(cx, cy, cx, cy, max_r).1 - 0.5).abs() < 1e-6);
        assert!((radar_px_to_polar_snapped(cx, cy - 300.0, cx, cy, max_r).1 - 10.0).abs() < 1e-6);
    }
}
