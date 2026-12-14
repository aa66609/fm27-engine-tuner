use crate::app::{OpenModal, ProfileTab, TunerApp};
use crate::tokens::{FONT_MONO, c, ca, spx, tok, u};
use crate::ws::setting_change_count;
use fm27_sandbox::sianim::AnimTier;
use fm27_tuner_core::Lang;
use gpui::{
    AnyElement, App, BoxShadow, Context, CursorStyle, Div, ElementInputHandler, FontWeight,
    IntoElement, MouseButton, MouseDownEvent, SharedString, Stateful, Window, canvas, div, point,
    prelude::*, px,
};
use std::rc::Rc;

impl TunerApp {
    pub(crate) fn render_profiles_pill(&self, cx: &mut Context<Self>) -> AnyElement {
        let open = self.modal == Some(OpenModal::Profiles);
        topbar_pill("tb-profiles", open, open || self.active_profile_id.is_some())
            .on_click(cx.listener(|this, _, _, cx| {
                this.commit_active_edit_buffer();
                if this.modal == Some(OpenModal::Profiles) {
                    this.modal = None;
                } else {
                    this.dismiss_stale_toast();
                    this.profile_tab = ProfileTab::Saved;
                    this.modal = Some(OpenModal::Profiles);
                }
                this.armed_delete_id = None;
                cx.notify();
            }))
            .child(self.t("我的方案", "我的方案", "Profiles", "내 프리셋", "プリセット"))
            .child(pill_count(self.profiles.len(), tok::PRIMARY))
            .into_any_element()
    }

    pub(crate) fn render_summary_pill(&self, cx: &mut Context<Self>) -> AnyElement {
        let diff_n = self.config.modified_channel_count(&self.baseline_config)
            + setting_change_count(&self.config, &self.baseline_config);
        let open = self.modal == Some(OpenModal::Summary);
        let zero_ink = if open { tok::MUTED } else { tok::SUBTLE };
        topbar_pill("tb-summary", open, open)
            .on_click(cx.listener(|this, _, _, cx| {
                this.commit_active_edit_buffer();
                this.modal = (this.modal != Some(OpenModal::Summary)).then_some(OpenModal::Summary);
                cx.notify();
            }))
            .child(self.t("修改摘要", "修改摘要", "Diffs", "변경 요약", "変更一覧"))
            .child(pill_count(diff_n, if diff_n > 0 { tok::BOOST_INK } else { zero_ink }))
            .into_any_element()
    }

    pub(crate) fn render_ime_layer(&self, cx: &mut Context<Self>) -> AnyElement {
        let (entity, focus, cell) = (cx.entity().clone(), self.focus_handle.clone(), self.active_edit_bounds.clone());
        div()
            .absolute().inset_0()
            .child(
                canvas(
                    move |bounds, _, _| { cell.set(Some(bounds)); bounds },
                    move |_, bounds, window, cx| window.handle_input(&focus, ElementInputHandler::new(bounds, entity.clone()), cx),
                )
                .size_full(),
            )
            .into_any_element()
    }

    pub(crate) fn render_step_field(
        &self,
        view: StepView,
        on_down: impl Fn(&mut Self, &MouseDownEvent, &mut Window, &mut Context<Self>) + 'static,
        on_up: impl Fn(&mut Self, &MouseDownEvent, &mut Window, &mut Context<Self>) + 'static,
        on_value: impl Fn(&mut Self, &MouseDownEvent, &mut Window, &mut Context<Self>) + 'static,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let scale = self.last_scale_out.effective_scale;
        let border = if view.error { tok::ERR } else if view.selected || view.editing { tok::PRIMARY } else { tok::LINE_STRONG };
        let glow = match (view.editing, view.error, view.selected) {
            (true, _, _) => Some(tok::PRIMARY),
            (_, true, _) => Some(tok::ERR_SOFT),
            (_, _, true) => Some(tok::PRIMARY_SOFT),
            _ => None,
        };
        let ink = match (view.placeholder, view.error, view.changed) {
            (true, _, _) => tok::SUBTLE,
            (_, true, _) => tok::ERR,
            (_, _, true) => tok::BOOST_INK,
            _ => tok::INK,
        };
        let strong = !view.placeholder && (view.error || view.changed);
        let shown = match (view.editing, view.placeholder) {
            (true, true) => format!("|{}", view.text),
            (true, false) => format!("{}|", view.text),
            _ => view.text,
        };
        let ime = view.editing.then(|| self.render_ime_layer(cx));
        div()
            .id(view.id).flex_none().flex().h(u(26.)).rounded(u(7.)).border_1().border_color(c(border))
            .bg(c(tok::SURFACE)).overflow_hidden()
            .when_some(glow, |d, col| d.shadow(ring(col, 0., 2., scale)))
            .child(step_button("−", view.can_down, true).when(view.can_down, |d| d.on_mouse_down(MouseButton::Left, cx.listener(on_down))))
            .child(
                div()
                    .relative().flex_1().min_w(u(40.)).px(u(4.)).flex().items_center().justify_center()
                    .font_family(FONT_MONO).text_size(u(12.)).text_color(c(ink))
                    .when(strong, |d| d.font_weight(FontWeight::SEMIBOLD))
                    .when(view.typable, |d| d.cursor(CursorStyle::IBeam))
                    .on_mouse_down(MouseButton::Left, cx.listener(on_value))
                    .child(shown).children(ime),
            )
            .child(step_button("+", view.can_up, false).when(view.can_up, |d| d.on_mouse_down(MouseButton::Left, cx.listener(on_up))))
            .into_any_element()
    }

    pub(crate) fn render_opt_row(
        &self,
        id: impl Into<SharedString>,
        title: &str,
        desc: &str,
        checked: bool,
        on_pick: impl Fn(&mut Self, &gpui::ClickEvent, &mut Window, &mut Context<Self>) + 'static,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        div()
            .id(id.into()).flex().gap(u(8.)).px(u(8.)).py(u(7.)).rounded(u(8.)).border_1()
            .border_color(c(if checked { tok::PRIMARY } else { tok::RAIL }))
            .when(checked, |d| d.bg(c(tok::SURFACE)))
            .when(!checked, |d| d.hover(|s| s.bg(c(tok::SURFACE_SUBTLE))))
            .cursor(CursorStyle::PointingHand).on_click(cx.listener(on_pick))
            .child(
                div()
                    .flex_none().mt(u(1.)).w(u(14.)).h(u(14.)).rounded(u(999.)).border_1()
                    .border_color(c(if checked { tok::PRIMARY } else { tok::LINE_STRONG }))
                    .bg(c(tok::SURFACE)).flex().items_center().justify_center()
                    .when(checked, |d| d.child(div().w(u(8.)).h(u(8.)).rounded(u(999.)).bg(c(tok::PRIMARY)))),
            )
            .child(
                div()
                    .flex_1().min_w_0().flex().flex_col().gap(u(2.))
                    .child(div().text_size(u(12.)).font_weight(FontWeight::SEMIBOLD).child(title.to_owned()))
                    .child(div().text_size(u(11.)).line_height(u(15.5)).text_color(c(tok::MUTED)).child(desc.to_owned())),
            )
            .into_any_element()
    }

    pub(crate) fn render_seg_control(
        &self,
        id_prefix: &'static str,
        labels: &[SharedString],
        active: usize,
        height_px: f32,
        on_select: impl Fn(&mut Self, usize, &mut Window, &mut Context<Self>) + 'static,
        cx: &mut Context<Self>,
    ) -> Div {
        let (entity, cb) = (cx.entity().clone(), Rc::new(on_select));
        seg_control(id_prefix, labels, active, height_px, self.last_scale_out.effective_scale, move |i, window, app| {
            let cb = cb.clone();
            entity.update(app, |this, cx| cb(this, i, window, cx));
        })
    }
}

/// Inputs of one numeric stepper: its text and the four visual states.
pub(crate) struct StepView {
    pub id: SharedString, pub text: String, pub placeholder: bool, pub editing: bool, pub typable: bool,
    pub selected: bool, pub changed: bool, pub error: bool, pub can_down: bool, pub can_up: bool,
}

pub(crate) fn topbar_pill(id: &'static str, open: bool, highlighted: bool) -> Stateful<Div> {
    div()
        .id(id).min_h(u(28.)).py(u(3.)).px(u(8.)).rounded(u(7.))
        .bg(c(if open { tok::PRIMARY_SOFT } else { tok::SURFACE }))
        .border_1().border_color(c(if highlighted { tok::PRIMARY } else { tok::LINE_STRONG }))
        .hover(|s| s.border_color(c(tok::PRIMARY)))
        .text_size(u(11.5)).font_weight(FontWeight::MEDIUM).text_color(c(tok::INK))
        .whitespace_nowrap().flex().items_center().gap(u(4.)).cursor(CursorStyle::PointingHand)
}

fn pill_count(n: usize, ink: u32) -> Div {
    div().font_family(FONT_MONO).font_weight(FontWeight::SEMIBOLD).text_color(c(ink)).child(n.to_string())
}

fn step_button(glyph: &'static str, enabled: bool, leading: bool) -> Div {
    div()
        .w(u(22.)).flex_none().flex().items_center().justify_center()
        .bg(c(tok::SURFACE_SUBTLE)).border_color(c(tok::LINE))
        .map(|d| if leading { d.border_r_1() } else { d.border_l_1() })
        .text_size(u(13.)).text_color(c(if enabled { tok::MUTED } else { tok::GHOST }))
        .when(enabled, |d| d.cursor(CursorStyle::PointingHand).hover(|s| s.text_color(c(tok::PRIMARY))))
        .child(glyph)
}

pub(crate) fn ring(color: u32, dy: f32, spread: f32, scale: f32) -> Vec<BoxShadow> {
    vec![BoxShadow { color: c(color), offset: point(px(0.), spx(dy, scale)), blur_radius: px(0.), spread_radius: spx(spread, scale) }]
}

pub(crate) fn field_err(message: String) -> Div {
    div().text_size(u(10.5)).line_height(u(14.)).font_weight(FontWeight::SEMIBOLD).text_color(c(tok::ERR)).child(message)
}

pub(crate) fn error_summary_box(head: String, items: Vec<String>) -> Div {
    div()
        .flex_none().px(u(10.)).py(u(8.)).rounded(u(8.)).bg(c(tok::ERR_SOFT))
        .border_1().border_color(c(tok::ERR)).flex().flex_col().gap(u(3.))
        .child(div().text_size(u(11.5)).font_weight(FontWeight::BOLD).text_color(c(tok::ERR)).child(head))
        .children(items.into_iter().map(|item| div().text_size(u(11.)).line_height(u(16.)).child(format!("• {item}"))))
}

pub(crate) fn allm_pill(label: &str) -> Div {
    div()
        .flex_none().h(u(24.)).pl(u(6.)).pr(u(8.)).rounded(u(999.)).border_1().border_dashed()
        .border_color(c(tok::PRIMARY)).bg(c(tok::SURFACE)).text_color(c(tok::PRIMARY))
        .text_size(u(11.)).font_weight(FontWeight::SEMIBOLD).whitespace_nowrap()
        .flex().items_center().gap(u(6.)).child("◎").child(label.to_owned())
}

/// Tone of a read-only trait name: granted, conditional or inherited.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum TraitTone { Granted, Conditional, Inherited }

pub(crate) fn trait_tag(label: String, tone: TraitTone) -> Div {
    let (bg, fg) = match tone {
        TraitTone::Granted => (tok::ROLL_SOFT, tok::ROLL_INK),
        TraitTone::Conditional => (tok::BOOST_SOFT, tok::BOOST_INK),
        TraitTone::Inherited => (tok::FILL, tok::MUTED),
    };
    div()
        .px(u(7.)).py(u(1.)).rounded(u(999.)).bg(c(bg)).text_color(c(fg))
        .text_size(u(10.5)).line_height(u(15.)).font_weight(FontWeight::SEMIBOLD).whitespace_nowrap().child(label)
}

pub(crate) fn trait_tags(tags: Vec<Div>) -> Div {
    div().w_full().min_w_0().flex().flex_wrap().justify_end().gap(u(3.)).children(tags)
}

pub(crate) fn card() -> Div {
    div()
        .flex_none().px(u(12.)).py(u(10.)).rounded(u(8.)).bg(c(tok::SURFACE))
        .border_1().border_color(c(tok::LINE)).flex().flex_col().gap(u(6.))
}

pub(crate) fn card_title(title: String, aside: Option<String>) -> Div {
    div()
        .flex().items_center().justify_between().gap(u(8.))
        .text_size(u(13.)).line_height(u(17.)).font_weight(FontWeight::SEMIBOLD)
        .child(div().min_w_0().child(title))
        .children(aside.map(|a| div().text_size(u(11.)).font_weight(FontWeight::NORMAL).text_color(c(tok::SUBTLE)).child(a)))
}

pub(crate) fn note(message: String, ink: u32) -> Div {
    div().text_size(u(11.)).line_height(u(16.)).text_color(c(ink)).child(message)
}

/// Returns the `(bg, fg)` token pair for an [`AnimTier`] badge per visual spec §5.4.2.
pub(crate) fn tier_badge_colors(tier: AnimTier) -> (u32, u32) {
    match tier {
        AnimTier::Rare => (tok::GOLD_SOFT, tok::GOLD_INK),
        AnimTier::Flair => (tok::ROLL_SOFT, tok::ROLL_INK),
        AnimTier::Hidden => (tok::TOAST_BG, tok::GOLD),
        AnimTier::Rabona | AnimTier::Overhead => (tok::NERF_SOFT, tok::NERF_INK),
        AnimTier::Gk => (tok::FILL, tok::INK),
        AnimTier::Defend => (tok::DEF_SOFT, tok::DEF_INK),
        AnimTier::Celebrate => (tok::BOOST_SOFT, tok::BOOST_INK),
        AnimTier::Basic | AnimTier::Loco | AnimTier::Standard => (tok::FILL, tok::MUTED),
    }
}

/// Renders a compact `h18` tier badge with explicit text.
pub(crate) fn tier_badge_with_label(tier: AnimTier, label: impl Into<SharedString>) -> Div {
    let (bg, fg) = tier_badge_colors(tier);
    div()
        .flex_none().h(u(18.)).px(u(6.)).rounded(u(4.)).bg(c(bg)).text_color(c(fg))
        .text_size(u(10.)).font_weight(FontWeight::BOLD).whitespace_nowrap()
        .flex().items_center().child(label.into())
}

/// Renders the site-wide `h18` tier badge (`RARE`, `FLAIR`, `BASIC`, localized `Hidden`, etc.).
pub(crate) fn tier_badge(tier: AnimTier, lang: Lang) -> Div {
    let label = match tier {
        AnimTier::Hidden | AnimTier::Standard => tier.label(lang),
        _ => tier.as_str(),
    };
    tier_badge_with_label(tier, label)
}

/// Semantic variant for [`status_chip`] and [`status_chip_with_icon`].
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum StatusChipKind { Vanilla, Patched, Locked, Warning, Neutral }

fn status_chip_colors(kind: StatusChipKind) -> (u32, u32, u32) {
    match kind {
        StatusChipKind::Vanilla => (tok::PRIMARY_SOFT, tok::PRIMARY, tok::PRIMARY),
        StatusChipKind::Patched => (tok::ROLL_SOFT, tok::ROLL_INK, tok::ROLL),
        StatusChipKind::Locked => (tok::ERR_SOFT, tok::ERR, tok::ERR),
        StatusChipKind::Warning => (tok::BOOST_SOFT, tok::BOOST_INK, tok::BOOST),
        StatusChipKind::Neutral => (tok::FILL, tok::MUTED, tok::GHOST),
    }
}

/// Renders an `h20` pill status chip with a custom leading icon (e.g. `10px` lock vector).
pub(crate) fn status_chip_with_icon(kind: StatusChipKind, icon: AnyElement, label: impl Into<SharedString>) -> Div {
    let (bg, fg, _) = status_chip_colors(kind);
    div()
        .flex_none().h(u(20.)).px(u(7.)).rounded(u(999.)).bg(c(bg)).text_color(c(fg))
        .text_size(u(10.5)).font_weight(FontWeight::SEMIBOLD).whitespace_nowrap()
        .flex().items_center().gap(u(5.)).child(icon).child(label.into())
}

/// Renders an `h20` pill status chip with a 6px status dot.
pub(crate) fn status_chip(kind: StatusChipKind, label: impl Into<SharedString>) -> Div {
    let (_, _, dot) = status_chip_colors(kind);
    let dot_el = div().flex_none().w(u(6.)).h(u(6.)).rounded(u(999.)).bg(c(dot)).into_any_element();
    status_chip_with_icon(kind, dot_el, label)
}

/// Renders a segmented control track (`FILL` bg, `SURFACE` active pill with `ring`).
pub(crate) fn seg_control(
    id_prefix: &'static str,
    labels: &[SharedString],
    active: usize,
    height_px: f32,
    scale: f32,
    on_select: impl Fn(usize, &mut Window, &mut App) + 'static,
) -> Div {
    let (inner_h, cb) = ((height_px - 4.).max(18.), Rc::new(on_select));
    div()
        .flex_none().h(u(height_px)).p(u(2.)).rounded(u(8.)).bg(c(tok::FILL))
        .flex().items_center().gap(u(2.))
        .children(labels.iter().enumerate().map(|(idx, label)| {
            let (on, cb) = (idx == active, cb.clone());
            div()
                .id(SharedString::from(format!("{id_prefix}-{idx}")))
                .flex_1().min_w_0().h(u(inner_h)).px(u(8.)).rounded(u(6.))
                .flex().items_center().justify_center().text_size(u(11.)).whitespace_nowrap()
                .cursor(CursorStyle::PointingHand)
                .when(on, |d| d.bg(c(tok::SURFACE)).text_color(c(tok::PRIMARY)).font_weight(FontWeight::SEMIBOLD).shadow(ring(tok::LINE, 1., 0., scale)))
                .when(!on, |d| d.text_color(c(tok::MUTED)).hover(|s| s.text_color(c(tok::INK))))
                .on_click(move |_, window, app| cb(idx, window, app))
                .child(label.clone())
        }))
}

/// Renders an `h32` collapsible accordion section header for rail panels.
pub(crate) fn accordion_head(
    id: impl Into<SharedString>,
    open: bool,
    title: impl Into<SharedString>,
    aside: Option<(SharedString, u32)>,
) -> Stateful<Div> {
    div()
        .id(id.into()).flex_none().w_full().h(u(32.)).px(u(2.))
        .flex().items_center().justify_between().gap(u(6.))
        .cursor(CursorStyle::PointingHand).hover(|s| s.bg(c(tok::SURFACE_SUBTLE)))
        .child(
            div()
                .flex().items_center().gap(u(5.)).min_w_0()
                .child(div().flex_none().text_size(u(10.)).text_color(c(tok::MUTED)).child(if open { "▾" } else { "▸" }))
                .child(div().min_w_0().overflow_hidden().whitespace_nowrap().text_size(u(12.)).font_weight(FontWeight::SEMIBOLD).text_color(c(tok::INK)).child(title.into())),
        )
        .children(aside.map(|(txt, ink)| div().flex_none().font_family(FONT_MONO).text_size(u(11.)).text_color(c(ink)).whitespace_nowrap().child(txt)))
}

/// Lifecycle phase of a two-stage [`armed_button`].
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum ArmedState { Idle, Armed { secs_left: u8 }, Busy, Disabled }

/// Visual tone preset for [`armed_button`] (WCAG AA compliant; never white on `BOOST`).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum ArmedTone { PrimaryCommit, DangerRevert }

/// Localized labels for [`armed_button`].
pub(crate) struct ArmedLabels {
    pub idle: SharedString,
    pub armed: SharedString,
    pub busy: SharedString,
}

/// Renders a two-stage confirmation button (`Idle -> Armed(countdown) -> Busy`).
pub(crate) fn armed_button(
    id: impl Into<SharedString>,
    state: ArmedState,
    tone: ArmedTone,
    labels: ArmedLabels,
    height_px: f32,
) -> Stateful<Div> {
    let base = div()
        .id(id.into()).flex_none().h(u(height_px)).px(u(10.)).rounded(u(7.))
        .flex().items_center().justify_center().gap(u(6.))
        .text_size(u(11.5)).font_weight(FontWeight::SEMIBOLD).whitespace_nowrap();
    match state {
        ArmedState::Idle => match tone {
            ArmedTone::PrimaryCommit => base
                .bg(c(tok::PRIMARY)).hover(|s| s.bg(c(tok::PRIMARY_HOVER)))
                .text_color(c(tok::PRIMARY_INK)).cursor(CursorStyle::PointingHand).child(labels.idle),
            ArmedTone::DangerRevert => base
                .bg(c(tok::SURFACE)).border_1().border_color(c(tok::ERR))
                .hover(|s| s.bg(c(tok::ERR_SOFT)))
                .text_color(c(tok::ERR)).cursor(CursorStyle::PointingHand).child(labels.idle),
        },
        ArmedState::Armed { secs_left } => {
            let bg = match tone { ArmedTone::PrimaryCommit => tok::BOOST_INK, ArmedTone::DangerRevert => tok::ERR };
            base.bg(c(bg)).text_color(c(tok::PRIMARY_INK)).cursor(CursorStyle::PointingHand)
                .child(labels.armed)
                .child(div().px(u(5.)).py(u(1.)).rounded(u(4.)).bg(ca(tok::WARN_COUNTDOWN_A)).font_family(FONT_MONO).text_size(u(10.5)).text_color(c(tok::PRIMARY_INK)).child(secs_left.to_string()))
        }
        ArmedState::Busy => base
            .bg(c(tok::FILL)).border_1().border_color(c(tok::LINE))
            .text_color(c(tok::MUTED)).cursor(CursorStyle::Arrow).child(format!("··· {}", labels.busy)),
        ArmedState::Disabled => base
            .bg(c(tok::FILL)).border_1().border_color(c(tok::LINE))
            .text_color(c(tok::MUTED)).opacity(0.55).cursor(CursorStyle::OperationNotAllowed).child(labels.idle),
    }
}
