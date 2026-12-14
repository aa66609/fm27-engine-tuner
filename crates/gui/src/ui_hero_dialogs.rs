use crate::app::{OpenModal, TunerApp};
use crate::hero_desk::HeroModal;
use crate::hero_feedback::{HeroDialog, HeroToast, bump_hero_toast_gen_if_idle};
use crate::hero_file_view::HERO_WRITE_TIMEOUT;
use crate::hero_roster::Edit;
use crate::hero_text::{HeroText, fill, text};
use crate::packager::open_in_explorer;
use crate::tokens::{c, ca, floating_shadow_scaled, tok, u};
use crate::ws::Workspace;
use fm27_tuner_core::{HeroFileError, HeroFileInvalid, Lang};
use gpui::{
    AnyElement, Context, CursorStyle, Div, FontWeight, IntoElement, KeyDownEvent, SharedString, Stateful, div,
    prelude::*,
};

const MAX_CONTEXT_LINES: usize = 4;

#[derive(Clone, Copy)]
pub(crate) enum Act {
    Close,
    Retry,
    Reload,
    Discard,
    KeepFolder,
    SwitchFolder,
    KeepTune,
    DropTune,
    Readd,
    Reveal,
    Dismiss(usize),
}

impl Act {
    fn close_modal(modal: HeroModal) -> Self {
        match modal {
            HeroModal::Error => Self::Close,
            HeroModal::Folder => Self::KeepFolder,
        }
    }
}

struct DialogView {
    warn: bool,
    title: String,
    message: String,
    context: Vec<String>,
    buttons: Vec<(Act, HeroText, bool)>,
    close: Act,
}

fn invalid_lines(invalid: &HeroFileInvalid, lang: Lang) -> Vec<String> {
    let HeroFileInvalid::Parse(errors) = invalid else {
        return vec![invalid.message(lang)];
    };
    let mut lines: Vec<String> = errors
        .iter()
        .take(MAX_CONTEXT_LINES)
        .map(|e| fill(HeroText::InvalidLine, lang, &[("line", &e.line.to_string()), ("message", &e.message)]))
        .collect();
    if errors.len() > MAX_CONTEXT_LINES {
        let more = (errors.len() - MAX_CONTEXT_LINES).to_string();
        lines.push(fill(HeroText::InvalidMore, lang, &[("n", &more)]));
    }
    lines
}

fn dialog_btn(id: SharedString, label: &str, primary: bool) -> Stateful<Div> {
    div()
        .id(id)
        .h(u(34.))
        .px(u(if primary { 16. } else { 14. }))
        .rounded(u(7.))
        .flex()
        .items_center()
        .whitespace_nowrap()
        .cursor(CursorStyle::PointingHand)
        .map(|d| match primary {
            true => d
                .bg(c(tok::PRIMARY))
                .hover(|s| s.bg(c(tok::PRIMARY_HOVER)))
                .text_color(c(tok::PRIMARY_INK))
                .text_size(u(12.5))
                .font_weight(FontWeight::SEMIBOLD),
            false => d
                .border_1()
                .border_color(c(tok::LINE_STRONG))
                .hover(|s| s.border_color(c(tok::PRIMARY)))
                .text_size(u(12.)),
        })
        .child(label.to_owned())
}

fn dim(child: impl IntoElement) -> AnyElement {
    div()
        .id("hero-dialog-dim")
        .absolute()
        .inset_0()
        .occlude()
        .bg(ca(tok::SCRIM_A))
        .flex()
        .items_center()
        .justify_center()
        .child(child)
        .into_any_element()
}

impl TunerApp {
    pub(crate) fn hero_act(&mut self, act: Act, cx: &mut Context<Self>) {
        let desk = &mut self.ws.hero;
        let read = match act {
            Act::Close => desk.close_dialog(),
            Act::Retry => {
                let removal = matches!(desk.feedback.dialog, Some(HeroDialog { edit: Edit::Remove(_), .. }));
                if let Some(job) = desk.retry_busy() {
                    self.run_hero_op(job, cx);
                    if removal {
                        self.hero_expire_readd(cx);
                    }
                }
                None
            }
            Act::Reload => desk.begin_reload(),
            Act::Discard => {
                if let Some(HeroDialog { edit: Edit::Tune(_), .. }) = desk.feedback.dialog.take() {
                    desk.discard_tune();
                }
                desk.pending_language_read()
            }
            Act::KeepFolder | Act::SwitchFolder => {
                self.confirm_hero_folder(matches!(act, Act::SwitchFolder), cx);
                None
            }
            Act::KeepTune | Act::DropTune => {
                let next = match self.modal.take() {
                    Some(OpenModal::HeroDiscard(next)) => next,
                    _ => None,
                };
                let dropped = matches!(act, Act::DropTune) && desk.close_tune(true);
                match next.filter(|_| dropped) {
                    Some(uid) => {
                        desk.roster.selected = Some(uid);
                        desk.open_tune(uid)
                    }
                    None => None,
                }
            }
            Act::Readd => {
                if let Some(job) = desk.readd_op() {
                    self.run_hero_op(job, cx);
                }
                None
            }
            Act::Reveal => {
                if let Some(path) = desk.path() {
                    open_in_explorer(path);
                }
                None
            }
            Act::Dismiss(i) if matches!(desk.feedback.toasts.get(i), Some(HeroToast::Removed(_))) => {
                let read = desk.clear_readd();
                bump_hero_toast_gen_if_idle(&mut self.hero_toast_gen, &desk.feedback.toasts);
                read
            }
            Act::Dismiss(i) => {
                if i < desk.feedback.toasts.len() {
                    desk.feedback.toasts.remove(i);
                    bump_hero_toast_gen_if_idle(&mut self.hero_toast_gen, &desk.feedback.toasts);
                }
                None
            }
        };
        if let Some(read) = read {
            self.read_heroes(read, cx);
        }
        cx.notify();
    }

    pub(crate) fn handle_hero_modal_keys(&mut self, ev: &KeyDownEvent, cx: &mut Context<Self>) -> bool {
        let Some(modal) = self.ws.hero.modal() else {
            return false;
        };
        if ev.keystroke.key == "escape" {
            self.hero_act(Act::close_modal(modal), cx);
        }
        true
    }

    pub(crate) fn handle_hero_dialog_keys(&mut self, ev: &KeyDownEvent, cx: &mut Context<Self>) -> bool {
        if ev.keystroke.key != "escape" || self.editing.is_some() {
            return false;
        }
        let desk = &self.ws.hero;
        let drawer = self.modal.is_none()
            && self.ws.active == Workspace::Hero
            && desk.tune().is_some()
            && desk.roster.menu.is_none()
            && desk.roster.armed.is_none();
        if drawer {
            self.hero_close_drawer(cx);
        }
        drawer
    }

    pub(crate) fn render_hero_overlays(&self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let desk = &self.ws.hero;
        let lang = self.lang;
        let mut out = Vec::new();
        let view = match (&desk.feedback.dialog, &desk.pending_folder) {
            (Some(dialog), _) => Some(self.hero_dialog_view(dialog)),
            (None, Some(_)) => Some(DialogView {
                warn: true,
                title: text(HeroText::DiscardFolder, lang).to_owned(),
                message: String::new(),
                context: Vec::new(),
                buttons: vec![(Act::KeepFolder, HeroText::Cancel, false), (Act::SwitchFolder, HeroText::Discard, true)],
                close: Act::KeepFolder,
            }),
            (None, None) => None,
        };
        out.extend(view.map(|v| dim(self.render_hero_dialog(v, cx))));
        out
    }

    pub(crate) fn render_hero_discard(&self, cx: &mut Context<Self>) -> AnyElement {
        let lang = self.lang;
        let fields: Vec<&str> = self
            .ws
            .hero
            .tune()
            .map(|t| t.changed_fields().iter().map(|f| f.label(lang)).collect())
            .unwrap_or_default();
        let view = DialogView {
            warn: true,
            title: text(HeroText::DiscardTuneTitle, lang).to_owned(),
            message: fields.join(text(HeroText::FieldSeparator, lang)),
            context: Vec::new(),
            buttons: vec![(Act::KeepTune, HeroText::Cancel, false), (Act::DropTune, HeroText::Discard, true)],
            close: Act::KeepTune,
        };
        div()
            .absolute()
            .inset_0()
            .flex()
            .items_center()
            .justify_center()
            .child(self.render_hero_dialog(view, cx))
            .into_any_element()
    }

    fn hero_dialog_view(&self, dialog: &HeroDialog) -> DialogView {
        let lang = self.lang;
        let message = dialog.message(lang, self.ws.hero.file());
        let change = dialog.edit.summary(lang);
        let (warn, title, context, buttons) = match &dialog.error {
            HeroFileError::Busy => (
                true,
                HeroText::BusyTitle,
                vec![fill(
                    HeroText::BusyContext,
                    lang,
                    &[("secs", &HERO_WRITE_TIMEOUT.as_secs().to_string()), ("change", &change)],
                )],
                vec![(Act::Close, HeroText::Cancel, false), (Act::Retry, HeroText::TryAgain, true)],
            ),
            HeroFileError::ExistingInvalid(invalid) => (
                false,
                HeroText::InvalidWriteTitle,
                invalid_lines(invalid, lang),
                vec![
                    (Act::Reveal, HeroText::Reveal, false),
                    (Act::Reload, HeroText::Reload, false),
                    (Act::Close, HeroText::Close, true),
                ],
            ),
            HeroFileError::Conflict => (
                true,
                HeroText::ConflictTitle,
                match &dialog.edit {
                    Edit::Tune(_) => vec![fill(HeroText::ConflictContext, lang, &[("change", &change)])],
                    _ => Vec::new(),
                },
                vec![(Act::Discard, HeroText::Discard, false), (Act::Reload, HeroText::Reload, true)],
            ),
            _ => (
                true,
                HeroText::ChangedTitle,
                vec![fill(HeroText::ChangedContext, lang, &[("change", &change)])],
                vec![(Act::Close, HeroText::Close, false), (Act::Reload, HeroText::Reload, true)],
            ),
        };
        DialogView { warn, title: text(title, lang).to_owned(), message, context, buttons, close: Act::Close }
    }

    fn render_hero_dialog(&self, view: DialogView, cx: &mut Context<Self>) -> Stateful<Div> {
        let lang = self.lang;
        let (ink, soft) = if view.warn { (tok::BOOST_INK, tok::BOOST_SOFT) } else { (tok::ERR, tok::ERR_SOFT) };
        let close = view.close;
        let buttons = view.buttons.into_iter().map(|(act, label, primary)| {
            dialog_btn(SharedString::from(format!("hero-dlg-{label:?}")), text(label, lang), primary)
                .on_click(cx.listener(move |this, _, _, cx| this.hero_act(act, cx)))
        });
        div()
            .id("hero-dialog")
            .w(u(460.))
            .occlude()
            .bg(c(tok::SURFACE))
            .border_1()
            .border_color(c(tok::LINE))
            .rounded(u(12.))
            .shadow(floating_shadow_scaled(self.last_scale_out.effective_scale))
            .p(u(18.))
            .flex()
            .flex_col()
            .gap(u(10.))
            .child(
                div()
                    .flex()
                    .items_start()
                    .gap(u(10.))
                    .child(
                        div()
                            .flex_none()
                            .size(u(32.))
                            .rounded(u(999.))
                            .bg(c(soft))
                            .text_color(c(ink))
                            .font_weight(FontWeight::BOLD)
                            .flex()
                            .items_center()
                            .justify_center()
                            .child("!"),
                    )
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .flex()
                            .flex_col()
                            .gap(u(2.))
                            .child(div().text_size(u(15.)).line_height(u(20.)).font_weight(FontWeight::BOLD).child(view.title))
                            .when(!view.message.is_empty(), |d| {
                                d.child(div().text_size(u(12.)).line_height(u(17.)).child(view.message))
                            }),
                    )
                    .child(
                        div()
                            .id("hero-dlg-x")
                            .flex_none()
                            .size(u(26.))
                            .rounded(u(6.))
                            .border_1()
                            .border_color(c(tok::LINE_STRONG))
                            .text_size(u(12.))
                            .text_color(c(tok::MUTED))
                            .flex()
                            .items_center()
                            .justify_center()
                            .cursor(CursorStyle::PointingHand)
                            .hover(|s| s.border_color(c(tok::PRIMARY)).text_color(c(tok::PRIMARY)))
                            .on_click(cx.listener(move |this, _, _, cx| this.hero_act(close, cx)))
                            .child("✕"),
                    ),
            )
            .when(!view.context.is_empty(), |d| {
                d.child(
                    div()
                        .px(u(10.))
                        .py(u(8.))
                        .rounded(u(8.))
                        .bg(c(tok::SURFACE_SUBTLE))
                        .border_1()
                        .border_color(c(tok::LINE))
                        .text_size(u(11.))
                        .line_height(u(16.))
                        .text_color(c(tok::MUTED))
                        .flex()
                        .flex_col()
                        .children(view.context),
                )
            })
            .child(
                div()
                    .text_size(u(11.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(c(tok::PRIMARY))
                    .child(text(HeroText::Untouched, lang)),
            )
            .child(div().flex().justify_end().gap(u(8.)).children(buttons))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn escape_closes_errors_and_keeps_the_current_folder() {
        assert!(matches!(Act::close_modal(HeroModal::Error), Act::Close));
        assert!(matches!(Act::close_modal(HeroModal::Folder), Act::KeepFolder));
    }
}
