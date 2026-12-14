use crate::app::TunerApp;
use crate::hero_file_view::DeskFile;
use crate::tokens::{c, rem_scale, tok, u};
use crate::ws::Workspace;
use fm27_tuner_core::HeroMode;
use gpui::{AnyElement, Context, Div, FontWeight, SharedString, Window, div, prelude::*};

impl TunerApp {
    pub(crate) fn render_workspace_columns(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> [AnyElement; 3] {
        match self.ws.active {
            Workspace::Attr => [
                self.render_left_rail(cx),
                self.render_workbench(cx),
                self.render_dossier(cx),
            ],
            Workspace::Star => [
                self.render_star_rail(cx),
                self.render_star_bench(cx),
                self.render_star_dossier(cx),
            ],
            Workspace::Hero => [
                self.render_hero_rail(cx),
                self.render_hero_bench(cx),
                self.render_hero_drawer(cx),
            ],
            Workspace::Sandbox => [
                self.render_sandbox_rail(cx),
                self.render_sandbox_stage(window, cx),
                self.render_sandbox_dossier(window, cx),
            ],
            Workspace::AnimLib => [
                self.render_anim_rail(cx),
                self.render_anim_stage(window, cx),
                self.render_anim_dossier(window, cx),
            ],
        }
    }

    pub(crate) fn switch_workspace(&mut self, target: Workspace) {
        self.commit_active_edit_buffer();
        self.cancel_star_hold();
        self.hover_tip = None;
        if self.ws.active == Workspace::Hero && target != Workspace::Hero {
            self.mark_workbench_dirty();
        }
        self.ws.active = target;
    }

    pub(crate) fn hero_ws_badge(&self) -> (u32, Option<String>) {
        let desk = &self.ws.hero;
        match (desk.file(), desk.config()) {
            (DeskFile::Invalid(_) | DeskFile::SavedInvalid(_), _) => (tok::ERR, Some("!".into())),
            (_, Some(cfg)) => {
                let dot = match cfg.mode {
                    HeroMode::Off => tok::GHOST,
                    HeroMode::Observe => tok::ROLL,
                    HeroMode::On => tok::PRIMARY,
                };
                (dot, Some(cfg.players.len().to_string()))
            }
            (DeskFile::Missing, None) => (tok::GHOST, Some("0".into())),
            _ => (tok::GHOST, None),
        }
    }
}

/// Computes responsive right-column logical widths `(sandbox_dossier_w, anim_dossier_w)`.
pub(crate) fn side_width_for_logical_w(logical_w: f32) -> (f32, f32) {
    if logical_w < 1360.0 {
        (420.0, 340.0)
    } else {
        (444.0, 360.0)
    }
}

/// Returns `(sandbox_dossier_w, anim_dossier_w)` from the current window logical viewport width.
pub(crate) fn side_width(window: &Window) -> (f32, f32) {
    let vw: f32 = window.viewport_size().width.into();
    side_width_for_logical_w(vw / rem_scale(window))
}

/// Context header for any workspace left rail (`pt 12 px 12 pb 8`, `INK` title + `MUTED` subtitle).
pub(crate) fn rail_context_head(
    title: impl Into<SharedString>,
    sub: impl Into<SharedString>,
) -> Div {
    div()
        .flex_none()
        .pt(u(12.))
        .px(u(12.))
        .pb(u(8.))
        .flex()
        .flex_col()
        .gap(u(2.))
        .child(
            div()
                .text_size(u(13.))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(c(tok::INK))
                .whitespace_nowrap()
                .child(title.into()),
        )
        .child(
            div()
                .text_size(u(11.))
                .text_color(c(tok::MUTED))
                .child(sub.into()),
        )
}

/// Left rail container parameterized by logical pixel width.
pub(crate) fn rail_frame_w(width_px: f32) -> Div {
    div()
        .w(u(width_px))
        .flex_none()
        .h_full()
        .bg(c(tok::RAIL))
        .border_r_1()
        .border_color(c(tok::LINE))
        .flex()
        .flex_col()
        .min_h_0()
        .overflow_hidden()
}

/// Standard 236px left rail container for Attributes, Stars, and Heroes workspaces.
pub(crate) fn rail_frame() -> Div {
    rail_frame_w(236.)
}

pub(crate) fn bench_frame() -> Div {
    div()
        .flex_1()
        .min_w_0()
        .h_full()
        .bg(c(tok::SURFACE))
        .px(u(16.))
        .py(u(10.))
        .flex()
        .flex_col()
        .gap(u(10.))
        .min_h_0()
        .overflow_hidden()
}

/// Right dossier container parameterized by logical pixel width.
pub(crate) fn dossier_frame_w(width_px: f32) -> Div {
    div()
        .w(u(width_px))
        .flex_none()
        .h_full()
        .bg(c(tok::BG))
        .border_l_1()
        .border_color(c(tok::LINE))
        .flex()
        .flex_col()
        .min_h_0()
        .overflow_hidden()
}

/// Standard 444px right dossier container for Attributes, Stars, and Heroes workspaces.
pub(crate) fn dossier_frame() -> Div {
    dossier_frame_w(444.)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn side_width_switches_at_1360_logical_px() {
        assert_eq!(side_width_for_logical_w(1200.0), (420.0, 340.0));
        assert_eq!(side_width_for_logical_w(1280.0), (420.0, 340.0));
        assert_eq!(side_width_for_logical_w(1359.9), (420.0, 340.0));
        assert_eq!(side_width_for_logical_w(1360.0), (444.0, 360.0));
        assert_eq!(side_width_for_logical_w(1920.0), (444.0, 360.0));
    }
}
