use crate::anim_desk::PLAYBACK_SPEEDS;
use crate::anim_text::{self, AnimText};
use crate::app::TunerApp;
use crate::stage25d::{CameraPreset, IconKind, icon_canvas};
use crate::stage_text::{StageText, stext};
use crate::tokens::{FONT_MONO, c, ca, tok, u};
use crate::ui_anim_studio::{anim_button, anim_glass};
use fm27_sandbox::pose::mirror_contact_node_name;
use fm27_sandbox::sianim::{AnimClipData, AnimClipMeta};
use fm27_tuner_core::Lang;
use gpui::{
    AnyElement, Context, CursorStyle, Div, FontWeight, MouseButton, MouseDownEvent, MouseMoveEvent,
    PathBuilder, SharedString, Stateful, Window, canvas, div, point, prelude::*, relative,
};
use std::time::Instant;

pub(crate) fn anim_contacts(meta: &AnimClipMeta, clip: Option<&AnimClipData>, mirror: bool) -> Vec<(u32, String)> {
    let label = |raw: &str| if mirror { mirror_contact_node_name(raw) } else { raw.to_owned() };
    if let Some(clip) = clip {
        clip.genuine_contacts().map(|event| {
            let name = if event.node_name.is_empty() { &event.action_name } else { &event.node_name };
            (event.frame, label(name))
        }).collect()
    } else {
        meta.contact_frames.iter().enumerate().map(|(i, &frame)| {
            (frame, meta.contact_nodes.get(i).map(|s| label(s)).unwrap_or_default())
        }).collect()
    }
}

const NODE_WIDTH: f32 = 12.;
const FRAME_LABEL_WIDTH: f32 = 40.;
const NAME_LABEL_WIDTH: f32 = 68.;
const LABEL_HEIGHT: f32 = 12.;

fn track_height(rhythm: bool) -> f32 {
    if rhythm { 50. } else { 48. }
}

struct ContactNode {
    index: usize,
    pct: f32,
    top: f32,
    height: f32,
    hit: bool,
    label: bool,
}

fn contact_layout(
    contacts: &[(u32, String)], total: u32, current: f32, width: f32, rhythm: bool,
) -> Vec<ContactNode> {
    let height = track_height(rhythm);
    let mut nodes: Vec<_> = contacts.iter().enumerate().map(|(index, (frame, _))| ContactNode {
        index, pct: (*frame as f32 / total.max(1) as f32).clamp(0., 1.),
        top: 0., height, hit: false, label: false,
    }).collect();
    nodes.sort_by_key(|node| contacts[node.index].0);
    let close = |a: &ContactNode, b: &ContactNode| {
        let gap = b.pct - a.pct;
        gap < 0.03 || gap * width < NODE_WIDTH
    };
    for cluster in nodes.chunk_by_mut(close) {
        if cluster.len() == 1 { continue; }
        let lane = (height - 2. * LABEL_HEIGHT) / cluster.len() as f32;
        for (row, node) in cluster.iter_mut().enumerate() {
            node.top = LABEL_HEIGHT + row as f32 * lane;
            node.height = lane;
        }
    }
    let distance = |node: &ContactNode| (current - contacts[node.index].0 as f32).abs();
    let mut labels = Vec::new();
    if let Some(active) = nodes.iter_mut().filter(|n| distance(n) <= 3.)
        .min_by(|a, b| distance(a).total_cmp(&distance(b))) {
        active.hit = true;
        active.label = true;
        labels.push(active.pct);
    }
    if nodes.len() <= 5 {
        let label_width = if rhythm { NAME_LABEL_WIDTH } else { FRAME_LABEL_WIDTH };
        let gap = (label_width / width.max(1.)).max(0.08);
        for node in &mut nodes {
            if distance(node) > 3. && labels.iter().all(|pct| (node.pct - pct).abs() >= gap) {
                node.label = true;
                labels.push(node.pct);
            }
        }
    }
    nodes
}

fn diamond(hit: bool, rhythm: bool, height: f32) -> Div {
    let size = height.min(if rhythm { 16. } else { 13. });
    let jewel = canvas(|_, _, _| (), |b, _, window, _| {
        let pt = |x: f32, y: f32| point(b.origin.x + b.size.width * x, b.origin.y + b.size.height * y);
        for (edge, color) in [(0., tok::SURFACE), (0.11, tok::GOLD)] {
            let mut shape = PathBuilder::fill();
            shape.add_polygon(&[pt(0.5, edge), pt(1. - edge, 0.5), pt(0.5, 1. - edge), pt(edge, 0.5)], true);
            if let Ok(path) = shape.build() { window.paint_path(path, c(color)); }
        }
    }).size(u(size));
    div().flex_none().size(u(size + 5.)).flex().items_center().justify_center().rounded(u(99.))
        .when(hit, |d| d.bg(ca(tok::AURA_STAR_A))).child(jewel)
}

fn beat_marks(progress: f32) -> impl Iterator<Item = Div> {
    (0..22).map(move |i| {
        let position = (i as f32 + 0.5) / 22.;
        let color = if position <= progress { c(tok::PRIMARY) } else { ca(tok::GLASS_BORDER_A) };
        div().absolute().left(relative(position)).ml(u(-1.)).top(relative(0.5)).mt(u(-5.)).w(u(2.)).h(u(10.)).rounded(u(1.)).bg(color)
    })
}

fn playhead(progress: f32, rhythm: bool) -> Div {
    let head = div().absolute().left(relative(progress)).top(relative(0.5));
    if rhythm {
        head.mt(u(-9.)).ml(u(-2.)).w(u(4.)).h(u(18.)).rounded(u(2.)).bg(c(tok::INK))
    } else {
        head.mt(u(-7.)).ml(u(-7.)).size(u(14.)).rounded(u(99.)).bg(c(tok::SURFACE)).border_2().border_color(c(tok::PRIMARY))
    }
}

fn node_text(text: String, below: bool) -> Div {
    let width = if below { NAME_LABEL_WIDTH } else { FRAME_LABEL_WIDTH };
    div().absolute().left(u((NODE_WIDTH - width) * 0.5)).w(u(width)).text_center().truncate()
        .when(below, |d| d.bottom_0()).when(!below, |d| d.top_0().font_family(FONT_MONO))
        .text_size(u(10.)).line_height(u(LABEL_HEIGHT)).font_weight(FontWeight::BOLD).text_color(c(tok::GOLD_INK)).child(text)
}

impl TunerApp {
    pub(crate) fn render_anim_filmstrip_dock(
        &self, clip: Option<&AnimClipData>, window: &Window, cx: &mut Context<Self>,
    ) -> AnyElement {
        let total = self.ws.anim.filmstrip_total_pages();
        let page = self.ws.anim.studio.filmstrip_page.min(total - 1) + 1;
        let page_info = stext(StageText::FilmstripPageFmt, self.lang)
            .replace("{cur}", &page.to_string()).replace("{tot}", &total.to_string());
        let row = self.anim_transport(clip, false, cx).h(u(track_height(false)))
            .child(div().flex_none().font_family(FONT_MONO).text_size(u(11.)).text_color(c(tok::MUTED)).child(page_info));
        anim_glass("ml-filmstrip-dock", window).absolute().left(u(14.)).right(u(14.)).bottom(u(14.))
            .px(u(12.)).pb(u(12.)).flex_col().child(row).child(self.anim_filmstrip(cx)).into_any_element()
    }

    pub(crate) fn anim_play_button(&self, size: f32, cx: &mut Context<Self>) -> Stateful<Div> {
        let icon = if self.ws.anim.play.playing { IconKind::IconPause } else { IconKind::IconPlay };
        anim_button("ml-dk-play").size(u(size)).px_0().bg(c(tok::PRIMARY)).hover(|s| s.bg(c(tok::PRIMARY_HOVER)))
            .on_click(cx.listener(|this, _, _, cx| {
                let total = this.ws.anim.selected_meta().map(|m| m.frames);
                this.ws.anim.play.toggle_play(total);
                this.ws.anim.studio.theater.touch(Instant::now());
                cx.notify();
            })).child(icon_canvas(icon, size * 0.47, tok::PRIMARY_INK))
    }

    pub(crate) fn anim_camera_control(&self, id: &'static str, cx: &mut Context<Self>) -> Div {
        let preset = self.ws.anim.play.camera.preset;
        let index = CameraPreset::ALL.iter().position(|p| *p == preset).unwrap_or(0);
        let labels = [AnimText::CamBroadcast, AnimText::CamCloseup, AnimText::CamTopDown]
            .map(|key| SharedString::from(anim_text::text(key, self.lang)));
        self.render_seg_control(id, &labels, index, 28., |this, i, _, cx| {
            this.ws.anim.play.camera.set_preset(CameraPreset::ALL[i]);
            this.ws.anim.studio.theater.touch(Instant::now());
            cx.notify();
        }, cx)
    }

    pub(crate) fn anim_transport(&self, clip: Option<&AnimClipData>, rhythm: bool, cx: &mut Context<Self>) -> Div {
        let desk = &self.ws.anim;
        let play = &desk.play;
        let frames = desk.selected_meta().map_or(1, |m| m.frames);
        let total = clip.map_or(frames, |cl| cl.total_frames).max(1);
        let elapsed = play.frame / clip.map_or(60, |cl| cl.fps.max(1)) as f32;
        let frame = play.frame.round() as u32;
        let speed = PLAYBACK_SPEEDS.iter().position(|&s| (s - play.speed).abs() < 0.05).unwrap_or(2);
        let speeds = PLAYBACK_SPEEDS.map(|s| SharedString::from(format!("{s}×")));
        let step = |forward: bool| {
            let (id, icon, by) = if forward { ("ml-dk-sf", IconKind::IconStepFwd, 1.) } else { ("ml-dk-sb", IconKind::IconStepBack, -1.) };
            anim_button(id).size(u(30.)).px_0().rounded(u(8.)).hover(|s| s.bg(c(tok::FILL)))
                .child(icon_canvas(icon, 16., tok::INK))
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.ws.anim.play.step_frame(by, total);
                    this.ws.anim.studio.theater.touch(Instant::now());
                    cx.notify();
                }))
        };
        let back = step(false);
        let forward = step(true);
        let looping = desk.studio.loop_enabled;
        let loop_button = anim_button("ml-dk-lp").size(u(30.)).px_0().rounded(u(8.))
            .when(looping, |d| d.bg(c(tok::PRIMARY_SOFT))).hover(|s| s.bg(c(tok::FILL)))
            .child(icon_canvas(IconKind::IconRepeat, 16., if looping { tok::PRIMARY } else { tok::MUTED }))
            .on_click(cx.listener(|this, _, _, cx| {
                this.ws.anim.studio.loop_enabled = !this.ws.anim.studio.loop_enabled;
                this.ws.anim.studio.theater.touch(Instant::now());
                cx.notify();
            }));
        let time = div().flex_none().font_family(FONT_MONO).font_weight(FontWeight::SEMIBOLD).text_size(u(11.5))
            .whitespace_nowrap().child(format!("F{frame:03}/{total} · {elapsed:.2}s"));
        let width = match self.lang { Lang::En => 222., Lang::Ja => 178., _ => 144. };
        div().flex().items_center().gap(u(6.)).min_w_0().text_color(c(tok::INK))
            .child(back).child(self.anim_play_button(if rhythm { 42. } else { 34. }, cx)).child(forward)
            .child(loop_button).child(time).child(self.anim_timeline(clip, total, rhythm, cx))
            .child(self.render_seg_control("ml-dk-spd", &speeds, speed, 28., |this, i, _, cx| {
                this.ws.anim.play.set_speed(PLAYBACK_SPEEDS[i]);
                this.ws.anim.studio.theater.touch(Instant::now());
                cx.notify();
            }, cx).w(u(158.)))
            .child(self.anim_camera_control("ml-dk-cam", cx).w(u(width)))
    }

    fn anim_timeline(&self, clip: Option<&AnimClipData>, total: u32, rhythm: bool, cx: &mut Context<Self>) -> Stateful<Div> {
        let play = &self.ws.anim.play;
        let progress = (play.frame / total as f32).clamp(0., 1.);
        let height = track_height(rhythm);
        let bounds = play.scrubber_bounds.clone();
        let contacts = self.ws.anim.selected_meta().map(|meta| anim_contacts(meta, clip, play.mirror)).unwrap_or_default();
        let width = bounds.get().map_or(320., |b| f32::from(b.size.width) / self.last_scale_out.effective_scale);
        let nodes = contact_layout(&contacts, total, play.frame, width, rhythm);
        let track = div().w_full().h(u(if rhythm { 2. } else { 5. })).rounded(u(99.)).bg(c(tok::TRACK)).overflow_hidden()
            .child(div().h_full().w(relative(progress)).bg(c(tok::PRIMARY)));
        div().id("ml-dk-scrub").relative().flex_1().min_w(u(62.)).mx(u(12.)).h(u(height))
            .flex().items_center().cursor(CursorStyle::PointingHand)
            .on_mouse_down(MouseButton::Left, cx.listener(move |this, ev: &MouseDownEvent, _, cx| {
                this.ws.anim.play.scrubbing = true;
                this.apply_anim_scrub_pos(ev.position, total);
                cx.notify();
            }))
            .on_mouse_move(cx.listener(move |this, ev: &MouseMoveEvent, _, cx| {
                if !this.ws.anim.play.scrubbing { return; }
                if ev.pressed_button == Some(MouseButton::Left) { this.apply_anim_scrub_pos(ev.position, total); }
                else { this.ws.anim.play.scrubbing = false; }
                cx.notify();
            }))
            .on_mouse_up(MouseButton::Left, cx.listener(|this, _, _, _| this.ws.anim.play.scrubbing = false))
            .on_mouse_up_out(MouseButton::Left, cx.listener(|this, _, _, _| this.ws.anim.play.scrubbing = false))
            .child(div().absolute().inset_0().child(canvas(move |b, _, _| bounds.set(Some(b)), |_, _, _, _| {}).size_full()))
            .child(track).when(rhythm, |d| d.children(beat_marks(progress))).child(playhead(progress, rhythm))
            .children(nodes.into_iter().map(|node| {
                let (frame, ref name) = contacts[node.index];
                let target = div().id(("ml-contact-node", node.index)).absolute().left_0().top(u(node.top))
                    .w_full().h(u(node.height)).flex().items_center().justify_center().cursor(CursorStyle::PointingHand)
                    .on_mouse_down(MouseButton::Left, cx.listener(move |this, _, _, cx| {
                        this.ws.anim.studio.theater.picker_open = false;
                        cx.stop_propagation();
                        this.ws.anim.play.scrubbing = false;
                        this.ws.anim.play.jump_to_frame_and_pause(frame as f32, total);
                        this.ws.anim.studio.theater.touch(Instant::now());
                        cx.notify();
                    }))
                    .child(diamond(node.hit, rhythm, node.height));
                div().absolute().left(relative(node.pct)).ml(u(-NODE_WIDTH * 0.5)).top_0().w(u(NODE_WIDTH)).h(u(height))
                    .child(target)
                    .when(node.label, |d| d.child(node_text(format!("F{frame}"), false)))
                    .when(rhythm && node.label && !name.is_empty(), |d| {
                        let short = name.replace("left_", "L·").replace("right_", "R·");
                        d.child(node_text(short, true))
                    })
            }))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pack_5079_contacts_get_separate_targets_and_only_the_nearest_label() {
        let contacts = [(64, String::new()), (67, String::new())];
        assert!(NODE_WIDTH >= 12.);
        for rhythm in [false, true] {
            for width in [160., 320., 900.] {
                for (current, nearest) in [(64., 0), (65.5, 0), (66., 1), (67., 1)] {
                    let nodes = contact_layout(&contacts, 167, current, width, rhythm);
                    let (a, b) = (&nodes[0], &nodes[1]);
                    assert!(a.pct < b.pct && a.top + a.height <= b.top);
                    assert!(nodes.iter().all(|node| node.height >= 12. && node.top + node.height <= track_height(rhythm)));
                    assert_eq!(nodes.iter().filter(|n| n.label).count(), 1);
                    assert!(nodes[nearest].hit && nodes[nearest].label);
                }
            }
        }
    }

    #[test]
    fn labels_reserve_both_pixel_width_and_eight_percent_of_the_track() {
        let contacts = [(10, String::new()), (17, String::new()), (28, String::new())];
        for (width, expected) in [(320., vec![1]), (1000., vec![1, 2])] {
            let nodes = contact_layout(&contacts, 100, 17., width, true);
            assert_eq!(nodes.iter().filter(|n| n.label).map(|n| n.index).collect::<Vec<_>>(), expected);
        }
    }
}
