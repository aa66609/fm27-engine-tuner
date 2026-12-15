//! Left rail (`276px`) for the Official Animation Library workspace (`Ctrl+5`).

use crate::anim_desk::SEARCH_DEBOUNCE_MS;
use crate::anim_text::{self, AnimText, fmt_thousands};
use crate::app::{EditState, EditTarget, TunerApp};
use crate::stage25d::{IconKind, icon_canvas, icon_equalizer_animated};
use crate::tokens::{FONT_MONO, c, tok, u};
use crate::ui_kit::tier_badge;
use crate::ui_ws_switch::{rail_context_head, rail_frame_w};
use fm27_sandbox::patch::hidden_patch_spec;
use fm27_sandbox::sianim::{AnimBankId, AnimCategoryId, AnimGender};
use gpui::{
    AnyElement, Bounds, Context, CursorStyle, Div, FontWeight, IntoElement, Pixels, SharedString,
    Stateful, div, prelude::*, uniform_list,
};
use std::cell::Cell;
use std::time::Duration;

pub(crate) fn clear_anim_search_editor(editing: &mut Option<EditState>, bounds: &Cell<Option<Bounds<Pixels>>>) -> bool {
    if editing.take_if(|e| e.target == EditTarget::AnimSearch).is_some() {
        bounds.set(None);
        true
    } else {
        false
    }
}

fn filter_pill(id: SharedString, label: String, active: bool) -> Stateful<Div> {
    div()
        .id(id).flex_none().h(u(22.)).px(u(7.)).rounded(u(999.))
        .flex().items_center().text_size(u(10.5)).font_weight(FontWeight::SEMIBOLD)
        .whitespace_nowrap().cursor(CursorStyle::PointingHand)
        .when(active, |d| d.bg(c(tok::PRIMARY)).text_color(c(tok::PRIMARY_INK)))
        .when(!active, |d| {
            d.bg(c(tok::SURFACE)).border_1().border_color(c(tok::LINE)).text_color(c(tok::MUTED))
                .hover(|s| s.border_color(c(tok::PRIMARY)).text_color(c(tok::INK)))
        })
        .child(label)
}

fn footer_nav_btn(id: &'static str, label: String, enabled: bool) -> Stateful<Div> {
    div()
        .id(id).flex_none().h(u(24.)).px(u(8.)).rounded(u(6.))
        .border_1().border_color(c(tok::LINE_STRONG)).bg(c(tok::SURFACE))
        .text_size(u(11.)).font_weight(FontWeight::MEDIUM).text_color(c(tok::INK))
        .flex().items_center().gap(u(4.))
        .when(!enabled, |d| d.opacity(0.45))
        .when(enabled, |d| {
            d.cursor(CursorStyle::PointingHand)
                .hover(|s| s.border_color(c(tok::PRIMARY)).text_color(c(tok::PRIMARY)))
        })
        .child(label)
}

impl TunerApp {
    /// Clears any active Animation Library search editor and resets all Animation Library filters.
    pub(crate) fn clear_anim_filters(&mut self) {
        clear_anim_search_editor(&mut self.editing, &self.active_edit_bounds);
        self.ws.anim.clear_filters();
    }

    /// Updates the Animation Library IME search input with an 80ms filter debounce.
    pub(crate) fn sync_anim_search(&mut self, query: &str, cx: &mut Context<Self>) {
        let gen_id = self.ws.anim.bump_search_gen(query);
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(Duration::from_millis(SEARCH_DEBOUNCE_MS)).await;
            let _ = this.update(cx, |app, cx| {
                if app.ws.anim.apply_search_if_current(gen_id) {
                    cx.notify();
                }
            });
        })
        .detach();
    }

    /// Renders the `276px` Animation Library left rail.
    pub(crate) fn render_anim_rail(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let lang = self.lang;
        rail_frame_w(276.)
            .child(rail_context_head(
                anim_text::text(AnimText::RailTitle, lang),
                anim_text::text(AnimText::RailSub, lang),
            ))
            .child(self.render_anim_search_box(cx))
            .child(self.render_anim_category_pills(cx))
            .child(self.render_anim_filter_row(cx))
            .child(self.render_anim_clip_list(cx))
            .child(self.render_anim_rail_footer(cx))
            .into_any_element()
    }

    fn render_anim_search_box(&self, cx: &mut Context<Self>) -> AnyElement {
        let active = self.editing.as_ref().is_some_and(|e| e.target == EditTarget::AnimSearch);
        let display = self.active_input_text(EditTarget::AnimSearch, &self.ws.anim.search_query);
        let empty = display.is_empty();
        let placeholder = anim_text::text(AnimText::SearchPlaceholder, self.lang);
        let shown = match (empty, active) {
            (true, true) => format!("| {placeholder}"),
            (true, false) => placeholder.to_owned(),
            (false, true) => format!("{display}|"),
            (false, false) => display.clone(),
        };
        let ime = active.then(|| self.render_ime_layer(cx));
        div()
            .flex_none().px(u(10.)).pt(u(6.)).pb(u(4.))
            .child(
                div()
                    .id("anim-search-box").relative().w_full().h(u(30.)).px(u(8.)).rounded(u(7.))
                    .bg(c(tok::SURFACE)).border_1().border_color(c(if active { tok::PRIMARY } else { tok::LINE_STRONG }))
                    .flex().items_center().gap(u(6.)).cursor(CursorStyle::IBeam)
                    .on_click(cx.listener(|this, _, window, cx| this.begin_edit(EditTarget::AnimSearch, window, cx)))
                    .child(icon_canvas(IconKind::IconSearch, 12., tok::MUTED))
                    .child(
                        div().flex_1().min_w_0().overflow_hidden().whitespace_nowrap()
                            .text_size(u(11.5)).text_color(c(if empty { tok::MUTED } else { tok::INK }))
                            .child(shown),
                    )
                    .when(!empty, |d| {
                        d.child(
                            div().id("anim-search-clear").flex_none().px(u(4.)).text_size(u(11.))
                                .text_color(c(tok::MUTED)).hover(|s| s.text_color(c(tok::INK)))
                                .cursor(CursorStyle::PointingHand)
                                .on_click(cx.listener(|this, _, _, cx| {
                                    cx.stop_propagation();
                                    clear_anim_search_editor(&mut this.editing, &this.active_edit_bounds);
                                    let g = this.ws.anim.bump_search_gen("");
                                    let _ = this.ws.anim.apply_search_if_current(g);
                                    cx.notify();
                                }))
                                .child("✕"),
                        )
                    })
                    .children(ime),
            )
            .into_any_element()
    }

    fn render_anim_category_pills(&self, cx: &mut Context<Self>) -> AnyElement {
        let lang = self.lang;
        let cur = self.ws.anim.category;
        let all_pill = filter_pill("anim-cat-all".into(), anim_text::text(AnimText::CatAll, lang).to_owned(), cur.is_none())
            .on_click(cx.listener(|this, _, _, cx| { this.ws.anim.set_category(None); cx.notify(); }));
        let cat_pills = AnimCategoryId::ALL.into_iter().map(|cat| {
            filter_pill(SharedString::from(format!("anim-cat-{}", cat.as_str())), cat.label(lang).to_owned(), cur == Some(cat))
                .on_click(cx.listener(move |this, _, _, cx| { this.ws.anim.set_category(Some(cat)); cx.notify(); }))
        });
        div().flex_none().px(u(10.)).py(u(4.)).flex().flex_wrap().gap(u(4.)).child(all_pill).children(cat_pills).into_any_element()
    }

    fn render_anim_filter_row(&self, cx: &mut Context<Self>) -> AnyElement {
        let lang = self.lang;
        let gender_idx = match self.ws.anim.gender {
            Some(AnimGender::Male) => 1,
            Some(AnimGender::Female) => 2,
            _ => 0,
        };
        let labels = [
            SharedString::from(anim_text::text(AnimText::GenderAll, lang)),
            SharedString::from(anim_text::text(AnimText::GenderMale, lang)),
            SharedString::from(anim_text::text(AnimText::GenderFemale, lang)),
        ];
        let hidden_on = self.ws.anim.hidden_only;
        let gender_seg = self.render_seg_control("anim-gender", &labels, gender_idx, 24., |this, idx, _, cx| {
            let next = match idx { 1 => Some(AnimGender::Male), 2 => Some(AnimGender::Female), _ => None };
            this.ws.anim.set_gender(next);
            cx.notify();
        }, cx);
        let hidden_btn = div()
            .id("anim-hidden-toggle").flex_none().h(u(24.)).px(u(8.)).rounded(u(7.))
            .flex().items_center().text_size(u(10.5)).font_weight(FontWeight::SEMIBOLD)
            .whitespace_nowrap().cursor(CursorStyle::PointingHand)
            .when(hidden_on, |d| d.bg(c(tok::TOAST_BG)).text_color(c(tok::GOLD)))
            .when(!hidden_on, |d| {
                d.bg(c(tok::SURFACE)).border_1().border_color(c(tok::LINE_STRONG))
                    .text_color(c(tok::MUTED)).hover(|s| s.border_color(c(tok::PRIMARY)).text_color(c(tok::INK)))
            })
            .on_click(cx.listener(|this, _, _, cx| { this.ws.anim.toggle_hidden_only(); cx.notify(); }))
            .child(anim_text::text(AnimText::OnlyHidden, lang));

        div()
            .flex_none().px(u(10.)).pb(u(6.)).border_b_1().border_color(c(tok::LINE))
            .flex().items_center().gap(u(6.))
            .child(div().flex_1().min_w_0().child(gender_seg))
            .child(hidden_btn)
            .into_any_element()
    }

    fn render_anim_clip_list(&self, cx: &mut Context<Self>) -> AnyElement {
        let count = self.ws.anim.filtered_keys.len();
        if count == 0 {
            let loaded = self.ws.anim.is_loaded();
            return div()
                .flex_1().min_h_0().p(u(16.)).flex().flex_col().items_center().justify_center().gap(u(8.))
                .when(loaded, |d| {
                    d.child(div().text_size(u(11.5)).text_color(c(tok::MUTED)).text_center().child(anim_text::text(AnimText::NoMatches, self.lang)))
                        .child(
                            footer_nav_btn("anim-clear-filters", anim_text::text(AnimText::ClearFilters, self.lang).to_owned(), true)
                                .on_click(cx.listener(|this, _, _, cx| { this.clear_anim_filters(); cx.notify(); })),
                        )
                })
                .into_any_element();
        }
        let list = uniform_list("anim-clip-list", count, cx.processor(|this, range: std::ops::Range<usize>, _window, cx| {
            let lang = this.lang;
            let (selected_key, playing, phase) = (this.ws.anim.selected_key.as_deref(), this.ws.anim.play.playing, this.ws.anim.play.anim_clock_sec);
            let Some(cat) = this.ws.anim.catalog() else { return Vec::new(); };
            range.filter_map(|ix| {
                let key = this.ws.anim.filtered_keys.get(ix)?;
                let meta = cat.clip_meta(key)?;
                let selected = selected_key == Some(key.as_str());
                let unlock_spec = (meta.bank == AnimBankId::Pack).then(|| hidden_patch_spec(meta.id as u32)).flatten();
                let unlocked = unlock_spec.is_some_and(|s| this.ws.sianim_patch.is_hidden_enabled(s.id));
                let id_tag = if meta.bank == AnimBankId::Pack { format!("#{}", meta.id) } else { meta.bank.as_str().to_owned() };
                let sub = format!("{id_tag} · {:.2}s · {}f", meta.duration_sec, meta.frames);
                let key_click = key.clone();
                Some(
                    div()
                        .id(SharedString::from(format!("anim-row-{ix}")))
                        .w_full().h(u(44.)).border_b_1().border_color(c(tok::GRID))
                        .bg(c(if selected { tok::PRIMARY_SOFT } else { tok::SURFACE }))
                        .when(!selected, |d| d.hover(|s| s.bg(c(tok::SURFACE_SUBTLE))))
                        .flex().cursor(CursorStyle::PointingHand)
                        .on_click(cx.listener(move |app, _, _, cx| { app.ws.anim.select_clip_key(&key_click, true); cx.notify(); }))
                        .child(div().w(u(3.)).flex_none().when(selected, |d| d.bg(c(tok::PRIMARY))))
                        .child(
                            div().flex_1().min_w_0().px(u(8.)).py(u(4.)).flex().flex_col().justify_center().gap(u(2.))
                                .child(
                                    div().flex().items_center().justify_between().gap(u(4.))
                                        .child(
                                            div().flex_1().min_w_0().flex().items_center().gap(u(4.))
                                                .when(selected, |d| d.child(if playing {
                                                    icon_equalizer_animated(11., tok::PRIMARY, phase)
                                                } else {
                                                    icon_canvas(IconKind::IconPlay, 10., tok::PRIMARY)
                                                }))
                                                .child(
                                                    div().flex_1().min_w_0().truncate().text_size(u(11.5))
                                                        .font_weight(if selected { FontWeight::SEMIBOLD } else { FontWeight::MEDIUM })
                                                        .text_color(c(if selected { tok::PRIMARY } else { tok::INK }))
                                                        .child(meta.label(lang).to_owned()),
                                                ),
                                        )
                                        .child(tier_badge(meta.tier, lang)),
                                )
                                .child(
                                    div().flex().items_center().justify_between().gap(u(4.))
                                        .child(div().font_family(FONT_MONO).text_size(u(10.)).text_color(c(tok::MUTED)).truncate().child(sub))
                                        .when(unlock_spec.is_some(), |d| {
                                            let (bg, fg, tag) = if !meta.is_hidden {
                                                (tok::PRIMARY, tok::PRIMARY_INK, AnimText::UnlockedDiskTag)
                                            } else if unlocked {
                                                (tok::PRIMARY, tok::PRIMARY_INK, AnimText::UnlockableTag)
                                            } else {
                                                (tok::ROLL_SOFT, tok::ROLL_INK, AnimText::UnlockableTag)
                                            };
                                            d.child(
                                                div().flex_none().px(u(5.)).rounded(u(4.)).bg(c(bg)).text_size(u(9.5))
                                                    .font_weight(FontWeight::SEMIBOLD).text_color(c(fg))
                                                    .child(anim_text::text(tag, lang)),
                                            )
                                        }),
                                ),
                        ),
                )
            }).collect()
        }))
        .track_scroll(self.ws.anim.list_scroll.clone())
        .flex_1()
        .w_full();
        div().flex_1().min_h_0().w_full().flex().flex_col().overflow_hidden().child(list).into_any_element()
    }

    fn render_anim_rail_footer(&self, cx: &mut Context<Self>) -> AnyElement {
        let total = self.ws.anim.filtered_keys.len();
        let enabled = total > 1;
        let counter = match self.ws.anim.selected_index() {
            Some(idx) if total > 0 => format!("{} / {}", fmt_thousands(idx + 1), fmt_thousands(total)),
            _ => format!("0 / {}", fmt_thousands(total)),
        };
        div()
            .flex_none().h(u(36.)).px(u(10.)).bg(c(tok::RAIL)).border_t_1().border_color(c(tok::LINE))
            .flex().items_center().justify_between().gap(u(6.))
            .child(
                footer_nav_btn("anim-prev-clip", format!("‹ {}", anim_text::text(AnimText::PrevClip, self.lang)), enabled)
                    .when(enabled, |d| d.on_click(cx.listener(|this, _, _, cx| { this.ws.anim.step_clip(-1); cx.notify(); }))),
            )
            .child(div().font_family(FONT_MONO).text_size(u(10.5)).font_weight(FontWeight::SEMIBOLD).text_color(c(tok::MUTED)).child(counter))
            .child(
                footer_nav_btn("anim-next-clip", format!("{} ›", anim_text::text(AnimText::NextClip, self.lang)), enabled)
                    .when(enabled, |d| d.on_click(cx.listener(|this, _, _, cx| { this.ws.anim.step_clip(1); cx.notify(); }))),
            )
            .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui::{point, px, size};

    #[test]
    fn clear_anim_search_editor_only_clears_anim_search_target() {
        let bounds = Cell::new(Some(Bounds::new(point(px(1.), px(2.)), size(px(100.), px(24.)))));
        let mut ed = Some(EditState::new(EditTarget::AnimSearch, "rabona".into()));
        assert!(clear_anim_search_editor(&mut ed, &bounds));
        assert!(ed.is_none() && bounds.get().is_none());

        bounds.set(Some(Bounds::new(point(px(1.), px(2.)), size(px(100.), px(24.)))));
        let mut other = Some(EditState::new(EditTarget::SandboxSeed, "42".into()));
        assert!(!clear_anim_search_editor(&mut other, &bounds));
        assert!(other.is_some() && bounds.get().is_some());
    }
}
