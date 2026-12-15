use crate::tokens::{c, floating_shadow_scaled, tok, u};
use gpui::{AnyView, App, Context, IntoElement, Render, SharedString, Window, div, prelude::*};

struct TextTip {
    text: SharedString,
    font: &'static str,
    scale: f32,
}

impl Render for TextTip {
    fn render(&mut self, _window: &mut Window, _cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .px(u(8.))
            .py(u(5.))
            .rounded(u(6.))
            .bg(c(tok::TOAST_BG))
            .text_color(c(tok::TOAST_INK))
            .font_family(self.font)
            .text_size(u(11.5))
            .shadow(floating_shadow_scaled(self.scale))
            .child(self.text.clone())
    }
}

pub(crate) fn text_tip(
    text: String,
    font: &'static str,
    scale: f32,
) -> impl Fn(&mut Window, &mut App) -> AnyView + 'static {
    let text = SharedString::from(text);
    move |_window, cx| {
        AnyView::from(cx.new(|_| TextTip {
            text: text.clone(),
            font,
            scale,
        }))
    }
}
