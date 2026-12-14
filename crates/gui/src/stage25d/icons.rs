use crate::tokens::{c, rem_scale, u};
use gpui::{AnyElement, Hsla, PathBuilder, Pixels, Point, Window, canvas, div, point, prelude::*, px};

/// Identifier for each crisp vector icon rendered via GPUI [`PathBuilder`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum IconKind {
    IconPlay,
    IconPause,
    IconStepBack,
    IconStepFwd,
    IconCrosshair,
    IconReel,
    IconShuffle,
    IconSearch,
    IconLock,
    IconShield,
    IconBall,
    IconWarn,
    IconEqualizer,
    IconMirror,
    IconRootTrail,
    IconSun,
    IconMoon,
    IconTheater,
    IconFullscreen,
    IconExitFullscreen,
    IconCompass,
    IconSliders,
    IconLayers,
    IconRepeat,
    IconEye,
    IconEyeOff,
    IconChevronLeft,
    IconChevronRight,
    IconChevronDown,
    IconPin,
    IconFilm,
    IconStar,
}

/// Complete list of all crisp vector icon variants for tests and galleries.
pub const ALL_ICONS: [IconKind; 32] = [
    IconKind::IconPlay,
    IconKind::IconPause,
    IconKind::IconStepBack,
    IconKind::IconStepFwd,
    IconKind::IconCrosshair,
    IconKind::IconReel,
    IconKind::IconShuffle,
    IconKind::IconSearch,
    IconKind::IconLock,
    IconKind::IconShield,
    IconKind::IconBall,
    IconKind::IconWarn,
    IconKind::IconEqualizer,
    IconKind::IconMirror,
    IconKind::IconRootTrail,
    IconKind::IconSun,
    IconKind::IconMoon,
    IconKind::IconTheater,
    IconKind::IconFullscreen,
    IconKind::IconExitFullscreen,
    IconKind::IconCompass,
    IconKind::IconSliders,
    IconKind::IconLayers,
    IconKind::IconRepeat,
    IconKind::IconEye,
    IconKind::IconEyeOff,
    IconKind::IconChevronLeft,
    IconKind::IconChevronRight,
    IconKind::IconChevronDown,
    IconKind::IconPin,
    IconKind::IconFilm,
    IconKind::IconStar,
];

pub(super) struct IconCtx {
    pub(super) ox: f32,
    pub(super) oy: f32,
    pub(super) sz: f32,
    pub(super) sw: f32,
    pub(super) color: Hsla,
}

impl IconCtx {
    fn from_bounds(bounds: gpui::Bounds<Pixels>, window: &Window, color: Hsla) -> Self {
        let s = rem_scale(window);
        let (bw, bh): (f32, f32) = (bounds.size.width.into(), bounds.size.height.into());
        let sz = bw.min(bh);
        Self {
            ox: f32::from(bounds.origin.x) + (bw - sz) * 0.5,
            oy: f32::from(bounds.origin.y) + (bh - sz) * 0.5,
            sz: sz.max(4.0),
            sw: (1.5 * s).max(1.0),
            color,
        }
    }

    pub(super) fn pt(&self, nx: f32, ny: f32) -> Point<Pixels> {
        point(px(self.ox + nx * self.sz), px(self.oy + ny * self.sz))
    }

    pub(super) fn paint_poly(&self, window: &mut Window, pts: &[(f32, f32)], fill: bool, closed: bool) {
        let mut pb = if fill { PathBuilder::fill() } else { PathBuilder::stroke(px(self.sw)) };
        let mapped: Vec<Point<Pixels>> = pts.iter().map(|&(x, y)| self.pt(x, y)).collect();
        pb.add_polygon(&mapped, fill || closed);
        if let Ok(path) = pb.build() {
            window.paint_path(path, self.color);
        }
    }

    pub(super) fn seg(&self, window: &mut Window, a: (f32, f32), b: (f32, f32)) {
        self.paint_poly(window, &[a, b], false, false);
    }

    pub(super) fn circle(&self, window: &mut Window, cx: f32, cy: f32, r: f32, fill: bool) {
        let rp = px(r * self.sz);
        let mut pb = if fill { PathBuilder::fill() } else { PathBuilder::stroke(px(self.sw)) };
        pb.move_to(self.pt(cx + r, cy));
        pb.arc_to(point(rp, rp), px(0.0), false, false, self.pt(cx - r, cy));
        pb.arc_to(point(rp, rp), px(0.0), false, false, self.pt(cx + r, cy));
        if fill {
            pb.close();
        }
        if let Ok(path) = pb.build() {
            window.paint_path(path, self.color);
        }
    }

    pub(super) fn rect(&self, window: &mut Window, x: f32, y: f32, w: f32, h: f32, fill: bool) {
        self.paint_poly(window, &[(x, y), (x + w, y), (x + w, y + h), (x, y + h)], fill, true);
    }
}

fn paint_transport_icon(ctx: &IconCtx, window: &mut Window, kind: IconKind) {
    match kind {
        IconKind::IconPlay => ctx.paint_poly(window, &[(0.24, 0.14), (0.86, 0.50), (0.24, 0.86)], true, true),
        IconKind::IconPause => {
            ctx.rect(window, 0.22, 0.16, 0.20, 0.68, true);
            ctx.rect(window, 0.58, 0.16, 0.20, 0.68, true);
        }
        IconKind::IconStepBack => {
            ctx.rect(window, 0.16, 0.18, 0.14, 0.64, true);
            ctx.paint_poly(window, &[(0.82, 0.18), (0.34, 0.50), (0.82, 0.82)], true, true);
        }
        IconKind::IconStepFwd => {
            ctx.paint_poly(window, &[(0.18, 0.18), (0.66, 0.50), (0.18, 0.82)], true, true);
            ctx.rect(window, 0.70, 0.18, 0.14, 0.64, true);
        }
        _ => {}
    }
}

fn paint_workflow_icon(ctx: &IconCtx, window: &mut Window, kind: IconKind) {
    match kind {
        IconKind::IconCrosshair => {
            ctx.circle(window, 0.50, 0.50, 0.30, false);
            for (a, b) in [((0.50, 0.08), (0.50, 0.28)), ((0.50, 0.72), (0.50, 0.92)), ((0.08, 0.50), (0.28, 0.50)), ((0.72, 0.50), (0.92, 0.50))] {
                ctx.seg(window, a, b);
            }
        }
        IconKind::IconReel => {
            ctx.rect(window, 0.10, 0.18, 0.80, 0.64, false);
            ctx.seg(window, (0.10, 0.34), (0.90, 0.34));
            ctx.seg(window, (0.10, 0.66), (0.90, 0.66));
            for x in [0.34, 0.66] {
                ctx.seg(window, (x, 0.18), (x, 0.34));
                ctx.seg(window, (x, 0.66), (x, 0.82));
            }
            ctx.paint_poly(window, &[(0.43, 0.41), (0.62, 0.50), (0.43, 0.59)], true, true);
        }
        IconKind::IconShuffle => {
            ctx.paint_poly(window, &[(0.10, 0.28), (0.34, 0.28), (0.64, 0.72), (0.86, 0.72)], false, false);
            ctx.paint_poly(window, &[(0.10, 0.72), (0.34, 0.72), (0.64, 0.28), (0.86, 0.28)], false, false);
            ctx.paint_poly(window, &[(0.74, 0.18), (0.88, 0.28), (0.74, 0.38)], false, false);
            ctx.paint_poly(window, &[(0.74, 0.62), (0.88, 0.72), (0.74, 0.82)], false, false);
        }
        IconKind::IconSearch => {
            ctx.circle(window, 0.43, 0.43, 0.27, false);
            ctx.seg(window, (0.63, 0.63), (0.88, 0.88));
        }
        IconKind::IconLock => {
            ctx.rect(window, 0.20, 0.44, 0.60, 0.42, false);
            let mut pb = PathBuilder::stroke(px(ctx.sw));
            pb.move_to(ctx.pt(0.32, 0.44));
            pb.line_to(ctx.pt(0.32, 0.32));
            let r = px(0.18 * ctx.sz);
            pb.arc_to(point(r, r), px(0.0), false, true, ctx.pt(0.68, 0.32));
            pb.line_to(ctx.pt(0.68, 0.44));
            if let Ok(path) = pb.build() {
                window.paint_path(path, ctx.color);
            }
            ctx.circle(window, 0.50, 0.65, 0.06, true);
        }
        _ => {}
    }
}

fn paint_domain_icon(ctx: &IconCtx, window: &mut Window, kind: IconKind) {
    match kind {
        IconKind::IconShield => {
            ctx.paint_poly(window, &[(0.50, 0.10), (0.84, 0.22), (0.80, 0.56), (0.50, 0.88), (0.20, 0.56), (0.16, 0.22)], false, true);
            ctx.paint_poly(window, &[(0.35, 0.50), (0.46, 0.61), (0.67, 0.38)], false, false);
        }
        IconKind::IconBall => {
            ctx.circle(window, 0.50, 0.50, 0.38, false);
            let mut pent = [(0.0f32, 0.0f32); 5];
            for (i, slot) in pent.iter_mut().enumerate() {
                let a = -std::f32::consts::FRAC_PI_2 + (i as f32) * std::f32::consts::TAU / 5.0;
                *slot = (0.50 + a.cos() * 0.15, 0.50 + a.sin() * 0.15);
                ctx.seg(window, *slot, (0.50 + a.cos() * 0.36, 0.50 + a.sin() * 0.36));
            }
            ctx.paint_poly(window, &pent, true, true);
        }
        IconKind::IconWarn => {
            ctx.paint_poly(window, &[(0.50, 0.12), (0.88, 0.84), (0.12, 0.84)], false, true);
            ctx.seg(window, (0.50, 0.37), (0.50, 0.61));
            ctx.circle(window, 0.50, 0.72, 0.055, true);
        }
        IconKind::IconEqualizer => paint_equalizer_bars(ctx, window, [0.48, 0.82, 0.60]),
        IconKind::IconMirror => {
            ctx.seg(window, (0.50, 0.12), (0.50, 0.88));
            ctx.paint_poly(window, &[(0.14, 0.50), (0.38, 0.24), (0.38, 0.76)], true, true);
            ctx.paint_poly(window, &[(0.86, 0.50), (0.62, 0.24), (0.62, 0.76)], false, true);
        }
        IconKind::IconRootTrail => {
            ctx.circle(window, 0.20, 0.78, 0.09, true);
            let mut pb = PathBuilder::stroke(px(ctx.sw));
            pb.move_to(ctx.pt(0.24, 0.72));
            pb.curve_to(ctx.pt(0.76, 0.24), ctx.pt(0.32, 0.28));
            if let Ok(path) = pb.build() {
                window.paint_path(path, ctx.color);
            }
            ctx.paint_poly(window, &[(0.56, 0.22), (0.78, 0.22), (0.78, 0.44)], false, false);
        }
        _ => {}
    }
}

fn paint_equalizer_bars(ctx: &IconCtx, window: &mut Window, heights: [f32; 3]) {
    for (x, h) in [0.16, 0.42, 0.68].into_iter().zip(heights) {
        let clamped = h.clamp(0.18, 0.86);
        ctx.rect(window, x, 0.88 - clamped, 0.16, clamped, true);
    }
}

fn paint_icon_ctx(ctx: &IconCtx, window: &mut Window, kind: IconKind) {
    match kind {
        IconKind::IconPlay | IconKind::IconPause | IconKind::IconStepBack | IconKind::IconStepFwd => {
            paint_transport_icon(ctx, window, kind);
        }
        IconKind::IconCrosshair | IconKind::IconReel | IconKind::IconShuffle | IconKind::IconSearch | IconKind::IconLock => {
            paint_workflow_icon(ctx, window, kind);
        }
        IconKind::IconShield
        | IconKind::IconBall
        | IconKind::IconWarn
        | IconKind::IconEqualizer
        | IconKind::IconMirror
        | IconKind::IconRootTrail => paint_domain_icon(ctx, window, kind),
        _ => super::icons_extra::paint_extra_icon(ctx, window, kind),
    }
}

/// Paints a single crisp vector icon directly onto `window` inside `[origin, origin + size_px]`.
pub fn paint_icon(window: &mut Window, origin: Point<Pixels>, size_px: f32, kind: IconKind, color: Hsla) {
    let ctx = IconCtx {
        ox: origin.x.into(),
        oy: origin.y.into(),
        sz: size_px.max(4.0),
        sw: (1.5 * rem_scale(window)).max(1.0),
        color,
    };
    paint_icon_ctx(&ctx, window, kind);
}

fn wrap_icon_canvas(
    size_px: f32,
    color: Hsla,
    paint: impl Fn(&IconCtx, &mut Window) + 'static,
) -> AnyElement {
    div()
        .flex_none()
        .w(u(size_px))
        .h(u(size_px))
        .child(
            canvas(
                |bounds, _, _| bounds,
                move |_, bounds, window, _| {
                    let ctx = IconCtx::from_bounds(bounds, window, color);
                    paint(&ctx, window);
                },
            )
            .size_full(),
        )
        .into_any_element()
}

/// Renders a vector icon using a `tok::*` hex RGB token.
pub fn icon_canvas(kind: IconKind, size_px: f32, color: u32) -> AnyElement {
    icon_canvas_hsla(kind, size_px, c(color))
}

/// Renders a vector icon with an explicit [`Hsla`] color.
pub fn icon_canvas_hsla(kind: IconKind, size_px: f32, color: Hsla) -> AnyElement {
    wrap_icon_canvas(size_px, color, move |ctx, window| paint_icon_ctx(ctx, window, kind))
}

/// Renders an animated 3-bar equalizer icon driven by `phase_sec` (for active playing row in Move Library).
pub fn icon_equalizer_animated(size_px: f32, color: u32, phase_sec: f32) -> AnyElement {
    wrap_icon_canvas(size_px, c(color), move |ctx, window| {
        let t = phase_sec * 5.2;
        let bars = [
            0.46 + 0.30 * t.sin().abs(),
            0.52 + 0.32 * (t + 1.1).sin().abs(),
            0.42 + 0.32 * (t + 2.3).sin().abs(),
        ];
        paint_equalizer_bars(ctx, window, bars);
    })
}
