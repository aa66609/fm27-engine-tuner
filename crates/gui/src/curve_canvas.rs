use crate::i18n::{Lang, pick};
use crate::tokens::{FONT_MONO, c, ca, rem_scale, tok};
use gpui::{
    App, Bounds, Font, FontWeight, Hsla, PathBuilder, Pixels, Point, SharedString, TextRun, Window,
    canvas, point, prelude::*, px, quad, size,
};

fn stroke_line(window: &mut Window, p0: Point<Pixels>, p1: Point<Pixels>, width: f32, color: Hsla) {
    let mut b = PathBuilder::stroke(px(width));
    b.move_to(p0);
    b.line_to(p1);
    if let Ok(path) = b.build() {
        window.paint_path(path, color);
    }
}

fn stroke_dashed_line(
    window: &mut Window,
    p0: Point<Pixels>,
    p1: Point<Pixels>,
    width: f32,
    dash: f32,
    gap: f32,
    color: Hsla,
) {
    let x0: f32 = p0.x.into();
    let y0: f32 = p0.y.into();
    let x1: f32 = p1.x.into();
    let y1: f32 = p1.y.into();
    let dx = x1 - x0;
    let dy = y1 - y0;
    let dist = (dx * dx + dy * dy).sqrt();
    if dist < 0.5 || dash <= 0.0 || dash + gap <= 0.0 {
        return;
    }
    let ux = dx / dist;
    let uy = dy / dist;
    let mut d = 0.0;
    while d < dist {
        let seg_end = (d + dash).min(dist);
        stroke_line(
            window,
            point(px(x0 + ux * d), px(y0 + uy * d)),
            point(px(x0 + ux * seg_end), px(y0 + uy * seg_end)),
            width,
            color,
        );
        d += dash + gap;
    }
}

fn paint_circle(window: &mut Window, cx: f32, cy: f32, radius: f32, color: Hsla) {
    let r = px(radius);
    let mut b = PathBuilder::fill();
    b.move_to(point(px(cx + radius), px(cy)));
    b.arc_to(
        point(r, r),
        px(0.0),
        false,
        false,
        point(px(cx - radius), px(cy)),
    );
    b.arc_to(
        point(r, r),
        px(0.0),
        false,
        false,
        point(px(cx + radius), px(cy)),
    );
    b.close();
    if let Ok(path) = b.build() {
        window.paint_path(path, color);
    }
}

fn paint_ring(window: &mut Window, cx: f32, cy: f32, radius: f32, stroke_w: f32, color: Hsla) {
    let r = px(radius);
    let mut b = PathBuilder::stroke(px(stroke_w));
    b.move_to(point(px(cx + radius), px(cy)));
    b.arc_to(
        point(r, r),
        px(0.0),
        false,
        false,
        point(px(cx - radius), px(cy)),
    );
    b.arc_to(
        point(r, r),
        px(0.0),
        false,
        false,
        point(px(cx + radius), px(cy)),
    );
    if let Ok(path) = b.build() {
        window.paint_path(path, color);
    }
}

#[derive(Clone, Copy)]
struct LabelStyle {
    font_size: f32,
    line_height: f32,
    family: &'static str,
    color: u32,
    right_align: bool,
}

fn paint_label(
    window: &mut Window,
    cx: &mut App,
    text: &str,
    pos: Point<Pixels>,
    style: LabelStyle,
) -> f32 {
    let s: SharedString = text.to_string().into();
    let run = TextRun {
        len: s.len(),
        font: Font {
            family: style.family.into(),
            features: Default::default(),
            fallbacks: None,
            weight: FontWeight::NORMAL,
            style: Default::default(),
        },
        color: c(style.color),
        background_color: None,
        underline: None,
        strikethrough: None,
    };
    let shaped = window
        .text_system()
        .shape_line(s, px(style.font_size), &[run], None);
    let w: f32 = shaped.width.into();
    let draw_pos = if style.right_align {
        point(pos.x - shaped.width, pos.y)
    } else {
        pos
    };
    let _ = shaped.paint(draw_pos, px(style.line_height), window, cx);
    w
}

/// Computes scaled plot paddings and inner plot dimensions `(pad_l, pad_r, pad_t, pad_b, plot_w, plot_h)`,
/// shrinking paddings proportionally if `bounds` is ever tiny so `plot_w`/`plot_h` stay `>= 1.0`.
fn compute_plot_layout(bw: f32, bh: f32, s: f32) -> (f32, f32, f32, f32, f32, f32) {
    let mut pad_l = 34.0 * s;
    let mut pad_r = 68.0 * s;
    let mut pad_t = 12.0 * s;
    let mut pad_b = 22.0 * s;

    let avail_w = (bw - 1.0).max(0.0);
    let pad_x = pad_l + pad_r;
    if pad_x > avail_w && pad_x > 0.0 {
        let k = avail_w / pad_x;
        pad_l *= k;
        pad_r *= k;
    }

    let avail_h = (bh - 1.0).max(0.0);
    let pad_y = pad_t + pad_b;
    if pad_y > avail_h && pad_y > 0.0 {
        let k = avail_h / pad_y;
        pad_t *= k;
        pad_b *= k;
    }

    let plot_w = (bw - pad_l - pad_r).max(1.0);
    let plot_h = (bh - pad_t - pad_b).max(1.0);
    (pad_l, pad_r, pad_t, pad_b, plot_w, plot_h)
}

/// Real FM27 engine-output dual curve (vanilla dashed vs current solid, matching `v2-split.html`).
#[derive(Debug, Clone)]
pub struct EngineCurveData {
    pub vanilla_pts: [i32; 20], // FM 1..=20
    pub mod_pts: [i32; 20],     // FM 1..=20
    pub axis_max: i32,
    pub probe_fm: i32,  // 1..=20
    pub anchor_fm: i32, // 12 (mid-anchor) or 20 (FM 27.2.0 top-anchor)
    pub lang: Lang,
    pub state_badge: Option<String>,
}

pub fn render_engine_curve(data: EngineCurveData) -> impl IntoElement {
    canvas(
        |bounds, _window, _cx| bounds,
        move |_bounds, rect_bounds, window, cx| {
            let s = rem_scale(window);
            let ox: f32 = rect_bounds.origin.x.into();
            let oy: f32 = rect_bounds.origin.y.into();
            let bw: f32 = rect_bounds.size.width.into();
            let bh: f32 = rect_bounds.size.height.into();
            let (pad_l, _pad_r, pad_t, _pad_b, plot_w, plot_h) = compute_plot_layout(bw, bh, s);
            let left = ox + pad_l;
            let top = oy + pad_t;
            let right = left + plot_w;
            let bottom = top + plot_h;
            let max_y = (data.axis_max.max(10)) as f32;

            let font_sz = 10.5 * s;
            let line_h = font_sz + 3.0 * s;
            let hairline_w = (1.0 * s).max(1.0);

            let x_of = |fm: i32| left + ((fm - 1) as f32 / 19.0) * plot_w;
            let y_of = |v: i32| {
                let t = (v as f32 / max_y).clamp(0.0, 1.0);
                bottom - t * plot_h
            };

            let fam = data.lang.font();

            window.paint_quad(quad(
                rect_bounds,
                px(0.),
                c(tok::SURFACE),
                px(0.),
                gpui::transparent_black(),
                Default::default(),
            ));

            let mid_v = (data.axis_max + 1) / 2;
            for v in [0, mid_v, data.axis_max] {
                let y = y_of(v);
                stroke_line(
                    window,
                    point(px(left), px(y)),
                    point(px(right), px(y)),
                    hairline_w,
                    c(tok::LINE),
                );
                paint_label(
                    window,
                    cx,
                    &v.to_string(),
                    point(px(left - 6.0 * s), px(y - 6.0 * s)),
                    LabelStyle {
                        font_size: font_sz,
                        line_height: line_h,
                        family: FONT_MONO,
                        color: tok::MUTED,
                        right_align: true,
                    },
                );
            }

            for fm in [1, 5, 8, 12, 16, 20] {
                let x = x_of(fm);
                paint_label(
                    window,
                    cx,
                    &fm.to_string(),
                    point(px(x - 6.0 * s), px(bottom + 4.0 * s)),
                    LabelStyle {
                        font_size: font_sz,
                        line_height: line_h,
                        family: FONT_MONO,
                        color: tok::MUTED,
                        right_align: false,
                    },
                );
            }

            let anc_fm = data.anchor_fm.clamp(1, 20);
            let x_anc = x_of(anc_fm);
            stroke_dashed_line(
                window,
                point(px(x_anc), px(top)),
                point(px(x_anc), px(bottom)),
                (1.5 * s).max(1.0),
                3.0 * s,
                3.0 * s,
                ca(tok::PRIMARY_ANN_A),
            );
            let anc_lbl = if anc_fm == 20 {
                pick(
                    data.lang,
                    "20 分錨點",
                    "20 分锚点",
                    "Anchor 20",
                    "20 기준",
                    "20基準",
                )
            } else {
                pick(
                    data.lang,
                    "12 分錨點",
                    "12 分锚点",
                    "Anchor 12",
                    "12 기준",
                    "12基準",
                )
            };
            let anc_right_align = anc_fm >= 18;
            let anc_x = if anc_right_align {
                x_anc - 5.0 * s
            } else {
                x_anc + 4.0 * s
            };
            paint_label(
                window,
                cx,
                anc_lbl,
                point(px(anc_x), px(top)),
                LabelStyle {
                    font_size: font_sz,
                    line_height: line_h,
                    family: fam,
                    color: tok::PRIMARY,
                    right_align: anc_right_align,
                },
            );

            let pfm = data.probe_fm.clamp(1, 20);
            let xp = x_of(pfm);
            stroke_line(
                window,
                point(px(xp), px(top)),
                point(px(xp), px(bottom)),
                hairline_w,
                c(tok::LINE_STRONG),
            );

            for i in 0..19 {
                let p0 = point(px(x_of(i as i32 + 1)), px(y_of(data.vanilla_pts[i])));
                let p1 = point(px(x_of(i as i32 + 2)), px(y_of(data.vanilla_pts[i + 1])));
                stroke_dashed_line(
                    window,
                    p0,
                    p1,
                    (1.8 * s).max(1.0),
                    5.0 * s,
                    4.0 * s,
                    c(tok::GHOST_INK),
                );
            }

            let mut pb = PathBuilder::stroke(px((2.5 * s).max(1.0)));
            for (i, &val) in data.mod_pts.iter().enumerate() {
                let pt = point(px(x_of(i as i32 + 1)), px(y_of(val)));
                if i == 0 {
                    pb.move_to(pt);
                } else {
                    pb.line_to(pt);
                }
            }
            if let Ok(path) = pb.build() {
                window.paint_path(path, c(tok::PRIMARY));
            }

            let idx = (pfm - 1) as usize;
            let yv_p = y_of(data.vanilla_pts[idx]);
            let ym_p = y_of(data.mod_pts[idx]);
            paint_circle(window, xp, yv_p, 4.0 * s, c(tok::SURFACE));
            paint_ring(window, xp, yv_p, 4.0 * s, (2.0 * s).max(1.0), c(tok::GHOST_INK));
            paint_circle(window, xp, ym_p, 4.5 * s, c(tok::PRIMARY));
            paint_ring(window, xp, ym_p, 4.5 * s, (1.5 * s).max(1.0), c(tok::SURFACE));

            let v20 = data.vanilla_pts[19];
            let m20 = data.mod_pts[19];
            let mut ym20 = y_of(m20);
            let mut yv20 = y_of(v20);
            if (ym20 - yv20).abs() < 14.0 * s {
                let mid = (ym20 + yv20) * 0.5;
                let sep = 7.5 * s;
                if m20 >= v20 {
                    ym20 = mid - sep;
                    yv20 = mid + sep;
                } else {
                    ym20 = mid + sep;
                    yv20 = mid - sep;
                }
            }
            let lbl_cur = pick(data.lang, "目前", "当前", "Now", "현재", "現在");
            let lbl_van = pick(data.lang, "原版", "原版", "Base", "원판", "原版");
            paint_label(
                window,
                cx,
                &format!("{lbl_cur} {m20}"),
                point(px(right + 6.0 * s), px(ym20 - 6.0 * s)),
                LabelStyle {
                    font_size: font_sz,
                    line_height: line_h,
                    family: FONT_MONO,
                    color: tok::PRIMARY,
                    right_align: false,
                },
            );
            paint_label(
                window,
                cx,
                &format!("{lbl_van} {v20}"),
                point(px(right + 6.0 * s), px(yv20 - 6.0 * s)),
                LabelStyle {
                    font_size: font_sz,
                    line_height: line_h,
                    family: FONT_MONO,
                    color: tok::GHOST_INK,
                    right_align: false,
                },
            );

            // Compact non-fresh state badge at top-left inside plot area (top-right holds Anchor 20).
            if let Some(ref badge) = data.state_badge {
                let b_font = 10.0 * s;
                let b_line_h = b_font + 2.0 * s;
                let sh_str: SharedString = badge.clone().into();
                let run = TextRun {
                    len: sh_str.len(),
                    font: Font {
                        family: fam.into(),
                        features: Default::default(),
                        fallbacks: None,
                        weight: FontWeight::SEMIBOLD,
                        style: Default::default(),
                    },
                    color: c(tok::BOOST_INK),
                    background_color: None,
                    underline: None,
                    strikethrough: None,
                };
                let shaped = window
                    .text_system()
                    .shape_line(sh_str, px(b_font), &[run], None);
                let text_w: f32 = shaped.width.into();
                let pad_x = 5.0 * s;
                let pad_y = 2.0 * s;
                let pill_w = text_w + pad_x * 2.0;
                let pill_h = b_line_h + pad_y * 2.0;
                let bx = left + 6.0 * s;
                let by = top + 2.0 * s;
                if pill_w < plot_w * 0.65 && pill_h < plot_h * 0.45 {
                    window.paint_quad(quad(
                        Bounds::new(point(px(bx), px(by)), size(px(pill_w), px(pill_h))),
                        px(4.0 * s),
                        c(tok::BOOST_SOFT),
                        px(1.0),
                        c(tok::BOOST),
                        Default::default(),
                    ));
                    let _ = shaped.paint(
                        point(px(bx + pad_x), px(by + pad_y)),
                        px(b_line_h),
                        window,
                        cx,
                    );
                }
            }
        },
    )
    .size_full()
}

#[cfg(test)]
mod tests {
    use super::compute_plot_layout;

    #[test]
    fn plot_layout_scales_proportionally_and_clamps_tiny_bounds() {
        let (pl, pr, pt, pb, pw, ph) = compute_plot_layout(480.0, 140.0, 1.0);
        assert!((pl - 34.0).abs() < 1e-4);
        assert!((pr - 68.0).abs() < 1e-4);
        assert!((pt - 12.0).abs() < 1e-4);
        assert!((pb - 22.0).abs() < 1e-4);
        assert!((pw - 378.0).abs() < 1e-4);
        assert!((ph - 106.0).abs() < 1e-4);

        let (pl2, pr2, pt2, pb2, pw2, ph2) = compute_plot_layout(720.0, 210.0, 1.5);
        assert!((pl2 - 51.0).abs() < 1e-4);
        assert!((pr2 - 102.0).abs() < 1e-4);
        assert!((pt2 - 18.0).abs() < 1e-4);
        assert!((pb2 - 33.0).abs() < 1e-4);
        assert!((pw2 - 567.0).abs() < 1e-4);
        assert!((ph2 - 159.0).abs() < 1e-4);

        for &(bw, bh, s) in &[
            (0.0, 0.0, 1.0),
            (10.0, 10.0, 2.0),
            (80.0, 30.0, 1.5),
            (102.0, 34.0, 1.0),
        ] {
            let (l, r, t, b, w, h) = compute_plot_layout(bw, bh, s);
            assert!(w >= 1.0 && h >= 1.0, "plot_w/h must stay >= 1.0 for ({bw}, {bh}, {s})");
            if bw >= 1.0 {
                assert!(l + r + w <= bw + 1e-3);
            }
            if bh >= 1.0 {
                assert!(t + b + h <= bh + 1e-3);
            }
        }
    }
}
