use crate::app::TunerApp;
use crate::export_gate::{export_report, star_warnings};
use crate::star_desk::{ModeSelection, mode_selection, set_mode};
use crate::star_text::{StarText, fill, star_mode_chip, text};
use crate::tokens::{FONT_MONO, c, tok, u};
use crate::ui_kit::{allm_pill, error_summary_box, topbar_pill};
use crate::ui_sianim_prompt::SianimPromptTrigger;
use crate::ui_ws_switch::{bench_frame, rail_context_head, rail_frame};
use fm27_tuner_core::vocab::{STAR_FLAIR_UI_MODES, star_tier_name};
use fm27_tuner_core::{StarFlairMode, StarTier};
use gpui::{AnyElement, Context, FontWeight, IntoElement, SharedString, div, prelude::*};

const MODE_TEXT: [(StarText, StarText); 3] = [
    (StarText::StarModeOff, StarText::StarModeOffDesc),
    (StarText::StarModeVanilla, StarText::StarModeVanillaDesc),
    (StarText::StarModeBeyond, StarText::StarModeBeyondDesc),
];

impl TunerApp {
    fn pick_star_mode(&mut self, mode: StarFlairMode, cx: &mut Context<Self>) {
        self.commit_active_edit_buffer();
        let prev_mode = self.config.star_flair.mode;
        if prev_mode != mode {
            self.push_undo();
            set_mode(&mut self.config.star_flair, mode);
            if prev_mode == StarFlairMode::Off && mode != StarFlairMode::Off {
                self.maybe_open_sianim_prompt(SianimPromptTrigger::StarMode, cx);
            }
        }
    }

    fn reset_star_tiers(&mut self) {
        self.commit_active_edit_buffer();
        let mut sf = self.config.star_flair.clone();
        if self.ws.star.reset_tiers(&mut sf) {
            self.push_undo();
            self.config.star_flair = sf;
        }
    }

    pub(crate) fn render_star_rail(&self, cx: &mut Context<Self>) -> AnyElement {
        let selection = mode_selection(self.config.star_flair.mode);
        let options = STAR_FLAIR_UI_MODES.into_iter().zip(MODE_TEXT).map(|(mode, (title, desc))| {
            self.render_opt_row(
                SharedString::from(format!("star-mode-{mode:?}")),
                text(title, self.lang),
                text(desc, self.lang),
                selection == ModeSelection::Ui(mode),
                move |this, _, _, cx| {
                    this.pick_star_mode(mode, cx);
                    cx.notify();
                },
                cx,
            )
        });
        let options: Vec<AnyElement> = options.collect();
        rail_frame()
            .child(rail_context_head(
                text(StarText::StarTitle, self.lang),
                star_mode_chip(self.config.star_flair.mode, self.lang),
            ))
            .child(
                div()
                    .flex_none()
                    .px(u(12.))
                    .py(u(4.))
                    .flex()
                    .justify_between()
                    .items_baseline()
                    .text_size(u(11.))
                    .child(
                        div()
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(text(StarText::StarModeLabel, self.lang)),
                    )
                    .child(div().font_family(FONT_MONO).text_color(c(tok::MUTED)).child("star_flair_mode")),
            )
            .child(
                div()
                    .id("star-mode-list")
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .px(u(8.))
                    .flex()
                    .flex_col()
                    .gap(u(4.))
                    .children(options)
                    .when(selection == ModeSelection::ConfigOnly, |d| {
                        d.child(
                            div()
                                .px(u(8.))
                                .flex()
                                .flex_col()
                                .gap(u(2.))
                                .text_size(u(10.5))
                                .line_height(u(15.))
                                .child(div().text_color(c(tok::WARN)).child(star_mode_chip(self.config.star_flair.mode, self.lang)))
                                .child(div().text_color(c(tok::MUTED)).child(text(StarText::ModeVariantNote, self.lang))),
                        )
                    }),
            )
            .child(
                div()
                    .flex_none()
                    .px(u(12.))
                    .pt(u(10.))
                    .pb(u(12.))
                    .border_t_1()
                    .border_color(c(tok::LINE))
                    .flex()
                    .flex_col()
                    .items_start()
                    .gap(u(6.))
                    .child(allm_pill(text(StarText::AppliesAllMatches, self.lang)))
                    .children(
                        [StarText::AppliesAllNote, StarText::StarOpponents, StarText::StarExclusions]
                            .map(|key| text(key, self.lang).to_owned())
                            .into_iter()
                            .chain([fill(
                                StarText::StarMatchChangeNote,
                                self.lang,
                                &[("star", text(StarText::StarTitle, self.lang))],
                            )])
                            .map(|line| div().text_size(u(11.)).line_height(u(16.)).text_color(c(tok::MUTED)).child(line)),
                    ),
            )
            .into_any_element()
    }

    pub(crate) fn render_star_bench(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let report = export_report(&self.config, &self.ws.star, self.lang);
        let draft_count = self.ws.star.draft_errors(&self.config.star_flair).len();
        let head_key = if draft_count == report.errors.len() {
            StarText::StarDraftErrHead
        } else {
            StarText::StarErrorsHead
        };
        let error_head = fill(head_key, self.lang, &[("n", &report.errors.len().to_string())]);
        let has_errors = report.has_errors();
        let warnings = star_warnings(&self.config, self.lang);
        let tiers = [StarTier::T3, StarTier::T2, StarTier::T1].map(|t| star_tier_name(t, self.lang).unwrap_or_default());
        bench_frame()
            .child(self.render_star_topbar(cx))
            .child(
                div()
                    .flex_none()
                    .flex()
                    .flex_col()
                    .gap(u(2.))
                    .child(
                        div()
                            .text_size(u(21.))
                            .line_height(u(26.))
                            .font_weight(FontWeight::BOLD)
                            .child(text(StarText::StarTitle, self.lang)),
                    )
                    .child(
                        div()
                            .text_size(u(12.))
                            .text_color(c(tok::MUTED))
                            .child(fill(
                                StarText::StarSub,
                                self.lang,
                                &[("three", tiers[0]), ("two", tiers[1]), ("one", tiers[2])],
                            )),
                    ),
            )
            .child(
                div()
                    .id("star-bench-scroll")
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .flex()
                    .flex_col()
                    .gap(u(8.))
                    .when(has_errors, |d| d.child(error_summary_box(error_head, report.errors)))
                    .child(self.render_star_table(cx))
                    .when(!warnings.is_empty(), |d| d.child(self.render_validation_warnings_box(&warnings, 4))),
            )
            .into_any_element()
    }

    fn render_star_topbar(&self, cx: &mut Context<Self>) -> AnyElement {
        div()
            .flex_none()
            .flex()
            .flex_wrap()
            .items_center()
            .gap(u(6.))
            .min_h(u(28.))
            .child(
                div()
                    .h(u(24.))
                    .px(u(9.))
                    .rounded(u(999.))
                    .bg(c(tok::ROLL_SOFT))
                    .text_color(c(tok::ROLL_INK))
                    .text_size(u(11.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .whitespace_nowrap()
                    .flex()
                    .items_center()
                    .gap(u(4.))
                    .child("✦")
                    .child(star_mode_chip(self.config.star_flair.mode, self.lang)),
            )
            .child(div().flex_1())
            .child(self.render_profiles_pill(cx))
            .child(self.render_summary_pill(cx))
            .child(
                topbar_pill("tb-star-reset", false, false)
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.reset_star_tiers();
                        cx.notify();
                    }))
                    .child(div().text_color(c(tok::MUTED)).child("↺"))
                    .child(text(StarText::StarReset, self.lang)),
            )
            .into_any_element()
    }
}
