use crate::anim_desk::CatalogLoadState;
use crate::anim_text::{self, AnimText, fmt_thousands};
use crate::app::{EditTarget, TunerApp};
use crate::stage25d::{IconKind, icon_canvas};
use crate::stage_text::{StageText, stext};
use crate::tokens::{FONT_MONO, c, ca, floating_shadow_scaled, rem_scale, tok, u};
use crate::ui_anim_rail::clear_anim_search_editor;
use fm27_sandbox::sianim::{AnimCategoryId, AnimGender};
use gpui::{
    AnyElement, Context, CursorStyle, Div, FontWeight, PathBuilder, SharedString, Stateful,
    Window, canvas, div, point, prelude::*, px,
};

pub(crate) fn anim_glass(id: &'static str, window: &Window) -> Stateful<Div> {
    div().id(id).occlude().flex().rounded(u(14.)).bg(ca(tok::GLASS_STRONG_A))
        .border_1().border_color(ca(tok::GLASS_BORDER_A)).text_color(c(tok::INK))
        .shadow(floating_shadow_scaled(rem_scale(window)))
}

pub(crate) fn anim_island(id: &'static str, window: &Window, collapsed: bool) -> Stateful<Div> {
    let height = (f32::from(window.viewport_size().height) / rem_scale(window) - 256.).max(160.);
    anim_glass(id, window).absolute().top(u(14.)).max_w(u(340.))
        .when(collapsed, |d| d.rounded(u(999.)).h(u(36.)).px(u(12.)).gap(u(8.))
            .items_center().text_size(u(12.)).whitespace_nowrap().cursor(CursorStyle::PointingHand)
            .hover(|s| s.border_color(c(tok::LINE_STRONG))))
        .when(!collapsed, |d| d.w(u(340.)).max_h(u(height)).flex_col().overflow_hidden())
}

pub(crate) fn chevron_up() -> AnyElement {
    canvas(|_, _, _| (), |b, _, window, _| {
        let pt = |x: f32, y: f32| point(b.origin.x + b.size.width * x, b.origin.y + b.size.height * y);
        let mut path = PathBuilder::stroke(px(1.6 * rem_scale(window)));
        path.add_polygon(&[pt(0.18, 0.66), pt(0.5, 0.34), pt(0.82, 0.66)], false);
        if let Ok(p) = path.build() { window.paint_path(p, c(tok::MUTED)); }
    }).size(u(14.)).into_any_element()
}

pub(crate) fn island_header(id: &'static str, icon: IconKind, title: String) -> Stateful<Div> {
    div().id(id).flex_none().h(u(40.)).pl(u(14.)).pr(u(12.)).border_b_1().border_color(c(tok::LINE))
        .flex().items_center().gap(u(7.)).cursor(CursorStyle::PointingHand).hover(|s| s.bg(c(tok::FILL)))
        .child(icon_canvas(icon, 15., tok::MUTED))
        .child(div().flex_1().truncate().text_size(u(13.)).font_weight(FontWeight::BOLD).child(title))
        .child(chevron_up())
}

pub(crate) fn anim_switch(on: bool, accent: u32) -> Div {
    div().flex_none().w(u(26.)).h(u(15.)).rounded(u(99.)).p(u(2.)).flex().items_center()
        .bg(c(if on { accent } else { tok::LINE_STRONG })).when(on, |d| d.justify_end())
        .child(div().size(u(11.)).rounded(u(99.)).bg(c(tok::SURFACE)))
}

pub(crate) fn anim_button(id: &'static str) -> Stateful<Div> {
    div().id(id).flex_none().h(u(32.)).px(u(10.)).rounded(u(999.)).flex().items_center()
        .justify_center().gap(u(6.)).text_size(u(12.)).font_weight(FontWeight::SEMIBOLD)
        .whitespace_nowrap().cursor(CursorStyle::PointingHand)
}

impl TunerApp {
    pub(crate) fn render_anim_free_workspace(&mut self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        self.ws.stage3d.borrow_mut().retain_only_slots(&["anim-solo-stage"], window);
        if self.ws.anim.load_state == CatalogLoadState::Idle { self.start_anim_catalog_load(cx); }
        else { self.ensure_stage3d_load(false, cx); }
        let root = div().flex_1().min_h_0().w_full().bg(c(tok::BG)).flex().flex_col().overflow_hidden();
        if !self.ws.anim.is_loaded() {
            self.ws.stage3d.borrow_mut().drop_slot_image("anim-solo-stage", window);
            let scanning = self.ws.anim.is_scanning();
            return root.child(self.render_free_stage_top_bar(window, cx))
                .child(div().flex_1().min_h_0().flex().child(self.render_anim_empty_card(scanning, cx)))
                .into_any_element();
        }
        if self.ws.anim.studio.theater.mode { return self.render_anim_theater(window, cx); }
        let (stage, clip) = self.anim_stage_content(window, cx);
        let field = div().relative().flex_1().min_h_0().w_full().overflow_hidden()
            .child(div().size_full().flex().child(stage));
        if self.ws.anim.studio.theater.studio_fullscreen {
            return root.child(field.child(self.anim_fullscreen_bar(window, cx))).into_any_element();
        }
        root.child(self.render_free_stage_top_bar(window, cx))
            .child(field.child(self.render_anim_finder_island(window, cx))
                .child(self.render_anim_dossier_island(clip.as_deref(), window, cx))
                .child(self.render_anim_filmstrip_dock(clip.as_deref(), window, cx)))
            .into_any_element()
    }

    fn anim_fullscreen_bar(&self, window: &Window, cx: &mut Context<Self>) -> Div {
        let name = self.ws.anim.selected_meta().map(|m| format!("{}  {}", crate::ui_anim_dossier_island::display_clip_id(m), m.label(self.lang)));
        let bar = anim_glass("ml-fs-bar", window).p(u(4.)).rounded(u(999.)).items_center().gap(u(6.))
            .child(self.anim_play_button(32., cx))
            .child(div().max_w(u(400.)).truncate().px(u(6.)).text_size(u(12.)).children(name))
            .child(anim_button("ml-fs-theater").hover(|s| s.bg(c(tok::FILL))).child(icon_canvas(IconKind::IconTheater, 15., tok::INK))
                .child(format!("{} (T)", stext(StageText::TheaterBtn, self.lang)))
                .on_click(cx.listener(|this, _, window, cx| { this.toggle_stage_theater(window); cx.notify(); })))
            .child(anim_button("ml-fs-exit").hover(|s| s.bg(c(tok::FILL))).child(icon_canvas(IconKind::IconExitFullscreen, 15., tok::INK))
                .child(format!("{} (Esc)", stext(StageText::ExitFullscreenBtn, self.lang)))
                .on_click(cx.listener(|this, _, window, cx| { this.exit_anim_presentation(window); cx.notify(); })));
        div().absolute().bottom(u(18.)).left_0().right_0().flex().justify_center().child(bar)
    }

    pub(crate) fn anim_clear_link(&self, id: &'static str, cx: &mut Context<Self>) -> Stateful<Div> {
        div().id(id).flex_none().text_size(u(11.)).font_weight(FontWeight::BOLD).text_color(c(tok::PRIMARY))
            .cursor(CursorStyle::PointingHand).hover(|s| s.text_color(c(tok::PRIMARY_HOVER)).underline())
            .on_click(cx.listener(|this, _, _, cx| {
                this.ws.anim.studio.filmstrip_page = 0;
                this.clear_anim_filters();
                cx.notify();
            })).child(stext(StageText::ClearFilters, self.lang))
    }

    fn anim_filter_summary(&self) -> Option<String> {
        let desk = &self.ws.anim;
        let mut parts = Vec::new();
        if let Some(category) = desk.category { parts.push(category.label(self.lang)); }
        if desk.studio.only_unlockable_7 { parts.push(stext(StageText::OnlyVault7, self.lang)); }
        if desk.hidden_only { parts.push(anim_text::text(AnimText::OnlyHidden, self.lang)); }
        if let Some(gender) = desk.gender {
            let key = if gender.is_female() { AnimText::GenderFemale } else { AnimText::GenderMale };
            parts.push(anim_text::text(key, self.lang));
        }
        let query = desk.search_query.trim();
        if !query.is_empty() { parts.push(query); }
        (!parts.is_empty()).then(|| parts.join(" · "))
    }

    fn render_anim_finder_island(&self, window: &Window, cx: &mut Context<Self>) -> AnyElement {
        let desk = &self.ws.anim;
        let count = fmt_thousands(desk.filtered_keys.len());
        let total = fmt_thousands(desk.total_clip_count());
        let summary = self.anim_filter_summary();
        let filtered = summary.is_some();
        let summary = summary.unwrap_or_else(|| anim_text::text(AnimText::CatAll, self.lang).to_owned());
        if desk.studio.finder_collapsed {
            return anim_island("ml-finder-pill", window, true).left(u(14.))
                .on_click(cx.listener(|this, _, _, cx| { this.ws.anim.studio.finder_collapsed = false; cx.notify(); }))
                .child(icon_canvas(IconKind::IconSearch, 15., tok::PRIMARY))
                .child(div().min_w_0().truncate().child(summary))
                .child(div().flex_none().font_family(FONT_MONO).child(count))
                .child(icon_canvas(IconKind::IconChevronDown, 14., tok::MUTED)).into_any_element();
        }
        let title = self.t("搜尋與分類", "搜索与分类", "Search & categories", "검색 및 분류", "検索と分類");
        let header = island_header("ml-finder-min", IconKind::IconSearch, format!("{title}   ·   {total}"))
            .on_click(cx.listener(|this, _, _, cx| {
                clear_anim_search_editor(&mut this.editing, &this.active_edit_bounds);
                this.ws.anim.studio.finder_collapsed = true;
                cx.notify();
            }));
        let tally = div().flex().items_center().gap(u(7.)).text_size(u(11.)).text_color(c(tok::MUTED))
            .child(div().flex_none().font_family(FONT_MONO).text_color(c(tok::INK)).child(format!("{count} / {total}")))
            .child(div().flex_1().min_w_0().truncate().child(summary))
            .when(filtered, |d| d.child(self.anim_clear_link("ml-clear-filters", cx)));
        let body = div().flex_none().p(u(12.)).flex().flex_col().gap(u(10.))
            .child(self.anim_finder_search(cx)).child(self.anim_category_pills(cx))
            .child(self.anim_gender_vault(cx)).child(tally);
        anim_island("ml-finder-island", window, false).left(u(14.)).child(header)
            .child(div().id("ml-finder-scroll").min_h_0().overflow_y_scroll().child(body)).into_any_element()
    }

    fn anim_finder_search(&self, cx: &mut Context<Self>) -> Stateful<Div> {
        let active = self.editing.as_ref().is_some_and(|e| e.target == EditTarget::AnimSearch);
        let display = self.active_input_text(EditTarget::AnimSearch, &self.ws.anim.search_query);
        let empty = display.is_empty();
        let placeholder = anim_text::text(AnimText::SearchPlaceholder, self.lang);
        let shown = match (empty, active) {
            (true, true) => format!("| {placeholder}"),
            (true, false) => placeholder.to_owned(),
            (false, true) => format!("{display}|"),
            (false, false) => display,
        };
        div().id("ml-search-box").relative().w_full().h(u(36.)).px(u(10.)).rounded(u(8.))
            .bg(c(tok::SURFACE)).border_1().border_color(c(if active { tok::PRIMARY } else { tok::LINE_STRONG }))
            .flex().items_center().gap(u(8.)).cursor(CursorStyle::IBeam)
            .on_click(cx.listener(|this, _, window, cx| this.begin_edit(EditTarget::AnimSearch, window, cx)))
            .when(active, |d| d.on_mouse_down_out(cx.listener(|this, _, _, cx| {
                this.commit_active_edit_buffer();
                cx.notify();
            })))
            .child(icon_canvas(IconKind::IconSearch, 16., tok::MUTED))
            .child(div().flex_1().min_w_0().truncate().text_size(u(12.)).text_color(c(if empty { tok::SUBTLE } else { tok::INK })).child(shown))
            .when(empty && !active, |d| d.child(div().px(u(5.)).py(u(1.)).border_1().border_color(c(tok::LINE_STRONG))
                .rounded(u(4.)).font_family(FONT_MONO).text_size(u(11.)).text_color(c(tok::SUBTLE)).child("/")))
            .when(!empty, |d| d.child(div().id("ml-search-clr").px(u(4.)).text_size(u(16.)).cursor(CursorStyle::PointingHand)
                .on_click(cx.listener(|this, _, _, cx| {
                    cx.stop_propagation();
                    clear_anim_search_editor(&mut this.editing, &this.active_edit_bounds);
                    let generation = this.ws.anim.bump_search_gen("");
                    this.ws.anim.studio.filmstrip_page = 0;
                    this.ws.anim.apply_search_if_current(generation);
                    cx.notify();
                })).child("×")))
            .children(active.then(|| self.render_ime_layer(cx)))
    }

    fn anim_category_pills(&self, cx: &mut Context<Self>) -> Div {
        let desk = &self.ws.anim;
        let categories = std::iter::once(None).chain(AnimCategoryId::ALL.map(Some));
        let pills = categories.map(|category| {
            let index = category.map_or(0, |cat| cat as usize + 1);
            let count = fmt_thousands(desk.category_counts[index]);
            let name = category.map_or(anim_text::text(AnimText::CatAll, self.lang), |cat| cat.label(self.lang));
            let on = desk.category == category;
            div().id(("ml-cat", index)).h(u(26.)).px(u(8.)).rounded(u(999.)).border_1()
                .flex().items_center().gap(u(5.)).text_size(u(11.5)).whitespace_nowrap().cursor(CursorStyle::PointingHand)
                .bg(c(if on { tok::PRIMARY_SOFT } else { tok::SURFACE }))
                .border_color(c(if on { tok::PRIMARY } else { tok::LINE_STRONG }))
                .text_color(c(if on { tok::PRIMARY } else { tok::MUTED })).hover(|s| s.border_color(c(tok::PRIMARY)))
                .when(on, |d| d.font_weight(FontWeight::BOLD))
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.ws.anim.studio.filmstrip_page = 0;
                    this.ws.anim.set_category(category);
                    cx.notify();
                }))
                .child(name).child(div().font_family(FONT_MONO).text_size(u(10.5)).child(count))
        });
        div().flex().flex_wrap().gap(u(5.)).children(pills)
            .child(self.anim_vault_filter(false, desk.hidden_only, cx))
    }

    fn anim_gender_vault(&self, cx: &mut Context<Self>) -> Div {
        let selected = match self.ws.anim.gender { Some(AnimGender::Male) => 1, Some(AnimGender::Female) => 2, _ => 0 };
        let labels = [AnimText::GenderAll, AnimText::GenderMale, AnimText::GenderFemale]
            .map(|key| SharedString::from(anim_text::text(key, self.lang)));
        div().flex().items_center().justify_between().flex_wrap().gap(u(6.)).pt(u(9.)).border_t_1().border_color(c(tok::LINE))
            .child(div().w(u(145.)).child(self.render_seg_control("ml-gen", &labels, selected, 28., |this, i, _, cx| {
                this.ws.anim.studio.filmstrip_page = 0;
                this.ws.anim.set_gender(match i { 1 => Some(AnimGender::Male), 2 => Some(AnimGender::Female), _ => None });
                cx.notify();
            }, cx)))
            .child(self.anim_vault_filter(true, self.ws.anim.studio.only_unlockable_7, cx))
    }

    fn anim_vault_filter(&self, seven: bool, on: bool, cx: &mut Context<Self>) -> Stateful<Div> {
        let label = if seven { stext(StageText::OnlyVault7, self.lang) } else { anim_text::text(AnimText::OnlyHidden, self.lang) };
        div().id(if seven { "ml-vault-seven" } else { "ml-vault-only" })
            .flex_none().h(u(if seven { 28. } else { 26. })).px(u(8.)).rounded(u(if seven { 8. } else { 99. }))
            .border_1().border_color(c(if on { tok::ROLL } else { tok::LINE_STRONG }))
            .bg(c(if on { tok::ROLL_SOFT } else { tok::SURFACE })).hover(|s| s.border_color(c(tok::ROLL)))
            .flex().items_center().gap(u(6.)).text_size(u(11.5)).text_color(c(tok::ROLL_INK)).cursor(CursorStyle::PointingHand)
            .on_click(cx.listener(move |this, _, _, cx| {
                this.ws.anim.studio.filmstrip_page = 0;
                if seven { this.ws.anim.toggle_unlockable_7(); } else { this.ws.anim.toggle_hidden_only(); }
                cx.notify();
            }))
            .child(icon_canvas(IconKind::IconLock, 13., tok::ROLL)).child(label)
            .when(seven, |d| d.child(anim_switch(on, tok::ROLL)))
    }
}
