//! Dynamic 3D tactical pitch-floor overlay geometry and analytic ground shadow uniforms.

use super::math::{CameraFrame, add3, scale3, sub3};
use crate::scene::StageRenderRequest;
use bytemuck::{Pod, Zeroable};
use std::f32::consts::TAU;

/// Maximum actors encoded into the analytic ground-shadow uniform buffer per frame.
pub const MAX_SHADOW_ACTORS: usize = 32;

const RING_SEGMENTS: usize = 48;
const SECTOR_SEGMENTS: usize = 20;
const NEAR_OVERLAY_Z: f32 = 0.28;

const KIT_OUTLINE_HEX: u32 = 0x102019;
const GOLD_HEX: u32 = 0xE3A82B;
const CONE45_HEX: u32 = 0xB91C1C;
const VETO_HEX: u32 = 0xC81E1E;
const REAR110_HEX: u32 = 0x6F48A8;
const BALL_ARC_SHADOW_HEX: u32 = 0x0B1F14;

/// Single vertex for screen-space extruded 3D tactical ribbons and filled ground sectors.
#[repr(C)]
#[derive(Debug, Clone, Copy, Pod, Zeroable)]
pub struct OverlayVertex {
    pub pos: [f32; 3],
    pub width_m: f32,
    pub other: [f32; 3],
    pub side: f32,
    pub color: [f32; 4],
    pub stroke: [f32; 4],
    pub dash: [f32; 4],
}

/// GPU uniform payload driving the analytic soft ground-shadow shader pass.
#[repr(C)]
#[derive(Debug, Clone, Copy, Pod, Zeroable)]
pub struct ShadowUniforms {
    pub counts: [u32; 4],
    pub ball_pos: [f32; 4],
    pub actors: [[f32; 4]; MAX_SHADOW_ACTORS],
}

/// Converts a 24-bit sRGB hex token `0xRRGGBB` into linear RGB floats.
pub fn srgb_hex_to_linear(hex: u32) -> [f32; 3] {
    let ch = |shift: u32| -> f32 {
        let s = f32::from(((hex >> shift) & 0xFF) as u8) / 255.0;
        if s <= 0.04045 { s / 12.92 } else { ((s + 0.055) / 1.055).powf(2.4) }
    };
    [ch(16), ch(8), ch(0)]
}

/// Converts FM27 radar bearing (`0 deg = +Z`, `+90 deg = -X`) and distance into `[x, z]` meters.
#[inline]
pub fn bearing_to_xz(angle_deg: f32, dist_m: f32) -> [f32; 2] {
    let rad = angle_deg.to_radians();
    [-rad.sin() * dist_m, rad.cos() * dist_m]
}

/// Builds the per-frame analytic ground-shadow caster table from `req`.
pub fn build_shadow_uniforms(req: &StageRenderRequest) -> ShadowUniforms {
    let mut actors = [[0.0f32; 4]; MAX_SHADOW_ACTORS];
    let count = req.actors.len().min(MAX_SHADOW_ACTORS);
    for (slot, actor) in actors.iter_mut().zip(req.actors.iter()).take(count) {
        *slot = [
            actor.hips_world_xz[0],
            actor.hips_world_xz[1],
            actor.pelvis_height.clamp(0.15, 2.5),
            1.0,
        ];
    }
    let (has_ball, ball_pos) = match &req.ball {
        Some(b) if b.opacity > 0.02 => (1u32, [b.pos[0], b.pos[1], b.pos[2], b.opacity.clamp(0.0, 1.0)]),
        _ => (0u32, [0.0; 4]),
    };
    ShadowUniforms { counts: [count as u32, has_ball, 0, 0], ball_pos, actors }
}

/// Builds all display-linear 3D tactical overlays in back-to-front painter order.
pub fn build_overlay_vertices(
    req: &StageRenderRequest,
    cam: &CameraFrame,
    width: u32,
    height: u32,
) -> Vec<OverlayVertex> {
    let mut b = OverlayBuilder {
        verts: Vec::with_capacity(2048),
        cam,
        w: width.max(1) as f32,
        h: height.max(1) as f32,
    };
    let gold = srgb_hex_to_linear(GOLD_HEX);
    let halo_rgb = srgb_hex_to_linear(KIT_OUTLINE_HEX);
    push_pod_overlays(&mut b, req, halo_rgb);
    let ov = &req.overlay;
    if ov.show_actor_rings {
        push_actor_overlays(&mut b, req, gold, halo_rgb);
    }
    if ov.root_trail_xz.len() >= 2 {
        let pts: Vec<[f32; 3]> = ov.root_trail_xz.iter().map(|p| [p[0], 0.016, p[1]]).collect();
        b.push_polyline_halo(&pts, 0.028, 2.0, [gold[0], gold[1], gold[2], 1.0], Some((5.0, 4.0)), halo_rgb);
    }
    push_ball_overlays(&mut b, req, gold, halo_rgb);
    b.verts
}

fn push_pod_overlays(b: &mut OverlayBuilder<'_>, req: &StageRenderRequest, halo_rgb: [f32; 3]) {
    let ov = &req.overlay;
    if ov.show_pod_ring {
        let pod_rgb = ov.pod_accent_rgb;
        let is_tuned = pod_rgb[1] > pod_rgb[2];
        let tint_a = if is_tuned { 0.055 } else { 0.045 };
        let ring_a = if is_tuned { 0.78 } else { 0.68 };
        b.push_disc([0.0, 0.010, 0.0], 3.52, [pod_rgb[0], pod_rgb[1], pod_rgb[2], tint_a]);
        b.push_ring_halo([0.0, 0.018, 0.0], 3.60, 0.08, 2.0, [pod_rgb[0], pod_rgb[1], pod_rgb[2], ring_a], None, halo_rgb);
        b.push_ring_halo([0.0, 0.014, 0.0], 3.00, 0.04, 1.4, [pod_rgb[0], pod_rgb[1], pod_rgb[2], 0.24], None, halo_rgb);
    }

    let Some(orig) = ov.attacker_xz else {
        return;
    };
    let cone45_rgb = srgb_hex_to_linear(CONE45_HEX);
    let veto_rgb = srgb_hex_to_linear(VETO_HEX);
    let rear_rgb = srgb_hex_to_linear(REAR110_HEX);
    let (cone_r, veto_r, rear_r) = if ov.show_pod_ring { (3.0, 2.4, 3.0) } else { (4.2, 3.2, 3.8) };

    b.push_sector_fill(orig, 0.020, 180.0, 70.0, rear_r, [rear_rgb[0], rear_rgb[1], rear_rgb[2], 0.122]);
    let cone_fill_a = if ov.narrow_veto_active { 0.145 } else { 0.102 };
    b.push_sector_fill(orig, 0.020, ov.exit_angle_deg, 45.0, cone_r, [cone45_rgb[0], cone45_rgb[1], cone45_rgb[2], cone_fill_a]);
    let veto_fill_a = if ov.narrow_veto_active { 0.26 } else { 0.220 };
    b.push_sector_fill(orig, 0.022, ov.exit_angle_deg, 20.0, veto_r, [veto_rgb[0], veto_rgb[1], veto_rgb[2], veto_fill_a]);

    let flash = ov.flash_gate;
    let (rear_px, rear_a) = if flash == Some(5) { (2.1, 1.0) } else { (1.4, 0.502) };
    let (cone_px, cone_a) = if matches!(flash, Some(3 | 4)) { (2.1, 1.0) } else { (1.4, 0.502) };
    let (veto_px, veto_a) = if matches!(flash, Some(2 | 3)) || ov.narrow_veto_active { (2.4, 1.0) } else { (1.8, 0.702) };

    b.push_sector_edge(&SectorEdgeSpec {
        orig, y: 0.020, center_deg: 180.0, half_deg: 70.0, radius: rear_r,
        min_px: rear_px, color: [rear_rgb[0], rear_rgb[1], rear_rgb[2], rear_a],
        dash: Some((6.0, 6.0)), halo_rgb,
    });
    b.push_sector_edge(&SectorEdgeSpec {
        orig, y: 0.020, center_deg: ov.exit_angle_deg, half_deg: 45.0, radius: cone_r,
        min_px: cone_px, color: [cone45_rgb[0], cone45_rgb[1], cone45_rgb[2], cone_a],
        dash: Some((6.0, 6.0)), halo_rgb,
    });
    b.push_sector_edge(&SectorEdgeSpec {
        orig, y: 0.022, center_deg: ov.exit_angle_deg, half_deg: 20.0, radius: veto_r,
        min_px: veto_px, color: [veto_rgb[0], veto_rgb[1], veto_rgb[2], veto_a],
        dash: None, halo_rgb,
    });
    for off in [-15.0f32, 15.0] {
        let [dx, dz] = bearing_to_xz(ov.exit_angle_deg + off, veto_r * 0.72);
        b.push_polyline_halo(
            &[[orig[0], 0.022, orig[1]], [orig[0] + dx, 0.022, orig[1] + dz]],
            0.0, 1.2, [veto_rgb[0], veto_rgb[1], veto_rgb[2], 0.65], Some((5.0, 4.0)), halo_rgb,
        );
    }
}

fn push_actor_overlays(
    b: &mut OverlayBuilder<'_>,
    req: &StageRenderRequest,
    gold: [f32; 3],
    halo_rgb: [f32; 3],
) {
    let ov = &req.overlay;
    let breath = 1.0 + 0.08 * (req.anim_time_sec * 1.2 * TAU).sin();
    for actor in &req.actors {
        if actor.kit.breathing_aura {
            let c = actor.hips_world_xz;
            b.push_disc([c[0], 0.009, c[1]], 0.82 * breath, [gold[0], gold[1], gold[2], 0.141]);
            b.push_disc([c[0], 0.010, c[1]], 0.58 * breath, [gold[0], gold[1], gold[2], 0.349]);
            b.push_ring_halo([c[0], 0.012, c[1]], 0.58 * breath, 0.024, 1.4, [gold[0], gold[1], gold[2], 1.0], None, halo_rgb);
        }
    }
    for actor in &req.actors {
        let c = actor.hips_world_xz;
        let r = actor.kit.ring_rgb;
        b.push_ring_halo([c[0], 0.011, c[1]], 0.42, 0.035, 1.6, [r[0], r[1], r[2], 1.0], None, halo_rgb);
    }

    if let Some(orig) = ov.attacker_xz {
        let (p_base, p_gain) = match ov.flash_gate {
            Some(2) => (1.5, 1.8),
            Some(5) => (1.8, 2.0),
            _ => (1.0, 1.6),
        };
        for def in &ov.defenders_xz {
            let dist = (def[0] - orig[0]).hypot(def[1] - orig[1]);
            if dist > 0.1 && dist < 12.0 {
                let t = ((12.0 - dist) / 12.0).clamp(0.0, 1.0);
                let alpha = 0.25 + 0.40 * t;
                let px_w = p_base + p_gain * t;
                b.push_polyline_halo(
                    &[[orig[0], 0.024, orig[1]], [def[0], 0.024, def[1]]],
                    0.0, px_w, [halo_rgb[0], halo_rgb[1], halo_rgb[2], alpha], None, halo_rgb,
                );
            }
        }
        let [ax, az] = bearing_to_xz(ov.exit_angle_deg, 2.2);
        let tip = [orig[0] + ax, 0.026, orig[1] + az];
        let arrow_px = if matches!(ov.flash_gate, Some(1 | 4)) { 3.3 } else { 2.2 };
        b.push_polyline_halo(&[[orig[0], 0.026, orig[1]], tip], 0.035, arrow_px, [gold[0], gold[1], gold[2], 1.0], None, halo_rgb);
        let [lx, lz] = bearing_to_xz(ov.exit_angle_deg - 17.0, 1.85);
        let [rx, rz] = bearing_to_xz(ov.exit_angle_deg + 17.0, 1.85);
        b.push_tri(tip, [orig[0] + lx, 0.026, orig[1] + lz], [orig[0] + rx, 0.026, orig[1] + rz], [gold[0], gold[1], gold[2], 1.0]);
    }
}

fn push_ball_overlays(
    b: &mut OverlayBuilder<'_>,
    req: &StageRenderRequest,
    gold: [f32; 3],
    halo_rgb: [f32; 3],
) {
    let Some(ball) = &req.ball else {
        return;
    };
    if let (Some(age), Some(c)) = (ball.contact_ripple_age_frames, ball.contact_world_xz)
        && (0.0..18.0).contains(&age)
    {
        let t = age / 18.0;
        let rad = 0.24 + t * 1.15;
        let alpha = (1.0 - t) * 0.82;
        let px_w = 2.2 * (1.0 - t * 0.5);
        b.push_ring_halo([c[0], 0.014, c[1]], rad, 0.025, px_w, [gold[0], gold[1], gold[2], alpha], None, halo_rgb);
    }
    if ball.flight_arc.len() >= 2 {
        let shadow_rgb = srgb_hex_to_linear(BALL_ARC_SHADOW_HEX);
        let ground_pts: Vec<[f32; 3]> = ball.flight_arc.iter().map(|p| [p[0], 0.012, p[2]]).collect();
        b.push_polyline_raw(&ground_pts, 0.0, 1.2, 0.0, [shadow_rgb[0], shadow_rgb[1], shadow_rgb[2], 0.25], Some((2.5, 3.5)));
        b.push_polyline_halo(&ball.flight_arc, 0.018, 1.6, [1.0, 1.0, 1.0, 0.80], Some((5.0, 4.0)), halo_rgb);
    }
}

struct SectorEdgeSpec {
    orig: [f32; 2],
    y: f32,
    center_deg: f32,
    half_deg: f32,
    radius: f32,
    min_px: f32,
    color: [f32; 4],
    dash: Option<(f32, f32)>,
    halo_rgb: [f32; 3],
}

struct OverlayBuilder<'a> {
    verts: Vec<OverlayVertex>,
    cam: &'a CameraFrame,
    w: f32,
    h: f32,
}

impl<'a> OverlayBuilder<'a> {
    fn push_tri(&mut self, a: [f32; 3], b: [f32; 3], c: [f32; 3], color: [f32; 4]) {
        let mk = |pos: [f32; 3]| OverlayVertex {
            pos, width_m: 0.0, other: pos, side: 0.0, color, stroke: [0.0; 4], dash: [0.0; 4],
        };
        self.verts.extend_from_slice(&[mk(a), mk(b), mk(c)]);
    }

    fn push_disc(&mut self, center: [f32; 3], radius: f32, color: [f32; 4]) {
        for i in 0..RING_SEGMENTS {
            let a0 = (i as f32 / RING_SEGMENTS as f32) * TAU;
            let a1 = ((i + 1) as f32 / RING_SEGMENTS as f32) * TAU;
            let p0 = [center[0] + a0.cos() * radius, center[1], center[2] + a0.sin() * radius];
            let p1 = [center[0] + a1.cos() * radius, center[1], center[2] + a1.sin() * radius];
            self.push_tri(center, p0, p1, color);
        }
    }

    fn push_sector_fill(&mut self, orig: [f32; 2], y: f32, center_deg: f32, half_deg: f32, radius: f32, color: [f32; 4]) {
        let c = [orig[0], y, orig[1]];
        for i in 0..SECTOR_SEGMENTS {
            let a0 = center_deg - half_deg + (i as f32 / SECTOR_SEGMENTS as f32) * (2.0 * half_deg);
            let a1 = center_deg - half_deg + ((i + 1) as f32 / SECTOR_SEGMENTS as f32) * (2.0 * half_deg);
            let [x0, z0] = bearing_to_xz(a0, radius);
            let [x1, z1] = bearing_to_xz(a1, radius);
            self.push_tri(c, [orig[0] + x0, y, orig[1] + z0], [orig[0] + x1, y, orig[1] + z1], color);
        }
    }

    fn push_sector_edge(&mut self, spec: &SectorEdgeSpec) {
        let mut pts = Vec::with_capacity(SECTOR_SEGMENTS + 3);
        pts.push([spec.orig[0], spec.y, spec.orig[1]]);
        for i in 0..=SECTOR_SEGMENTS {
            let a = spec.center_deg - spec.half_deg
                + (i as f32 / SECTOR_SEGMENTS as f32) * (2.0 * spec.half_deg);
            let [dx, dz] = bearing_to_xz(a, spec.radius);
            pts.push([spec.orig[0] + dx, spec.y, spec.orig[1] + dz]);
        }
        pts.push([spec.orig[0], spec.y, spec.orig[1]]);
        self.push_polyline_halo(&pts, 0.0, spec.min_px, spec.color, spec.dash, spec.halo_rgb);
    }

    #[allow(clippy::too_many_arguments)]
    fn push_ring_halo(
        &mut self,
        center: [f32; 3],
        radius: f32,
        width_m: f32,
        min_px: f32,
        color: [f32; 4],
        dash: Option<(f32, f32)>,
        halo_rgb: [f32; 3],
    ) {
        let mut pts = Vec::with_capacity(RING_SEGMENTS + 1);
        for i in 0..=RING_SEGMENTS {
            let a = (i as f32 / RING_SEGMENTS as f32) * TAU;
            pts.push([center[0] + a.cos() * radius, center[1], center[2] + a.sin() * radius]);
        }
        self.push_polyline_halo(&pts, width_m, min_px, color, dash, halo_rgb);
    }

    fn push_polyline_halo(
        &mut self,
        pts: &[[f32; 3]],
        width_m: f32,
        min_px: f32,
        color: [f32; 4],
        dash: Option<(f32, f32)>,
        halo_rgb: [f32; 3],
    ) {
        let halo = [halo_rgb[0], halo_rgb[1], halo_rgb[2], 0.28 * color[3]];
        self.push_polyline_raw(pts, width_m, min_px, 1.0, halo, dash);
        self.push_polyline_raw(pts, width_m, min_px, 0.0, color, dash);
    }

    fn push_polyline_raw(
        &mut self,
        pts: &[[f32; 3]],
        width_m: f32,
        min_px: f32,
        extra_px: f32,
        color: [f32; 4],
        dash: Option<(f32, f32)>,
    ) {
        let (period, on_px) = dash.map_or((0.0, 0.0), |(on, off)| (on + off, on));
        let mut accum_px = 0.0f32;
        for seg in pts.windows(2) {
            let Some((a, b)) = clip_segment_near(self.cam, seg[0], seg[1]) else {
                continue;
            };
            let seg_px = match (self.cam.project_px(a, self.w, self.h), self.cam.project_px(b, self.w, self.h)) {
                (Some(pa), Some(pb)) => (pb[0] - pa[0]).hypot(pb[1] - pa[1]),
                _ => 0.0,
            };
            let (d0, d1) = (accum_px, accum_px + seg_px);
            accum_px = d1;
            let mk = |pos: [f32; 3], other: [f32; 3], side: f32, dir_sign: f32, dc: f32| OverlayVertex {
                pos, width_m, other, side, color,
                stroke: [min_px, extra_px, dir_sign, 0.0],
                dash: [dc, period, on_px, 0.0],
            };
            let (a_l, a_r) = (mk(a, b, -1.0, 1.0, d0), mk(a, b, 1.0, 1.0, d0));
            let (b_l, b_r) = (mk(b, a, -1.0, -1.0, d1), mk(b, a, 1.0, -1.0, d1));
            self.verts.extend_from_slice(&[a_l, a_r, b_r, a_l, b_r, b_l]);
        }
    }
}

fn clip_segment_near(cam: &CameraFrame, mut a: [f32; 3], mut b: [f32; 3]) -> Option<([f32; 3], [f32; 3])> {
    let za = cam.to_cam(a)[2];
    let zb = cam.to_cam(b)[2];
    if za < NEAR_OVERLAY_Z && zb < NEAR_OVERLAY_Z {
        return None;
    }
    if za < NEAR_OVERLAY_Z {
        let t = ((NEAR_OVERLAY_Z - za) / (zb - za).max(1e-6)).clamp(0.0, 1.0);
        a = add3(a, scale3(sub3(b, a), t));
    } else if zb < NEAR_OVERLAY_Z {
        let t = ((NEAR_OVERLAY_Z - zb) / (za - zb).max(1e-6)).clamp(0.0, 1.0);
        b = add3(b, scale3(sub3(a, b), t));
    }
    Some((a, b))
}
