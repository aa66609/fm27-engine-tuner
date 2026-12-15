use crate::app::TunerApp;
use crate::hero_file_view::DeskFile;
use crate::ui_hero_dialogs::Act;
use crate::hero_text::{HeroText, fill, preset_description, rare_boost_name, text};
use crate::hero_tune::{TuneField, clutch_rare_pct};
use crate::tokens::{FONT_MONO, c, tok, u};
use crate::ui_kit::{TraitTone, card, card_title, note, trait_tag, trait_tags};
use crate::ui_ws_switch::dossier_frame;
use fm27_tuner_core::vocab::{self, PlayerTrait};
use fm27_tuner_core::{HeroFileInvalid, HeroSaltLockMode, Lang, ResolvedHeroSpec};
use gpui::{AnyElement, Context, CursorStyle, Div, FontWeight, IntoElement, div, prelude::*};

fn first_error(invalid: &HeroFileInvalid, lang: Lang) -> (String, usize) {
    match invalid {
        HeroFileInvalid::Parse(errors) if !errors.is_empty() => {
            let line = errors[0].line.to_string();
            let args = [("line", line.as_str()), ("message", errors[0].message.as_str())];
            (fill(HeroText::InvalidLine, lang, &args), errors.len() - 1)
        }
        other => (other.message(lang), 0),
    }
}

fn badge(ink: u32, soft: u32) -> Div {
    div()
        .flex_none()
        .w(u(40.))
        .h(u(40.))
        .rounded(u(999.))
        .bg(c(soft))
        .text_color(c(ink))
        .text_size(u(18.))
        .font_weight(FontWeight::BOLD)
        .flex()
        .items_center()
        .justify_center()
        .child("!")
}

fn kv(key: &str, value: String) -> Div {
    div()
        .flex()
        .justify_between()
        .gap(u(10.))
        .text_size(u(11.5))
        .child(div().text_color(c(tok::MUTED)).child(key.to_owned()))
        .child(div().font_family(FONT_MONO).child(value))
}

fn resolved_traits(resolved: &ResolvedHeroSpec, lang: Lang) -> Div {
    let mut tags: Vec<Div> = PlayerTrait::ALL
        .into_iter()
        .filter(|t| *t != PlayerTrait::RunsWithBallOften && resolved.spec.ppm_mask & t.bit() != 0)
        .map(|t| trait_tag(vocab::player_trait_name(t, lang).to_owned(), TraitTone::Granted))
        .collect();
    if resolved.request_carry_pmro {
        let name = vocab::player_trait_name(PlayerTrait::RunsWithBallOften, lang);
        tags.push(trait_tag(format!("+{name}*"), TraitTone::Conditional));
    }
    trait_tags(tags)
}

impl TunerApp {
    fn hero_reload_btn(&self, cx: &mut Context<Self>) -> AnyElement {
        let enabled = !self.ws.hero.blocked();
        div()
            .id("hero-state-reload")
            .flex_none()
            .h(u(34.))
            .px(u(16.))
            .rounded(u(7.))
            .bg(c(tok::PRIMARY))
            .text_color(c(tok::PRIMARY_INK))
            .text_size(u(12.5))
            .font_weight(FontWeight::SEMIBOLD)
            .flex()
            .items_center()
            .gap(u(6.))
            .when(!enabled, |d| d.opacity(0.45))
            .when(enabled, |d| {
                d.cursor(CursorStyle::PointingHand)
                    .hover(|s| s.bg(c(tok::PRIMARY_HOVER)))
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.commit_active_edit_buffer();
                        this.reload_heroes(cx);
                        cx.notify();
                    }))
            })
            .child("↻")
            .child(text(HeroText::Reload, self.lang))
            .into_any_element()
    }

    fn hero_reveal_btn(&self, cx: &mut Context<Self>) -> AnyElement {
        let enabled = self.ws.hero.path().is_some() && !self.ws.hero.input_locked();
        div()
            .id("hero-state-reveal")
            .flex_none()
            .h(u(34.))
            .px(u(14.))
            .rounded(u(7.))
            .border_1()
            .border_color(c(tok::LINE_STRONG))
            .text_size(u(12.))
            .flex()
            .items_center()
            .when(!enabled, |d| d.opacity(0.45))
            .when(enabled, |d| {
                d.cursor(CursorStyle::PointingHand)
                    .hover(|s| s.border_color(c(tok::PRIMARY)))
                    .on_click(cx.listener(|this, _, _, cx| this.hero_act(Act::Reveal, cx)))
            })
            .child(text(HeroText::Reveal, self.lang))
            .into_any_element()
    }

    pub(crate) fn render_hero_state(&self, cx: &mut Context<Self>) -> AnyElement {
        let file = self.ws.hero.file();
        let frame = div()
            .flex_1()
            .min_h_0()
            .rounded(u(8.))
            .bg(c(tok::SURFACE))
            .border_1()
            .border_color(c(tok::LINE))
            .px(u(22.))
            .py(u(28.))
            .flex()
            .flex_col()
            .items_start()
            .gap(u(10.));
        let message = file.message(self.lang).unwrap_or_default();
        match file {
            DeskFile::Invalid(invalid) | DeskFile::SavedInvalid(invalid) => {
                let saved = matches!(file, DeskFile::SavedInvalid(_));
                frame.child(self.render_hero_invalid(invalid, saved, cx)).into_any_element()
            }
            DeskFile::Missing | DeskFile::Valid(_) => frame
                .items_center()
                .justify_center()
                .child(note(message, tok::SUBTLE))
                .into_any_element(),
            DeskFile::NoFolder => frame
                .child(badge(tok::BOOST_INK, tok::BOOST_SOFT))
                .child(div().text_size(u(14.)).font_weight(FontWeight::SEMIBOLD).child(message))
                .into_any_element(),
            DeskFile::NoPluginDir | DeskFile::Pending | DeskFile::ReadError(_) | DeskFile::SavedReadError(_) => {
                let warn = !matches!(file, DeskFile::Pending);
                let mut lines = message.lines().map(str::to_owned);
                let head = lines.next().unwrap_or_default();
                frame
                    .when(warn, |d| d.child(badge(tok::ERR, tok::ERR_SOFT)))
                    .child(div().text_size(u(14.)).font_weight(FontWeight::SEMIBOLD).child(head))
                    .children(lines.map(|line| note(line, tok::INK)))
                    .child(self.hero_reload_btn(cx))
                    .into_any_element()
            }
        }
    }

    fn render_hero_invalid(&self, invalid: &HeroFileInvalid, saved: bool, cx: &mut Context<Self>) -> Div {
        let (first, more) = first_error(invalid, self.lang);
        let title = if saved { HeroText::SavedInvalid } else { HeroText::InvalidTitle };
        div()
            .w_full()
            .flex()
            .flex_col()
            .items_start()
            .gap(u(10.))
            .child(badge(tok::ERR, tok::ERR_SOFT))
            .child(div().text_size(u(16.)).font_weight(FontWeight::BOLD).child(text(title, self.lang)))
            .child(note(text(HeroText::InvalidLead, self.lang).to_owned(), tok::INK))
            .child(
                div()
                    .w_full()
                    .px(u(10.))
                    .py(u(8.))
                    .rounded(u(8.))
                    .bg(c(tok::ERR_SOFT))
                    .border_1()
                    .border_color(c(tok::ERR))
                    .flex()
                    .flex_col()
                    .gap(u(3.))
                    .child(
                        div()
                            .text_size(u(11.))
                            .font_weight(FontWeight::BOLD)
                            .text_color(c(tok::ERR))
                            .child(text(HeroText::InvalidFirst, self.lang)),
                    )
                    .child(div().font_family(FONT_MONO).text_size(u(11.5)).line_height(u(16.)).child(first))
                    .when(more > 0, |d| {
                        d.child(note(
                            fill(HeroText::InvalidMore, self.lang, &[("n", &more.to_string())]),
                            tok::MUTED,
                        ))
                    }),
            )
            .child(div().flex().gap(u(8.)).child(self.hero_reload_btn(cx)).child(self.hero_reveal_btn(cx)))
    }

    pub(crate) fn render_hero_dossier(&self, _cx: &mut Context<Self>) -> AnyElement {
        let desk = &self.ws.hero;
        let lang = self.lang;
        let invalid = matches!(desk.file(), DeskFile::Invalid(_) | DeskFile::SavedInvalid(_));
        let player = desk
            .roster
            .selected
            .and_then(|uid| desk.config()?.find_player(uid).cloned())
            .filter(|_| !invalid);
        let resolved = player.as_ref().and_then(|p| desk.config()?.resolve_player(p.uid));
        let (title, sub) = match &player {
            Some(p) => {
                let id = format!("{} {}", vocab::player_id_label(lang), p.uid);
                let name = p.note.clone().filter(|n| !n.is_empty()).unwrap_or_else(|| id.clone());
                (format!("{name} · {}", vocab::hero_preset_name(p.preset, lang)), Some(id))
            }
            None if invalid => (fill(HeroText::InvalidHookHead, lang, &[]), None),
            None => (text(HeroText::Title, lang).to_owned(), None),
        };
        let apply = [("apply", vocab::deploy_action(lang))];
        let body = div()
            .id("hero-dossier-body")
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .px(u(14.))
            .py(u(10.))
            .flex()
            .flex_col()
            .gap(u(10.));
        let body = match (&player, resolved) {
            _ if invalid => body
                .child(
                    card()
                        .children([HeroText::InvalidRunning, HeroText::InvalidStart].map(|key| {
                            note(format!("• {}", fill(key, lang, &[])), tok::INK)
                        }))
                        .child(note(fill(HeroText::InvalidUnknown, lang, &[]), tok::MUTED)),
                )
                .child(
                    card()
                        .child(card_title(fill(HeroText::InvalidZipHead, lang, &apply), None))
                        .child(note(fill(HeroText::InvalidZip, lang, &apply), tok::INK)),
                ),
            (Some(p), Some(r)) => body
                .child(
                    card()
                        .child(card_title(vocab::hero_preset_name(p.preset, lang).to_owned(), None))
                        .child(note(preset_description(p.preset, lang), tok::INK))
                        .when(r.spec.salt_lock == HeroSaltLockMode::OnBallMod3, |d| {
                            let rate = r.spec.rare_prob_pct.to_string();
                            d.child(note(fill(HeroText::LockExplain, lang, &[("r", &rate)]), tok::INK))
                        })
                        .children(clutch_rare_pct(&r).map(|rz| {
                            note(fill(HeroText::ZoneExplain, lang, &[("rz", &rz.to_string())]), tok::INK)
                        })),
                )
                .child(self.render_hero_resolved(&r)),
            _ => body.child(card().child(note(text(HeroText::Sub, lang).to_owned(), tok::INK))),
        };
        dossier_frame()
            .child(
                div()
                    .flex_none()
                    .px(u(14.))
                    .py(u(10.))
                    .border_b_1()
                    .border_color(c(tok::LINE))
                    .flex()
                    .flex_col()
                    .gap(u(2.))
                    .child(div().text_size(u(15.5)).font_weight(FontWeight::BOLD).child(title))
                    .children(sub.map(|s| note(s, tok::MUTED))),
            )
            .child(body)
            .into_any_element()
    }

    fn render_hero_resolved(&self, r: &ResolvedHeroSpec) -> Div {
        let lang = self.lang;
        let spec = &r.spec;
        card()
            .bg(c(tok::SURFACE_SUBTLE))
            .child(kv(
                TuneField::Flair.label(lang),
                format!("{}–{}", spec.flair_rolled_min, spec.flair_rolled_max),
            ))
            .child(kv(TuneField::Drib.label(lang), spec.drib_rolled_floor.to_string()))
            .child(kv(TuneField::Ft.label(lang), spec.ft_rolled_floor.to_string()))
            .child(kv(TuneField::Salt.label(lang), rare_boost_name(spec.salt_lock, lang).to_owned()))
            .when(spec.salt_lock == HeroSaltLockMode::OnBallMod3, |d| {
                d.child(kv(TuneField::Rare.label(lang), format!("{}%", spec.rare_prob_pct)))
            })
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(u(4.))
                    .child(div().text_size(u(11.5)).text_color(c(tok::MUTED)).child(TuneField::Ppm.label(lang)))
                    .child(resolved_traits(r, lang)),
            )
    }
}
