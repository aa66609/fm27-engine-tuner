use crate::anim_desk::CatalogLoadState;
use crate::anim_text::{self, AnimText};
use crate::app::{EditTarget, TunerApp};
use crate::stage25d::{
    KIT_TUNED, KitPalette, SoloStageView, StageActorView, StageBallView, StageCamera,
    StageInteraction, render_ghost_mannequin_canvas, render_solo_stage_canvas, spin_quat_to_25d_rad,
};
use crate::stage3d_host::{Stage3dLoadState, camera_to_3d, kit3d_solo};
use crate::tokens::{c, tok, u};
use crate::ui_anim_rail::clear_anim_search_editor;
use crate::ui_ws_switch::bench_frame;
use crate::ws::Workspace;
use fm27_sandbox::pose::{RenderJoint, RenderSkeletonFrame, SolvedFrameResult};
use fm27_sandbox::sianim::{AnimCatalog, AnimClipData, DEFAULT_SIANIM_REL_PATH};
use fm27_sandbox::sim::DangerZone;
use fm27_stage3d::{
    ActorRender3d, BallRender3d, OverlayRender3d, Stage3dEngine, StageRenderRequest,
    load_or_extract_fm27_assets,
};
use gpui::{AnyElement, Context, CursorStyle, FontWeight, KeyDownEvent, Pixels, Point, Window, div, prelude::*};
use std::{rc::Rc, sync::Arc, time::Instant};

const SOLO_KIT: KitPalette = KitPalette { breathing_aura: false, ..KIT_TUNED };

pub(crate) fn build_solo_stage3d_req(
    clip: &AnimClipData,
    solved: SolvedFrameResult,
    render: &RenderSkeletonFrame,
    cam: &StageCamera,
    ball_fx: (Option<[f32; 4]>, Option<f32>),
    trail_xz: Vec<[f32; 2]>,
    anim_time_sec: f32,
) -> StageRenderRequest {
    let hip = render.joint(RenderJoint::Pelvis);
    let (ball_spin, ball_ripple) = ball_fx;
    let ball = render.ball_pos_gltf.map(|pos| BallRender3d {
        pos, spin_quat: ball_spin.unwrap_or([0.0, 0.0, 0.0, 1.0]), opacity: 1.0,
        contact_flash: render.contact_flash, contact_ripple_age_frames: ball_ripple,
        contact_world_xz: render.contact_world_xz, flight_arc: Vec::new(),
    });
    StageRenderRequest {
        width: 640, height: 480, camera: camera_to_3d(cam),
        actors: vec![ActorRender3d {
            gender: clip.rig_gender, world_anchor_xz: [0.0, 0.0], yaw_rad: 0.0,
            hips_world_xz: [hip[0], hip[2]], pelvis_height: render.pelvis_height,
            bone_world_local: Some(solved.bone_world_gltf), kit: kit3d_solo(),
        }],
        ball,
        overlay: OverlayRender3d {
            show_pod_ring: false, show_actor_rings: true, danger_zone: DangerZone::Open, root_trail_xz: trail_xz,
            ..OverlayRender3d::default()
        },
        anim_time_sec,
    }
}

impl TunerApp {
    pub(crate) fn ensure_stage3d_load(&mut self, force: bool, cx: &mut Context<Self>) {
        let Some(dir) = self.fm27_info.as_ref().map(|i| i.path.clone()) else {
            if force { self.ws.stage3d.borrow_mut().reset_unavailable(); }
            return;
        };
        let gen_id = {
            let mut host = self.ws.stage3d.borrow_mut();
            if !force && host.loaded_dir() == Some(dir.as_path()) && host.load_state() == Stage3dLoadState::Unavailable {
                return;
            }
            host.begin_load(dir.clone(), force)
        };
        let Some(gen_id) = gen_id else { return };
        cx.spawn(async move |this, cx| {
            let res = cx.background_executor().spawn(async move {
                load_or_extract_fm27_assets(&dir).and_then(|assets| Stage3dEngine::try_new(&assets))
            }).await;
            let _ = this.update(cx, |app, cx| {
                if app.ws.stage3d.borrow_mut().finish_load(gen_id, res.ok()) { cx.notify(); }
            });
        }).detach();
    }

    pub(crate) fn start_anim_catalog_load(&mut self, cx: &mut Context<Self>) {
        self.reload_anim_catalog(true, cx);
    }

    pub(crate) fn reload_anim_catalog(&mut self, force_stage3d: bool, cx: &mut Context<Self>) {
        clear_anim_search_editor(&mut self.editing, &self.active_edit_bounds);
        self.refresh_sianim_disk_status(cx);
        self.ensure_stage3d_load(force_stage3d, cx);
        let gen_id = self.ws.anim.begin_catalog_load();
        let Some(sianim_dir) = self.fm27_info.as_ref().map(|i| i.path.join(DEFAULT_SIANIM_REL_PATH)) else {
            let empty = AnimCatalog::load_from_sianim_dir(std::path::Path::new(""));
            self.ws.anim.finish_catalog_load(gen_id, empty);
            self.on_anim_catalog_ready(cx);
            cx.notify();
            return;
        };
        cx.spawn(async move |this, cx| {
            let catalog = cx.background_executor().spawn(async move {
                AnimCatalog::load_from_sianim_dir(&sianim_dir)
            }).await;
            let _ = this.update(cx, |app, cx| {
                if app.ws.anim.finish_catalog_load(gen_id, catalog) {
                    app.on_anim_catalog_ready(cx);
                    cx.notify();
                }
            });
        }).detach();
    }

    pub(crate) fn open_anim_clip_by_id(&mut self, clip_id: u32, cx: &mut Context<Self>) {
        clear_anim_search_editor(&mut self.editing, &self.active_edit_bounds);
        self.switch_workspace(Workspace::AnimLib);
        if self.ws.anim.load_state == CatalogLoadState::Idle { self.start_anim_catalog_load(cx); }
        self.ws.anim.jump_to_clip_by_id(clip_id as usize);
        cx.notify();
    }

    pub(crate) fn exit_anim_presentation(&mut self, window: &mut Window) {
        let hud = &mut self.ws.anim.studio.theater;
        hud.set_mode(false, Instant::now());
        hud.studio_fullscreen = false;
        if window.is_fullscreen() { window.toggle_fullscreen(); }
    }

    fn dismiss_anim_layer(&mut self, window: &mut Window) -> bool {
        let studio = &mut self.ws.anim.studio;
        if studio.warn_vanilla_hidden.take().is_some() { return true; }
        if studio.theater.picker_open {
            studio.theater.picker_open = false;
        } else if studio.theater.mode || studio.theater.studio_fullscreen || window.is_fullscreen() {
            self.exit_anim_presentation(window);
        } else {
            return false;
        }
        true
    }

    pub(crate) fn handle_anim_keys(&mut self, ev: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let mods = &ev.keystroke.modifiers;
        if self.ws.active != Workspace::AnimLib || self.editing.is_some() || self.modal.is_some()
            || mods.control || mods.alt || mods.platform { return false; }
        let key = ev.keystroke.key.to_ascii_lowercase();
        if key == "escape" {
            if !self.dismiss_anim_layer(window) { return false; }
            cx.notify();
            return true;
        }
        if !self.ws.anim.is_loaded() { return false; }
        if ev.is_held && matches!(key.as_str(), "space" | "t" | "m") { return true; }
        self.ws.anim.studio.theater.touch(Instant::now());
        let total = self.ws.anim.selected_meta().map(|m| m.frames);
        match key.as_str() {
            "space" => self.ws.anim.play.toggle_play(total),
            "left" => self.ws.anim.play.step_frame(-1., total.unwrap_or(1)),
            "right" => self.ws.anim.play.step_frame(1., total.unwrap_or(1)),
            "[" => { self.ws.anim.step_clip(-1); }
            "]" => { self.ws.anim.step_clip(1); }
            "/" => {
                self.exit_anim_presentation(window);
                self.ws.anim.studio.finder_collapsed = false;
                self.begin_edit(EditTarget::AnimSearch, window, cx);
            }
            "m" => self.ws.anim.play.toggle_mirror(),
            "t" => self.toggle_stage_theater(window),
            _ => return false,
        }
        cx.notify();
        true
    }

    pub(crate) fn apply_anim_scrub_pos(&mut self, pos: Point<Pixels>, total_frames: u32) {
        let Some(b) = self.ws.anim.play.scrubber_bounds.get() else { return; };
        let width = f32::from(b.size.width);
        if width <= 2.0 { return; }
        let frac = (f32::from(pos.x - b.origin.x) / width).clamp(0., 1.);
        self.ws.anim.play.jump_to_frame_and_pause(frac * total_frames as f32, total_frames);
    }

    pub(crate) fn render_anim_solo_canvas_only(
        &mut self, window: &mut Window, cx: &mut Context<Self>,
    ) -> Option<(AnyElement, Arc<AnimClipData>)> {
        let total = self.ws.anim.selected_meta().map(|m| m.frames);
        let looping = self.ws.anim.studio.loop_enabled;
        let advanced = self.ws.anim.play.advance_clock_with_loop(Instant::now(), total, looping);
        let (clip, solved, render, trail_xz, spin_q) = self.ws.anim.evaluate_current_frame()?;
        if advanced { window.request_animation_frame(); }
        let play = &self.ws.anim.play;
        let lang = self.lang;
        let contact_chip = render.active_contact_node.as_deref()
            .zip(play.active_contact_within(&clip, 3.0))
            .map(|(node, ev)| format!("{}: {node} (F{})", anim_text::text(AnimText::BallNodePrefix, lang), ev.frame))
            .or_else(|| render.ball_is_estimated.then(|| anim_text::text(AnimText::EstimatedBallChip, lang).to_owned()));
        let ball_ripple = play.contact_ripple_age(&clip);
        let ball_spin = render.ball_pos_gltf.map(|_| spin_q);
        let ball = render.ball_pos_gltf.map(|pos| StageBallView {
            pos, spin_rad: spin_quat_to_25d_rad(spin_q), opacity: 1., flight_arc: Vec::new(),
            contact_ripple_age_frames: ball_ripple, contact_world_xz: render.contact_world_xz,
        });
        let cam = if play.root_motion {
            let o = render.root_offset_gltf;
            play.camera.with_target([o[0], 0.85, o[2]])
        } else { play.camera };
        let req3d = build_solo_stage3d_req(&clip, solved, &render, &cam, (ball_spin, ball_ripple), trail_xz.clone(), play.anim_clock_sec);
        let entity = cx.entity().clone();
        let on_interact: Rc<dyn Fn(StageInteraction, &mut Window, &mut gpui::App)> = Rc::new(move |ev, _, app| {
            entity.update(app, |this, cx| { this.ws.anim.play.apply_interaction(ev); cx.notify(); });
        });
        let view = SoloStageView {
            id: "anim-solo-stage".into(), camera: cam,
            actor: StageActorView { skeleton: render, kit: SOLO_KIT, chip: None }, ball,
            root_trail_xz: trail_xz, show_root_trail: play.root_motion,
            telemetry_top_left: None, contact_chip, anim_time_sec: play.anim_clock_sec, lang,
            stage3d: Some((self.ws.stage3d.clone(), req3d)),
        };
        Some((render_solo_stage_canvas(view, play.stage_drag.clone(), on_interact), clip))
    }

    pub(crate) fn anim_stage_content(
        &mut self, window: &mut Window, cx: &mut Context<Self>,
    ) -> (AnyElement, Option<Arc<AnimClipData>>) {
        if let Some((stage, clip)) = self.render_anim_solo_canvas_only(window, cx) {
            return (stage, Some(clip));
        }
        self.ws.stage3d.borrow_mut().drop_slot_image("anim-solo-stage", window);
        let empty = div().flex_1().flex().flex_col().items_center().justify_center().gap(u(8.))
            .text_size(u(13.)).text_color(c(tok::MUTED))
            .child(render_ghost_mannequin_canvas(200., 136., self.lang))
            .child(anim_text::text(AnimText::NoMatches, self.lang))
            .child(self.anim_clear_link("anim-stage-clear", cx));
        (empty.into_any_element(), None)
    }

    pub(crate) fn render_anim_stage(&mut self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        if self.ws.anim.load_state == CatalogLoadState::Idle { self.start_anim_catalog_load(cx); }
        else { self.ensure_stage3d_load(false, cx); }
        if !self.ws.anim.is_loaded() {
            self.ws.stage3d.borrow_mut().drop_slot_image("anim-solo-stage", window);
            return self.render_anim_empty_card(self.ws.anim.is_scanning(), cx);
        }
        let (stage, clip) = self.anim_stage_content(window, cx);
        bench_frame().child(div().flex_1().min_h_0().w_full().child(stage))
            .child(self.anim_transport(clip.as_deref(), false, cx))
            .child(self.anim_pose_switches(cx)).into_any_element()
    }

    pub(crate) fn render_anim_empty_card(&self, scanning: bool, cx: &mut Context<Self>) -> AnyElement {
        let lang = self.lang;
        let (title, body) = if scanning {
            (AnimText::ScanningTitle, AnimText::ScanningSub)
        } else { (AnimText::MissingTitle, AnimText::MissingBody) };
        bench_frame().items_center().justify_center().child(
            div().w(u(420.)).p(u(20.)).rounded(u(10.)).bg(c(tok::SURFACE_SUBTLE)).border_1().border_color(c(tok::LINE))
                .flex().flex_col().items_center().gap(u(12.))
                .child(render_ghost_mannequin_canvas(240., 160., lang))
                .child(div().text_size(u(15.)).font_weight(FontWeight::BOLD).text_color(c(tok::INK)).text_center().child(anim_text::text(title, lang)))
                .child(div().text_size(u(12.)).line_height(u(17.5)).text_color(c(tok::MUTED)).text_center().child(anim_text::text(body, lang)))
                .when(!scanning, |d| d.child(
                    div().flex().items_center().gap(u(8.)).pt(u(4.))
                        .child(div().id("anim-empty-rescan").h(u(30.)).px(u(12.)).rounded(u(7.))
                            .border_1().border_color(c(tok::LINE_STRONG)).bg(c(tok::SURFACE))
                            .hover(|s| s.border_color(c(tok::PRIMARY)).text_color(c(tok::PRIMARY)))
                            .text_size(u(12.)).font_weight(FontWeight::MEDIUM).text_color(c(tok::INK))
                            .flex().items_center().cursor(CursorStyle::PointingHand)
                            .on_click(cx.listener(|this, _, _, cx| { this.start_anim_catalog_load(cx); cx.notify(); }))
                            .child(anim_text::text(AnimText::RescanBtn, lang)))
                        .child(div().id("anim-empty-pick").h(u(30.)).px(u(14.)).rounded(u(7.))
                            .bg(c(tok::PRIMARY)).hover(|s| s.bg(c(tok::PRIMARY_HOVER)))
                            .text_size(u(12.)).font_weight(FontWeight::SEMIBOLD).text_color(c(tok::PRIMARY_INK))
                            .flex().items_center().cursor(CursorStyle::PointingHand)
                            .on_click(cx.listener(|this, _, _, cx| this.action_browse_fm27_folder(cx)))
                            .child(anim_text::text(AnimText::ChooseFolderBtn, lang))),
                )),
        ).into_any_element()
    }
}
