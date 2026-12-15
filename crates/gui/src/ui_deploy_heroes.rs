use crate::app::{OpenModal, TunerApp};
use crate::copy_app;
use crate::deploy_text::{self, DeployText};
use crate::hero_bundle::{DeployHeroesRow, HeroActivity, HeroEditStatus, HookHeroSupport, NotScopeLimited};
use crate::hero_text::{self, HeroText};
use crate::i18n::match_scope_desc;
use crate::packager::{Fm27InstallInfo, display_plugin_rel_dir, has_bundled_plugin};
use crate::star_text::{self, StarText, star_mode_chip};
use crate::tokens::{FONT_MONO, c, tok, u};
use crate::ui_kit::{TraitTone, allm_pill, note, trait_tag};
use fm27_tuner_core::{Lang, MatchScope, vocab};
use gpui::{AnyElement, Context, CursorStyle, Div, FontWeight, IntoElement, div, prelude::*};
use std::path::Path;

const MAX_LEVER_WARNINGS: usize = 4;

impl OpenModal {
    pub(crate) fn holds_settings(self) -> bool {
        matches!(self, Self::DeployConfirm(_))
    }
}

fn heroes_file_line(row: &DeployHeroesRow, lang: Lang) -> (String, u32) {
    let plain = |key| deploy_text::fill(key, lang, &[]);
    match row {
        DeployHeroesRow::NoFolder => (plain(DeployText::HeroesNoFolder), tok::MUTED),
        DeployHeroesRow::NoFile => (plain(DeployText::HeroesAbsent), tok::MUTED),
        DeployHeroesRow::Kept { players, mode } => (
            deploy_text::fill(
                DeployText::HeroesKept,
                lang,
                &[("n", &players.to_string()), ("mode", vocab::hero_mode_name(*mode, lang))],
            ),
            tok::PRIMARY,
        ),
        DeployHeroesRow::ChangedSinceRead { .. } => (plain(DeployText::HeroesChangedRow), tok::BOOST_INK),
        DeployHeroesRow::Invalid => (plain(DeployText::HeroesInvalid), tok::ERR),
        DeployHeroesRow::ReadFailed => (plain(DeployText::HeroesReadFailed), tok::ERR),
    }
}

fn heroes_on_disk(row: &DeployHeroesRow) -> Option<DeployText> {
    match row {
        DeployHeroesRow::NoFile => Some(DeployText::NoHeroes),
        DeployHeroesRow::Kept { .. } | DeployHeroesRow::ChangedSinceRead { .. } | DeployHeroesRow::Invalid => {
            Some(DeployText::HasHeroes)
        }
        DeployHeroesRow::NoFolder | DeployHeroesRow::ReadFailed => None,
    }
}

fn edit_lines(status: HeroEditStatus, lang: Lang) -> Vec<String> {
    let activity = status.activity.map(|job| match job {
        HeroActivity::Reading => DeployText::HeroesReading,
        HeroActivity::Writing => DeployText::HeroesWriting,
    });
    [activity, status.has_draft.then_some(DeployText::HeroesDraft)]
        .into_iter()
        .flatten()
        .map(|key| deploy_text::fill(key, lang, &[]))
        .collect()
}

fn hero_warnings(hook: &HookHeroSupport, checks: &[String], writes_hook_dll: bool, lang: Lang) -> Vec<String> {
    (*hook == HookHeroSupport::Missing && !writes_hook_dll)
        .then(|| deploy_text::fill(DeployText::HookMissing, lang, &[]))
        .into_iter()
        .chain(checks.iter().cloned())
        .collect()
}

fn writes_hook_dll() -> bool {
    has_bundled_plugin()
}

fn merge_warnings(mut levers: Vec<String>, heroes: Vec<String>) -> (Vec<String>, usize) {
    let tail = levers.split_off(levers.len().min(MAX_LEVER_WARNINGS));
    levers.extend(heroes);
    let shown = levers.len();
    levers.extend(tail);
    (levers, shown)
}

fn file_row(name: &'static str, action: String, ink: u32) -> Div {
    div()
        .flex()
        .items_start()
        .gap(u(8.))
        .py(u(4.))
        .border_b_1()
        .border_color(c(tok::GRID))
        .child(
            div()
                .w(u(150.))
                .flex_none()
                .font_family(FONT_MONO)
                .text_size(u(11.))
                .line_height(u(16.))
                .text_color(c(tok::INK))
                .child(name),
        )
        .child(
            div()
                .flex_1()
                .min_w_0()
                .text_size(u(11.5))
                .line_height(u(16.))
                .text_color(c(ink))
                .when(ink != tok::MUTED, |d| d.font_weight(FontWeight::SEMIBOLD))
                .child(action),
        )
}

fn not_limited_box(scope: &NotScopeLimited, lang: Lang) -> Div {
    let star = scope
        .star
        .map(|mode| (vocab::star_flair_feature_name(lang), TraitTone::Granted, star_mode_chip(mode, lang)));
    let hero = scope.hero.map(|(mode, n)| {
        let value = deploy_text::fill(
            DeployText::AlwaysHero,
            lang,
            &[("mode", vocab::hero_mode_name(mode, lang)), ("n", &n.to_string())],
        );
        (hero_text::text(HeroText::Title, lang), TraitTone::Conditional, value)
    });
    div()
        .flex_none()
        .px(u(12.))
        .py(u(10.))
        .rounded(u(8.))
        .bg(c(tok::SURFACE))
        .border_1()
        .border_dashed()
        .border_color(c(tok::PRIMARY))
        .flex()
        .flex_col()
        .gap(u(6.))
        .child(
            div()
                .flex()
                .flex_wrap()
                .items_center()
                .gap(u(8.))
                .child(allm_pill(vocab::scope_not_limited(lang)))
                .child(note(deploy_text::text(DeployText::AlwaysNote, lang).to_owned(), tok::MUTED)),
        )
        .children([star, hero].into_iter().flatten().map(|(tag, tone, value)| {
            div()
                .flex()
                .items_center()
                .gap(u(6.))
                .text_size(u(11.5))
                .text_color(c(tok::INK))
                .child(trait_tag(tag.to_owned(), tone))
                .child(value)
        }))
}

fn match_change_notes(hero_note: String, lang: Lang) -> Div {
    let star = vocab::star_flair_feature_name(lang);
    div()
        .flex_none()
        .px(u(10.))
        .py(u(7.))
        .rounded(u(8.))
        .bg(c(tok::PRIMARY_SOFT))
        .flex()
        .flex_col()
        .gap(u(3.))
        .child(note(star_text::fill(StarText::StarMatchChangeNote, lang, &[("star", star)]), tok::PRIMARY))
        .child(note(hero_note, tok::PRIMARY))
}

pub(crate) fn scope_notes(scope: MatchScope, lang: Lang) -> Div {
    let line = |text: String, ink| div().text_size(u(11.)).line_height(u(15.5)).text_color(c(ink)).child(text);
    div()
        .flex()
        .flex_col()
        .gap(u(2.))
        .child(line(deploy_text::fill(DeployText::ScopeDescLeversOnly, lang, &[]), tok::INK))
        .child(line(match_scope_desc(scope, lang).to_owned(), tok::MUTED))
}

fn write_list_head(lang: Lang, plugin_dir: &Path) -> Div {
    div()
        .flex()
        .flex_wrap()
        .items_center()
        .gap(u(6.))
        .pb(u(2.))
        .text_size(u(12.))
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(c(tok::INK))
        .child(deploy_text::text(DeployText::WriteList, lang))
        .child(
            div()
                .font_family(FONT_MONO)
                .text_size(u(11.))
                .font_weight(FontWeight::NORMAL)
                .text_color(c(tok::MUTED))
                .child(display_plugin_rel_dir(plugin_dir)),
        )
}

impl TunerApp {
    pub(crate) fn deploy_environment(&self, info: &Fm27InstallInfo) -> String {
        let env = copy_app::deployment_environment(self.lang, info);
        match self.ws.hero.deploy.as_ref().and_then(|d| heroes_on_disk(&d.row)) {
            Some(key) => format!("{env} · {}", deploy_text::text(key, self.lang)),
            None => env,
        }
    }

    pub(crate) fn render_deploy_always(&self) -> Vec<AnyElement> {
        let deploy = self.ws.hero.deploy.as_ref();
        let scope = deploy.and_then(|d| d.not_limited(&self.config));
        let hero_note = deploy.map_or_else(
            || hero_text::fill(HeroText::MatchChangeNote, self.lang, &[]),
            |d| d.match_change_note.clone(),
        );
        scope
            .map(|scope| not_limited_box(&scope, self.lang))
            .into_iter()
            .chain([match_change_notes(hero_note, self.lang)])
            .map(IntoElement::into_any_element)
            .collect()
    }

    pub(crate) fn deploy_warnings(&self) -> (Vec<String>, usize) {
        let heroes = self.ws.hero.deploy.as_ref().map_or_else(Vec::new, |deploy| {
            hero_warnings(&deploy.hook, &deploy.warnings, writes_hook_dll(), self.lang)
        });
        merge_warnings(self.config.validate_lang(self.lang).warnings, heroes)
    }

    pub(crate) fn render_deploy_files(&self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let lang = self.lang;
        let plain = |key| deploy_text::fill(key, lang, &[]);
        let mut rows = Vec::new();
        if writes_hook_dll() {
            rows.push(file_row("FM27EngineTuner.dll", plain(DeployText::LoaderDll), tok::MUTED));
            rows.push(file_row(crate::packager::FILE_NATIVE_DLL, plain(DeployText::HookDll), tok::MUTED));
            if self.mod_status.has_panel_dll() {
                rows.push(file_row(crate::packager::FILE_PANEL_DLL, plain(DeployText::PanelDll), tok::MUTED));
            }
        }
        rows.push(file_row("levers.cfg", plain(DeployText::Levers), tok::MUTED));
        let deploy = self.ws.hero.deploy.as_ref();
        if let Some((line, ink)) = deploy.map(|d| heroes_file_line(&d.row, lang)) {
            rows.push(file_row("heroes.cfg", line, ink));
        }
        let plugin_dir = self.ws.hero.path().and_then(Path::parent).unwrap_or_else(|| Path::new(""));
        let mut out = vec![
            div()
                .flex_none()
                .flex()
                .flex_col()
                .child(write_list_head(lang, plugin_dir))
                .children(rows)
                .child(note(plain(DeployText::ApplyNotes), tok::MUTED).pt(u(4.)))
                .into_any_element(),
        ];
        if let Some(DeployHeroesRow::ChangedSinceRead { read_at }) = deploy.map(|d| &d.row) {
            out.push(self.render_heroes_changed(read_at, cx));
        }
        if deploy.is_some() {
            out.extend(
                edit_lines(self.ws.hero.edit_status(), lang)
                    .into_iter()
                    .map(|line| note(line, tok::BOOST_INK).flex_none().into_any_element()),
            );
        }
        if let Some(sianim_section) = self.render_deploy_sianim(cx) {
            out.push(sianim_section);
        }
        out
    }

    /// Confirm button text for the Deploy Confirm modal, reflecting explicit `sianim` opt-in.
    pub(crate) fn deploy_confirm_label(&self) -> &'static str {
        if self.ws.anim.deploy_opt_in() && self.ws.sianim_patch.has_any_changes() {
            crate::anim_text::text(crate::anim_text::AnimText::DeployConfirmWithSianim, self.lang)
        } else {
            crate::i18n::apply_now_label(self.lang)
        }
    }

    fn render_heroes_changed(&self, read_at: &str, cx: &mut Context<Self>) -> AnyElement {
        let desk = &self.ws.hero;
        let enabled = desk.path().is_some() && !desk.blocked();
        let reload = div()
            .id("dep-hero-reload")
            .flex_none()
            .h(u(26.))
            .px(u(10.))
            .rounded(u(7.))
            .border_1()
            .border_color(c(tok::LINE_STRONG))
            .bg(c(tok::SURFACE))
            .text_size(u(11.5))
            .text_color(c(tok::INK))
            .flex()
            .items_center()
            .gap(u(6.))
            .when(!enabled, |d| d.opacity(0.45))
            .when(enabled, |d| {
                d.cursor(CursorStyle::PointingHand)
                    .hover(|s| s.border_color(c(tok::PRIMARY)).text_color(c(tok::PRIMARY)))
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.commit_active_edit_buffer();
                        this.reload_heroes(cx);
                        cx.notify();
                    }))
            })
            .child("↻")
            .child(deploy_text::text(DeployText::ReloadHeroes, self.lang));
        div()
            .flex_none()
            .p(u(9.))
            .rounded(u(8.))
            .bg(c(tok::BOOST_SOFT))
            .border_1()
            .border_color(c(tok::BOOST))
            .flex()
            .flex_col()
            .gap(u(4.))
            .child(
                div()
                    .text_size(u(11.5))
                    .line_height(u(16.))
                    .font_weight(FontWeight::BOLD)
                    .text_color(c(tok::BOOST_INK))
                    .child(deploy_text::fill(DeployText::HeroesChanged, self.lang, &[("time", read_at)])),
            )
            .child(note(deploy_text::text(DeployText::HeroesChangedStale, self.lang).to_owned(), tok::INK))
            .child(div().flex().pt(u(2.)).child(reload))
            .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use fm27_tuner_core::HeroMode;

    #[test]
    fn only_the_deploy_confirmation_holds_settings_still() {
        for scope in [MatchScope::All, MatchScope::WatchedOnly] {
            assert!(OpenModal::DeployConfirm(scope).holds_settings());
        }
        for modal in [
            OpenModal::Profiles,
            OpenModal::Glossary,
            OpenModal::Summary,
            OpenModal::LanguagePicker,
            OpenModal::AddMixSource,
            OpenModal::ZoomPopover,
            OpenModal::HeroDiscard(None),
            OpenModal::SianimPrompt,
        ] {
            assert!(!modal.holds_settings(), "{modal:?}");
        }
    }

    #[test]
    fn every_heroes_row_names_what_apply_does_and_tints_problems() {
        let rows = [
            (DeployHeroesRow::NoFolder, tok::MUTED, None),
            (DeployHeroesRow::NoFile, tok::MUTED, Some(DeployText::NoHeroes)),
            (DeployHeroesRow::Kept { players: 6, mode: HeroMode::On }, tok::PRIMARY, Some(DeployText::HasHeroes)),
            (DeployHeroesRow::ChangedSinceRead { read_at: "12:41".into() }, tok::BOOST_INK, Some(DeployText::HasHeroes)),
            (DeployHeroesRow::Invalid, tok::ERR, Some(DeployText::HasHeroes)),
            (DeployHeroesRow::ReadFailed, tok::ERR, None),
        ];
        for lang in Lang::ALL {
            let mut lines = Vec::new();
            for (row, ink, disk) in &rows {
                let (line, tint) = heroes_file_line(row, lang);
                assert_eq!(tint, *ink, "{row:?}");
                assert_eq!(heroes_on_disk(row), *disk, "{row:?}");
                assert!(!line.is_empty() && !line.contains(['{', '}']), "{line}");
                lines.push(line);
            }
            let kept = lines[2].clone();
            assert!(kept.contains('6') && kept.contains(vocab::hero_mode_name(HeroMode::On, lang)), "{kept}");
            lines.sort();
            lines.dedup();
            assert_eq!(lines.len(), rows.len(), "{lang:?}");
        }
    }

    #[test]
    fn deploy_notes_follow_background_work_and_drafts() {
        let status = |activity, has_draft| HeroEditStatus { activity, has_draft };
        let line = |key| deploy_text::fill(key, Lang::En, &[]);
        assert!(edit_lines(status(None, false), Lang::En).is_empty());
        assert_eq!(
            edit_lines(status(Some(HeroActivity::Writing), true), Lang::En),
            [line(DeployText::HeroesWriting), line(DeployText::HeroesDraft)]
        );
        assert_eq!(
            edit_lines(status(Some(HeroActivity::Reading), false), Lang::En),
            [line(DeployText::HeroesReading)]
        );
        assert_eq!(edit_lines(status(None, true), Lang::En), [line(DeployText::HeroesDraft)]);
    }

    #[test]
    fn old_plugin_warning_shows_only_when_apply_keeps_the_old_plugin() {
        let checks = vec!["check".to_owned()];
        let missing = deploy_text::fill(DeployText::HookMissing, Lang::En, &[]);
        assert_eq!(hero_warnings(&HookHeroSupport::Missing, &checks, false, Lang::En), [missing, "check".to_owned()]);
        assert_eq!(hero_warnings(&HookHeroSupport::Missing, &checks, true, Lang::En), checks);
        for hook in [HookHeroSupport::Supported, HookHeroSupport::Unknown] {
            for writes in [false, true] {
                assert_eq!(hero_warnings(&hook, &checks, writes, Lang::En), checks, "{hook:?} {writes}");
            }
        }
        assert!(hero_warnings(&HookHeroSupport::Missing, &[], true, Lang::En).is_empty());
    }

    #[test]
    fn hero_warnings_stay_visible_however_many_lever_warnings_come_first() {
        let words = |list: &[&str]| list.iter().map(|s| (*s).to_owned()).collect::<Vec<_>>();
        let (all, shown) = merge_warnings(words(&["a", "b", "c", "d", "e", "f"]), words(&["h1", "h2"]));
        assert_eq!(all, words(&["a", "b", "c", "d", "h1", "h2", "e", "f"]));
        assert_eq!(shown, 6);
        let (few, shown) = merge_warnings(words(&["a"]), words(&["h1"]));
        assert_eq!((few, shown), (words(&["a", "h1"]), 2));
        assert_eq!(merge_warnings(Vec::new(), Vec::new()), (Vec::new(), 0));
    }
}
