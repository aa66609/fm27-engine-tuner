use crate::app::{OpenModal, TunerApp};
use crate::hero_file_view::DeskFile;
use crate::star_text::{StarText, text};
use crate::tokens::{FONT_MONO, c, tok, u};
use fm27_tuner_core::HeroMode;
use crate::ui_kit::ring;
use crate::ws::Workspace;
use gpui::{
    AnyElement, Context, CursorStyle, Div, FontWeight, IntoElement, SharedString, div, prelude::*,
};

impl TunerApp {
    pub(crate) fn render_workspace_columns(&mut self, cx: &mut Context<Self>) -> [AnyElement; 3] {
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
        }
    }

    pub(crate) fn switch_workspace(&mut self, target: Workspace) {
        self.commit_active_edit_buffer();
        self.cancel_star_hold();
        self.hover_tip = None;
        self.ws.active = target;
    }

    pub(crate) fn render_rail_head(&self, cx: &mut Context<Self>) -> AnyElement {
        div()
            .flex_none()
            .flex()
            .flex_col()
            .child(
                div()
                    .flex_none()
                    .px(u(12.))
                    .pt(u(12.))
                    .pb(u(6.))
                    .flex()
                    .flex_col()
                    .gap(u(2.))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .justify_between()
                            .gap(u(6.))
                            .child(
                                div()
                                    .text_size(u(14.))
                                    .font_weight(FontWeight::BOLD)
                                    .text_color(c(tok::INK))
                                    .whitespace_nowrap()
                                    .child(self.t("FM27 引擎調校台", "FM27 引擎调校台", "FM27 Engine Tuner", "FM27 엔진 튜너", "FM27 エンジン調整")),
                            )
                            .child(
                                div()
                                    .id("lang-btn")
                                    .px(u(6.))
                                    .py(u(1.))
                                    .rounded(u(5.))
                                    .bg(c(tok::SURFACE))
                                    .border_1()
                                    .border_color(c(tok::LINE_STRONG))
                                    .hover(|s| s.border_color(c(tok::PRIMARY)).text_color(c(tok::PRIMARY)))
                                    .text_size(u(10.5))
                                    .font_weight(FontWeight::MEDIUM)
                                    .text_color(c(tok::MUTED))
                                    .cursor(CursorStyle::PointingHand)
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.commit_active_edit_buffer();
                                        this.modal = if this.modal == Some(OpenModal::LanguagePicker) {
                                            None
                                        } else {
                                            Some(OpenModal::LanguagePicker)
                                        };
                                        cx.notify();
                                    }))
                                    .child(format!("{} ▾", self.lang.short_code())),
                            ),
                    )
                    .child(
                        div()
                            .text_size(u(11.))
                            .text_color(c(tok::MUTED))
                            .child(self.t(
                                "三欄引擎儀表板 · 54 個可調屬性",
                                "三栏引擎仪表板 · 54 个可调属性",
                                "3-Pane Engine Desk · 54 Attributes",
                                "3단 엔진 대시보드 · 54개 능력치",
                                "3カラム詳細ボード · 全54能力",
                            )),
                    ),
            )
            .child(self.render_ws_switch(cx))
            .into_any_element()
    }

    fn render_ws_switch(&self, cx: &mut Context<Self>) -> AnyElement {
        let star_dot = if self.config.star_flair.is_enabled() {
            tok::PRIMARY
        } else {
            tok::GHOST
        };
        div()
            .flex_none()
            .mx(u(12.))
            .mb(u(6.))
            .p(u(2.))
            .rounded(u(8.))
            .bg(c(tok::FILL))
            .flex()
            .gap(u(2.))
            .children(Workspace::ALL.into_iter().map(|target| match target {
                Workspace::Attr => self.render_ws_segment(target, StarText::WsAttr, None, None, cx),
                Workspace::Star => self.render_ws_segment(target, StarText::WsStar, Some(star_dot), None, cx),
                Workspace::Hero => {
                    let (dot, count) = self.hero_ws_badge();
                    self.render_ws_segment(target, StarText::WsHero, Some(dot), count, cx)
                }
            }))
            .into_any_element()
    }

    fn hero_ws_badge(&self) -> (u32, Option<String>) {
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

    fn render_ws_segment(
        &self,
        target: Workspace,
        label: StarText,
        dot: Option<u32>,
        count: Option<String>,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let on = self.ws.active == target;
        let scale = self.last_scale_out.effective_scale;
        div()
            .id(SharedString::from(format!("ws-{target:?}")))
            .flex_1()
            .min_w_0()
            .h(u(28.))
            .rounded(u(6.))
            .flex()
            .items_center()
            .justify_center()
            .gap(u(5.))
            .text_size(u(11.5))
            .whitespace_nowrap()
            .cursor(CursorStyle::PointingHand)
            .when(on, |d| {
                d.bg(c(tok::SURFACE))
                    .text_color(c(tok::PRIMARY))
                    .font_weight(FontWeight::SEMIBOLD)
                    .shadow(ring(tok::LINE, 1., 0., scale))
            })
            .when(!on, |d| {
                d.text_color(c(tok::MUTED))
                    .hover(|s| s.text_color(c(tok::INK)))
            })
            .on_click(cx.listener(move |this, _, _, cx| {
                this.switch_workspace(target);
                cx.notify();
            }))
            .children(dot.map(|col| div().flex_none().w(u(6.)).h(u(6.)).rounded(u(999.)).bg(c(col))))
            .child(text(label, self.lang))
            .children(count.map(|n| {
                div()
                    .font_family(FONT_MONO)
                    .text_size(u(10.5))
                    .font_weight(FontWeight::NORMAL)
                    .text_color(c(tok::SUBTLE))
                    .child(n)
            }))
            .into_any_element()
    }
}

pub(crate) fn rail_frame() -> Div {
    div()
        .w(u(236.))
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

pub(crate) fn dossier_frame() -> Div {
    div()
        .w(u(444.))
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
