use super::icons::{IconCtx, IconKind};
use gpui::{PathBuilder, Window, point, px};

pub(super) fn paint_extra_icon(ctx: &IconCtx, window: &mut Window, kind: IconKind) {
    match kind {
        IconKind::IconSun => {
            ctx.circle(window, 0.50, 0.50, 0.21, false);
            for i in 0..8 {
                let a = (i as f32) * std::f32::consts::FRAC_PI_4;
                let (ca, sa) = (a.cos(), a.sin());
                ctx.seg(window, (0.50 + ca * 0.31, 0.50 + sa * 0.31), (0.50 + ca * 0.43, 0.50 + sa * 0.43));
            }
        }
        IconKind::IconMoon => {
            ctx.paint_poly(
                window,
                &[
                    (0.58, 0.14), (0.42, 0.24), (0.36, 0.42), (0.44, 0.60),
                    (0.62, 0.68), (0.82, 0.64), (0.72, 0.80), (0.50, 0.86),
                    (0.26, 0.76), (0.16, 0.52), (0.24, 0.26), (0.42, 0.14),
                ],
                false,
                true,
            );
        }
        IconKind::IconTheater => {
            ctx.rect(window, 0.10, 0.18, 0.80, 0.52, false);
            ctx.seg(window, (0.34, 0.82), (0.66, 0.82));
            ctx.seg(window, (0.50, 0.70), (0.50, 0.82));
        }
        IconKind::IconFullscreen => {
            for pts in [
                [(0.14, 0.34), (0.14, 0.14), (0.34, 0.14)],
                [(0.66, 0.14), (0.86, 0.14), (0.86, 0.34)],
                [(0.86, 0.66), (0.86, 0.86), (0.66, 0.86)],
                [(0.34, 0.86), (0.14, 0.86), (0.14, 0.66)],
            ] {
                ctx.paint_poly(window, &pts, false, false);
            }
        }
        IconKind::IconExitFullscreen => {
            for pts in [
                [(0.14, 0.34), (0.34, 0.34), (0.34, 0.14)],
                [(0.66, 0.14), (0.66, 0.34), (0.86, 0.34)],
                [(0.86, 0.66), (0.66, 0.66), (0.66, 0.86)],
                [(0.34, 0.86), (0.34, 0.66), (0.14, 0.66)],
            ] {
                ctx.paint_poly(window, &pts, false, false);
            }
        }
        IconKind::IconCompass => {
            ctx.circle(window, 0.50, 0.50, 0.38, false);
            ctx.paint_poly(window, &[(0.66, 0.34), (0.56, 0.56), (0.34, 0.66), (0.44, 0.44)], true, true);
        }
        IconKind::IconSliders => {
            for (y, kx) in [(0.26, 0.36), (0.50, 0.66), (0.74, 0.44)] {
                ctx.seg(window, (0.12, y), (0.88, y));
                ctx.circle(window, kx, y, 0.09, true);
            }
        }
        IconKind::IconLayers => {
            ctx.paint_poly(window, &[(0.50, 0.14), (0.88, 0.34), (0.50, 0.54), (0.12, 0.34)], false, true);
            ctx.paint_poly(window, &[(0.12, 0.54), (0.50, 0.74), (0.88, 0.54)], false, false);
            ctx.paint_poly(window, &[(0.12, 0.70), (0.50, 0.90), (0.88, 0.70)], false, false);
        }
        IconKind::IconRepeat => {
            ctx.paint_poly(window, &[(0.18, 0.42), (0.18, 0.28), (0.80, 0.28)], false, false);
            ctx.paint_poly(window, &[(0.68, 0.16), (0.82, 0.28), (0.68, 0.40)], false, false);
            ctx.paint_poly(window, &[(0.82, 0.58), (0.82, 0.72), (0.20, 0.72)], false, false);
            ctx.paint_poly(window, &[(0.32, 0.60), (0.18, 0.72), (0.32, 0.84)], false, false);
        }
        IconKind::IconEye | IconKind::IconEyeOff => {
            let mut pb = PathBuilder::stroke(px(ctx.sw));
            pb.move_to(ctx.pt(0.10, 0.50));
            pb.curve_to(ctx.pt(0.90, 0.50), ctx.pt(0.50, 0.14));
            pb.move_to(ctx.pt(0.10, 0.50));
            pb.curve_to(ctx.pt(0.90, 0.50), ctx.pt(0.50, 0.86));
            if let Ok(path) = pb.build() {
                window.paint_path(path, ctx.color);
            }
            ctx.circle(window, 0.50, 0.50, 0.14, false);
            if kind == IconKind::IconEyeOff {
                ctx.seg(window, (0.16, 0.84), (0.84, 0.16));
            }
        }
        IconKind::IconChevronLeft => ctx.paint_poly(window, &[(0.64, 0.20), (0.34, 0.50), (0.64, 0.80)], false, false),
        IconKind::IconChevronRight => ctx.paint_poly(window, &[(0.36, 0.20), (0.66, 0.50), (0.36, 0.80)], false, false),
        IconKind::IconChevronDown => ctx.paint_poly(window, &[(0.20, 0.36), (0.50, 0.66), (0.80, 0.36)], false, false),
        IconKind::IconPin => {
            ctx.seg(window, (0.32, 0.20), (0.68, 0.20));
            ctx.paint_poly(window, &[(0.38, 0.20), (0.62, 0.20), (0.70, 0.56), (0.30, 0.56)], false, true);
            ctx.seg(window, (0.50, 0.56), (0.50, 0.88));
        }
        IconKind::IconFilm => {
            ctx.rect(window, 0.12, 0.16, 0.76, 0.68, false);
            ctx.seg(window, (0.28, 0.16), (0.28, 0.84));
            ctx.seg(window, (0.72, 0.16), (0.72, 0.84));
            for y in [0.38, 0.62] {
                ctx.seg(window, (0.12, y), (0.28, y));
                ctx.seg(window, (0.72, y), (0.88, y));
            }
        }
        IconKind::IconStar => {
            let mut pts = [(0.0f32, 0.0f32); 10];
            for (i, slot) in pts.iter_mut().enumerate() {
                let a = -std::f32::consts::FRAC_PI_2 + (i as f32) * std::f32::consts::PI / 5.0;
                let r = if i % 2 == 0 { 0.40 } else { 0.17 };
                *slot = (0.50 + a.cos() * r, 0.50 + a.sin() * r);
            }
            ctx.paint_poly(window, &pts, true, true);
        }
        _ => {}
    }
    let _ = point(px(0.), px(0.));
}
