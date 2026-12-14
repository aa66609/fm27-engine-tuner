//! 2.5D perspective orbit camera (`Broadcast`, `Closeup`, `TopDown`), projection, and pose transforms.

use fm27_sandbox::pose::{RENDER_JOINT_COUNT, RenderJoint, RenderSkeletonFrame};
use gpui::{Bounds, Path, PathBuilder, Pixels, Point, point, px};

/// Named preset viewpoints (`Broadcast`, `Closeup`, `TopDown`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum CameraPreset {
    #[default]
    Broadcast,
    Closeup,
    TopDown,
}

impl CameraPreset {
    /// All camera presets in control-bar display order.
    pub const ALL: [CameraPreset; 3] = [Self::Broadcast, Self::Closeup, Self::TopDown];

    /// Default `(yaw_deg, pitch_deg, distance_m, fov_deg)` for each preset.
    pub const fn defaults(self) -> (f32, f32, f32, f32) {
        match self {
            Self::Broadcast => (18.0, 30.0, 15.0, 38.0),
            Self::Closeup => (28.0, 16.0, 4.8, 34.0),
            Self::TopDown => (0.0, 84.0, 24.0, 30.0),
        }
    }
}

/// Screen-space projection result of one 3D glTF Y-up world point.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ProjectedPt {
    pub pos: Point<Pixels>,
    pub depth: f32,
    pub scale_px_per_m: f32,
}

impl ProjectedPt {
    /// Horizontal screen coordinate in logical pixels.
    #[inline]
    pub fn x(self) -> f32 {
        self.pos.x.into()
    }

    /// Vertical screen coordinate in logical pixels.
    #[inline]
    pub fn y(self) -> f32 {
        self.pos.y.into()
    }
}

/// Bundled per-frame camera basis, viewport bounds, and UI scale shared by pitch and actor painters.
#[derive(Clone, Copy)]
pub(crate) struct PaintCtx<'a> {
    pub basis: &'a CameraBasis,
    pub bounds: Bounds<Pixels>,
    pub s: f32,
}

/// Interactive orbit camera targeting the glTF Y-up stage origin (`+Z` forward, `-X` right).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct StageCamera {
    pub preset: CameraPreset,
    pub yaw_deg: f32,
    pub pitch_deg: f32,
    pub distance: f32,
    pub fov_deg: f32,
    pub target: [f32; 3],
}

impl StageCamera {
    /// Orbit sensitivity in degrees per dragged logical pixel.
    pub const ORBIT_DEG_PER_PX: f32 = 0.4;
    /// Minimum allowed vertical pitch in degrees.
    pub const PITCH_MIN_DEG: f32 = 10.0;
    /// Maximum allowed vertical pitch in degrees.
    pub const PITCH_MAX_DEG: f32 = 86.0;
    /// Minimum zoom distance in meters.
    pub const DIST_MIN_M: f32 = 2.5;
    /// Maximum zoom distance in meters.
    pub const DIST_MAX_M: f32 = 32.0;
    /// Default vertical focus target centered on the player pelvis.
    pub const DEFAULT_TARGET: [f32; 3] = [0.0, 0.85, 0.0];
    /// Near clipping plane depth in meters.
    pub const NEAR_CLIP_M: f32 = 0.35;

    /// Builds a camera initialized to `preset`.
    pub const fn from_preset(preset: CameraPreset) -> Self {
        let (yaw_deg, pitch_deg, distance, fov_deg) = preset.defaults();
        Self { preset, yaw_deg, pitch_deg, distance, fov_deg, target: Self::DEFAULT_TARGET }
    }

    /// Switches preset and restores that preset's default orbit parameters.
    pub fn set_preset(&mut self, preset: CameraPreset) {
        let (yaw_deg, pitch_deg, distance, fov_deg) = preset.defaults();
        self.preset = preset;
        self.yaw_deg = yaw_deg;
        self.pitch_deg = pitch_deg;
        self.distance = distance;
        self.fov_deg = fov_deg;
    }

    /// Resets orbit angle and zoom distance back to the current preset defaults.
    pub fn reset_to_preset(&mut self) {
        self.set_preset(self.preset);
    }

    /// Returns a copy centered on `target` (useful for root-motion solo tracking).
    pub const fn with_target(mut self, target: [f32; 3]) -> Self {
        self.target = target;
        self
    }

    /// Applies mouse-drag orbit delta in pixels (`0.4 deg/px`, pitch clamped to `10..86 deg`).
    pub fn apply_orbit_drag(&mut self, dx_px: f32, dy_px: f32) {
        self.yaw_deg = wrap_deg_180(self.yaw_deg + dx_px * Self::ORBIT_DEG_PER_PX);
        self.pitch_deg = (self.pitch_deg + dy_px * Self::ORBIT_DEG_PER_PX)
            .clamp(Self::PITCH_MIN_DEG, Self::PITCH_MAX_DEG);
    }

    /// Applies mouse-wheel zoom delta (positive lines zoom in; distance clamped to `6..32 m`).
    pub fn apply_zoom_delta(&mut self, wheel_lines: f32) {
        let factor = (-wheel_lines.clamp(-40.0, 40.0) * 0.09).exp();
        self.distance = (self.distance * factor).clamp(Self::DIST_MIN_M, Self::DIST_MAX_M);
    }

    /// Returns `true` if yaw, pitch, or zoom has deviated from the active preset defaults.
    pub fn is_deviated_from_preset(&self) -> bool {
        let (dyaw, dpitch, ddist, _) = self.preset.defaults();
        wrap_deg_180(self.yaw_deg - dyaw).abs() > 0.25
            || (self.pitch_deg - dpitch).abs() > 0.25
            || (self.distance - ddist).abs() > 0.1
    }

    /// Precomputes orthonormal camera basis vectors for fast per-frame projection.
    pub fn basis(&self) -> CameraBasis {
        let (yaw_r, pitch_r) = (self.yaw_deg.to_radians(), self.pitch_deg.to_radians());
        let horiz = self.distance * pitch_r.cos();
        let eye = [
            self.target[0] + horiz * yaw_r.sin(),
            self.target[1] + self.distance * pitch_r.sin(),
            self.target[2] - horiz * yaw_r.cos(),
        ];
        let forward = norm3(sub3(self.target, eye));
        let raw_right = cross3(forward, [0.0, 1.0, 0.0]);
        let right = if len3(raw_right) > 1e-5 { norm3(raw_right) } else { [-yaw_r.cos(), 0.0, -yaw_r.sin()] };
        let cam_up = norm3(cross3(right, forward));
        let half_tan = (self.fov_deg.clamp(12.0, 90.0).to_radians() * 0.5).tan().max(1e-4);
        CameraBasis { eye, right, cam_up, forward, pitch_r, half_tan }
    }

    /// Projects a 3D glTF Y-up world point into `bounds` screen coordinates.
    pub fn project(&self, world: [f32; 3], bounds: Bounds<Pixels>) -> Option<ProjectedPt> {
        self.basis().project(world, bounds)
    }
}

impl Default for StageCamera {
    fn default() -> Self {
        Self::from_preset(CameraPreset::Broadcast)
    }
}

/// Precomputed camera frame for projecting many 3D points within a single render pass.
#[derive(Debug, Clone, Copy)]
pub struct CameraBasis {
    pub eye: [f32; 3],
    pub right: [f32; 3],
    pub cam_up: [f32; 3],
    pub forward: [f32; 3],
    pitch_r: f32,
    half_tan: f32,
}

impl CameraBasis {
    /// Transforms a world point into camera-local `[cx, cy, cz]` coordinates.
    #[inline]
    pub fn to_cam(&self, world: [f32; 3]) -> [f32; 3] {
        let rel = sub3(world, self.eye);
        [dot3(rel, self.right), dot3(rel, self.cam_up), dot3(rel, self.forward)]
    }

    /// Projects camera-local `[cx, cy, cz]` into viewport `bounds`.
    #[inline]
    pub fn project_cam(&self, cam: [f32; 3], bounds: Bounds<Pixels>) -> Option<ProjectedPt> {
        if cam[2] < StageCamera::NEAR_CLIP_M || !cam[2].is_finite() {
            return None;
        }
        let (bw, bh) = (f32::from(bounds.size.width).max(1.0), f32::from(bounds.size.height).max(1.0));
        let (focal, inv_z) = ((bh * 0.5) / self.half_tan, 1.0 / cam[2]);
        let sx = f32::from(bounds.origin.x) + bw * 0.5 + cam[0] * inv_z * focal;
        let sy = f32::from(bounds.origin.y) + bh * 0.5 - cam[1] * inv_z * focal;
        Some(ProjectedPt { pos: point(px(sx), px(sy)), depth: cam[2], scale_px_per_m: focal * inv_z })
    }

    /// Projects a world-space point into viewport `bounds`.
    #[inline]
    pub fn project(&self, world: [f32; 3], bounds: Bounds<Pixels>) -> Option<ProjectedPt> {
        self.project_cam(self.to_cam(world), bounds)
    }

    /// Computes the screen Y coordinate of the ground horizon line.
    pub fn horizon_y(&self, bounds: Bounds<Pixels>) -> f32 {
        let bh = f32::from(bounds.size.height).max(1.0);
        let cos_p = self.pitch_r.cos();
        if cos_p < 1e-3 {
            return f32::from(bounds.origin.y) - bh;
        }
        f32::from(bounds.origin.y) + bh * 0.5 - (self.pitch_r.sin() / cos_p) * ((bh * 0.5) / self.half_tan)
    }

    /// Clips a world-space line segment against the camera near plane and projects both endpoints.
    pub fn clip_project_segment(&self, a: [f32; 3], b: [f32; 3], bounds: Bounds<Pixels>) -> Option<(ProjectedPt, ProjectedPt)> {
        let (mut ca, mut cb, near) = (self.to_cam(a), self.to_cam(b), StageCamera::NEAR_CLIP_M);
        if ca[2] < near && cb[2] < near {
            return None;
        }
        if ca[2] < near {
            ca = lerp3(ca, cb, (near - ca[2]) / (cb[2] - ca[2]));
            ca[2] = near;
        } else if cb[2] < near {
            cb = lerp3(cb, ca, (near - cb[2]) / (ca[2] - cb[2]));
            cb[2] = near;
        }
        Some((self.project_cam(ca, bounds)?, self.project_cam(cb, bounds)?))
    }

    /// Clips a closed world-space polygon against the near plane and returns projected screen points.
    pub fn clip_project_polygon(&self, world_pts: &[[f32; 3]], bounds: Bounds<Pixels>) -> Vec<Point<Pixels>> {
        let (near, n) = (StageCamera::NEAR_CLIP_M, world_pts.len());
        if n < 3 {
            return Vec::new();
        }
        let cam_pts: Vec<[f32; 3]> = world_pts.iter().map(|&p| self.to_cam(p)).collect();
        let mut clipped = Vec::with_capacity(n + 2);
        for i in 0..n {
            let (cur, nxt) = (cam_pts[i], cam_pts[(i + 1) % n]);
            let (cur_in, nxt_in) = (cur[2] >= near, nxt[2] >= near);
            if cur_in {
                clipped.push(cur);
            }
            if cur_in != nxt_in {
                let mut p = lerp3(cur, nxt, (near - cur[2]) / (nxt[2] - cur[2]));
                p[2] = near;
                clipped.push(p);
            }
        }
        clipped.into_iter().filter_map(|p| self.project_cam(p, bounds).map(|pt| pt.pos)).collect()
    }
}

/// Rotates and translates a clip-local [`RenderSkeletonFrame`] into stage world coordinates.
pub fn transform_render_frame(frame: &RenderSkeletonFrame, world_xz: [f32; 2], yaw_deg: f32) -> RenderSkeletonFrame {
    let (sy, cy) = yaw_deg.to_radians().sin_cos();
    let rot_pt = |p: [f32; 3]| [world_xz[0] + p[0] * cy + p[2] * sy, p[1], world_xz[1] - p[0] * sy + p[2] * cy];
    let mut out = frame.clone();
    for j in &mut out.joints {
        *j = rot_pt(*j);
    }
    let hf = frame.head_forward_gltf;
    out.head_forward_gltf = [hf[0] * cy + hf[2] * sy, hf[1], -hf[0] * sy + hf[2] * cy];
    out.root_offset_gltf = rot_pt(frame.root_offset_gltf);
    out.ball_pos_gltf = frame.ball_pos_gltf.map(rot_pt);
    out
}

/// Builds a calibrated procedural 25-joint [`RenderSkeletonFrame`] when `sianim` clips are unavailable.
pub fn synthetic_skeleton(world_xz: [f32; 2], yaw_deg: f32, stride_phase: f32, lean_fwd: f32) -> RenderSkeletonFrame {
    let (sw, cw) = (stride_phase.sin() * 0.28, stride_phase.cos() * 0.14);
    let mut j = [[0.0f32; 3]; RENDER_JOINT_COUNT];
    j[RenderJoint::Pelvis as usize] = [0.0, 0.94, lean_fwd * 0.04];
    j[RenderJoint::Spine as usize] = [0.0, 1.08, lean_fwd * 0.07];
    j[RenderJoint::Spine2 as usize] = [0.0, 1.24, lean_fwd * 0.10];
    j[RenderJoint::Spine3 as usize] = [0.0, 1.41, lean_fwd * 0.13];
    j[RenderJoint::Neck as usize] = [0.0, 1.50, lean_fwd * 0.14];
    j[RenderJoint::Head as usize] = [0.0, 1.65, lean_fwd * 0.16];
    let sides = [
        (1.0_f32, RenderJoint::LeftShoulder, RenderJoint::LeftArm, RenderJoint::LeftForeArm, RenderJoint::LeftHand, RenderJoint::LeftUpLeg, RenderJoint::LeftLeg, RenderJoint::LeftFoot, RenderJoint::LeftToeBase, RenderJoint::LeftToeEnd),
        (-1.0_f32, RenderJoint::RightShoulder, RenderJoint::RightArm, RenderJoint::RightForeArm, RenderJoint::RightHand, RenderJoint::RightUpLeg, RenderJoint::RightLeg, RenderJoint::RightFoot, RenderJoint::RightToeBase, RenderJoint::RightToeEnd),
    ];
    for (sign, sh, ar, fa, ha, ul, lg, ft, tb, te) in sides {
        let (s_leg, s_arm) = (sw * sign, -sw * 0.75 * sign);
        let lift = (-s_leg).max(0.0);
        j[sh as usize] = [sign * 0.18, 1.42, lean_fwd * 0.12];
        j[ar as usize] = [sign * 0.23, 1.38, lean_fwd * 0.11 + s_arm * 0.25];
        j[fa as usize] = [sign * 0.26, 1.12, lean_fwd * 0.12 + s_arm * 0.65];
        j[ha as usize] = [sign * 0.24, 0.92 + cw.max(0.0) * 0.4, lean_fwd * 0.15 + s_arm];
        j[ul as usize] = [sign * 0.11, 0.90, lean_fwd * 0.03];
        j[lg as usize] = [sign * 0.11, 0.50 + lift * 0.22, s_leg * 0.65 + 0.04];
        j[ft as usize] = [sign * 0.11, 0.08 + lift * 0.35, s_leg];
        j[tb as usize] = [sign * 0.11, 0.03 + lift * 0.28, s_leg + 0.14];
        j[te as usize] = [sign * 0.11, 0.02 + lift * 0.25, s_leg + 0.21];
    }
    let local = RenderSkeletonFrame {
        joints: j,
        pelvis_height: 0.94,
        root_offset_gltf: [0.0, 0.0, 0.0],
        root_yaw_rad: yaw_deg.to_radians(),
        root_speed_ms: 0.0,
        head_forward_gltf: [0.0, 0.0, 1.0],
        ball_pos_gltf: None,
        ball_is_estimated: false,
        contact_flash: 0.0,
        active_contact_node: None,
        contact_world_xz: None,
    };
    transform_render_frame(&local, world_xz, yaw_deg)
}

/// Derives a deterministic 2.5D ball panel rotation angle from a 3D unit spin quaternion.
pub fn spin_quat_to_25d_rad(q: [f32; 4]) -> f32 {
    let (qx, qy, qz, qw) = (q[0], q[1], q[2], q[3]);
    let ax = 2.0 * (qx * qy - qz * qw);
    let ay = 1.0 - 2.0 * (qx * qx + qz * qz);
    let az = 2.0 * (qy * qz + qx * qw);
    (az + ax).atan2(ay) + 2.0 * qy.atan2(qw)
}

fn wrap_deg_180(deg: f32) -> f32 {
    let mut r = (deg + 180.0).rem_euclid(360.0) - 180.0;
    if r <= -180.0 {
        r += 360.0;
    }
    r
}

fn sub3(a: [f32; 3], b: [f32; 3]) -> [f32; 3] { [a[0] - b[0], a[1] - b[1], a[2] - b[2]] }
fn dot3(a: [f32; 3], b: [f32; 3]) -> f32 { a[0] * b[0] + a[1] * b[1] + a[2] * b[2] }
fn cross3(a: [f32; 3], b: [f32; 3]) -> [f32; 3] { [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]] }
fn len3(a: [f32; 3]) -> f32 { dot3(a, a).sqrt() }
fn norm3(a: [f32; 3]) -> [f32; 3] {
    let l = len3(a);
    if l < 1e-6 { [0.0, 0.0, 1.0] } else { [a[0] / l, a[1] / l, a[2] / l] }
}
fn lerp3(a: [f32; 3], b: [f32; 3], t: f32) -> [f32; 3] {
    [a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t, a[2] + (b[2] - a[2]) * t]
}

/// Exact external bitangent geometry for a screen-space tapered rounded capsule.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TaperedCapsuleGeom {
    pub a_pos: (f32, f32),
    pub b_pos: (f32, f32),
    pub b_neg: (f32, f32),
    pub a_neg: (f32, f32),
    pub r0: f32,
    pub r1: f32,
    pub large_arc_end: bool,
    pub large_arc_start: bool,
    pub sweep: bool,
}

/// Computes exact external bitangents and SVG arc flags for a tapered capsule from `(p0, r0)` to `(p1, r1)`.
pub fn compute_tapered_capsule(p0: (f32, f32), r0: f32, p1: (f32, f32), r1: f32) -> Option<TaperedCapsuleGeom> {
    let (dx, dy) = (p1.0 - p0.0, p1.1 - p0.1);
    let d = dx.hypot(dy);
    if d < 1e-3 || d <= (r0 - r1).abs() + 1e-3 {
        return None;
    }
    let ((ux, uy), (nx, ny)) = ((dx / d, dy / d), (-dy / d, dx / d));
    let sin_a = ((r0 - r1) / d).clamp(-0.95, 0.95);
    let cos_a = (1.0 - sin_a * sin_a).sqrt();
    let n_pos = (ux * sin_a + nx * cos_a, uy * sin_a + ny * cos_a);
    let n_neg = (ux * sin_a - nx * cos_a, uy * sin_a - ny * cos_a);
    Some(TaperedCapsuleGeom {
        a_pos: (p0.0 + r0 * n_pos.0, p0.1 + r0 * n_pos.1),
        b_pos: (p1.0 + r1 * n_pos.0, p1.1 + r1 * n_pos.1),
        b_neg: (p1.0 + r1 * n_neg.0, p1.1 + r1 * n_neg.1),
        a_neg: (p0.0 + r0 * n_neg.0, p0.1 + r0 * n_neg.1),
        r0, r1, large_arc_end: r1 > r0, large_arc_start: r0 > r1, sweep: false,
    })
}

/// Builds a filled or stroked GPUI [`Path`] for a tapered rounded capsule between `(p0, r0)` and `(p1, r1)`.
pub fn build_tapered_capsule_path(
    p0: (f32, f32), r0: f32, p1: (f32, f32), r1: f32, stroke_w: Option<f32>,
) -> Option<Path<Pixels>> {
    let mut pb = stroke_w.map(|w| PathBuilder::stroke(px(w.max(1.0)))).unwrap_or_else(PathBuilder::fill);
    if let Some(g) = compute_tapered_capsule(p0, r0, p1, r1) {
        pb.move_to(point(px(g.a_pos.0), px(g.a_pos.1)));
        pb.line_to(point(px(g.b_pos.0), px(g.b_pos.1)));
        pb.arc_to(point(px(g.r1), px(g.r1)), px(0.0), g.large_arc_end, g.sweep, point(px(g.b_neg.0), px(g.b_neg.1)));
        pb.line_to(point(px(g.a_neg.0), px(g.a_neg.1)));
        pb.arc_to(point(px(g.r0), px(g.r0)), px(0.0), g.large_arc_start, g.sweep, point(px(g.a_pos.0), px(g.a_pos.1)));
        pb.close();
    } else {
        let (cx, cy, r) = if r0 >= r1 { (p0.0, p0.1, r0) } else { (p1.0, p1.1, r1) };
        let rp = px(r.max(0.75));
        pb.move_to(point(px(cx + r), px(cy)));
        pb.arc_to(point(rp, rp), px(0.0), false, false, point(px(cx - r), px(cy)));
        pb.arc_to(point(rp, rp), px(0.0), false, false, point(px(cx + r), px(cy)));
        pb.close();
    }
    pb.build().ok()
}

#[cfg(test)]
mod tests {
    use super::{CameraPreset, StageCamera};
    use gpui::{Bounds, point, px, size};

    #[test]
    fn near_plane_clip_never_drops_1ulp_segment_or_polygon() {
        let bounds = Bounds { origin: point(px(0.0), px(0.0)), size: size(px(320.0), px(260.0)) };
        let mut cam = StageCamera::from_preset(CameraPreset::Broadcast);
        cam.yaw_deg = 0.0;
        cam.pitch_deg = 30.0;
        cam.distance = 6.0;
        let basis = cam.basis();
        let (a, b) = basis
            .clip_project_segment([0.0, 0.004, -15.0], [0.0, 0.004, 20.0], bounds)
            .expect("near-plane clipped segment must not drop on 1-ULP rounding");
        assert!(a.depth >= StageCamera::NEAR_CLIP_M && b.depth >= StageCamera::NEAR_CLIP_M);

        let quad_pts = [[-10.0, 0.0, -15.0], [10.0, 0.0, -15.0], [10.0, 0.0, 20.0], [-10.0, 0.0, 20.0]];
        let clipped_poly = basis.clip_project_polygon(&quad_pts, bounds);
        assert!(clipped_poly.len() >= 4, "clipped near-plane turf quad must keep all 4 vertices");
    }
}
