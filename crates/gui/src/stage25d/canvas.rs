use super::actor::{
    KIT_VANILLA, StageActorView, StageBallView, StageChip, paint_ground_layer,
    paint_sorted_entities, paint_stacked_actor_chips,
};
use super::camera::{CameraPreset, PaintCtx, StageCamera, synthetic_skeleton};
use super::pitch::{
    PathBudget, TacticalOverlayView, paint_pitch, paint_tactical_overlays, stroke_polyline_3d,
};
use crate::stage3d_host::{Stage3dHost, clamp_stage3d_dimensions};
use crate::tokens::{FONT_MONO, c, ca, rem_scale, spx, tok, u};
use fm27_sandbox::sim::DangerZone;
use fm27_stage3d::StageRenderRequest;
use fm27_tuner_core::Lang;
use gpui::{
    AnyElement, App, BoxShadow, Corners, CursorStyle, FontWeight, MouseButton, MouseDownEvent,
    MouseMoveEvent, ScrollDelta, ScrollWheelEvent, SharedString, Window, canvas, div, point,
    prelude::*, px,
};
use std::cell::{Cell, RefCell};
use std::rc::Rc;

/// Interactive camera events emitted by 2.5D stage canvases on orbit drag, wheel zoom, or double-click.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum StageInteraction {
    OrbitDelta { dx_px: f32, dy_px: f32 },
    ZoomLines(f32),
    ResetCamera,
}

/// Shared orbit drag anchor stored on desk state so dual pods orbit together smoothly.
#[derive(Debug, Clone, Default)]
pub struct StageDragState {
    pub anchor: Rc<Cell<Option<(f32, f32)>>>,
}

/// Immutable view-model for one Sandbox 2.5D Pod (`Vanilla` or `Tuned`).
#[derive(Debug, Clone)]
pub struct PodStageView {
    pub id: SharedString,
    pub full_bleed: bool,
    pub camera: StageCamera,
    pub danger_zone: DangerZone,
    pub actors: Vec<StageActorView>,
    pub ball: Option<StageBallView>,
    pub overlays: Option<TacticalOverlayView>,
    pub badge_left: Option<StageChip>,
    pub badge_right: Option<StageChip>,
    pub footer_chip: Option<StageChip>,
    pub highlight_divergent: bool,
    pub anim_time_sec: f32,
    pub path_budget_limit: usize,
    pub lang: Lang,
    pub stage3d: Option<(Rc<RefCell<Stage3dHost>>, StageRenderRequest)>,
}

/// Immutable view-model for the Animation Library solo 2.5D mannequin stage.
#[derive(Debug, Clone)]
pub struct SoloStageView {
    pub id: SharedString,
    pub camera: StageCamera,
    pub actor: StageActorView,
    pub ball: Option<StageBallView>,
    pub root_trail_xz: Vec<[f32; 2]>,
    pub show_root_trail: bool,
    pub telemetry_top_left: Option<String>,
    pub contact_chip: Option<String>,
    pub anim_time_sec: f32,
    pub lang: Lang,
    pub stage3d: Option<(Rc<RefCell<Stage3dHost>>, StageRenderRequest)>,
}

fn try_paint_stage3d(
    window: &mut Window,
    cx: &mut App,
    pctx: PaintCtx<'_>,
    slot_id: &str,
    stage3d: Option<(Rc<RefCell<Stage3dHost>>, StageRenderRequest)>,
    actors: &[StageActorView],
    font_family: &'static str,
) -> bool {
    let Some((host, mut req)) = stage3d else { return false; };
    if !host.borrow().is_ready() {
        host.borrow_mut().drop_slot_image(slot_id, window);
        return false;
    }
    let sf = window.scale_factor();
    let (w, h) = clamp_stage3d_dimensions(f32::from(pctx.bounds.size.width) * sf, f32::from(pctx.bounds.size.height) * sf);
    (req.width, req.height) = (w, h);
    let painted = host.borrow_mut().render_slot_image(slot_id, &req, window)
        .is_some_and(|img| window.paint_image(pctx.bounds, Corners::all(px(0.)), img, 0, false).is_ok());
    if !painted {
        host.borrow_mut().drop_slot_image(slot_id, window);
        return false;
    }
    paint_stacked_actor_chips(window, cx, pctx, actors, font_family);
    true
}

pub(super) fn paint_pod_content(
    view: PodStageView,
    slot_id: &str,
    bounds: gpui::Bounds<gpui::Pixels>,
    window: &mut Window,
    cx: &mut App,
) {
    let basis = view.camera.basis();
    let pctx = PaintCtx { basis: &basis, bounds, s: rem_scale(window) };
    if try_paint_stage3d(window, cx, pctx, slot_id, view.stage3d, &view.actors, view.lang.font()) {
        return;
    }
    let mut budget = PathBudget::new(view.path_budget_limit.clamp(60, 450));
    let target_xz = [view.camera.target[0], view.camera.target[2]];
    paint_pitch(window, pctx, target_xz, view.danger_zone, &mut budget);
    if let Some(ov) = &view.overlays {
        paint_tactical_overlays(window, cx, pctx, ov, &mut budget);
    }
    paint_ground_layer(window, pctx, &view.actors, view.ball.as_ref(), view.anim_time_sec, view.overlays.is_some(), &mut budget);
    paint_sorted_entities(window, cx, pctx, &view.actors, view.ball.as_ref(), view.lang.font(), &mut budget);
}

pub(super) fn attach_stage_input(
    base: gpui::Stateful<gpui::Div>,
    drag: StageDragState,
    on_interact: Rc<dyn Fn(StageInteraction, &mut Window, &mut App)>,
) -> gpui::Stateful<gpui::Div> {
    let (a_down, cb_down) = (drag.anchor.clone(), on_interact.clone());
    let (a_move, cb_move) = (drag.anchor.clone(), on_interact.clone());
    let (a_up, a_out) = (drag.anchor.clone(), drag.anchor);

    base.cursor(CursorStyle::OpenHand)
        .on_mouse_down(MouseButton::Left, move |ev: &MouseDownEvent, window, cx| {
            if ev.click_count >= 2 {
                a_down.set(None);
                cb_down(StageInteraction::ResetCamera, window, cx);
            } else {
                a_down.set(Some((ev.position.x.into(), ev.position.y.into())));
            }
        })
        .on_mouse_move(move |ev: &MouseMoveEvent, window, cx| {
            if ev.pressed_button == Some(MouseButton::Left) {
                if let Some((lx, ly)) = a_move.get() {
                    let (nx, ny): (f32, f32) = (ev.position.x.into(), ev.position.y.into());
                    a_move.set(Some((nx, ny)));
                    if (nx - lx).abs() + (ny - ly).abs() > 0.01 {
                        cb_move(StageInteraction::OrbitDelta { dx_px: nx - lx, dy_px: ny - ly }, window, cx);
                    }
                }
            } else if a_move.get().is_some() {
                a_move.set(None);
            }
        })
        .on_mouse_up(MouseButton::Left, move |_, _, _| a_up.set(None))
        .on_mouse_up_out(MouseButton::Left, move |_, _, _| a_out.set(None))
        .on_scroll_wheel(move |ev: &ScrollWheelEvent, window, cx| {
            if ev.modifiers.control || ev.modifiers.platform { return; }
            cx.stop_propagation();
            let lines = match ev.delta {
                ScrollDelta::Lines(p) => p.y,
                ScrollDelta::Pixels(p) => f32::from(p.y) / 36.0,
            };
            if lines.abs() > 1e-4 {
                on_interact(StageInteraction::ZoomLines(lines), window, cx);
            }
        })
}

pub(super) fn render_overlay_chip(chip: &StageChip, mono: bool) -> gpui::Div {
    let bg = chip.bg.map(c).unwrap_or_else(|| ca(tok::STAGE_CHIP_A));
    div()
        .flex_none()
        .px(u(7.))
        .py(u(2.))
        .rounded(u(999.))
        .bg(bg)
        .when_some(chip.border, |d, b| d.border_1().border_color(c(b)))
        .when(mono, |d| d.font_family(FONT_MONO))
        .text_size(u(10.5))
        .line_height(u(14.))
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(c(chip.ink))
        .whitespace_nowrap()
        .child(chip.text.clone())
}

/// Renders one interactive 2.5D Sandbox duel pod (`Vanilla` or `Tuned`).
pub fn render_pod_canvas(
    view: PodStageView,
    drag: StageDragState,
    on_interact: Rc<dyn Fn(StageInteraction, &mut Window, &mut App)>,
    window: &Window,
) -> AnyElement {
    let s = rem_scale(window);
    let (highlight, id) = (view.highlight_divergent, view.id.clone());
    let full_bleed = view.full_bleed;
    let (badge_l, badge_r, footer) = (view.badge_left.clone(), view.badge_right.clone(), view.footer_chip.clone());

    let slot_id = id.clone();
    let stage_canvas = canvas(
        |bounds, _, _| bounds,
        move |_, bounds, window, cx| {
            paint_pod_content(view, slot_id.as_ref(), bounds, window, cx);
        },
    )
    .size_full();

    let shell = div()
        .id(id)
        .relative()
        .flex_1()
        .min_w_0()
        .h_full()
        .when(!full_bleed, |d| d.rounded(u(8.)))
        .overflow_hidden()
        .bg(c(tok::BG))
        .when(!full_bleed && highlight, |d| {
            d.border_2().border_color(c(tok::BOOST)).shadow(vec![BoxShadow {
                color: c(tok::BOOST_SOFT),
                offset: point(px(0.), px(0.)),
                blur_radius: px(0.),
                spread_radius: spx(3., s),
            }])
        })
        .when(!full_bleed && !highlight, |d| d.border_1().border_color(c(tok::LINE)));

    attach_stage_input(shell, drag, on_interact)
        .child(stage_canvas)
        .when(badge_l.is_some() || badge_r.is_some(), |d| {
            d.child(
                div()
                    .absolute().top(u(8.)).left(u(8.)).right(u(8.))
                    .flex().items_center().justify_between().gap(u(6.))
                    .children(badge_l.as_ref().map(|ch| render_overlay_chip(ch, false)))
                    .children(badge_r.as_ref().map(|ch| render_overlay_chip(ch, false))),
            )
        })
        .when_some(footer, |d, chip| {
            let inset = if badge_l.is_none() { 88. } else { 8. };
            d.child(div().absolute().bottom(u(inset)).left(u(10.)).child(render_overlay_chip(&chip, false)))
        })
        .into_any_element()
}

/// Renders the full-width solo 2.5D Animation Library mannequin stage with optional root trail and contact chip.
pub fn render_solo_stage_canvas(
    view: SoloStageView,
    drag: StageDragState,
    on_interact: Rc<dyn Fn(StageInteraction, &mut Window, &mut App)>,
) -> AnyElement {
    let (id, telemetry, contact) = (view.id.clone(), view.telemetry_top_left.clone(), view.contact_chip.clone());
    let slot_id = id.clone();
    let stage_canvas = canvas(
        |bounds, _, _| bounds,
        move |_, bounds, window, cx| {
            let basis = view.camera.basis();
            let pctx = PaintCtx { basis: &basis, bounds, s: rem_scale(window) };
            let actors = [view.actor];
            if try_paint_stage3d(window, cx, pctx, slot_id.as_ref(), view.stage3d, &actors, view.lang.font()) {
                return;
            }
            let mut budget = PathBudget::new(450);
            paint_pitch(window, pctx, [view.camera.target[0], view.camera.target[2]], DangerZone::Open, &mut budget);
            if view.show_root_trail && view.root_trail_xz.len() >= 2 {
                let trail3: Vec<[f32; 3]> = view.root_trail_xz.iter().map(|p| [p[0], 0.016, p[1]]).collect();
                let dash = [px(5.0 * pctx.s), px(4.0 * pctx.s)];
                stroke_polyline_3d(window, pctx, &trail3, 2.0 * pctx.s, Some(&dash), c(tok::GOLD), &mut budget);
            }
            paint_ground_layer(window, pctx, &actors, view.ball.as_ref(), view.anim_time_sec, true, &mut budget);
            paint_sorted_entities(window, cx, pctx, &actors, view.ball.as_ref(), view.lang.font(), &mut budget);
        },
    )
    .size_full();

    let shell = div()
        .id(id).relative().size_full().rounded(u(8.)).overflow_hidden()
        .bg(c(tok::BG)).border_1().border_color(c(tok::LINE));

    let tel_chip = telemetry.map(|text| StageChip { text, ink: tok::INK, bg: None, border: None });
    let cnt_chip = contact.map(|text| StageChip { text, ink: tok::GOLD_INK, bg: Some(tok::GOLD_SOFT), border: Some(tok::GOLD) });

    attach_stage_input(shell, drag, on_interact)
        .child(stage_canvas)
        .when_some(tel_chip, |d, chip| {
            d.child(div().absolute().top(u(8.)).left(u(8.)).child(render_overlay_chip(&chip, true)))
        })
        .when_some(cnt_chip, |d, chip| {
            d.child(div().absolute().top(u(72.)).left(px(0.)).right(px(0.)).flex().justify_center()
                .child(render_overlay_chip(&chip, true)))
        })
        .into_any_element()
}

/// Renders a calm static ghost-mannequin preview canvas for empty states when FM27 `sianim` is absent.
pub fn render_ghost_mannequin_canvas(width_px: f32, height_px: f32, lang: Lang) -> AnyElement {
    let camera = StageCamera::from_preset(CameraPreset::Closeup);
    let actor = StageActorView { skeleton: synthetic_skeleton([0.0, 0.0], 12.0, 0.4, 0.25), kit: KIT_VANILLA, chip: None };
    div()
        .flex_none().w(u(width_px)).h(u(height_px)).rounded(u(8.)).overflow_hidden()
        .border_1().border_color(c(tok::LINE))
        .child(
            canvas(
                |bounds, _, _| bounds,
                move |_, bounds, window, cx| {
                    let basis = camera.basis();
                    let pctx = PaintCtx { basis: &basis, bounds, s: rem_scale(window) };
                    let mut budget = PathBudget::new(220);
                    paint_pitch(window, pctx, [0.0, 0.0], DangerZone::Open, &mut budget);
                    let list = [actor.clone()];
                    paint_ground_layer(window, pctx, &list, None, 0.0, true, &mut budget);
                    paint_sorted_entities(window, cx, pctx, &list, None, lang.font(), &mut budget);
                },
            )
            .size_full(),
        )
        .into_any_element()
}

#[cfg(test)]
mod tests {
    use super::super::actor::{ActorLod, select_actor_lod, stack_chip_positions};
    use super::super::camera::{
        CameraPreset, StageCamera, build_tapered_capsule_path, compute_tapered_capsule,
    };
    use super::super::pitch::{PathBudget, bearing_to_xz};
    use gpui::{Bounds, point, px, size};

    #[test]
    fn camera_project_preserves_right_handed_screen_orientation_and_clamp() {
        let bounds = Bounds { origin: point(px(10.0), px(20.0)), size: size(px(300.0), px(240.0)) };
        let mut cam = StageCamera::from_preset(CameraPreset::TopDown);
        assert!(!cam.is_deviated_from_preset());
        let center = cam.project(cam.target, bounds).expect("target visible");
        assert!((center.x() - 160.0).abs() < 1e-2 && (center.y() - 140.0).abs() < 1e-2);

        let ahead = cam.project([0.0, 0.85, 2.0], bounds).expect("ahead visible");
        let right_side = cam.project([-2.0, 0.85, 0.0], bounds).expect("right visible");
        assert!(ahead.y() < center.y(), "+Z forward must project upward on screen");
        assert!(right_side.x() > center.x(), "-X (+90 deg radar) must project rightward on screen");

        cam.apply_orbit_drag(100.0, 500.0);
        assert!(cam.is_deviated_from_preset());
        assert!((cam.pitch_deg - StageCamera::PITCH_MAX_DEG).abs() < 1e-4);
        cam.apply_orbit_drag(0.0, -500.0);
        assert!((cam.pitch_deg - StageCamera::PITCH_MIN_DEG).abs() < 1e-4);
        cam.apply_zoom_delta(50.0);
        assert!((cam.distance - StageCamera::DIST_MIN_M).abs() < 1e-4);
        cam.apply_zoom_delta(-50.0);
        assert!((cam.distance - StageCamera::DIST_MAX_M).abs() < 1e-4);
        cam.reset_to_preset();
        assert!(!cam.is_deviated_from_preset());
    }

    #[test]
    fn tapered_capsule_arc_sweep_bulges_outward_and_builds_clean_path() {
        let g = compute_tapered_capsule((0.0, 0.0), 12.0, (100.0, 0.0), 8.0).expect("non-degenerate");
        assert!(!g.sweep, "SVG sweep must be false (CCW in +Y down) for outward caps");
        assert!(g.large_arc_start && !g.large_arc_end, "larger end r0>r1 spans >180 deg");
        assert!(g.a_pos.1 > 0.0 && g.a_neg.1 < 0.0 && g.b_pos.1 > 0.0 && g.b_neg.1 < 0.0);

        let path = build_tapered_capsule_path((0.0, 0.0), 12.0, (100.0, 0.0), 8.0, None)
            .expect("fill capsule builds");
        assert!(format!("{path:?}").contains("bounds: Bounds"));
        let stroke = build_tapered_capsule_path((0.0, 0.0), 8.0, (100.0, 0.0), 12.0, Some(1.25))
            .expect("reversed taper stroke capsule builds");
        assert!(!format!("{stroke:?}").is_empty());
    }

    #[test]
    fn lod_and_path_budget_stay_within_450_cap() {
        let mut budget = PathBudget::new(450);
        assert_eq!(select_actor_lod(12.0, budget.remaining(), 4), ActorLod::Full);
        assert_eq!(select_actor_lod(24.0, budget.remaining(), 4), ActorLod::NoOutline);
        assert_eq!(select_actor_lod(30.0, budget.remaining(), 4), ActorLod::NoArms);
        assert_eq!(select_actor_lod(10.0, 60, 4), ActorLod::NoArms);
        assert_eq!(select_actor_lod(10.0, 100, 4), ActorLod::NoOutline);

        for _ in 0..500 {
            let _ = budget.spend(1);
        }
        assert_eq!(budget.used, 450);
        assert_eq!(budget.remaining(), 0);
        assert!((bearing_to_xz(0.0, 5.0)[1] - 5.0).abs() < 1e-4);
        assert!((bearing_to_xz(90.0, 5.0)[0] + 5.0).abs() < 1e-4);

        let stacked = stack_chip_positions(&[(100.0, 80.0, 60.0), (105.0, 80.0, 60.0)], 20.0);
        assert!((stacked[0].1 - stacked[1].1).abs() >= 23.0);
    }
}
