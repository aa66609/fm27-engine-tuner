use crate::app::TunerApp;
use crate::hero_feedback::HeroToast;
use crate::hero_roster::UidCheck;
use crate::hero_text::{HeroText, text};
use crate::tokens::{c, ca, floating_shadow_scaled, tok, u};
use crate::ui_hero_dialogs::Act;
use gpui::{AnyElement, Context, CursorStyle, Div, FontWeight, IntoElement, SharedString, Stateful, div, prelude::*};
use std::time::Duration;

fn toast_tone(toast: &HeroToast) -> u32 {
    match toast {
        HeroToast::Created(_) | HeroToast::Added(..) | HeroToast::Removed(_) | HeroToast::TuneSkipped(..) => tok::TOAST_BG,
        HeroToast::KeptExisting | HeroToast::PresetBusy { .. } => tok::BOOST_INK,
        HeroToast::SavedReadError(_) | HeroToast::Error(_) => tok::ERR,
    }
}

fn toast_btn(id: &'static str, label: &str, enabled: bool) -> Stateful<Div> {
    div()
        .id(id)
        .flex_none()
        .px(u(8.))
        .py(u(2.))
        .rounded(u(5.))
        .bg(ca(0xFFFFFF24))
        .font_weight(FontWeight::SEMIBOLD)
        .when(!enabled, |d| d.opacity(0.5))
        .when(enabled, |d| d.cursor(CursorStyle::PointingHand))
        .child(label.to_owned())
}

impl TunerApp {
    pub(crate) fn hero_expire_readd(&mut self, cx: &mut Context<Self>) {
        cx.spawn(async move |this, cx| {
            let mut removed = None;
            for _ in 0..120 {
                cx.background_executor().timer(Duration::from_millis(250)).await;
                let Ok(settled) = this.update(cx, |app, _| {
                    let desk = &app.ws.hero;
                    let shown = desk.feedback.toasts.iter().any(|t| matches!(t, HeroToast::Removed(_)));
                    removed = shown.then(|| desk.roster.removal_id());
                    desk.busy().is_none()
                }) else {
                    return;
                };
                if settled {
                    break;
                }
            }
            let Some(removal) = removed else { return };
            cx.background_executor().timer(Duration::from_secs(8)).await;
            let _ = this.update(cx, |app, cx| {
                let desk = &mut app.ws.hero;
                if desk.roster.removal_id() == removal
                    && let Some(read) = desk.clear_readd()
                {
                    app.read_heroes(read, cx);
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub(crate) fn render_hero_toasts(&self, cx: &mut Context<Self>) -> AnyElement {
        let desk = &self.ws.hero;
        let lang = self.lang;
        let scale = self.last_scale_out.effective_scale;
        let toasts = desk.feedback.toasts.iter().enumerate().map(|(i, toast)| {
            let removed = matches!(toast, HeroToast::Removed(_));
            let readd = desk.roster.last_removed.as_ref().filter(|_| removed);
            let can_readd = !desk.blocked()
                && readd.is_some_and(|info| matches!(desk.uid_check(&info.uid.to_string()), UidCheck::Ok(_)));
            let notes: Vec<String> = match readd {
                Some(info) => info.warnings(lang),
                None => Vec::new(),
            };
            div()
                .id(SharedString::from(format!("hero-toast-{i}")))
                .occlude()
                .max_w(u(740.))
                .px(u(14.))
                .py(u(9.))
                .rounded(u(8.))
                .bg(c(toast_tone(toast)))
                .text_color(c(tok::TOAST_INK))
                .shadow(floating_shadow_scaled(scale))
                .flex()
                .items_start()
                .gap(u(10.))
                .text_size(u(12.5))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .flex()
                        .flex_col()
                        .gap(u(2.))
                        .child(div().line_height(u(17.)).child(toast.message(lang)))
                        .children(notes.into_iter().chain(removed.then(|| text(HeroText::NotInUndo, lang).to_owned())).map(
                            |line| div().text_size(u(11.)).line_height(u(15.)).text_color(ca(0xFFFFFFB3)).child(line),
                        )),
                )
                .when(readd.is_some(), |d| {
                    d.child(toast_btn("hero-toast-readd", text(HeroText::Readd, lang), can_readd).when(can_readd, |d| {
                        d.on_click(cx.listener(|this, _, _, cx| this.hero_act(Act::Readd, cx)))
                    }))
                })
                .when(matches!(toast, HeroToast::KeptExisting) && desk.path().is_some(), |d| {
                    d.child(
                        toast_btn("hero-toast-reveal", text(HeroText::Reveal, lang), true)
                            .on_click(cx.listener(|this, _, _, cx| this.hero_act(Act::Reveal, cx))),
                    )
                })
                .child(
                    div()
                        .id("hero-toast-x")
                        .flex_none()
                        .pl(u(4.))
                        .cursor(CursorStyle::PointingHand)
                        .text_color(ca(0xFFFFFFB3))
                        .on_click(cx.listener(move |this, _, _, cx| this.hero_act(Act::Dismiss(i), cx)))
                        .child("✕"),
                )
        });
        div()
            .absolute()
            .left_0()
            .right_0()
            .bottom(u(if self.toast.is_some() { 108. } else { 62. }))
            .flex()
            .flex_col()
            .items_center()
            .gap(u(6.))
            .children(toasts)
            .into_any_element()
    }
}
