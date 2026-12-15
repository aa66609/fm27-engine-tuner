//! Double-precision 4x4 skeleton matrix math and inverse bind matrix (IBM) verification.

use super::unity_value::UnityValue;
use anyhow::{Context, Result, ensure};

/// Row-major double-precision 4x4 matrix used for exact skeleton bind-pose inversion.
pub type Mat4d = [[f64; 4]; 4];

/// Computes world-space bind matrices and column-major `f32` inverse bind matrices for a rig.
pub fn compute_world_and_ibms(
    parents: &[i32],
    pos: &[[f32; 3]],
    rot: &[[f32; 4]],
    scale: &[[f32; 3]],
) -> Result<(Vec<Mat4d>, Vec<[[f32; 4]; 4]>)> {
    let n = parents.len();
    ensure!(
        pos.len() == n && rot.len() == n && scale.len() == n,
        "skeleton array length mismatch"
    );
    let mut world: Vec<Option<Mat4d>> = vec![None; n];
    let mut visiting = vec![false; n];
    for i in 0..n {
        resolve_world(i, parents, pos, rot, scale, &mut visiting, &mut world)?;
    }
    let world_mats: Vec<Mat4d> = world
        .into_iter()
        .map(|m| m.expect("world matrix resolved"))
        .collect();
    let mut ibms = Vec::with_capacity(n);
    for w in &world_mats {
        let inv = invert_mat4(w)?;
        ibms.push(row_to_col_major_f32(&inv));
    }
    Ok((world_mats, ibms))
}

fn resolve_world(
    i: usize,
    parents: &[i32],
    pos: &[[f32; 3]],
    rot: &[[f32; 4]],
    scale: &[[f32; 3]],
    visiting: &mut [bool],
    cache: &mut [Option<Mat4d>],
) -> Result<Mat4d> {
    if let Some(m) = cache[i] {
        return Ok(m);
    }
    ensure!(!visiting[i], "cyclic skeleton parent chain at bone {i}");
    visiting[i] = true;
    let local = trs_to_mat4(pos[i], rot[i], scale[i]);
    let p = parents[i];
    let w = if p >= 0 && (p as usize) < parents.len() {
        let pw = resolve_world(p as usize, parents, pos, rot, scale, visiting, cache)?;
        mat4_mul(&pw, &local)
    } else {
        local
    };
    visiting[i] = false;
    cache[i] = Some(w);
    Ok(w)
}

/// Converts a quaternion `(x, y, z, w)` to a row-major 4x4 rotation matrix.
pub fn quat_to_mat4(q: [f32; 4]) -> Mat4d {
    let (mut x, mut y, mut z, mut w) = (
        f64::from(q[0]),
        f64::from(q[1]),
        f64::from(q[2]),
        f64::from(q[3]),
    );
    let n = (x * x + y * y + z * z + w * w).sqrt();
    if n > 1e-9 {
        x /= n;
        y /= n;
        z /= n;
        w /= n;
    }
    let (xx, yy, zz) = (x * x, y * y, z * z);
    let (xy, xz, yz) = (x * y, x * z, y * z);
    let (wx, wy, wz) = (w * x, w * y, w * z);
    [
        [1.0 - 2.0 * (yy + zz), 2.0 * (xy - wz), 2.0 * (xz + wy), 0.0],
        [2.0 * (xy + wz), 1.0 - 2.0 * (xx + zz), 2.0 * (yz - wx), 0.0],
        [2.0 * (xz - wy), 2.0 * (yz + wx), 1.0 - 2.0 * (xx + yy), 0.0],
        [0.0, 0.0, 0.0, 1.0],
    ]
}

/// Builds a row-major 4x4 transform matrix from translation, rotation quaternion, and scale.
pub fn trs_to_mat4(t: [f32; 3], q: [f32; 4], s: [f32; 3]) -> Mat4d {
    let mut m = quat_to_mat4(q);
    for row in m.iter_mut().take(3) {
        row[0] *= f64::from(s[0]);
        row[1] *= f64::from(s[1]);
        row[2] *= f64::from(s[2]);
    }
    m[0][3] = f64::from(t[0]);
    m[1][3] = f64::from(t[1]);
    m[2][3] = f64::from(t[2]);
    m
}

/// Multiplies two row-major 4x4 matrices (`a * b`).
pub fn mat4_mul(a: &Mat4d, b: &Mat4d) -> Mat4d {
    let mut out = [[0.0f64; 4]; 4];
    for r in 0..4 {
        for c in 0..4 {
            out[r][c] = a[r][0] * b[0][c]
                + a[r][1] * b[1][c]
                + a[r][2] * b[2][c]
                + a[r][3] * b[3][c];
        }
    }
    out
}

/// Inverts a row-major 4x4 matrix via Gauss-Jordan elimination with partial pivoting.
pub fn invert_mat4(m: &Mat4d) -> Result<Mat4d> {
    let mut aug = [[0.0f64; 8]; 4];
    for r in 0..4 {
        for c in 0..4 {
            aug[r][c] = m[r][c];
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
        ensure!(best > 1e-12, "singular 4x4 matrix in skeleton IBM inversion");
        if pivot != col {
            aug.swap(col, pivot);
        }
        let inv_diag = 1.0 / aug[col][col];
        for v in &mut aug[col] {
            *v *= inv_diag;
        }
        for r in 0..4 {
            if r == col {
                continue;
            }
            let factor = aug[r][col];
            if factor != 0.0 {
                for c in 0..8 {
                    aug[r][c] -= factor * aug[col][c];
                }
            }
        }
    }
    let mut out = [[0.0f64; 4]; 4];
    for r in 0..4 {
        for c in 0..4 {
            out[r][c] = aug[r][c + 4];
        }
    }
    Ok(out)
}

/// Converts a row-major `Mat4d` to column-major `[[f32; 4]; 4]` for `wgpu`/glTF upload.
pub fn row_to_col_major_f32(m: &Mat4d) -> [[f32; 4]; 4] {
    let mut cols = [[0.0f32; 4]; 4];
    for (c, col) in cols.iter_mut().enumerate() {
        for (r, slot) in col.iter_mut().enumerate() {
            *slot = m[r][c] as f32;
        }
    }
    cols
}

/// Computes maximum absolute entry error between computed IBMs and a Unity mesh's `m_BindPose`.
pub fn max_bind_pose_error(
    mesh_val: &UnityValue,
    ibms_col: &[[[f32; 4]; 4]],
    verified_mask: &mut [bool],
) -> Result<f32> {
    let bps = mesh_val
        .get("m_BindPose")
        .and_then(UnityValue::as_slice)
        .context("Mesh missing m_BindPose")?;
    let mut max_err = 0.0f32;
    let keys = [
        ["e00", "e01", "e02", "e03"],
        ["e10", "e11", "e12", "e13"],
        ["e20", "e21", "e22", "e23"],
        ["e30", "e31", "e32", "e33"],
    ];
    for (i, bp) in bps.iter().enumerate() {
        if i >= ibms_col.len() {
            break;
        }
        let mut u = [[0.0f64; 4]; 4];
        let mut is_ident = true;
        for r in 0..4 {
            for c in 0..4 {
                let v = bp.get(keys[r][c]).and_then(UnityValue::as_f64).unwrap_or(0.0);
                u[r][c] = v;
                let expected = if r == c { 1.0 } else { 0.0 };
                if (v - expected).abs() > 1e-5 {
                    is_ident = false;
                }
            }
        }
        if i > 0 && is_ident {
            continue;
        }
        for r in 0..4 {
            for c in 0..4 {
                let sign = if (r == 0) ^ (c == 0) { -1.0 } else { 1.0 };
                let rh = sign * u[r][c];
                let err = (rh as f32 - ibms_col[i][c][r]).abs();
                if err > max_err {
                    max_err = err;
                }
            }
        }
        if let Some(slot) = verified_mask.get_mut(i) {
            *slot = true;
        }
    }
    Ok(max_err)
}
