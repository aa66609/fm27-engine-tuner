//! Column-major 4x4 matrix, quaternion, and orbit camera projection matching `stage25d::StageCamera`.

use crate::scene::StageCamera3d;

/// Column-major 4x4 single-precision matrix (`m[col][row]`).
pub type Mat4 = [[f32; 4]; 4];

/// Near clipping plane distance in meters for the 3D stage perspective projection.
pub const NEAR_CLIP_M: f32 = 0.25;

/// Far clipping plane distance in meters for the 3D stage perspective projection.
pub const FAR_CLIP_M: f32 = 140.0;

/// Identity 4x4 column-major matrix.
pub const MAT4_IDENTITY: Mat4 = [
    [1.0, 0.0, 0.0, 0.0],
    [0.0, 1.0, 0.0, 0.0],
    [0.0, 0.0, 1.0, 0.0],
    [0.0, 0.0, 0.0, 1.0],
];

/// Precomputed camera basis and projection matrices for one rendered frame.
#[derive(Debug, Clone, Copy)]
pub struct CameraFrame {
    pub eye: [f32; 3],
    pub right: [f32; 3],
    pub cam_up: [f32; 3],
    pub forward: [f32; 3],
    pub half_tan: f32,
    pub aspect: f32,
    pub view: Mat4,
    pub proj: Mat4,
    pub view_proj: Mat4,
    pub inv_view_proj: Mat4,
}

impl CameraFrame {
    /// Transforms a world-space point into camera-local `[right, up, forward]` coordinates.
    #[inline]
    pub fn to_cam(&self, world: [f32; 3]) -> [f32; 3] {
        let rel = sub3(world, self.eye);
        [
            dot3(rel, self.right),
            dot3(rel, self.cam_up),
            dot3(rel, self.forward),
        ]
    }

    /// Projects a world-space point into `(ndc_x, ndc_y, ndc_z)` in wgpu NDC space.
    #[inline]
    pub fn project_ndc(&self, world: [f32; 3]) -> Option<[f32; 3]> {
        let clip = mul_mat4_vec4(&self.view_proj, [world[0], world[1], world[2], 1.0]);
        if clip[3] <= 1e-5 || !clip[3].is_finite() {
            return None;
        }
        let inv_w = 1.0 / clip[3];
        Some([clip[0] * inv_w, clip[1] * inv_w, clip[2] * inv_w])
    }

    /// Projects a world-space point into top-down pixel coordinates `[px_x, px_y]`.
    #[inline]
    pub fn project_px(&self, world: [f32; 3], width: f32, height: f32) -> Option<[f32; 2]> {
        let ndc = self.project_ndc(world)?;
        Some([
            (ndc[0] * 0.5 + 0.5) * width,
            (0.5 - ndc[1] * 0.5) * height,
        ])
    }
}

/// Multiplies two column-major 4x4 matrices (`a * b`).
#[inline]
pub fn mul_mat4(a: &Mat4, b: &Mat4) -> Mat4 {
    let mut out = [[0.0f32; 4]; 4];
    for c in 0..4 {
        let bc = b[c];
        for r in 0..4 {
            out[c][r] = a[0][r] * bc[0] + a[1][r] * bc[1] + a[2][r] * bc[2] + a[3][r] * bc[3];
        }
    }
    out
}

/// Multiplies a column-major 4x4 matrix by a 4D column vector.
#[inline]
pub fn mul_mat4_vec4(m: &Mat4, v: [f32; 4]) -> [f32; 4] {
    [
        m[0][0] * v[0] + m[1][0] * v[1] + m[2][0] * v[2] + m[3][0] * v[3],
        m[0][1] * v[0] + m[1][1] * v[1] + m[2][1] * v[2] + m[3][1] * v[3],
        m[0][2] * v[0] + m[1][2] * v[1] + m[2][2] * v[2] + m[3][2] * v[3],
        m[0][3] * v[0] + m[1][3] * v[1] + m[2][3] * v[2] + m[3][3] * v[3],
    ]
}

/// Builds a pure translation column-major 4x4 matrix.
#[inline]
pub fn translate(t: [f32; 3]) -> Mat4 {
    [
        [1.0, 0.0, 0.0, 0.0],
        [0.0, 1.0, 0.0, 0.0],
        [0.0, 0.0, 1.0, 0.0],
        [t[0], t[1], t[2], 1.0],
    ]
}

/// Builds a right-handed rotation matrix around the `+Y` axis by `yaw_rad` radians.
#[inline]
pub fn rot_y(yaw_rad: f32) -> Mat4 {
    let (s, c) = yaw_rad.sin_cos();
    [
        [c, 0.0, -s, 0.0],
        [0.0, 1.0, 0.0, 0.0],
        [s, 0.0, c, 0.0],
        [0.0, 0.0, 0.0, 1.0],
    ]
}

/// Normalizes a quaternion `(x, y, z, w)`, falling back to identity on near-zero length.
#[inline]
pub fn quat_norm(q: [f32; 4]) -> [f32; 4] {
    let len = (q[0] * q[0] + q[1] * q[1] + q[2] * q[2] + q[3] * q[3]).sqrt();
    if len > 1e-8 && len.is_finite() {
        [q[0] / len, q[1] / len, q[2] / len, q[3] / len]
    } else {
        [0.0, 0.0, 0.0, 1.0]
    }
}

/// Returns the conjugate (inverse for unit quaternions) of `(x, y, z, w)`.
#[inline]
pub fn quat_conj(q: [f32; 4]) -> [f32; 4] {
    [-q[0], -q[1], -q[2], q[3]]
}

/// Multiplies two quaternions `a * b` in `(x, y, z, w)` layout.
#[inline]
pub fn quat_mul(a: [f32; 4], b: [f32; 4]) -> [f32; 4] {
    [
        a[3] * b[0] + a[0] * b[3] + a[1] * b[2] - a[2] * b[1],
        a[3] * b[1] - a[0] * b[2] + a[1] * b[3] + a[2] * b[0],
        a[3] * b[2] + a[0] * b[1] - a[1] * b[0] + a[2] * b[3],
        a[3] * b[3] - a[0] * b[0] - a[1] * b[1] - a[2] * b[2],
    ]
}

/// Rotates a 3D vector `v` by unit quaternion `q` `(x, y, z, w)`.
#[inline]
pub fn quat_rotate(q: [f32; 4], v: [f32; 3]) -> [f32; 3] {
    let qv = [q[0], q[1], q[2]];
    let t = scale3(cross3(qv, v), 2.0);
    add3(add3(v, scale3(t, q[3])), cross3(qv, t))
}

/// Builds a unit quaternion from a unit rotation `axis` and `angle_rad`.
#[inline]
pub fn quat_from_axis_angle(axis: [f32; 3], angle_rad: f32) -> [f32; 4] {
    let n = norm3(axis);
    let (s, c) = (angle_rad * 0.5).sin_cos();
    quat_norm([n[0] * s, n[1] * s, n[2] * s, c])
}

/// Converts a quaternion `(x, y, z, w)` to a column-major 4x4 rotation matrix.
#[inline]
pub fn quat_to_mat4(q: [f32; 4]) -> Mat4 {
    let [x, y, z, w] = quat_norm(q);
    let (xx, yy, zz) = (x * x, y * y, z * z);
    let (xy, xz, yz) = (x * y, x * z, y * z);
    let (wx, wy, wz) = (w * x, w * y, w * z);
    [
        [1.0 - 2.0 * (yy + zz), 2.0 * (xy + wz), 2.0 * (xz - wy), 0.0],
        [2.0 * (xy - wz), 1.0 - 2.0 * (xx + zz), 2.0 * (yz + wx), 0.0],
        [2.0 * (xz + wy), 2.0 * (yz - wx), 1.0 - 2.0 * (xx + yy), 0.0],
        [0.0, 0.0, 0.0, 1.0],
    ]
}

/// Builds a column-major TRS matrix `T * R * S`.
#[inline]
pub fn from_trs(t: [f32; 3], q: [f32; 4], s: [f32; 3]) -> Mat4 {
    let mut m = quat_to_mat4(q);
    for r in 0..3 {
        m[0][r] *= s[0];
        m[1][r] *= s[1];
        m[2][r] *= s[2];
    }
    m[3] = [t[0], t[1], t[2], 1.0];
    m
}

/// Builds a right-handed view matrix matching `stage25d::StageCamera::basis`.
pub fn look_at_rh(eye: [f32; 3], target: [f32; 3], up: [f32; 3]) -> Mat4 {
    let f = norm3(sub3(target, eye));
    let raw_s = cross3(f, up);
    let s = if len3(raw_s) > 1e-5 {
        norm3(raw_s)
    } else {
        [-1.0, 0.0, 0.0]
    };
    let u = norm3(cross3(s, f));
    look_from_basis(eye, s, u, f)
}

fn look_from_basis(eye: [f32; 3], right: [f32; 3], up: [f32; 3], forward: [f32; 3]) -> Mat4 {
    [
        [right[0], up[0], -forward[0], 0.0],
        [right[1], up[1], -forward[1], 0.0],
        [right[2], up[2], -forward[2], 0.0],
        [-dot3(right, eye), -dot3(up, eye), dot3(forward, eye), 1.0],
    ]
}

/// Builds a right-handed `wgpu` perspective projection matrix mapping NDC Z to `[0.0, 1.0]`.
pub fn perspective_rh(fov_y_rad: f32, aspect: f32, near: f32, far: f32) -> Mat4 {
    let half_tan = (fov_y_rad * 0.5).tan().max(1e-4);
    let fy = 1.0 / half_tan;
    let fx = fy / aspect.max(1e-4);
    let inv_range = 1.0 / (near - far);
    [
        [fx, 0.0, 0.0, 0.0],
        [0.0, fy, 0.0, 0.0],
        [0.0, 0.0, far * inv_range, -1.0],
        [0.0, 0.0, far * near * inv_range, 0.0],
    ]
}

/// Inverts a column-major 4x4 matrix in double precision, returning identity if singular.
pub fn invert_mat4(m: &Mat4) -> Mat4 {
    let mut aug = [[0.0f64; 8]; 4];
    for r in 0..4 {
        for c in 0..4 {
            aug[r][c] = f64::from(m[c][r]);
        }
        aug[r][r + 4] = 1.0;
    }
    for col in 0..4 {
        let mut pivot = col;
        let mut best = aug[col][col].abs();
        for (r, row) in aug.iter().enumerate().skip(col + 1) {
            if row[col].abs() > best {
                best = row[col].abs();
                pivot = r;
            }
        }
        if best < 1e-12 {
            return MAT4_IDENTITY;
        }
        if pivot != col {
            aug.swap(col, pivot);
        }
        let inv = 1.0 / aug[col][col];
        for v in &mut aug[col] {
            *v *= inv;
        }
        for r in 0..4 {
            if r == col {
                continue;
            }
            let f = aug[r][col];
            if f != 0.0 {
                for c in 0..8 {
                    aug[r][c] -= f * aug[col][c];
                }
            }
        }
    }
    let mut out = [[0.0f32; 4]; 4];
    for c in 0..4 {
        for r in 0..4 {
            out[c][r] = aug[r][c + 4] as f32;
        }
    }
    out
}

/// Computes full camera basis and projection matrices matching `stage25d::StageCamera`.
pub fn camera_frame(cam: &StageCamera3d, aspect: f32) -> CameraFrame {
    let yaw_r = cam.yaw_deg.to_radians();
    let pitch_r = cam.pitch_deg.to_radians();
    let horiz = cam.distance * pitch_r.cos();
    let eye = [
        cam.target[0] + horiz * yaw_r.sin(),
        cam.target[1] + cam.distance * pitch_r.sin(),
        cam.target[2] - horiz * yaw_r.cos(),
    ];
    let forward = norm3(sub3(cam.target, eye));
    let raw_right = cross3(forward, [0.0, 1.0, 0.0]);
    let right = if len3(raw_right) > 1e-5 {
        norm3(raw_right)
    } else {
        [-yaw_r.cos(), 0.0, -yaw_r.sin()]
    };
    let cam_up = norm3(cross3(right, forward));
    let fov_rad = cam.fov_deg.clamp(12.0, 90.0).to_radians();
    let half_tan = (fov_rad * 0.5).tan().max(1e-4);
    let view = look_from_basis(eye, right, cam_up, forward);
    let proj = perspective_rh(fov_rad, aspect, NEAR_CLIP_M, FAR_CLIP_M);
    let view_proj = mul_mat4(&proj, &view);
    let inv_view_proj = invert_mat4(&view_proj);
    CameraFrame {
        eye,
        right,
        cam_up,
        forward,
        half_tan,
        aspect: aspect.max(1e-4),
        view,
        proj,
        view_proj,
        inv_view_proj,
    }
}

/// Computes the combined column-major `proj * view` matrix matching `stage25d::StageCamera`.
pub fn camera_view_proj(cam: &StageCamera3d, aspect: f32) -> Mat4 {
    camera_frame(cam, aspect).view_proj
}

/// Vector addition `a + b`.
#[inline]
pub fn add3(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
    [a[0] + b[0], a[1] + b[1], a[2] + b[2]]
}

/// Vector subtraction `a - b`.
#[inline]
pub fn sub3(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

/// Scalar multiplication `a * s`.
#[inline]
pub fn scale3(a: [f32; 3], s: f32) -> [f32; 3] {
    [a[0] * s, a[1] * s, a[2] * s]
}

/// Dot product of two 3D vectors.
#[inline]
pub fn dot3(a: [f32; 3], b: [f32; 3]) -> f32 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

/// Cross product of two 3D vectors.
#[inline]
pub fn cross3(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}

/// Euclidean length of a 3D vector.
#[inline]
pub fn len3(a: [f32; 3]) -> f32 {
    dot3(a, a).sqrt()
}

/// Normalizes a 3D vector, returning `[0, 0, 1]` on degenerate inputs.
#[inline]
pub fn norm3(a: [f32; 3]) -> [f32; 3] {
    let l = len3(a);
    if l < 1e-6 {
        [0.0, 0.0, 1.0]
    } else {
        [a[0] / l, a[1] / l, a[2] / l]
    }
}
