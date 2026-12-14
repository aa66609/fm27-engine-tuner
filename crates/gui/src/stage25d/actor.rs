//! Depth-sorted 25-joint volumetric capsule mannequins, shaded soccer ball, contact ripples, and chip stacking.

use super::camera::{PaintCtx, compute_tapered_capsule};
use super::pitch::{ChipStyle, PathBudget, paint_ground_ellipse, paint_stage_chip, stroke_polyline_3d};
use crate::tokens::{c, ca, tok};
use fm27_sandbox::pose::{RenderJoint, RenderSkeletonFrame};
use gpui::{App, FillOptions, Hsla, PathBuilder, PathStyle, Window, point, px};
use std::f32::consts::{FRAC_PI_2, TAU};

/// Kit color palette for one mannequin on the 2.5D stage.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct KitPalette {
    pub jersey: u32,
    pub shorts: u32,
    pub ring: u32,
    pub trim: Option<u32>,
    pub breathing_aura: bool,
}

/// Vanilla attacker kit (sky blue jersey, navy shorts, `NERF` ring).
pub const KIT_VANILLA: KitPalette = KitPalette { jersey: tok::KIT_VAN_JERSEY, shorts: tok::KIT_VAN_SHORTS, ring: tok::NERF, trim: None, breathing_aura: false };

/// Tuned attacker kit (emerald teal jersey, cream shorts, gold collar/cuffs, breathing aura).
pub const KIT_TUNED: KitPalette = KitPalette { jersey: tok::KIT_TUN_JERSEY, shorts: tok::KIT_TUN_SHORTS, ring: tok::PRIMARY, trim: Some(tok::GOLD), breathing_aura: true };

/// Defender kit (crimson jersey, slate shorts, crimson ring).
pub const KIT_DEFENDER: KitPalette = KitPalette { jersey: tok::KIT_DEF_JERSEY, shorts: tok::KIT_DEF_SHORTS, ring: tok::KIT_DEF_JERSEY, trim: None, breathing_aura: false };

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
    pub opacity: f32,
    pub flight_arc: Vec<[f32; 3]>,
    pub contact_ripple_age_frames: Option<f32>,
    pub contact_world_xz: Option<[f32; 2]>,
}

/// Level-of-detail tier enforcing the `<= 450` `paint_path` frame budget.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ActorLod { Full, NoOutline, NoArms }

/// Selects mannequin LOD from camera depth and remaining frame `paint_path` budget.
pub fn select_actor_lod(depth_m: f32, remaining_budget: usize, remaining_actors: usize) -> ActorLod {
    let per_actor = remaining_budget / remaining_actors.max(1);
    if per_actor < 18 || depth_m > 28.0 { ActorLod::NoArms } else if per_actor < 32 || depth_m > 21.0 { ActorLod::NoOutline } else { ActorLod::Full }
}

/// Natural hair tones (espresso, dark brown, chestnut, dark blonde) cycled by actor slot, mirrored in the 3D spec.
const HAIR: [u32; 4] = [0x2B1D14, 0x4A3020, 0x7A4E2D, 0xA88452];
/// Unit stage-space vector pointing toward the daylight sun.
const SUN_DIR: [f32; 3] = [-0.4964, 0.7672, -0.4062];
/// Shaded-sphere ball tones for the shadow and sunlit hemispheres.
const BALL_SHADE: u32 = 0xBFC9C2;
const BALL_LIT: u32 = 0xEEF1EC;
/// Color slot for capsules that only widen the outline silhouette under-fill.
const OUTLINE_ONLY: usize = usize::MAX;

/// Screen-space capsule end disc `(x, y, radius_px)`.
type Disc = (f32, f32, f32);

/// One screen-space capsule assigned to a color slot of a depth layer.
#[derive(Clone, Copy)]
struct Seg { a: Disc, b: Disc, slot: usize, outline: bool }

fn dot3(a: [f32; 3], b: [f32; 3]) -> f32 { a[0] * b[0] + a[1] * b[1] + a[2] * b[2] }
fn lerp3(a: [f32; 3], b: [f32; 3], t: f32) -> [f32; 3] { [a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t, a[2] + (b[2] - a[2]) * t] }

/// Fraction of a body axis spread across the screen: `1` when the chest faces the camera, `0` in side profile.
fn lateral_visibility(axis: [f32; 3], view_fwd: [f32; 3]) -> f32 {
    let len = dot3(axis, axis).sqrt();
    if len < 1e-4 { 1.0 } else { (1.0 - (dot3(axis, view_fwd) / len).powi(2)).max(0.0).sqrt() }
}

/// Elliptical torso cross-section radius blended from depth (side profile) to width (frontal) for the current view.
fn torso_radius(width_m: f32, depth_m: f32, lateral: f32) -> f32 { depth_m + (width_m - depth_m) * lateral.clamp(0.0, 1.0) }

/// Socks follow the shorts for defenders and the jersey otherwise.
fn sock_color(kit: KitPalette) -> u32 { if kit.jersey == tok::KIT_DEF_JERSEY { kit.shorts } else { kit.jersey } }

fn c_op(hex: u32, op: f32) -> Hsla { ca((hex << 8) | ((op.clamp(0.0, 1.0) * 255.0).round() as u32 & 0xFF)) }
fn mix_hex(a: u32, b: u32, t: f32) -> u32 {
    let ch = |s: u32| { let (x, y) = (((a >> s) & 0xFF) as f32, ((b >> s) & 0xFF) as f32); ((x + (y - x) * t).round() as u32) << s };
    ch(16) | ch(8) | ch(0)
}

/// Screen-space unit direction toward the sun for the current camera (straight up when the sun is on the view axis).
fn screen_light(pctx: PaintCtx<'_>) -> (f32, f32) {
    let (lx, ly) = (dot3(SUN_DIR, pctx.basis.right), dot3(SUN_DIR, pctx.basis.cam_up));
    let l = lx.hypot(ly);
    if l > 0.15 { (lx / l, -ly / l) } else { (0.0, -1.0) }
}

/// Appends one tapered capsule sub-path; discs become 0.02px capsules so every sub-path shares one winding.
fn push_capsule(pb: &mut PathBuilder, a: Disc, b: Disc) {
    let geom = |a: Disc, b: Disc| compute_tapered_capsule((a.0, a.1), a.2, (b.0, b.1), b.2);
    let m = if a.2 >= b.2 { a } else { b };
    let Some(g) = geom(a, b).or_else(|| geom((m.0 - 0.01, m.1, m.2), (m.0 + 0.01, m.1, m.2))) else { return; };
    let p = |q: (f32, f32)| point(px(q.0), px(q.1));
    pb.move_to(p(g.a_pos));
    pb.line_to(p(g.b_pos));
    pb.arc_to(point(px(g.r1), px(g.r1)), px(0.0), g.large_arc_end, g.sweep, p(g.b_neg));
    pb.line_to(p(g.a_neg));
    pb.arc_to(point(px(g.r0), px(g.r0)), px(0.0), g.large_arc_start, g.sweep, p(g.a_pos));
    pb.close();
}

/// Fills the non-zero union of capsules with one `paint_path` call (skipped when empty).
fn union_fill(window: &mut Window, discs: impl Iterator<Item = (Disc, Disc)>, color: Hsla, budget: &mut PathBudget) {
    let mut pb = PathBuilder::fill().with_style(PathStyle::Fill(FillOptions::non_zero()));
    let n = discs.fold(0usize, |n, (a, b)| { push_capsule(&mut pb, a, b); n + 1 });
    if n > 0 && budget.spend(1) { if let Ok(path) = pb.build() { window.paint_path(path, color); } }
}

/// Paints one depth layer: one grown `KIT_OUTLINE` silhouette under-fill, then one union path per color slot.
fn paint_layer(window: &mut Window, segs: &[Seg], palette: &[Hsla], ow: Option<f32>, budget: &mut PathBudget) {
    let grow = |d: Disc, w: f32| (d.0, d.1, d.2 + w);
    if let Some(w) = ow { union_fill(window, segs.iter().filter(|s| s.outline).map(|s| (grow(s.a, w), grow(s.b, w))), c(tok::KIT_OUTLINE), budget); }
    for (slot, &color) in palette.iter().enumerate() {
        union_fill(window, segs.iter().filter(|s| s.slot == slot).map(|s| (s.a, s.b)), color, budget);
    }
}

/// Paints Layer 1: ground shadows, role rings, Tuned breathing gold aura, ball ground shadow & ripple.
pub(crate) fn paint_ground_layer(
    window: &mut Window, pctx: PaintCtx<'_>, actors: &[StageActorView], ball: Option<&StageBallView>,
    anim_time_sec: f32, show_ring: bool, budget: &mut PathBudget,
) {
    let pulse = 1.0 + 0.08 * (anim_time_sec * 1.2 * TAU).sin();
    for actor in actors {
        let p = actor.skeleton.joint(RenderJoint::Pelvis);
        let k = (1.0 - (actor.skeleton.pelvis_height - 0.85).clamp(0.0, 0.8) * 0.25).clamp(0.65, 1.0);
        paint_ground_ellipse(window, pctx, [p[0], 0.006, p[2]], [0.55 * k, 0.55 * k], None, ca(tok::TURF_SHADOW_A), budget);
        paint_ground_ellipse(window, pctx, [p[0], 0.008, p[2]], [0.32 * k, 0.32 * k], None, ca(tok::TURF_SHADOW_CORE_A), budget);
        if !show_ring { continue; }
        paint_ground_ellipse(window, pctx, [p[0], 0.011, p[2]], [0.42, 0.42], Some(1.6 * pctx.s), c(actor.kit.ring), budget);
        if actor.kit.breathing_aura {
            paint_ground_ellipse(window, pctx, [p[0], 0.009, p[2]], [0.82 * pulse, 0.82 * pulse], None, ca(tok::AURA_OUTER_A), budget);
            paint_ground_ellipse(window, pctx, [p[0], 0.010, p[2]], [0.58 * pulse, 0.58 * pulse], None, ca(tok::AURA_A), budget);
            paint_ground_ellipse(window, pctx, [p[0], 0.012, p[2]], [0.58 * pulse, 0.58 * pulse], Some(1.4 * pctx.s), c(tok::GOLD), budget);
        }
    }
    if let Some(b) = ball {
        let op = b.opacity.clamp(0.0, 1.0);
        if op > 0.015 {
            let h = (b.pos[1] - 0.11).max(0.0);
            let (rad, alpha) = ((0.18 + h * 0.07).min(0.42), ((1.0 - (h / 3.5).min(0.75)) * 90.0 * op).round() as u32);
            if alpha > 0 { paint_ground_ellipse(window, pctx, [b.pos[0], 0.009, b.pos[2]], [rad, rad], None, ca(0x0B1F_1400 | (alpha & 0xFF)), budget); }
            if b.flight_arc.len() >= 2 {
                let ground_arc: Vec<[f32; 3]> = b.flight_arc.iter().map(|p| [p[0], 0.012, p[2]]).collect();
                stroke_polyline_3d(window, pctx, &ground_arc, 1.2 * pctx.s, Some(&[px(2.5 * pctx.s), px(3.5 * pctx.s)]), c_op(tok::BALL_ARC_GROUND_A >> 8, op * ((tok::BALL_ARC_GROUND_A & 0xFF) as f32 / 255.0)), budget);
            }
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
pub(crate) fn paint_sorted_entities(window: &mut Window, cx: &mut App, pctx: PaintCtx<'_>, actors: &[StageActorView], ball: Option<&StageBallView>, font_family: &'static str, budget: &mut PathBudget) {
    let mut order: Vec<(Option<usize>, f32)> = actors.iter().enumerate().map(|(i, a)| (Some(i), pctx.basis.to_cam(a.skeleton.joint(RenderJoint::Pelvis))[2])).collect();
    order.extend(ball.map(|b| (None, pctx.basis.to_cam(b.pos)[2])));
    order.sort_by(|a, b| b.1.total_cmp(&a.1));
    let mut rem_actors = actors.len();
    for (slot, zc) in order {
        if let Some(idx) = slot {
            let lod = select_actor_lod(zc, budget.remaining(), rem_actors);
            paint_mannequin(window, pctx, &actors[idx], HAIR[idx % HAIR.len()], lod, budget);
            rem_actors = rem_actors.saturating_sub(1);
        } else if let Some(b) = ball {
            paint_ball(window, pctx, b, budget);
        }
    }
    paint_stacked_actor_chips(window, cx, pctx, actors, font_family);
}

/// Volumetric mannequin: far limbs, elliptical spine/shoulder torso, near limbs, then neck/hair/face (`<= 25` paths at `Full`).
fn paint_mannequin(window: &mut Window, pctx: PaintCtx<'_>, actor: &StageActorView, hair: u32, lod: ActorLod, budget: &mut PathBudget) {
    use RenderJoint as J;
    let (sk, kit, full) = (&actor.skeleton, actor.kit, lod == ActorLod::Full);
    let ow = full.then_some((1.25 * pctx.s).max(1.0));
    let proj = |w: [f32; 3]| pctx.basis.project(w, pctx.bounds);
    let at = |a: J, b: J, t: f32, r: f32| proj(lerp3(sk.joint(a), sk.joint(b), t)).map(|p| (p.x(), p.y(), (r * p.scale_px_per_m).max(1.0)));
    let push = |v: &mut Vec<Seg>, a: Option<Disc>, b: Option<Disc>, slot: usize, outline: bool| v.extend(a.zip(b).map(|(a, b)| Seg { a, b, slot, outline }));
    let side = |[ul, lg, ft, tb]: [J; 4], [sh, ar, fa, ha]: [J; 4]| {
        let mut v = Vec::with_capacity(14);
        push(&mut v, at(ul, lg, 0.62, 0.071), at(ul, lg, 1.0, 0.060), 0, true);
        push(&mut v, at(lg, ft, 0.0, 0.058), at(lg, ft, 0.24, 0.060), 0, true);
        push(&mut v, at(ul, lg, 0.0, 0.096), at(ul, lg, 0.62, 0.080), 1, false);
        push(&mut v, at(ul, lg, 0.3, 0.090), at(ul, lg, 0.62, 0.080), OUTLINE_ONLY, true);
        push(&mut v, at(lg, ft, 0.24, 0.062), at(lg, ft, 1.0, 0.043), 2, true);
        push(&mut v, at(ft, tb, 0.0, 0.050), at(ft, tb, 1.0, 0.044), 3, true);
        if lod != ActorLod::NoArms {
            push(&mut v, at(ar, fa, 0.35, 0.056), at(ar, fa, 1.0, 0.047), 4, true);
            push(&mut v, at(fa, ha, 0.0, 0.046), at(fa, ha, 1.0, 0.037), 4, true);
            push(&mut v, at(fa, ha, 1.0, 0.040), at(fa, ha, 1.28, 0.034), 4, true);
            push(&mut v, at(sh, ar, 0.0, 0.078), at(sh, ar, 1.0, 0.072), 5, false);
            push(&mut v, at(ar, fa, 0.0, 0.071), at(ar, fa, 0.35, 0.065), 5, false);
            push(&mut v, at(ar, fa, 0.2, 0.068), at(ar, fa, 0.35, 0.065), OUTLINE_ONLY, true);
            push(&mut v, at(ar, fa, 0.28, 0.069).filter(|_| full && kit.trim.is_some()), at(ar, fa, 0.40, 0.067), 6, false);
        }
        v
    };
    let (skin, jersey, shorts) = (c(tok::SKIN), c(kit.jersey), c(kit.shorts));
    let side_pal = [skin, shorts, c(sock_color(kit)), c(tok::BOOT), skin, jersey, c(kit.trim.unwrap_or(kit.jersey))];

    let axis = |a: J, b: J| { let (p, q) = (sk.joint(a), sk.joint(b)); [q[0] - p[0], q[1] - p[1], q[2] - p[2]] };
    let lat_hip = lateral_visibility(axis(J::LeftUpLeg, J::RightUpLeg), pctx.basis.forward);
    let lat_sh = lateral_visibility(axis(J::LeftShoulder, J::RightShoulder), pctx.basis.forward);
    let (r_waist, r_ribs, r_chest) = (torso_radius(0.145, 0.112, lat_hip), torso_radius(0.155, 0.115, lat_sh), torso_radius(0.170, 0.120, lat_sh));
    let mut torso = Vec::with_capacity(10);
    push(&mut torso, at(J::LeftUpLeg, J::RightUpLeg, 0.0, 0.105), at(J::LeftUpLeg, J::RightUpLeg, 1.0, 0.105), 0, true);
    push(&mut torso, at(J::Pelvis, J::Spine, 0.35, r_waist), at(J::Pelvis, J::Spine, 1.0, r_waist), 1, true);
    push(&mut torso, at(J::Spine, J::Spine2, 0.0, r_waist), at(J::Spine, J::Spine2, 1.0, r_ribs), 1, true);
    push(&mut torso, at(J::Spine2, J::Spine3, 0.0, r_ribs), at(J::Spine2, J::Spine3, 0.65, r_chest), 1, true);
    push(&mut torso, at(J::LeftShoulder, J::RightShoulder, 0.0, 0.08), at(J::LeftShoulder, J::RightShoulder, 1.0, 0.08), 1, true);
    let (lx, ly) = screen_light(pctx);
    let lit = |d: Disc| (d.0 + lx * d.2 * 0.2, d.1 + ly * d.2 * 0.2, d.2 * 0.8);
    let highlight: Vec<Seg> = torso.iter().filter(|s| full && s.slot == 1).map(|s| Seg { a: lit(s.a), b: lit(s.b), slot: 2, outline: false }).collect();
    torso.extend(highlight);
    let torso_pal = [shorts, if full { c(mix_hex(kit.jersey, tok::KIT_OUTLINE, 0.22)) } else { jersey }, jersey];

    let mut head = Vec::with_capacity(5);
    push(&mut head, at(J::Spine3, J::Neck, 0.0, 0.056), at(J::Spine3, J::Neck, 1.0, 0.050), 2, true);
    let collar = at(J::Spine3, J::Neck, 0.2, 0.085).filter(|_| full);
    push(&mut head, collar, collar, 0, false);
    let (hd, pelvis) = (proj(sk.joint(J::Head)), proj(sk.joint(J::Pelvis)));
    let mut visor = None;
    if let Some(hd) = hd {
        let hr = (0.115 * hd.scale_px_per_m).max(2.5);
        head.push(Seg { a: (hd.x(), hd.y(), hr), b: (hd.x(), hd.y(), hr), slot: 1, outline: true });
        let (hw, hf) = (sk.joint(J::Head), sk.head_forward_gltf);
        if let Some(tip) = proj([hw[0] + hf[0] * 0.25, hw[1] + hf[1] * 0.25, hw[2] + hf[2] * 0.25]) {
            let k = (0.25 * hd.scale_px_per_m).max(1e-3);
            let (vx, vy) = ((tip.x() - hd.x()) / k, (tip.y() - hd.y()) / k);
            if (hd.depth - tip.depth) / 0.25 > -0.35 {
                let (ox, oy) = (vx * 0.16 * hr, (0.12 + vy * 0.06) * hr);
                let shrink = (0.16 * hr / ox.hypot(oy).max(1e-3)).min(1.0);
                let face = (hd.x() + ox * shrink, hd.y() + oy * shrink, hr * 0.84);
                head.push(Seg { a: face, b: face, slot: 2, outline: false });
            }
            visor = (vx.hypot(vy) > 0.35).then(|| (hd, hr, vy.atan2(vx)));
        }
    }
    let head_pal = [c(kit.trim.unwrap_or(kit.shorts)), c(hair), skin];

    let l_side = ([J::LeftUpLeg, J::LeftLeg, J::LeftFoot, J::LeftToeBase], [J::LeftShoulder, J::LeftArm, J::LeftForeArm, J::LeftHand]);
    let r_side = ([J::RightUpLeg, J::RightLeg, J::RightFoot, J::RightToeBase], [J::RightShoulder, J::RightArm, J::RightForeArm, J::RightHand]);
    let depth = |s: &([J; 4], [J; 4])| proj(sk.joint(s.0[0])).map_or(0.0, |p| p.depth) + proj(sk.joint(s.1[1])).map_or(0.0, |p| p.depth);
    let (far, near) = if depth(&l_side) >= depth(&r_side) { (l_side, r_side) } else { (r_side, l_side) };
    let head_first = matches!((hd, pelvis), (Some(h), Some(p)) if h.depth > p.depth + 0.35);

    paint_layer(window, &side(far.0, far.1), &side_pal, ow, budget);
    if head_first { paint_layer(window, &head, &head_pal, ow, budget); }
    paint_layer(window, &torso, &torso_pal, ow, budget);
    paint_layer(window, &side(near.0, near.1), &side_pal, ow, budget);
    if !head_first { paint_layer(window, &head, &head_pal, ow, budget); }
    if let Some((hd, hr, ang)) = visor.filter(|_| budget.spend(1)) {
        let (half, vr) = (35.0_f32.to_radians(), hr * 0.78);
        let mut pb = PathBuilder::stroke(px((2.0 * pctx.s).max(1.2)));
        pb.move_to(point(px(hd.x() + (ang - half).cos() * vr), px(hd.y() + (ang - half).sin() * vr)));
        pb.arc_to(point(px(vr), px(vr)), px(0.0), false, true, point(px(hd.x() + (ang + half).cos() * vr), px(hd.y() + (ang + half).sin() * vr)));
        if let Ok(path) = pb.build() { window.paint_path(path, c(tok::KIT_OUTLINE)); }
    }
}

/// Shaded soccer ball: outline, shadow/sunlit hemispheres, rotating foreshortened pentagon panels, specular glint.
fn paint_ball(window: &mut Window, pctx: PaintCtx<'_>, ball: &StageBallView, budget: &mut PathBudget) {
    let op = ball.opacity.clamp(0.0, 1.0);
    if op <= 0.015 { return; }
    if ball.flight_arc.len() >= 2 {
        stroke_polyline_3d(window, pctx, &ball.flight_arc, 1.6 * pctx.s, Some(&[px(5.0 * pctx.s), px(4.0 * pctx.s)]), c_op(tok::BALL_ARC_A >> 8, op * ((tok::BALL_ARC_A & 0xFF) as f32 / 255.0)), budget);
    }
    let Some(pt) = pctx.basis.project(ball.pos, pctx.bounds) else { return; };
    let (x, y, r, l) = (pt.x(), pt.y(), (0.115 * pt.scale_px_per_m).max(3.6 * pctx.s), screen_light(pctx));
    let disc = |k: f32, rk: f32| { let d = (x + l.0 * k * r, y + l.1 * k * r, rk * r); std::iter::once((d, d)) };
    if let Some(age) = ball.contact_ripple_age_frames.filter(|&a| (0.0..=6.0).contains(&a)) {
        let alpha = ((1.0 - age / 6.0) * 190.0 * op).round() as u32;
        union_fill(window, disc(0.0, 1.9), ca((tok::GOLD << 8) | (alpha & 0xFF)), budget);
    }
    union_fill(window, disc(0.0, 1.0 + (1.25 * pctx.s).max(1.0) / r), c_op(tok::KIT_OUTLINE, op), budget);
    union_fill(window, disc(0.0, 1.0), c_op(BALL_SHADE, op), budget);
    union_fill(window, disc(0.12, 0.86), c_op(BALL_LIT, op), budget);
    if budget.spend(1) {
        let s = ball.spin_rad;
        let pentagon = |cx: f32, cy: f32, rot: f32, (rr, rt): (f32, f32)| -> Vec<_> {
            (0..5).map(|i| { let (t, (ux, uy)) = (i as f32 * TAU / 5.0, (rot.cos(), rot.sin())); let (a, b) = (t.cos() * rr, t.sin() * rt); point(px(cx + ux * a - uy * b), px(cy + uy * a + ux * b)) }).collect()
        };
        let mut pb = PathBuilder::fill();
        pb.add_polygon(&pentagon(x + s.cos() * r * 0.26, y + s.sin() * r * 0.22, s - FRAC_PI_2, (r * 0.27, r * 0.27)), true);
        for k in 0..5 {
            let a = s + (k as f32 + 0.5) * TAU / 5.0;
            pb.add_polygon(&pentagon(x + a.cos() * r * 0.74, y + a.sin() * r * 0.74, a, (r * 0.11, r * 0.19)), true);
        }
        if let Ok(path) = pb.build() { window.paint_path(path, c_op(tok::BOOT, op)); }
    }
    union_fill(window, disc(0.44, 0.17), c_op(tok::BALL, op), budget);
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
            if !placed.iter().any(|&(px_, py_, pw)| (x - px_).abs() < (w + pw) * 0.5 + 4.0 && (y - py_).abs() < chip_h + 3.0) { break; }
            y -= chip_h + 4.0;
        }
        placed.push((x, y, w));
        out[idx] = (x, y);
    }
    out
}

pub(crate) fn paint_stacked_actor_chips(window: &mut Window, cx: &mut App, pctx: PaintCtx<'_>, actors: &[StageActorView], font_family: &'static str) {
    let items: Vec<_> = actors.iter().filter_map(|actor| {
        let chip = actor.chip.as_ref()?;
        let hd = pctx.basis.project(actor.skeleton.joint(RenderJoint::Head), pctx.bounds)?;
        let est_w = (chip.text.chars().count() as f32) * 6.5 * pctx.s + 16.0 * pctx.s;
        let head_r = (0.12 * hd.scale_px_per_m).max(4.0 * pctx.s);
        Some((chip, hd.x(), hd.y() - head_r - 14.0 * pctx.s, est_w))
    }).collect();
    let anchors: Vec<_> = items.iter().map(|&(_, x, y, w)| (x, y, w)).collect();
    let min_y = f32::from(pctx.bounds.origin.y) + 32.0 * pctx.s;
    for ((chip, _, _, _), (x, y)) in items.into_iter().zip(stack_chip_positions(&anchors, 19.0 * pctx.s)) {
        let style = ChipStyle { ink_hex: chip.ink, bg_override: chip.bg, border_hex: chip.border, font_family };
        paint_stage_chip(window, cx, point(px(x), px(y.max(min_y))), &chip.text, style, pctx.s);
    }
}

#[cfg(test)]
mod tests {
    use super::{KIT_DEFENDER, KIT_TUNED, KIT_VANILLA, lateral_visibility, push_capsule, sock_color, torso_radius};
    use crate::tokens::tok;
    use gpui::{FillOptions, PathBuilder, PathStyle};

    #[test]
    fn side_profile_torso_keeps_volume_instead_of_collapsing_to_a_ribbon() {
        let (side, front) = (lateral_visibility([0.0, 0.0, 0.36], [0.0, 0.0, 1.0]), lateral_visibility([-0.36, 0.0, 0.0], [0.0, 0.0, 1.0]));
        assert!(side < 1e-4 && (front - 1.0).abs() < 1e-4);
        assert!((torso_radius(0.17, 0.12, side) - 0.12).abs() < 1e-6, "side profile keeps chest depth");
        assert!((torso_radius(0.17, 0.12, front) - 0.17).abs() < 1e-6, "frontal view shows full chest width");
    }

    #[test]
    fn socks_follow_shorts_for_defenders_and_jersey_otherwise() {
        assert_eq!(sock_color(KIT_DEFENDER), tok::KIT_DEF_SHORTS);
        assert_eq!(sock_color(KIT_VANILLA), tok::KIT_VAN_JERSEY);
        assert_eq!(sock_color(KIT_TUNED), tok::KIT_TUN_JERSEY);
    }

    #[test]
    fn overlapping_capsules_and_discs_union_into_one_nonzero_path() {
        let mut pb = PathBuilder::fill().with_style(PathStyle::Fill(FillOptions::non_zero()));
        push_capsule(&mut pb, (0.0, 0.0, 12.0), (60.0, 0.0, 8.0));
        push_capsule(&mut pb, (60.0, 0.0, 9.0), (60.0, 0.0, 9.0));
        push_capsule(&mut pb, (30.0, 0.0, 4.0), (30.0, 1.0, 20.0));
        assert!(format!("{:?}", pb.build().expect("union path tessellates")).contains("bounds: Bounds"));
    }
}
