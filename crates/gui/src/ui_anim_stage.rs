//! Center solo 2.5D stage, async `AnimCatalog` loader, keyboard bindings, and 2-row playback controls.

use crate::anim_desk::{CatalogLoadState, PLAYBACK_SPEEDS};
use crate::anim_text::{self, AnimText};
use crate::app::TunerApp;
use crate::stage25d::{
    CameraPreset, IconKind, KIT_TUNED, KitPalette, SoloStageView, StageActorView, StageBallView,
    StageCamera, StageInteraction, icon_canvas, render_ghost_mannequin_canvas,
    render_solo_stage_canvas, spin_quat_to_25d_rad,
};
use crate::stage3d_host::{Stage3dLoadState, camera_to_3d, kit3d_solo};
use crate::tokens::{FONT_MONO, c, tok, u};
use crate::ui_ws_switch::bench_frame;
use crate::ws::Workspace;
use fm27_sandbox::pose::{RenderJoint, RenderSkeletonFrame, SolvedFrameResult};
use fm27_sandbox::sianim::{AnimCatalog, AnimClipData, DEFAULT_SIANIM_REL_PATH};
use fm27_sandbox::sim::DangerZone;
use fm27_stage3d::{
    ActorRender3d, BallRender3d, OverlayRender3d, Stage3dEngine, StageRenderRequest,
    load_or_extract_fm27_assets,
};
use gpui::{
    AnyElement, Context, CursorStyle, Div, FontWeight, IntoElement, KeyDownEvent, MouseButton,
    MouseDownEvent, MouseMoveEvent, Pixels, Point, SharedString, Stateful, Window, canvas, div,
    prelude::*, relative,
};
use std::{rc::Rc, time::Instant};

const SOLO_KIT: KitPalette = KitPalette { breathing_aura: false, ..KIT_TUNED };

fn build_solo_stage3d_req(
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
            show_pod_ring: false, danger_zone: DangerZone::Open, root_trail_xz: trail_xz,
            ..OverlayRender3d::default()
        },
        anim_time_sec,
    }
}

fn stage_icon_btn(id: &'static str, icon: IconKind, primary: bool) -> Stateful<Div> {
    div()
        .id(id).flex_none().w(u(28.)).h(u(28.)).rounded(u(7.))
        .flex().items_center().justify_center().cursor(CursorStyle::PointingHand)
        .when(primary, |d| d.bg(c(tok::PRIMARY)).hover(|s| s.bg(c(tok::PRIMARY_HOVER))))
        .when(!primary, |d| {
            d.bg(c(tok::SURFACE)).border_1().border_color(c(tok::LINE_STRONG))
                .hover(|s| s.border_color(c(tok::PRIMARY)))
        })
        .child(icon_canvas(icon, 12., if primary { tok::PRIMARY_INK } else { tok::INK }))
}

fn toggle_chip(id: &'static str, icon: IconKind, label: &'static str, on: bool) -> Stateful<Div> {
    div()
        .id(id).flex_none().h(u(26.)).px(u(9.)).rounded(u(7.)).border_1()
        .flex().items_center().gap(u(5.)).text_size(u(11.)).font_weight(FontWeight::SEMIBOLD)
        .whitespace_nowrap().cursor(CursorStyle::PointingHand)
        .when(on, |d| d.bg(c(tok::PRIMARY_SOFT)).border_color(c(tok::PRIMARY)).text_color(c(tok::PRIMARY)))
        .when(!on, |d| {
            d.bg(c(tok::SURFACE)).border_color(c(tok::LINE_STRONG)).text_color(c(tok::MUTED))
                .hover(|s| s.border_color(c(tok::PRIMARY)).text_color(c(tok::INK)))
        })
        .child(icon_canvas(icon, 12., if on { tok::PRIMARY } else { tok::MUTED }))
        .child(label)
}

impl TunerApp {
    /// Ensures background FM27 3D asset extraction and `Stage3dEngine` initialization is running or ready.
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

    /// Starts an asynchronous read-only scan of `<fm27_dir>/shared/data/sianim/` and reloads 3D assets.
    pub(crate) fn start_anim_catalog_load(&mut self, cx: &mut Context<Self>) {
        self.reload_anim_catalog(true, cx);
    }

    /// Refreshes `AnimCatalog` and `SianimDiskStatus` asynchronously, optionally forcing a 3D reload.
    pub(crate) fn reload_anim_catalog(&mut self, force_stage3d: bool, cx: &mut Context<Self>) {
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
            let catalog = cx
                .background_executor()
                .spawn(async move { AnimCatalog::load_from_sianim_dir(&sianim_dir) })
                .await;
            let _ = this.update(cx, |app, cx| {
                if app.ws.anim.finish_catalog_load(gen_id, catalog) {
                    if app.ws.anim.search_query.is_empty() {
                        crate::ui_anim_rail::clear_anim_search_editor(&mut app.editing, &app.active_edit_bounds);
                    }
                    app.on_anim_catalog_ready(cx);
                    cx.notify();
                }
            });
        })
        .detach();
    }

    /// Switches to the Animation Library and focuses `pack:{clip_id}` (for Sandbox preview buttons).
    pub(crate) fn open_anim_clip_by_id(&mut self, clip_id: u32, cx: &mut Context<Self>) {
        crate::ui_anim_rail::clear_anim_search_editor(&mut self.editing, &self.active_edit_bounds);
        self.switch_workspace(Workspace::AnimLib);
        if self.ws.anim.load_state == CatalogLoadState::Idle {
            self.start_anim_catalog_load(cx);
        }
        let _ = self.ws.anim.jump_to_clip_by_id(clip_id as usize);
        cx.notify();
    }

    /// Handles non-editing Animation Library shortcuts (`Space`, `Left`, `Right`, `[`, `]`).
    pub(crate) fn handle_anim_keys(&mut self, ev: &KeyDownEvent, cx: &mut Context<Self>) -> bool {
        if self.ws.active != Workspace::AnimLib || self.editing.is_some() || self.modal.is_some() {
            return false;
        }
        let m = &ev.keystroke.modifiers;
        if m.control || m.alt || m.platform {
            return false;
        }
        match ev.keystroke.key.as_str() {
            "space" => self.ws.anim.play.toggle_play(),
            "left" => {
                let total = self.ws.anim.selected_meta().map_or(1, |m| m.frames);
                self.ws.anim.play.step_frame(-1.0, total);
            }
            "right" => {
                let total = self.ws.anim.selected_meta().map_or(1, |m| m.frames);
                self.ws.anim.play.step_frame(1.0, total);
            }
            "[" => { let _ = self.ws.anim.step_clip(-1); }
            "]" => { let _ = self.ws.anim.step_clip(1); }
            _ => return false,
        }
        cx.notify();
        true
    }

    fn apply_anim_scrub_pos(&mut self, pos: Point<Pixels>, total_frames: u32) {
        let Some(b) = self.ws.anim.play.scrubber_bounds.get() else { return; };
        let (ox, w): (f32, f32) = (b.origin.x.into(), b.size.width.into());
        if w <= 2.0 { return; }
        let px_x: f32 = pos.x.into();
        let frac = ((px_x - ox) / w).clamp(0.0, 1.0);
        self.ws.anim.play.jump_to_frame_and_pause(frac * total_frames.saturating_sub(1) as f32, total_frames);
    }

    /// Renders the center column of the Animation Library (`Ctrl+5`).
    pub(crate) fn render_anim_stage(&mut self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        if self.ws.anim.load_state == CatalogLoadState::Idle {
            self.start_anim_catalog_load(cx);
        } else {
            self.ensure_stage3d_load(false, cx);
        }
        match self.ws.anim.load_state {
            CatalogLoadState::Loaded => {}
            st => {
                self.ws.stage3d.borrow_mut().drop_slot_image("anim-solo-stage", window);
                let scanning = matches!(st, CatalogLoadState::Idle | CatalogLoadState::Scanning { .. });
                return self.render_anim_empty_card(scanning, cx);
            }
        }

        let total_frames = self.ws.anim.selected_meta().map(|m| m.frames);
        let advanced = self.ws.anim.play.advance_clock(Instant::now(), total_frames);
        let evaluated = self.ws.anim.evaluate_current_frame();
        if advanced && evaluated.is_some() {
            window.request_animation_frame();
        }
        let lang = self.lang;
        if let Some((clip, solved, render, trail_xz, spin_q)) = evaluated {
            let total = clip.total_frames.max(1);
            let cur_f = self.ws.anim.play.frame.round() as u32;
            let on_off = |v| anim_text::text(if v { AnimText::StateOn } else { AnimText::StateOff }, lang);
            let telemetry = format!(
                "{} {} · {} {} · {:.2}× · F {:03}/{:03}",
                anim_text::text(AnimText::MirrorLbl, lang), on_off(self.ws.anim.play.mirror),
                anim_text::text(AnimText::RootMotionLbl, lang), on_off(self.ws.anim.play.root_motion),
                self.ws.anim.play.speed, cur_f, total,
            );
            let contact_chip = render.active_contact_node.as_deref()
                .zip(self.ws.anim.play.active_contact_within(&clip, 6.0))
                .map(|(node, ev)| format!("{}: {node} (F{})", anim_text::text(AnimText::BallNodePrefix, lang), ev.frame))
                .or_else(|| render.ball_is_estimated.then(|| anim_text::text(AnimText::EstimatedBallChip, lang).to_owned()));
            let ball_ripple = self.ws.anim.play.contact_ripple_age(&clip);
            let ball_spin = render.ball_pos_gltf.map(|_| spin_q);
            let ball = render.ball_pos_gltf.map(|pos| StageBallView {
                pos, spin_rad: spin_quat_to_25d_rad(spin_q), opacity: 1.0, flight_arc: Vec::new(),
                contact_ripple_age_frames: ball_ripple, contact_world_xz: render.contact_world_xz,
            });
            let cam = if self.ws.anim.play.root_motion {
                let o = render.root_offset_gltf;
                self.ws.anim.play.camera.with_target([o[0], 0.85, o[2]])
            } else {
                self.ws.anim.play.camera
            };
            let trail_3d = if self.ws.anim.play.root_motion { trail_xz.clone() } else { Vec::new() };
            let req3d = build_solo_stage3d_req(&clip, solved, &render, &cam, (ball_spin, ball_ripple), trail_3d, self.ws.anim.play.anim_clock_sec);
            let entity = cx.entity().clone();
            let on_interact: Rc<dyn Fn(StageInteraction, &mut Window, &mut gpui::App)> = Rc::new(move |ev, _, app| {
                entity.update(app, |this, cx| { this.ws.anim.play.apply_interaction(ev); cx.notify(); });
            });
            let view = SoloStageView {
                id: "anim-solo-stage".into(), camera: cam,
                actor: StageActorView { skeleton: render, kit: SOLO_KIT, chip: None }, ball,
                root_trail_xz: trail_xz, show_root_trail: self.ws.anim.play.root_motion,
                telemetry_top_left: Some(telemetry), contact_chip,
                anim_time_sec: self.ws.anim.play.anim_clock_sec, lang,
                stage3d: Some((self.ws.stage3d.clone(), req3d)),
            };
            let stage = render_solo_stage_canvas(view, self.ws.anim.play.stage_drag.clone(), on_interact);
            let controls = self.render_anim_controls(&clip, cx);
            bench_frame().child(div().flex_1().min_h_0().w_full().child(stage)).child(controls).into_any_element()
        } else {
            self.ws.stage3d.borrow_mut().drop_slot_image("anim-solo-stage", window);
            bench_frame().items_center().justify_center().child(
                div().w(u(340.)).p(u(18.)).rounded(u(10.)).bg(c(tok::SURFACE_SUBTLE)).border_1().border_color(c(tok::LINE))
                    .flex().flex_col().items_center().gap(u(10.))
                    .child(render_ghost_mannequin_canvas(200., 136., lang))
                    .child(div().text_size(u(13.)).font_weight(FontWeight::SEMIBOLD).text_color(c(tok::INK)).child(anim_text::text(AnimText::NoMatches, lang)))
                    .child(
                        div().id("anim-stage-clear").h(u(28.)).px(u(12.)).rounded(u(7.))
                            .border_1().border_color(c(tok::LINE_STRONG)).bg(c(tok::SURFACE))
                            .hover(|s| s.border_color(c(tok::PRIMARY)).text_color(c(tok::PRIMARY)))
                            .text_size(u(11.5)).font_weight(FontWeight::MEDIUM).text_color(c(tok::INK))
                            .flex().items_center().cursor(CursorStyle::PointingHand)
                            .on_click(cx.listener(|this, _, _, cx| { this.clear_anim_filters(); cx.notify(); }))
                            .child(anim_text::text(AnimText::ClearFilters, lang)),
                    ),
            ).into_any_element()
        }
    }

    fn render_anim_empty_card(&self, scanning: bool, cx: &mut Context<Self>) -> AnyElement {
        let lang = self.lang;
        let (title, body) = if scanning {
            (anim_text::text(AnimText::ScanningTitle, lang), anim_text::text(AnimText::ScanningSub, lang))
        } else {
            (anim_text::text(AnimText::MissingTitle, lang), anim_text::text(AnimText::MissingBody, lang))
        };
        bench_frame().items_center().justify_center().child(
            div().w(u(420.)).p(u(20.)).rounded(u(10.)).bg(c(tok::SURFACE_SUBTLE)).border_1().border_color(c(tok::LINE))
                .flex().flex_col().items_center().gap(u(12.))
                .child(render_ghost_mannequin_canvas(240., 160., lang))
                .child(div().text_size(u(15.)).font_weight(FontWeight::BOLD).text_color(c(tok::INK)).text_center().child(title))
                .child(div().text_size(u(12.)).line_height(u(17.5)).text_color(c(tok::MUTED)).text_center().child(body))
                .when(!scanning, |d| {
                    d.child(
                        div().flex().items_center().gap(u(8.)).pt(u(4.))
                            .child(
                                div().id("anim-empty-rescan").h(u(30.)).px(u(12.)).rounded(u(7.))
                                    .border_1().border_color(c(tok::LINE_STRONG)).bg(c(tok::SURFACE))
                                    .hover(|s| s.border_color(c(tok::PRIMARY)).text_color(c(tok::PRIMARY)))
                                    .text_size(u(12.)).font_weight(FontWeight::MEDIUM).text_color(c(tok::INK))
                                    .flex().items_center().cursor(CursorStyle::PointingHand)
                                    .on_click(cx.listener(|this, _, _, cx| { this.start_anim_catalog_load(cx); cx.notify(); }))
                                    .child(anim_text::text(AnimText::RescanBtn, lang)),
                            )
                            .child(
                                div().id("anim-empty-pick").h(u(30.)).px(u(14.)).rounded(u(7.))
                                    .bg(c(tok::PRIMARY)).hover(|s| s.bg(c(tok::PRIMARY_HOVER)))
                                    .text_size(u(12.)).font_weight(FontWeight::SEMIBOLD).text_color(c(tok::PRIMARY_INK))
                                    .flex().items_center().cursor(CursorStyle::PointingHand)
                                    .on_click(cx.listener(|this, _, _, cx| this.action_browse_fm27_folder(cx)))
                                    .child(anim_text::text(AnimText::ChooseFolderBtn, lang)),
                            ),
                    )
                }),
        ).into_any_element()
    }

    fn render_anim_controls(&self, clip: &AnimClipData, cx: &mut Context<Self>) -> AnyElement {
        let lang = self.lang;
        let total = clip.total_frames.max(1);
        let cur_f = self.ws.anim.play.frame.round() as u32;
        let frac = (self.ws.anim.play.frame / total.saturating_sub(1).max(1) as f32).clamp(0.0, 1.0);
        let speed_idx = PLAYBACK_SPEEDS.iter().position(|&s| (s - self.ws.anim.play.speed).abs() < 0.05).unwrap_or(2);
        let speed_labels = [SharedString::from("0.25×"), SharedString::from("0.5×"), SharedString::from("1×")];
        let speed_seg = self.render_seg_control("anim-spd", &speed_labels, speed_idx, 26., |this, idx, _, cx| {
            this.ws.anim.play.set_speed(PLAYBACK_SPEEDS[idx]);
            cx.notify();
        }, cx);

        let cam_idx = match self.ws.anim.play.camera.preset { CameraPreset::Broadcast => 0, CameraPreset::Closeup => 1, CameraPreset::TopDown => 2 };
        let cam_labels = [AnimText::CamBroadcast, AnimText::CamCloseup, AnimText::CamTopDown].map(|k| SharedString::from(anim_text::text(k, lang)));
        let cam_seg = self.render_seg_control("anim-cam", &cam_labels, cam_idx, 26., |this, idx, _, cx| {
            this.ws.anim.play.camera.set_preset(CameraPreset::ALL[idx]); cx.notify();
        }, cx);

        let bounds_cell = self.ws.anim.play.scrubber_bounds.clone();
        let contact_fracs: Vec<f32> = clip.genuine_contacts()
            .map(|c| (c.frame as f32 / total.saturating_sub(1).max(1) as f32).clamp(0.0, 1.0))
            .collect();
        let scrubber = div()
            .id("anim-scrubber").relative().flex_1().min_w(u(80.)).h(u(24.)).flex().items_center().cursor(CursorStyle::PointingHand)
            .on_mouse_down(MouseButton::Left, cx.listener(move |this, ev: &MouseDownEvent, _, cx| {
                this.ws.anim.play.scrubbing = true; this.apply_anim_scrub_pos(ev.position, total); cx.notify();
            }))
            .on_mouse_move(cx.listener(move |this, ev: &MouseMoveEvent, _, cx| {
                if this.ws.anim.play.scrubbing {
                    if ev.pressed_button == Some(MouseButton::Left) { this.apply_anim_scrub_pos(ev.position, total); }
                    else { this.ws.anim.play.scrubbing = false; }
                    cx.notify();
                }
            }))
            .on_mouse_up(MouseButton::Left, cx.listener(|this, _, _, cx| { this.ws.anim.play.scrubbing = false; cx.notify(); }))
            .on_mouse_up_out(MouseButton::Left, cx.listener(|this, _, _, cx| { this.ws.anim.play.scrubbing = false; cx.notify(); }))
            .child(div().absolute().inset_0().child(canvas(move |b, _, _| { bounds_cell.set(Some(b)); }, |_, _, _, _| {}).size_full()))
            .child(div().relative().w_full().h(u(6.)).rounded(u(999.)).bg(c(tok::TRACK)).overflow_hidden().child(div().h_full().w(relative(frac)).bg(c(tok::PRIMARY))))
            .children(contact_fracs.into_iter().map(|cf| div().absolute().left(relative(cf)).top(u(5.)).w(u(2.)).h(u(14.)).rounded(u(1.)).bg(c(tok::GOLD_INK))))
            .child(div().absolute().left(relative(frac)).ml(u(-6.)).w(u(12.)).h(u(12.)).rounded(u(999.)).bg(c(tok::SURFACE)).border_2().border_color(c(tok::PRIMARY)));

        let row1 = div().flex().items_center().gap(u(6.))
            .child(stage_icon_btn("anim-play", if self.ws.anim.play.playing { IconKind::IconPause } else { IconKind::IconPlay }, true).on_click(cx.listener(|this, _, _, cx| { this.ws.anim.play.toggle_play(); cx.notify(); })))
            .child(stage_icon_btn("anim-step-b", IconKind::IconStepBack, false).on_click(cx.listener(move |this, _, _, cx| { this.ws.anim.play.step_frame(-1.0, total); cx.notify(); })))
            .child(stage_icon_btn("anim-step-f", IconKind::IconStepFwd, false).on_click(cx.listener(move |this, _, _, cx| { this.ws.anim.play.step_frame(1.0, total); cx.notify(); })))
            .child(speed_seg).child(scrubber)
            .child(div().flex_none().font_family(FONT_MONO).text_size(u(11.)).font_weight(FontWeight::SEMIBOLD).text_color(c(tok::INK)).child(format!("{cur_f:03}/{total:03}")));

        let row2 = div().flex().items_center().justify_between().gap(u(8.))
            .child(
                div().flex().items_center().gap(u(6.))
                    .child(toggle_chip("anim-mirror", IconKind::IconMirror, anim_text::text(AnimText::MirrorLbl, lang), self.ws.anim.play.mirror).on_click(cx.listener(|this, _, _, cx| { this.ws.anim.play.toggle_mirror(); cx.notify(); })))
                    .child(toggle_chip("anim-root", IconKind::IconRootTrail, anim_text::text(AnimText::RootMotionLbl, lang), self.ws.anim.play.root_motion).on_click(cx.listener(|this, _, _, cx| { this.ws.anim.play.toggle_root_motion(); cx.notify(); }))),
            )
            .child(cam_seg);

        div().flex_none().flex().flex_col().gap(u(6.)).pt(u(2.)).child(row1).child(row2).into_any_element()
    }
}
