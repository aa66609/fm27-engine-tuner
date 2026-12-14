//! Depth-sorted 25-joint tapered-capsule mannequins, soccer ball, contact ripples, and chip stacking.

use super::camera::{PaintCtx, ProjectedPt, build_tapered_capsule_path};
use super::pitch::{ChipStyle, PathBudget, paint_ground_ellipse, paint_stage_chip, stroke_polyline_3d};
use crate::tokens::{c, ca, tok};
use fm27_sandbox::pose::{RENDER_JOINT_COUNT, RenderJoint, RenderSkeletonFrame};
use gpui::{App, Hsla, PathBuilder, Window, point, px};
use std::f32::consts::{FRAC_PI_2, TAU};

/// Kit color palette for one mannequin on the 2.5D stage (`sandbox_visual_spec.md` §2.1 & §4.5).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct KitPalette {
    pub jersey: u32,
    pub shorts: u32,
    pub ring: u32,
    pub trim: Option<u32>,
    pub breathing_aura: bool,
}

/// Vanilla attacker kit (sky blue jersey, navy shorts, `NERF` ring).
pub const KIT_VANILLA: KitPalette = KitPalette {
    jersey: tok::KIT_VAN_JERSEY,
    shorts: tok::KIT_VAN_SHORTS,
    ring: tok::NERF,
    trim: None,
    breathing_aura: false,
};

/// Tuned attacker kit (emerald teal jersey, cream shorts, gold collar/cuffs, breathing aura).
pub const KIT_TUNED: KitPalette = KitPalette {
    jersey: tok::KIT_TUN_JERSEY,
    shorts: tok::KIT_TUN_SHORTS,
    ring: tok::PRIMARY,
    trim: Some(tok::GOLD),
    breathing_aura: true,
};

/// Defender kit (crimson jersey, slate shorts, crimson ring).
pub const KIT_DEFENDER: KitPalette = KitPalette {
    jersey: tok::KIT_DEF_JERSEY,
    shorts: tok::KIT_DEF_SHORTS,
    ring: tok::KIT_DEF_JERSEY,
    trim: None,
    breathing_aura: false,
};

/// WCAG-safe floating chip rendered on `STAGE_CHIP_A` (or an explicit semantic background).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StageChip {
    pub text: String,
    pub ink: u32,
    pub bg: Option<u32>,
    pub border: Option<u32>,
}

/// One mannequin actor rendered on a 2.5D stage pod.
#[derive(Debug, Clone)]
pub struct StageActorView {
    pub skeleton: RenderSkeletonFrame,
    pub kit: KitPalette,
    pub chip: Option<StageChip>,
}

/// Soccer ball state including aerial flight arc and 18-frame contact gold ripple.
#[derive(Debug, Clone)]
pub struct StageBallView {
    pub pos: [f32; 3],
    pub spin_rad: f32,
    pub flight_arc: Vec<[f32; 3]>,
    pub contact_ripple_age_frames: Option<f32>,
    pub contact_world_xz: Option<[f32; 2]>,
}

/// Level-of-detail tier enforcing the `<= 450` `paint_path` frame budget.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ActorLod {
    Full,
    NoOutline,
    NoArms,
}

/// Selects mannequin LOD from camera depth and remaining frame `paint_path` budget.
pub fn select_actor_lod(depth_m: f32, remaining_budget: usize, remaining_actors: usize) -> ActorLod {
    let per_actor = remaining_budget / remaining_actors.max(1);
    if per_actor < 18 || depth_m > 28.0 {
        ActorLod::NoArms
    } else if per_actor < 32 || depth_m > 21.0 {
        ActorLod::NoOutline
    } else {
        ActorLod::Full
    }
}

fn paint_capsule_raw(window: &mut Window, p0: (f32, f32), r0: f32, p1: (f32, f32), r1: f32, fill: Hsla, outline: Option<f32>, budget: &mut PathBudget) {
    if budget.spend(1) {
        if let Some(p) = build_tapered_capsule_path(p0, r0.max(1.2), p1, r1.max(1.0), None) {
            window.paint_path(p, fill);
        }
    }
    if let Some(ow) = outline.filter(|_| budget.spend(1)) {
        if let Some(p) = build_tapered_capsule_path(p0, r0.max(1.2), p1, r1.max(1.0), Some(ow)) {
            window.paint_path(p, c(tok::KIT_OUTLINE));
        }
    }
}

fn paint_capsule(window: &mut Window, a: ProjectedPt, b: ProjectedPt, r_m: (f32, f32), fill: Hsla, outline: Option<f32>, budget: &mut PathBudget) {
    paint_capsule_raw(window, (a.x(), a.y()), r_m.0 * a.scale_px_per_m, (b.x(), b.y()), r_m.1 * b.scale_px_per_m, fill, outline, budget);
}

/// Paints Layer 1: ground shadows, role rings, Tuned breathing gold aura, ball ground shadow & ripple.
pub(crate) fn paint_ground_layer(
    window: &mut Window,
    pctx: PaintCtx<'_>,
    actors: &[StageActorView],
    ball: Option<&StageBallView>,
    anim_time_sec: f32,
    budget: &mut PathBudget,
) {
    let pulse = 1.0 + 0.08 * (anim_time_sec * 1.2 * TAU).sin();
    for actor in actors {
        let p = actor.skeleton.joint(RenderJoint::Pelvis);
        let k = (1.0 - (actor.skeleton.pelvis_height - 0.85).clamp(0.0, 0.8) * 0.25).clamp(0.65, 1.0);
        paint_ground_ellipse(window, pctx, [p[0], 0.006, p[2]], [0.55 * k, 0.55 * k], None, ca(tok::TURF_SHADOW_A), budget);
        paint_ground_ellipse(window, pctx, [p[0], 0.008, p[2]], [0.32 * k, 0.32 * k], None, ca(tok::TURF_SHADOW_CORE_A), budget);
        paint_ground_ellipse(window, pctx, [p[0], 0.011, p[2]], [0.42, 0.42], Some(1.6 * pctx.s), c(actor.kit.ring), budget);
        if actor.kit.breathing_aura {
            paint_ground_ellipse(window, pctx, [p[0], 0.009, p[2]], [0.82 * pulse, 0.82 * pulse], None, ca(tok::AURA_OUTER_A), budget);
            paint_ground_ellipse(window, pctx, [p[0], 0.010, p[2]], [0.58 * pulse, 0.58 * pulse], None, ca(tok::AURA_A), budget);
            paint_ground_ellipse(window, pctx, [p[0], 0.012, p[2]], [0.58 * pulse, 0.58 * pulse], Some(1.4 * pctx.s), c(tok::GOLD), budget);
        }
    }
    if let Some(b) = ball {
        let h = (b.pos[1] - 0.11).max(0.0);
        let rad = (0.18 + h * 0.07).min(0.42);
        let alpha = ((1.0 - (h / 3.5).min(0.75)) * 90.0).round() as u32;
        paint_ground_ellipse(window, pctx, [b.pos[0], 0.009, b.pos[2]], [rad, rad], None, ca(0x0B1F_1400 | (alpha & 0xFF)), budget);
        if b.flight_arc.len() >= 2 {
            let ground_arc: Vec<[f32; 3]> = b.flight_arc.iter().map(|p| [p[0], 0.012, p[2]]).collect();
            let dots = [px(2.5 * pctx.s), px(3.5 * pctx.s)];
            stroke_polyline_3d(window, pctx, &ground_arc, 1.2 * pctx.s, Some(&dots), ca(tok::BALL_ARC_GROUND_A), budget);
        }
        if let Some(age) = b.contact_ripple_age_frames.filter(|&a| (0.0..=18.0).contains(&a)) {
            let t = age / 18.0;
            let a_byte = ((1.0 - t) * 210.0).round() as u32;
            let xz = b.contact_world_xz.unwrap_or([b.pos[0], b.pos[2]]);
            paint_ground_ellipse(window, pctx, [xz[0], 0.014, xz[1]], [0.24 + t * 1.15, 0.24 + t * 1.15], Some((2.2 * (1.0 - t * 0.5)) * pctx.s), ca((tok::GOLD << 8) | (a_byte & 0xFF)), budget);
        }
    }
}

/// Paints Layer 2 (depth-sorted mannequins and ball) and floating overlap-stacked `STAGE_CHIP_A` labels.
pub(crate) fn paint_sorted_entities(
    window: &mut Window,
    cx: &mut App,
    pctx: PaintCtx<'_>,
    actors: &[StageActorView],
    ball: Option<&StageBallView>,
    font_family: &'static str,
    budget: &mut PathBudget,
) {
    let mut order: Vec<(Option<usize>, f32)> = actors
        .iter()
        .enumerate()
        .map(|(i, a)| (Some(i), pctx.basis.to_cam(a.skeleton.joint(RenderJoint::Pelvis))[2]))
        .collect();
    if let Some(b) = ball {
        order.push((None, pctx.basis.to_cam(b.pos)[2]));
    }
    order.sort_by(|a, b| b.1.total_cmp(&a.1));

    let mut rem_actors = actors.len();
    for (slot, zc) in order {
        match slot {
            Some(idx) => {
                let lod = select_actor_lod(zc, budget.remaining(), rem_actors);
                paint_mannequin(window, pctx, &actors[idx], lod, budget);
                rem_actors = rem_actors.saturating_sub(1);
            }
            None => {
                if let Some(b) = ball {
                    paint_ball(window, pctx, b, budget);
                }
            }
        }
    }
    paint_stacked_actor_chips(window, cx, pctx, actors, font_family);
}

fn paint_mannequin(window: &mut Window, pctx: PaintCtx<'_>, actor: &StageActorView, lod: ActorLod, budget: &mut PathBudget) {
    let mut pj = [None; RENDER_JOINT_COUNT];
    for (dst, &pos) in pj.iter_mut().zip(&actor.skeleton.joints) {
        *dst = pctx.basis.project(pos, pctx.bounds);
    }
    let j = |id: RenderJoint| pj[id as usize];
    let ow = (lod == ActorLod::Full).then_some((1.25 * pctx.s).max(1.0));
    let draw_leg = |w: &mut Window, ids: [RenderJoint; 4], b: &mut PathBudget| {
        if let (Some(p0), Some(p1)) = (j(ids[0]), j(ids[1])) { paint_capsule(w, p0, p1, (0.095, 0.068), c(actor.kit.shorts), ow, b); }
        if let (Some(p0), Some(p1)) = (j(ids[1]), j(ids[2])) { paint_capsule(w, p0, p1, (0.064, 0.048), c(tok::SKIN), ow, b); }
        if let (Some(p0), Some(p1)) = (j(ids[2]), j(ids[3])) { paint_capsule(w, p0, p1, (0.052, 0.042), c(tok::BOOT), ow, b); }
    };
    let draw_arm = |w: &mut Window, ids: [RenderJoint; 4], b: &mut PathBudget| {
        if lod == ActorLod::NoArms { return; }
        if let (Some(p0), Some(p1)) = (j(ids[0]), j(ids[1])) { paint_capsule(w, p0, p1, (0.066, 0.056), c(actor.kit.jersey), ow, b); }
        if let (Some(p0), Some(p1)) = (j(ids[1]), j(ids[2])) {
            paint_capsule(w, p0, p1, (0.054, 0.044), c(tok::SKIN), ow, b);
            if let Some(trim) = actor.kit.trim.filter(|_| lod == ActorLod::Full) {
                let r = (0.058 * p0.scale_px_per_m).max(1.6);
                paint_capsule_raw(w, (p0.x(), p0.y()), r, (p0.x(), p0.y()), r, c(trim), None, b);
            }
        }
        if let (Some(p0), Some(p1)) = (j(ids[2]), j(ids[3])) { paint_capsule(w, p0, p1, (0.042, 0.036), c(tok::SKIN), ow, b); }
    };

    let l_leg = [RenderJoint::LeftUpLeg, RenderJoint::LeftLeg, RenderJoint::LeftFoot, RenderJoint::LeftToeBase];
    let r_leg = [RenderJoint::RightUpLeg, RenderJoint::RightLeg, RenderJoint::RightFoot, RenderJoint::RightToeBase];
    let l_arm = [RenderJoint::LeftShoulder, RenderJoint::LeftArm, RenderJoint::LeftForeArm, RenderJoint::LeftHand];
    let r_arm = [RenderJoint::RightShoulder, RenderJoint::RightArm, RenderJoint::RightForeArm, RenderJoint::RightHand];
    let (far_leg, near_leg) = if j(l_leg[0]).map(|p| p.depth).unwrap_or(0.0) >= j(r_leg[0]).map(|p| p.depth).unwrap_or(0.0) { (l_leg, r_leg) } else { (r_leg, l_leg) };
    let (far_arm, near_arm) = if j(l_arm[1]).map(|p| p.depth).unwrap_or(0.0) >= j(r_arm[1]).map(|p| p.depth).unwrap_or(0.0) { (l_arm, r_arm) } else { (r_arm, l_arm) };

    draw_leg(window, far_leg, budget);
    draw_arm(window, far_arm, budget);
    if let (Some(lu), Some(ru)) = (j(RenderJoint::LeftUpLeg), j(RenderJoint::RightUpLeg)) {
        paint_capsule(window, lu, ru, (0.095, 0.095), c(actor.kit.shorts), ow, budget);
        if let (Some(ls), Some(rs)) = (j(RenderJoint::LeftShoulder), j(RenderJoint::RightShoulder)) {
            let pts = [ls.pos, rs.pos, ru.pos, lu.pos];
            if budget.spend(1) {
                let mut pb = PathBuilder::fill();
                pb.add_polygon(&pts, true);
                if let Ok(path) = pb.build() { window.paint_path(path, c(actor.kit.jersey)); }
            }
            if let Some(w) = ow.filter(|_| budget.spend(1)) {
                let mut pb = PathBuilder::stroke(px(w));
                pb.add_polygon(&pts, true);
                if let Ok(path) = pb.build() { window.paint_path(path, c(tok::KIT_OUTLINE)); }
            }
            if let (Some(trim), Some(nk)) = (actor.kit.trim.filter(|_| lod == ActorLod::Full), j(RenderJoint::Neck)) {
                if budget.spend(1) {
                    let mut pb = PathBuilder::stroke(px((2.2 * pctx.s).max(1.2)));
                    pb.add_polygon(&[ls.pos, nk.pos, rs.pos], false);
                    if let Ok(path) = pb.build() { window.paint_path(path, c(trim)); }
                }
            }
        }
    }
    draw_leg(window, near_leg, budget);
    draw_arm(window, near_arm, budget);

    if let (Some(s3), Some(nk)) = (j(RenderJoint::Spine3), j(RenderJoint::Neck)) {
        paint_capsule(window, s3, nk, (0.055, 0.048), c(tok::SKIN), ow, budget);
    }
    if let Some(hd) = j(RenderJoint::Head) {
        let hr = (0.115 * hd.scale_px_per_m).max(2.5);
        paint_capsule_raw(window, (hd.x(), hd.y()), hr, (hd.x(), hd.y()), hr, c(tok::SKIN), ow, budget);
        let (hw, hf) = (actor.skeleton.joint(RenderJoint::Head), actor.skeleton.head_forward_gltf);
        if let (Some(tip), true) = (pctx.basis.project([hw[0] + hf[0] * 0.25, hw[1] + hf[1] * 0.25, hw[2] + hf[2] * 0.25], pctx.bounds), budget.spend(1)) {
            let (dx, dy) = (tip.x() - hd.x(), tip.y() - hd.y());
            let ang = if dx.hypot(dy) > 0.5 { dy.atan2(dx) } else if tip.depth < hd.depth { FRAC_PI_2 } else { -FRAC_PI_2 };
            let (half, vr) = (35.0_f32.to_radians(), hr * 0.78);
            let mut pb = PathBuilder::stroke(px((2.0 * pctx.s).max(1.2)));
            pb.move_to(point(px(hd.x() + (ang - half).cos() * vr), px(hd.y() + (ang - half).sin() * vr)));
            pb.arc_to(point(px(vr), px(vr)), px(0.0), false, true, point(px(hd.x() + (ang + half).cos() * vr), px(hd.y() + (ang + half).sin() * vr)));
            if let Ok(path) = pb.build() { window.paint_path(path, c(tok::KIT_OUTLINE)); }
        }
    }
}

fn paint_ball(window: &mut Window, pctx: PaintCtx<'_>, ball: &StageBallView, budget: &mut PathBudget) {
    if ball.flight_arc.len() >= 2 {
        let dash = [px(5.0 * pctx.s), px(4.0 * pctx.s)];
        stroke_polyline_3d(window, pctx, &ball.flight_arc, 1.6 * pctx.s, Some(&dash), ca(tok::BALL_ARC_A), budget);
    }
    let Some(pt) = pctx.basis.project(ball.pos, pctx.bounds) else { return; };
    let r = (0.115 * pt.scale_px_per_m).max(3.6 * pctx.s);
    if let Some(age) = ball.contact_ripple_age_frames.filter(|&a| (0.0..=6.0).contains(&a)) {
        let alpha = ((1.0 - age / 6.0) * 190.0).round() as u32;
        paint_capsule_raw(window, (pt.x(), pt.y()), r * 1.9, (pt.x(), pt.y()), r * 1.9, ca((tok::GOLD << 8) | (alpha & 0xFF)), None, budget);
    }
    paint_capsule_raw(window, (pt.x(), pt.y()), r, (pt.x(), pt.y()), r, c(tok::BALL), Some((1.25 * pctx.s).max(1.0)), budget);
    if budget.spend(1) {
        let (px_off, py_off, pr) = (ball.spin_rad.cos() * r * 0.30, ball.spin_rad.sin() * r * 0.26, (r * 0.36).max(1.2));
        let pts: Vec<_> = (0..5)
            .map(|i| {
                let a = ball.spin_rad - FRAC_PI_2 + (i as f32) * TAU / 5.0;
                point(px(pt.x() + px_off + a.cos() * pr), px(pt.y() + py_off + a.sin() * pr))
            })
            .collect();
        let mut pb = PathBuilder::fill();
        pb.add_polygon(&pts, true);
        if let Ok(path) = pb.build() { window.paint_path(path, c(tok::BOOT)); }
    }
}

/// Resolves vertical overlap among floating actor chips so labels never collide.
pub fn stack_chip_positions(anchors: &[(f32, f32, f32)], chip_h: f32) -> Vec<(f32, f32)> {
    let mut placed: Vec<(f32, f32, f32)> = Vec::with_capacity(anchors.len());
    let mut out = vec![(0.0f32, 0.0f32); anchors.len()];
    let mut indices: Vec<usize> = (0..anchors.len()).collect();
    indices.sort_by(|&a, &b| anchors[a].0.total_cmp(&anchors[b].0));
    for idx in indices {
        let (x, mut y, w) = anchors[idx];
        for _ in 0..6 {
            if !placed.iter().any(|&(px_, py_, pw)| (x - px_).abs() < (w + pw) * 0.5 + 4.0 && (y - py_).abs() < chip_h + 3.0) {
                break;
            }
            y -= chip_h + 4.0;
        }
        placed.push((x, y, w));
        out[idx] = (x, y);
    }
    out
}

fn paint_stacked_actor_chips(window: &mut Window, cx: &mut App, pctx: PaintCtx<'_>, actors: &[StageActorView], font_family: &'static str) {
    let items: Vec<_> = actors
        .iter()
        .filter_map(|actor| {
            let chip = actor.chip.as_ref()?;
            let hd = pctx.basis.project(actor.skeleton.joint(RenderJoint::Head), pctx.bounds)?;
            let est_w = (chip.text.chars().count() as f32) * 6.5 * pctx.s + 16.0 * pctx.s;
            let head_r = (0.12 * hd.scale_px_per_m).max(4.0 * pctx.s);
            Some((chip, hd.x(), hd.y() - head_r - 14.0 * pctx.s, est_w))
        })
        .collect();
    let anchors: Vec<_> = items.iter().map(|&(_, x, y, w)| (x, y, w)).collect();
    let min_y = f32::from(pctx.bounds.origin.y) + 32.0 * pctx.s;
    for ((chip, _, _, _), (x, y)) in items.into_iter().zip(stack_chip_positions(&anchors, 19.0 * pctx.s)) {
        let style = ChipStyle { ink_hex: chip.ink, bg_override: chip.bg, border_hex: chip.border, font_family };
        paint_stage_chip(window, cx, point(px(x), px(y.max(min_y))), &chip.text, style, pctx.s);
    }
}
