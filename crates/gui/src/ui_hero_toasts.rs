use crate::app::{OpenModal, TunerApp};
use crate::hero_feedback::{HeroToast, expire_transient_hero_toasts_if_visible, is_transient_hero_toast};
use crate::hero_roster::UidCheck;
use crate::hero_text::{HeroText, text};
use crate::tokens::{c, floating_shadow_scaled, tok, u};
use crate::ui_hero_dialogs::Act;
use gpui::{AnyElement, AsyncApp, Context, CursorStyle, Div, FontWeight, IntoElement, SharedString, Stateful, WeakEntity, div, prelude::*};
use std::time::Duration;

fn toast_colors(toast: &HeroToast) -> (u32, u32) {
    match toast {
        HeroToast::Created(_) | HeroToast::Added(..) | HeroToast::Removed(_) | HeroToast::TuneSkipped(..) => (tok::TOAST_BG, tok::TOAST_INK),
        HeroToast::KeptExisting | HeroToast::PresetBusy { .. } => (tok::BOOST_INK, tok::PRIMARY_INK),
        HeroToast::SavedReadError(_) | HeroToast::Error(_) => (tok::ERR, tok::PRIMARY_INK),
    }
}

fn toast_btn(id: &'static str, label: &str, enabled: bool, fg: u32) -> Stateful<Div> {
    div()
        .id(id)
        .flex_none()
        .px(u(8.))
        .py(u(2.))
        .rounded(u(5.))
        .border_1()
        .border_color(c(fg))
        .text_color(c(fg))
        .font_weight(FontWeight::SEMIBOLD)
        .when(!enabled, |d| d.opacity(0.5))
        .when(enabled, |d| d.cursor(CursorStyle::PointingHand))
        .child(label.to_owned())
}

enum ToastWaitStep {
    Stop,
    Hidden,
    Ready,
}

fn wait_step(keep_alive: bool, dimmed: bool) -> ToastWaitStep {
    if !keep_alive {
        ToastWaitStep::Stop
    } else if dimmed {
        ToastWaitStep::Hidden
    } else {
        ToastWaitStep::Ready
    }
}

async fn run_visible_countdown<P, F>(
    this: WeakEntity<TunerApp>,
    cx: &mut AsyncApp,
    wait: Duration,
    poll: P,
    mut on_expire: F,
) where
    P: Fn(&TunerApp) -> ToastWaitStep,
    F: FnMut(&mut TunerApp, &mut Context<TunerApp>) -> bool,
{
    let tick = Duration::from_millis(250);
    let mut visible = Duration::ZERO;
    loop {
        let Ok(step) = this.update(cx, |app, _| poll(app)) else {
            return;
        };
        match step {
            ToastWaitStep::Stop => return,
            ToastWaitStep::Hidden => {
                visible = Duration::ZERO;
                cx.background_executor().timer(tick).await;
                continue;
            }
            ToastWaitStep::Ready => {}
        }
        if visible >= wait {
            let Ok(done) = this.update(cx, |app, cx| on_expire(app, cx)) else {
                return;
            };
            if done {
                return;
            }
            visible = Duration::ZERO;
        }
        cx.background_executor().timer(tick).await;
        visible += tick;
    }
}

impl TunerApp {
    pub(crate) fn has_dimmed_modal(&self) -> bool {
        self.modal.is_some_and(OpenModal::is_dimmed) || self.ws.hero.modal().is_some()
    }

    pub(crate) fn hero_expire_transient(&mut self, cx: &mut Context<Self>) {
        if !self.ws.hero.feedback.toasts.iter().any(is_transient_hero_toast) {
            return;
        }
        self.hero_toast_gen = self.hero_toast_gen.wrapping_add(1);
        let gen_id = self.hero_toast_gen;
        cx.spawn(async move |this, cx| {
            run_visible_countdown(
                this,
                cx,
                Duration::from_secs(5),
                |app| {
                    let alive = app.hero_toast_gen == gen_id
                        && app.ws.hero.feedback.toasts.iter().any(is_transient_hero_toast);
                    wait_step(alive, app.has_dimmed_modal())
                },
                |app, cx| {
                    let dimmed = app.has_dimmed_modal();
                    match expire_transient_hero_toasts_if_visible(
                        &mut app.ws.hero.feedback.toasts,
                        app.hero_toast_gen,
                        gen_id,
                        dimmed,
                    ) {
                        None => false,
                        Some(changed) => {
                            if changed {
                                cx.notify();
                            }
                            true
                        }
                    }
                },
            )
            .await;
        })
        .detach();
    }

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
            run_visible_countdown(
                this,
                cx,
                Duration::from_secs(8),
                |app| {
                    let desk = &app.ws.hero;
                    let alive = desk.roster.removal_id() == removal
                        && desk.feedback.toasts.iter().any(|t| matches!(t, HeroToast::Removed(_)));
                    wait_step(alive, app.has_dimmed_modal())
                },
                |app, cx| {
                    if app.ws.hero.roster.removal_id() != removal {
                        return true;
                    }
                    if app.has_dimmed_modal() {
                        return false;
                    }
                    if let Some(read) = app.ws.hero.clear_readd() {
                        app.read_heroes(read, cx);
                    }
                    cx.notify();
                    true
                },
            )
            .await;
        })
        .detach();
    }

    pub(crate) fn render_hero_toast_cards(&self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let desk = &self.ws.hero;
        let lang = self.lang;
        let scale = self.last_scale_out.effective_scale;
        desk.feedback
            .toasts
            .iter()
            .enumerate()
            .map(|(i, toast)| {
                let removed = matches!(toast, HeroToast::Removed(_));
                let readd = desk.roster.last_removed.as_ref().filter(|_| removed);
                let can_readd = !desk.blocked()
                    && readd.is_some_and(|info| matches!(desk.uid_check(&info.uid.to_string()), UidCheck::Ok(_)));
                let notes: Vec<String> = match readd {
                    Some(info) => info.warnings(lang),
                    None => Vec::new(),
                };
                let (bg_col, fg_col) = toast_colors(toast);
                div()
                    .id(SharedString::from(format!("hero-toast-{i}")))
                    .occlude()
                    .max_w(u(680.))
                    .px(u(14.))
                    .py(u(9.))
                    .rounded(u(8.))
                    .bg(c(bg_col))
                    .text_color(c(fg_col))
                    .shadow(floating_shadow_scaled(scale))
                    .flex()
                    .items_start()
                    .gap(u(10.))
                    .text_size(u(12.5))
                    .child(
                        div()
                            .flex_auto()
                            .min_w_0()
                            .flex()
                            .flex_col()
                            .gap(u(2.))
                            .child(div().line_height(u(17.)).child(toast.message(lang)))
                            .children(
                                notes
                                    .into_iter()
                                    .chain(removed.then(|| text(HeroText::NotInUndo, lang).to_owned()))
                                    .map(|line| {
                                        div()
                                            .text_size(u(11.))
                                            .line_height(u(15.))
                                            .text_color(c(fg_col))
                                            .opacity(0.85)
                                            .child(line)
                                    }),
                            ),
                    )
                    .when(readd.is_some(), |d| {
                        d.child(
                            toast_btn("hero-toast-readd", text(HeroText::Readd, lang), can_readd, fg_col).when(
                                can_readd,
                                |d| d.on_click(cx.listener(|this, _, _, cx| this.hero_act(Act::Readd, cx))),
                            ),
                        )
                    })
                    .when(matches!(toast, HeroToast::KeptExisting) && desk.path().is_some(), |d| {
                        d.child(
                            toast_btn("hero-toast-reveal", text(HeroText::Reveal, lang), true, fg_col)
                                .on_click(cx.listener(|this, _, _, cx| this.hero_act(Act::Reveal, cx))),
                        )
                    })
                    .child(
                        div()
                            .id("hero-toast-x")
                            .flex_none()
                            .pl(u(4.))
                            .cursor(CursorStyle::PointingHand)
                            .text_color(c(fg_col))
                            .on_click(cx.listener(move |this, _, _, cx| this.hero_act(Act::Dismiss(i), cx)))
                            .child("✕"),
                    )
                    .into_any_element()
            })
            .collect()
    }
}
