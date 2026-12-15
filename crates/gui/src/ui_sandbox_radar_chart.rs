use crate::sandbox_text::{SandboxText, text};
use crate::stage25d::{IconKind, icon_canvas};
use crate::tokens::{FONT_MONO, c, rem_scale, tok, u};
use crate::ui_kit::card;
use fm27_sandbox::sim::{ScenarioPreviewRow, pick_lang};
use fm27_tuner_core::Lang;
use gpui::{Bounds, Div, FontWeight, PathBuilder, Pixels, Point, Window, canvas, div, point, prelude::*, px};
use std::f32::consts::FRAC_PI_4;

const AXES: usize = 8;
const RADIUS: f32 = 73.;
const CENTER: f32 = 100.;

fn offset(index: usize, radius: f32) -> (f32, f32) {
    let (sin, cos) = (index as f32 * FRAC_PI_4).sin_cos();
    (radius * sin, -radius * cos)
}

fn polygon(window: &mut Window, vertices: &[Point<Pixels>], color: u32, width: f32, filled: bool) {
    if filled {
        let mut fill = PathBuilder::fill();
        fill.add_polygon(vertices, true);
        if let Ok(path) = fill.build() { window.paint_path(path, c(color).opacity(0.22)); }
    }
    let mut stroke = PathBuilder::stroke(px(width.max(1.)));
    stroke.add_polygon(vertices, true);
    if let Ok(path) = stroke.build() { window.paint_path(path, c(color)); }
}

fn paint_web(window: &mut Window, bounds: Bounds<Pixels>, scores: [[f32; AXES]; 2]) {
    let scale = rem_scale(window);
    let center = bounds.center();
    let vertex = |i, fraction: f32| {
        let (x, y) = offset(i, RADIUS * fraction * scale);
        point(center.x + px(x), center.y + px(y))
    };
    let vertices = |values: [f32; AXES]| -> [Point<Pixels>; AXES] {
        std::array::from_fn(|i| vertex(i, (values[i] / 100.).clamp(0., 1.)))
    };
    for step in [100. / 3., 200. / 3., 100.] {
        polygon(window, &vertices([step; AXES]), tok::LINE, scale, false);
    }
    let mut spokes = PathBuilder::stroke(px(scale.max(1.)));
    for i in 0..AXES {
        spokes.move_to(center);
        spokes.line_to(vertex(i, 1.));
    }
    if let Ok(path) = spokes.build() { window.paint_path(path, c(tok::LINE_STRONG)); }
    for (values, color, width) in [(scores[0], tok::NERF, 2.6), (scores[1], tok::PRIMARY, 1.7)] {
        polygon(window, &vertices(values), color, width * scale, true);
    }
}

pub(crate) fn scenario_radar_chart(rows: &[ScenarioPreviewRow], active_id: &str, lang: Lang) -> Div {
    let title = pick_lang(lang, "分支等級預覽指數", "分支等级预览指数", "Branch-tier preview index", "분기 등급 미리보기 지수", "分岐ランクのプレビュー指数");
    let chart = card().bg(c(tok::SURFACE_SUBTLE)).gap(u(4.))
        .child(div().flex().items_center().gap(u(5.)).font_weight(FontWeight::BOLD).text_size(u(11.5))
            .child(icon_canvas(IconKind::IconLayers, 14., tok::INK)).child(title)
            .child(div().flex_1().text_right().font_family(FONT_MONO).text_color(c(tok::SUBTLE)).child("0–100")));
    if rows.len() != AXES {
        return chart.child(div().text_size(u(11.)).child(text(SandboxText::Computing, lang)));
    }
    let scores = [
        std::array::from_fn(|i| rows[i].vanilla_success_pct),
        std::array::from_fn(|i| rows[i].tuned_success_pct),
    ];
    let plot = div().relative().w_full().h(u(2. * CENTER)).flex_none()
        .child(canvas(|_, _, _| (), move |bounds, _, window, _| paint_web(window, bounds, scores)).size_full())
        .children(rows.iter().enumerate().map(|(i, row)| {
            let (dx, dy) = offset(i, RADIUS + 16.);
            let dx = dx + if dx.abs() > 1. { 8. * dx.signum() } else { 0. };
            let selected = row.id == active_id;
            div().absolute().left(gpui::relative(0.5)).ml(u(dx - 34.)).top(u(CENTER + dy - 8.))
                .w(u(68.)).line_height(u(16.)).text_center().text_size(u(10.5)).whitespace_nowrap()
                .text_color(c(if selected { tok::GOLD_INK } else { tok::MUTED }))
                .when(selected, |d| d.font_weight(FontWeight::BOLD)).child(row.badge.clone())
        }));
    let legend = |key, color, ink| {
        div().flex().items_center().gap(u(4.)).text_color(c(ink))
            .child(div().w(u(14.)).h(u(4.)).rounded(u(3.)).bg(c(color)))
            .child(text(key, lang))
    };
    chart.child(plot)
        .child(div().flex().justify_center().gap(u(12.)).text_size(u(10.5)).font_weight(FontWeight::SEMIBOLD)
            .child(legend(SandboxText::PodVanilla, tok::NERF, tok::NERF_INK))
            .child(legend(SandboxText::PodTuned, tok::PRIMARY, tok::PRIMARY)))
        .child(div().text_center().text_size(u(10.5)).text_color(c(tok::MUTED))
            .child(format!("[ ]  {}", pick_lang(lang, "輪巡情境", "轮巡场景", "Cycle scenarios", "시나리오 전환", "状況切替"))))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scenario_axes_start_north_and_run_clockwise_with_opposite_pairs() {
        assert_eq!(offset(0, RADIUS), (0., -RADIUS));
        assert!((offset(2, RADIUS).0 - RADIUS).abs() < 0.001);
        for i in 0..AXES / 2 {
            let (x, y) = offset(i, RADIUS);
            let (opposite_x, opposite_y) = offset(i + AXES / 2, RADIUS);
            assert!((x.hypot(y) - RADIUS).abs() < 0.001);
            assert!((x + opposite_x).hypot(y + opposite_y) < 0.001);
        }
    }
}
