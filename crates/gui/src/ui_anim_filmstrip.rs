use crate::anim_desk::FILMSTRIP_PAGE_SIZE;
use crate::anim_text::{self, AnimText};
use crate::app::TunerApp;
use crate::stage25d::{IconKind, icon_canvas};
use crate::tokens::{FONT_MONO, active_theme, c, ca, tok, u};
use crate::ui_anim_dossier_island::{archived, display_clip_id};
use fm27_sandbox::sianim::{AnimCategoryId, AnimClipMeta, AnimTier};
use gpui::{
    Bounds, Context, CursorStyle, Div, FontWeight, Hsla, PathBuilder, Pixels, Stateful, Window,
    canvas, div, fill, linear_color_stop, linear_gradient, point, prelude::*, px, size,
};

#[derive(Clone, Copy)]
struct Pose {
    lean: f32,
    reach: f32,
    stride: f32,
    lift: f32,
    arc: f32,
    hidden: bool,
}

impl Pose {
    fn from_meta(meta: &AnimClipMeta) -> Self {
        let speed_mps = meta.ball_speed_out.abs().min(36.) as f32;
        let touches = meta.contact_frames.len() as f32;
        let phase = (meta.duration_sec as f32 * 4.7 + touches * 0.9 + meta.id as f32 * 0.41).sin();
        let (lean, reach, lift) = match meta.category {
            AnimCategoryId::Goalkeeper => (9., -9., 6.),
            AnimCategoryId::SpecialKicks => (-5., 0., 16.),
            AnimCategoryId::Defending => (-7., 5., 4.),
            AnimCategoryId::Celebrations => (1., -10., 7.),
            AnimCategoryId::Skills | AnimCategoryId::Dribbling => (3., 0., 9.),
            AnimCategoryId::PassesControl => (-2., 3., 10.),
            _ => (5., 5., 5.),
        };
        Self {
            lean: lean + phase * 2.5,
            reach: reach + phase * 3.,
            stride: 10. + phase * 4. + speed_mps * 0.13,
            lift: (lift + phase * 3. + speed_mps * 0.15).clamp(2., 19.),
            arc: (7. + 0.46 * speed_mps + touches.min(8.) + 3. * phase).clamp(5., 26.),
            hidden: archived(meta),
        }
    }

    fn paint(self, b: Bounds<Pixels>, window: &mut Window) {
        let w = f32::from(b.size.width);
        let h = f32::from(b.size.height);
        let scale = (h / 48.).min(w / 88.);
        if scale <= 0. { return; }
        let dark = active_theme().is_dark();
        let pitch = linear_gradient(165.,
            linear_color_stop(c(if dark { tok::THEATER_BG } else { tok::TURF_DARK }), 0.),
            linear_color_stop(c(if dark { tok::TURF_DARK } else { tok::TURF_LIGHT }), 1.));
        window.paint_quad(fill(b, pitch).corner_radii(px(5. * scale)));
        let pt = |x: f32, y: f32| point(b.origin.x + px(w * 0.43 + x * scale), b.origin.y + px(h * 0.5 + (y - 24.) * scale));
        let oval = |window: &mut Window, x: f32, y: f32, rx: f32, ry: f32, color: Hsla| {
            let area = Bounds::new(pt(x - rx, y - ry), size(px(2. * rx * scale), px(2. * ry * scale)));
            window.paint_quad(fill(area, color).corner_radii(px(ry * scale)));
        };
        let mut markings = PathBuilder::stroke(px(scale));
        markings.add_polygon(&[pt(-w * 0.4 / scale, 34.), pt(w * 0.54 / scale, 34.)], false);
        markings.add_polygon(&[pt(-22., 1.), pt(-37., 47.)], false);
        if let Ok(path) = markings.build() { window.paint_path(path, ca(tok::PITCH_GRID_A)); }
        oval(window, 0., 42., 17., 2.4, ca(tok::TURF_SHADOW_A));
        let head = self.lean * 1.3;
        let shoulder = pt(self.lean, 14.);
        let hip = pt(0., 26.);
        let foot = pt(self.stride, 42. - self.lift);
        let ink = c(if dark { tok::KIT_TUN_SHORTS } else { tok::KIT_OUTLINE });
        let mut limbs = PathBuilder::stroke(px(3.1 * scale));
        limbs.add_polygon(&[pt(-self.stride, 42.), pt(-4., 34.), hip, pt(7., 31. - self.lift * 0.32), foot], false);
        limbs.add_polygon(&[pt(self.lean - 13., 16. + self.reach), pt(self.lean - 7., 17.), shoulder,
            pt(self.lean + 7., 18.), pt(self.lean + 12., 14. + self.reach)], false);
        limbs.add_polygon(&[pt(head, 8.), shoulder, hip], false);
        if let Ok(path) = limbs.build() { window.paint_path(path, ink); }
        oval(window, head, 7.5, 3.7, 3.9, ink);
        let mut shirt = PathBuilder::fill();
        shirt.add_polygon(&[pt(self.lean - 5., 12.), pt(self.lean + 5., 12.), pt(3.6, 27.), pt(-3.6, 27.)], true);
        if let Ok(path) = shirt.build() {
            window.paint_path(path, if self.hidden { c(tok::ROLL) } else { ink });
        }
        let mut trail = PathBuilder::stroke(px(1.2 * scale)).dash_array(&[px(2.5 * scale), px(2. * scale)]);
        trail.move_to(pt(self.stride + 3., 40. - self.lift));
        trail.curve_to(pt(39., 26.), pt(26., 24. - self.arc));
        if let Ok(path) = trail.build() { window.paint_path(path, ca(tok::BALL_ARC_A)); }
        oval(window, 39., 26., 3.4, 3.4, c(tok::KIT_OUTLINE));
        oval(window, 39., 26., 2.6, 2.6, c(tok::BALL));
    }
}

impl TunerApp {
    pub(crate) fn anim_filmstrip(&self, cx: &mut Context<Self>) -> Div {
        let desk = &self.ws.anim;
        if desk.filtered_keys.is_empty() {
            return div().h(u(112.)).rounded(u(9.)).border_1().border_color(c(tok::LINE_STRONG))
                .flex().flex_col().items_center().justify_center().gap(u(8.)).text_size(u(12.)).text_color(c(tok::MUTED))
                .child(anim_text::text(AnimText::NoMatches, self.lang))
                .child(self.anim_clear_link("ml-corridor-clear", cx).rounded(u(7.)).px(u(10.)).py(u(5.)).bg(c(tok::PRIMARY_SOFT)));
        }
        let slice = desk.filmstrip_page_slice();
        let catalog = desk.catalog();
        let cards = slice.iter().enumerate().filter_map(|(i, key)| {
            let meta = catalog?.clip_meta(key)?;
            Some(self.anim_film_card(i, meta, cx))
        });
        let strip = div().flex_1().min_w_0().flex().gap(u(8.)).children(cards)
            .children((slice.len()..FILMSTRIP_PAGE_SIZE).map(|_| div().flex_1().min_w_0()));
        div().flex().items_center().gap(u(8.))
            .child(self.anim_page_button(false, cx)).child(strip).child(self.anim_page_button(true, cx))
    }

    fn anim_page_button(&self, next: bool, cx: &mut Context<Self>) -> Stateful<Div> {
        let desk = &self.ws.anim;
        let (id, icon, enabled, delta) = if next {
            ("ml-next-pg", IconKind::IconChevronRight, desk.can_next_page(), 1)
        } else {
            ("ml-prev-pg", IconKind::IconChevronLeft, desk.can_prev_page(), -1)
        };
        div().id(id).flex_none().w(u(30.)).h(u(112.)).rounded(u(9.)).bg(c(tok::SURFACE))
            .border_1().border_color(c(tok::LINE)).flex().items_center().justify_center()
            .when(!enabled, |d| d.opacity(0.35))
            .when(enabled, |d| d.cursor(CursorStyle::PointingHand).hover(|s| s.bg(c(tok::FILL)))
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.ws.anim.step_filmstrip_page(delta);
                    cx.notify();
                })))
            .child(icon_canvas(icon, 16., tok::MUTED))
    }

    fn anim_film_card(&self, i: usize, meta: &AnimClipMeta, cx: &mut Context<Self>) -> Stateful<Div> {
        let key = meta.key.clone();
        let selected = self.ws.anim.selected_key.as_ref() == Some(&key);
        let hidden = archived(meta);
        let accent = if hidden { tok::ROLL } else { tok::PRIMARY };
        let soft = if hidden { tok::ROLL_SOFT } else { tok::PRIMARY_SOFT };
        let contacts = self.t("接觸", "接触", "contacts", "접촉", "接触");
        let detail = format!("{} · {} {contacts}", display_clip_id(meta), meta.contact_frames.len());
        let badge = if hidden { self.t("隱藏", "隐藏", "Hidden", "봉인", "隠し") } else { AnimTier::Standard.label(self.lang) };
        div().id(("ml-film", i)).flex_1().min_w_0().h(u(112.)).p(u(5.)).rounded(u(9.)).border_1()
            .bg(c(if selected { soft } else { tok::SURFACE })).border_color(c(if selected { accent } else { tok::LINE }))
            .hover(move |s| s.border_color(c(accent))).flex().flex_col().justify_between().cursor(CursorStyle::PointingHand)
            .on_click(cx.listener(move |this, _, _, cx| {
                this.ws.anim.select_clip_key(&key, true);
                cx.notify();
            }))
            .child(self.anim_thumbnail(meta))
            .child(div().h(u(30.)).line_height(u(15.)).text_size(u(11.5)).font_weight(FontWeight::BOLD)
                .text_color(c(tok::INK)).overflow_hidden().line_clamp(2).child(meta.label(self.lang).to_owned()))
            .child(div().flex().items_center().gap(u(3.))
                .child(div().flex_1().min_w_0().truncate().font_family(FONT_MONO).text_size(u(10.))
                    .text_color(c(if selected { accent } else { tok::MUTED })).child(detail))
                .child(div().flex_none().rounded(u(99.)).px(u(5.)).text_size(u(9.5)).line_height(u(16.))
                    .bg(c(if hidden { tok::ROLL_SOFT } else { tok::FILL }))
                    .text_color(c(if hidden { tok::ROLL_INK } else { tok::MUTED })).child(badge)))
    }

    fn anim_thumbnail(&self, meta: &AnimClipMeta) -> Div {
        let pose = Pose::from_meta(meta);
        let duration = format!("{:.2}s · {}f", meta.duration_sec, meta.frames);
        div().relative().flex_none().w_full().h(u(48.)).rounded(u(5.)).overflow_hidden()
            .child(canvas(|_, _, _| (), move |b, _, window, _| pose.paint(b, window)).size_full())
            .child(div().absolute().bottom(u(2.)).right(u(3.)).px(u(4.)).rounded(u(4.)).bg(ca(tok::GLASS_BG_A))
                .font_family(FONT_MONO).text_size(u(9.5)).line_height(u(13.)).text_color(c(tok::INK)).child(duration))
            .when(pose.hidden, |d| d.child(div().absolute().top(u(3.)).left(u(3.)).h(u(16.)).px(u(4.)).rounded(u(4.))
                .bg(c(tok::ROLL)).text_color(c(tok::BG)).flex().items_center().gap(u(3.)).text_size(u(10.)).font_weight(FontWeight::BOLD)
                .child(icon_canvas(IconKind::IconLock, 11., tok::BG))
                .child(self.t("封存", "封存", "Vault", "봉인", "封印"))))
    }
}
