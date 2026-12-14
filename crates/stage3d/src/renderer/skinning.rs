//! Exact 86-bone FM27 skeleton retargeting and GPU skin matrix palette builder.

use super::math::{
    MAT4_IDENTITY, Mat4, from_trs, mul_mat4, quat_conj, quat_from_axis_angle, quat_mul, quat_norm,
    quat_rotate, rot_y, translate,
};
use crate::assets::CharacterModel3d;
use fm27_sandbox::pose::SolvedBonePose;
use std::collections::{BTreeMap, HashMap};

/// Maximum bone palette size uploaded to the skinned vertex shader.
pub const MAX_BONES: usize = 86;

/// Exact topological parent-child chain for `sianim` 86-bone retargeting (`playerRig.ts`).
pub const SIANIM_CHAIN_ORDER: [(&str, Option<&str>); 25] = [
    ("Character_Root", None),
    ("Character_Hips", Some("Character_Root")),
    ("Character_Spine", Some("Character_Hips")),
    ("Character_Spine1", Some("Character_Spine")),
    ("Character_Spine2", Some("Character_Spine1")),
    ("Character_Spine3", Some("Character_Spine2")),
    ("Character_Neck", Some("Character_Spine3")),
    ("Character_Neck1", Some("Character_Neck")),
    ("Character_Head", Some("Character_Neck1")),
    ("Character_LeftShoulder", Some("Character_Spine3")),
    ("Character_LeftArm", Some("Character_LeftShoulder")),
    ("Character_LeftForeArm", Some("Character_LeftArm")),
    ("Character_LeftHand", Some("Character_LeftForeArm")),
    ("Character_RightShoulder", Some("Character_Spine3")),
    ("Character_RightArm", Some("Character_RightShoulder")),
    ("Character_RightForeArm", Some("Character_RightArm")),
    ("Character_RightHand", Some("Character_RightForeArm")),
    ("Character_LeftUpLeg", Some("Character_Hips")),
    ("Character_LeftLeg", Some("Character_LeftUpLeg")),
    ("Character_LeftFoot", Some("Character_LeftLeg")),
    ("Character_LeftToeBase", Some("Character_LeftFoot")),
    ("Character_RightUpLeg", Some("Character_Hips")),
    ("Character_RightLeg", Some("Character_RightUpLeg")),
    ("Character_RightFoot", Some("Character_RightLeg")),
    ("Character_RightToeBase", Some("Character_RightFoot")),
];

const STANDING_WORLD_ROTS: [(&str, [f32; 3]); 17] = [
    ("Character_Hips", [0.02, 0.0, 0.0]),
    ("Character_Spine", [0.03, 0.0, 0.0]),
    ("Character_Spine1", [0.02, 0.0, 0.0]),
    ("Character_Spine2", [0.01, 0.0, 0.0]),
    ("Character_Head", [-0.02, 0.0, 0.0]),
    ("Character_LeftShoulder", [0.0, 0.0, -0.08]),
    ("Character_RightShoulder", [0.0, 0.0, 0.08]),
    ("Character_LeftArm", [0.06, 0.04, -0.58]),
    ("Character_RightArm", [0.06, -0.04, 0.58]),
    ("Character_LeftForeArm", [-0.26, 0.0, -0.08]),
    ("Character_RightForeArm", [-0.26, 0.0, 0.08]),
    ("Character_LeftUpLeg", [-0.05, 0.05, 0.02]),
    ("Character_LeftLeg", [0.08, 0.0, 0.0]),
    ("Character_LeftFoot", [-0.03, 0.0, 0.0]),
    ("Character_RightUpLeg", [0.04, -0.05, -0.02]),
    ("Character_RightLeg", [0.06, 0.0, 0.0]),
    ("Character_RightFoot", [-0.03, 0.0, 0.0]),
];

/// Computes character-space rest-pose world matrices for all bones in `model`.
pub fn compute_rest_world_matrices(model: &CharacterModel3d) -> Vec<Mat4> {
    let n = model.bone_names.len();
    let mut cache = vec![None; n];
    let mut visiting = vec![false; n];
    for i in 0..n {
        resolve_world_mat(
            i,
            &model.bone_parents,
            &model.rest_local_pos,
            &model.rest_local_rot,
            &model.rest_local_scale,
            &mut cache,
            &mut visiting,
        );
    }
    cache.into_iter().map(|m| m.unwrap_or(MAT4_IDENTITY)).collect()
}

/// Builds the 86-bone GPU skinning matrix palette (`actor_world * world_bone * IBM`).
pub fn build_skin_matrices(
    model: &CharacterModel3d,
    pose_local: Option<&BTreeMap<String, SolvedBonePose>>,
    world_anchor_xz: [f32; 2],
    yaw_rad: f32,
) -> [Mat4; MAX_BONES] {
    let n = model.bone_names.len().min(MAX_BONES);
    let mut local_pos: Vec<[f32; 3]> = model.rest_local_pos.iter().take(n).copied().collect();
    let mut local_rot: Vec<[f32; 4]> = model.rest_local_rot.iter().take(n).copied().collect();
    let local_scale: Vec<[f32; 3]> = model.rest_local_scale.iter().take(n).copied().collect();

    let name_to_idx: HashMap<&str, usize> = model
        .bone_names
        .iter()
        .take(n)
        .enumerate()
        .map(|(i, name)| (name.as_str(), i))
        .collect();

    if let Some(map) = pose_local {
        apply_sianim_chain(map, &name_to_idx, &mut local_pos, &mut local_rot);
    } else {
        apply_athletic_standing_pose(model, &name_to_idx, &mut local_rot);
    }

    let mut world_cache = vec![None; n];
    let mut visiting = vec![false; n];
    for i in 0..n {
        resolve_world_mat(
            i,
            &model.bone_parents,
            &local_pos,
            &local_rot,
            &local_scale,
            &mut world_cache,
            &mut visiting,
        );
    }

    let actor_world = mul_mat4(
        &translate([world_anchor_xz[0], 0.0, world_anchor_xz[1]]),
        &rot_y(yaw_rad),
    );

    let mut palette = [MAT4_IDENTITY; MAX_BONES];
    for i in 0..n {
        let world_m = world_cache[i].unwrap_or(MAT4_IDENTITY);
        let ibm = model.inverse_bind_matrices.get(i).copied().unwrap_or(MAT4_IDENTITY);
        palette[i] = mul_mat4(&actor_world, &mul_mat4(&world_m, &ibm));
    }
    palette
}

fn apply_sianim_chain(
    map: &BTreeMap<String, SolvedBonePose>,
    name_to_idx: &HashMap<&str, usize>,
    local_pos: &mut [[f32; 3]],
    local_rot: &mut [[f32; 4]],
) {
    let has_solved_root = map.contains_key("Character_Root");
    if !has_solved_root
        && let Some(&root_idx) = name_to_idx.get("Character_Root")
    {
        local_pos[root_idx] = [0.0, 0.0, 0.0];
        local_rot[root_idx] = [0.0, 0.0, 0.0, 1.0];
    }

    for &(bone_name, parent_name) in &SIANIM_CHAIN_ORDER {
        let (Some(&idx), Some(solved)) = (name_to_idx.get(bone_name), map.get(bone_name)) else {
            continue;
        };
        let s_pos = [solved.pos[0] as f32, solved.pos[1] as f32, solved.pos[2] as f32];
        let s_q = quat_norm([
            solved.quat[0] as f32,
            solved.quat[1] as f32,
            solved.quat[2] as f32,
            solved.quat[3] as f32,
        ]);

        if parent_name.is_none() || (parent_name == Some("Character_Root") && !has_solved_root) {
            local_pos[idx] = s_pos;
            local_rot[idx] = s_q;
        } else if let Some(parent_solved) = parent_name.and_then(|pn| map.get(pn)) {
            let p_pos = [
                parent_solved.pos[0] as f32,
                parent_solved.pos[1] as f32,
                parent_solved.pos[2] as f32,
            ];
            let p_q = quat_norm([
                parent_solved.quat[0] as f32,
                parent_solved.quat[1] as f32,
                parent_solved.quat[2] as f32,
                parent_solved.quat[3] as f32,
            ]);
            let inv_pq = quat_conj(p_q);
            let delta = [s_pos[0] - p_pos[0], s_pos[1] - p_pos[1], s_pos[2] - p_pos[2]];
            local_pos[idx] = quat_rotate(inv_pq, delta);
            local_rot[idx] = quat_norm(quat_mul(inv_pq, s_q));
        }
    }
}

fn apply_athletic_standing_pose(
    model: &CharacterModel3d,
    name_to_idx: &HashMap<&str, usize>,
    local_rot: &mut [[f32; 4]],
) {
    let n = local_rot.len();
    let mut world_q_cache = vec![None; n];
    let mut visiting = vec![false; n];
    for i in 0..n {
        resolve_world_quat(
            i,
            &model.bone_parents,
            &model.rest_local_rot,
            &mut world_q_cache,
            &mut visiting,
        );
    }

    for &(bone_name, [rx, ry, rz]) in &STANDING_WORLD_ROTS {
        let Some(&idx) = name_to_idx.get(bone_name) else {
            continue;
        };
        let rest_wq = world_q_cache[idx].unwrap_or([0.0, 0.0, 0.0, 1.0]);
        let inv_wq = quat_conj(rest_wq);
        let mut q = quat_norm(model.rest_local_rot[idx]);
        if rx != 0.0 {
            let axis = quat_rotate(inv_wq, [1.0, 0.0, 0.0]);
            q = quat_mul(q, quat_from_axis_angle(axis, rx));
        }
        if ry != 0.0 {
            let axis = quat_rotate(inv_wq, [0.0, 1.0, 0.0]);
            q = quat_mul(q, quat_from_axis_angle(axis, ry));
        }
        if rz != 0.0 {
            let axis = quat_rotate(inv_wq, [0.0, 0.0, 1.0]);
            q = quat_mul(q, quat_from_axis_angle(axis, rz));
        }
        local_rot[idx] = quat_norm(q);
    }
}

fn resolve_world_mat(
    i: usize,
    parents: &[i32],
    pos: &[[f32; 3]],
    rot: &[[f32; 4]],
    scale: &[[f32; 3]],
    cache: &mut [Option<Mat4>],
    visiting: &mut [bool],
) -> Mat4 {
    if let Some(m) = cache[i] {
        return m;
    }
    let local = from_trs(pos[i], rot[i], scale[i]);
    if visiting[i] {
        return local;
    }
    visiting[i] = true;
    let p = parents.get(i).copied().unwrap_or(-1);
    let w = if p >= 0 && (p as usize) < cache.len() && (p as usize) != i {
        let pw = resolve_world_mat(p as usize, parents, pos, rot, scale, cache, visiting);
        mul_mat4(&pw, &local)
    } else {
        local
    };
    visiting[i] = false;
    cache[i] = Some(w);
    w
}

fn resolve_world_quat(
    i: usize,
    parents: &[i32],
    rot: &[[f32; 4]],
    cache: &mut [Option<[f32; 4]>],
    visiting: &mut [bool],
) -> [f32; 4] {
    if let Some(q) = cache[i] {
        return q;
    }
    let local = quat_norm(rot[i]);
    if visiting[i] {
        return local;
    }
    visiting[i] = true;
    let p = parents.get(i).copied().unwrap_or(-1);
    let w = if p >= 0 && (p as usize) < cache.len() && (p as usize) != i {
        let pq = resolve_world_quat(p as usize, parents, rot, cache, visiting);
        quat_norm(quat_mul(pq, local))
    } else {
        local
    };
    visiting[i] = false;
    cache[i] = Some(w);
    w
}
