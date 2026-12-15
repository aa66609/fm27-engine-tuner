//! Precomputed 86-bone skeleton rig constants, bone hierarchy resolver, and contact node mapper.

use super::math3d::{Quat, Vec3, q_conj, q_mul, q_norm, q_rot, v_add, v_len, v_norm, v_scale, v_sub};
use crate::sianim::{BallContactNode, BoneDef, SkeletonData, fnv1a32_hi};
use std::collections::HashMap;

pub(crate) const MALE_HIPS_BIND: Vec3 = [0.0, -0.015_860_49, 0.910_965_14];
pub(crate) const MALE_HIPS_Z: f64 = 0.910_965_14;
pub(crate) const MALE_TOE_Z: f64 = 0.027_811_02;
pub(crate) const MALE_SP0_FROM_BK9: Vec3 = [0.0, 0.0, 0.104_535];
pub(crate) const MALE_SP3_FROM_BK12: Vec3 = [0.0, -0.0219, -0.105_622];
pub(crate) const MALE_SPINE_FLEX: f64 = 0.3143;

pub(crate) const FEMALE_HIPS_BIND: Vec3 = [0.0, -0.015_358_11, 0.889_707_21];
pub(crate) const FEMALE_HIPS_Z: f64 = 0.889_707_21;
pub(crate) const FEMALE_TOE_Z: f64 = 0.017_034_04;
pub(crate) const FEMALE_SP0_FROM_BK9: Vec3 = [0.0, -0.000_502, 0.116_693];
pub(crate) const FEMALE_SP3_FROM_BK12: Vec3 = [0.0, -0.0215, -0.151_040];
pub(crate) const FEMALE_SPINE_FLEX: f64 = 0.1942;

pub(crate) struct LegBindConstants {
    pub side_sign: f64,
    pub up_name: &'static str,
    pub leg_name: &'static str,
    pub foot_name: &'static str,
    pub toe_name: &'static str,
    pub hip_off: Vec3,
    pub ankle_off: Vec3,
    pub l1: f64,
    pub l2: f64,
    pub foot_bind_q: Quat,
    pub foot_to_toe_q: Quat,
    pub foot_sole_probes: [Vec3; 4],
    pub toe_sole_probes: [Vec3; 3],
}

pub(crate) struct ArmBindConstants {
    pub side_sign: f64,
    pub sh_name: &'static str,
    pub arm_name: &'static str,
    pub fa_name: &'static str,
    pub hand_name: &'static str,
    pub sh_off: Vec3,
    pub sh_bind_q: Quat,
    pub sh_len: f64,
    pub l1: f64,
    pub l2: f64,
    pub fa_to_hand_q: Quat,
}

pub(crate) struct BoneBindLocal {
    pub parent_name: Option<String>,
    pub local_pos: Vec3,
    pub local_rot: Quat,
}

pub(crate) struct SolverRig {
    pub skel: SkeletonData,
    pub is_female: bool,
    pub hips_off: Vec3,
    pub bone_name_by_hash: HashMap<u32, String>,
    pub bcn_by_hash: HashMap<u32, (String, BallContactNode)>,
    pub bone_bind_local: HashMap<String, BoneBindLocal>,
    pub left_leg: LegBindConstants,
    pub right_leg: LegBindConstants,
    pub left_arm: ArmBindConstants,
    pub right_arm: ArmBindConstants,
    pub sp0_off: Vec3,
    pub sp3_off: Vec3,
    pub sp3_bind_q: Quat,
    pub sp_ts: [f64; 4],
    pub sp_t0_local: Vec3,
    pub sp_t1_local: Vec3,
    pub neck0_off: Vec3,
    pub neck_t: f64,
    pub neck_t0_local: Vec3,
    pub neck_t1_local: Vec3,
    pub head_bind_q: Quat,
}

pub(crate) struct SolvedPoseSi {
    pub si_pos: HashMap<String, Vec3>,
    pub si_rot: HashMap<String, Quat>,
    pub hips_pos: Vec3,
    pub r0x: f64,
    pub r0y: f64,
    pub rcx: f64,
    pub rcy: f64,
    pub root_yaw: f64,
    pub root_speed_ms: f64,
    pub root_cur_si_pos: Vec3,
    pub root_cur_si_q: Quat,
}

struct LegBuildSpec {
    is_female: bool,
    hips_p: Vec3,
    hips_q: Quat,
    side_sign: f64,
    names: [&'static str; 4],
    toe_slot: usize,
}

pub(crate) fn swap_bone_side_name(bone_name: &str) -> String {
    if bone_name.contains("Left") {
        bone_name.replacen("Left", "Right", 1)
    } else if bone_name.contains("Right") {
        bone_name.replacen("Right", "Left", 1)
    } else {
        bone_name.to_string()
    }
}

/// Maps a `slot[88]` contact bone/node name to its left/right mirror counterpart.
pub fn mirror_contact_node_name(name: &str) -> String {
    match name {
        "" => return String::new(),
        "left_hand" => return "right_hand_temp".to_string(),
        "right_hand_temp" => return "left_hand".to_string(),
        "left_foot_under" => return "right_under_foot".to_string(),
        "right_under_foot" => return "left_foot_under".to_string(),
        "right_side_reation" => return "left_side_reaction".to_string(),
        _ => {}
    }
    if let Some(rest) = name.strip_prefix("left_") {
        format!("right_{rest}")
    } else if let Some(rest) = name.strip_prefix("right_") {
        format!("left_{rest}")
    } else if let Some(rest) = name.strip_suffix("_left") {
        format!("{rest}_right")
    } else if let Some(rest) = name.strip_suffix("_right") {
        format!("{rest}_left")
    } else {
        name.to_string()
    }
}

fn bk_vec3(bk: &[Vec<f64>], slot: usize, fallback: Vec3) -> Vec3 {
    bk.get(slot).filter(|v| v.len() >= 3).map(|v| [v[0], v[1], v[2]]).unwrap_or(fallback)
}

fn bk_vec2(bk: &[Vec<f64>], slot: usize, fallback: [f64; 2]) -> [f64; 2] {
    bk.get(slot).filter(|v| v.len() >= 2).map(|v| [v[0], v[1]]).unwrap_or(fallback)
}

fn bk_scalar(bk: &[Vec<f64>], slot: usize, fallback: f64) -> f64 {
    bk.get(slot).and_then(|v| v.first()).copied().unwrap_or(fallback)
}

fn bone_pos(by_name: &HashMap<&str, &BoneDef>, name: &str) -> Vec3 {
    by_name.get(name).map(|b| b.bind_transform.position).unwrap_or([0.0, 0.0, 0.0])
}

fn bone_rot(by_name: &HashMap<&str, &BoneDef>, name: &str) -> Quat {
    by_name.get(name).map(|b| b.bind_transform.rotation).unwrap_or([0.0, 0.0, 0.0, 1.0])
}

fn build_leg(by_name: &HashMap<&str, &BoneDef>, bk: &[Vec<f64>], spec: LegBuildSpec) -> LegBindConstants {
    let [up_name, leg_name, foot_name, toe_name] = spec.names;
    let up_p = bone_pos(by_name, up_name);
    let leg_p = bone_pos(by_name, leg_name);
    let foot_p = bone_pos(by_name, foot_name);
    let foot_q = bone_rot(by_name, foot_name);
    let toe_q = bone_rot(by_name, toe_name);
    let toe_bk = bk_vec3(bk, spec.toe_slot, bone_pos(by_name, toe_name));

    let (foot_bot_z, toe_bot_z, heel_y, mid_y, ball_y, tip_y, tip_z) = if spec.is_female {
        (-0.0033, 0.0009, -0.0969, 0.068, 0.1265, 0.1671, 0.006)
    } else {
        (-0.0097, -0.007, -0.1068, 0.0675, 0.1294, 0.1755, 0.002)
    };
    let (inv_foot_q, inv_toe_q, s) = (q_conj(foot_q), q_conj(toe_q), spec.side_sign);
    let foot_world = [
        [foot_p[0] - 0.032 * s, heel_y, foot_bot_z],
        [foot_p[0] + 0.032 * s, heel_y, foot_bot_z],
        [foot_p[0] - 0.042 * s, mid_y, foot_bot_z],
        [foot_p[0] + 0.042 * s, mid_y, foot_bot_z],
    ];
    let toe_world = [
        [toe_bk[0] - 0.044 * s, ball_y, toe_bot_z],
        [toe_bk[0] + 0.044 * s, ball_y, toe_bot_z],
        [toe_bk[0], tip_y, tip_z],
    ];
    LegBindConstants {
        side_sign: s, up_name, leg_name, foot_name, toe_name,
        hip_off: q_rot(q_conj(spec.hips_q), v_sub(up_p, spec.hips_p)),
        ankle_off: v_sub(foot_p, toe_bk),
        l1: v_len(v_sub(leg_p, up_p)),
        l2: v_len(v_sub(foot_p, leg_p)),
        foot_bind_q: foot_q,
        foot_to_toe_q: q_mul(inv_foot_q, toe_q),
        foot_sole_probes: foot_world.map(|p| q_rot(inv_foot_q, v_sub(p, foot_p))),
        toe_sole_probes: toe_world.map(|p| q_rot(inv_toe_q, v_sub(p, toe_bk))),
    }
}

fn build_arm(
    by_name: &HashMap<&str, &BoneDef>,
    torso_bk: Vec3,
    side_sign: f64,
    names: [&'static str; 4],
) -> ArmBindConstants {
    let [sh_name, arm_name, fa_name, hand_name] = names;
    let (sh_p, sh_q) = (bone_pos(by_name, sh_name), bone_rot(by_name, sh_name));
    let (arm_p, fa_p, fa_q) = (bone_pos(by_name, arm_name), bone_pos(by_name, fa_name), bone_rot(by_name, fa_name));
    let (hand_p, hand_q) = (bone_pos(by_name, hand_name), bone_rot(by_name, hand_name));
    ArmBindConstants {
        side_sign, sh_name, arm_name, fa_name, hand_name,
        sh_off: v_sub(sh_p, torso_bk),
        sh_bind_q: sh_q,
        sh_len: v_len(v_sub(arm_p, sh_p)),
        l1: v_len(v_sub(fa_p, arm_p)),
        l2: v_len(v_sub(hand_p, fa_p)),
        fa_to_hand_q: q_mul(q_conj(fa_q), hand_q),
    }
}

fn build_bone_bind_locals(bones: &[BoneDef]) -> HashMap<String, BoneBindLocal> {
    let mut map = HashMap::with_capacity(bones.len());
    for b in bones {
        let p_def = usize::try_from(b.parent_index).ok().and_then(|idx| bones.get(idx));
        let entry = if let Some(p) = p_def {
            let pq_inv = q_conj(p.bind_transform.rotation);
            BoneBindLocal {
                parent_name: Some(p.name.clone()),
                local_pos: q_rot(pq_inv, v_sub(b.bind_transform.position, p.bind_transform.position)),
                local_rot: q_mul(pq_inv, b.bind_transform.rotation),
            }
        } else {
            BoneBindLocal { parent_name: None, local_pos: b.bind_transform.position, local_rot: b.bind_transform.rotation }
        };
        map.insert(b.name.clone(), entry);
    }
    map
}

impl SolverRig {
    pub fn new(skel: SkeletonData) -> Self {
        let mut by_name: HashMap<&str, &BoneDef> = HashMap::new();
        let mut bone_name_by_hash = HashMap::new();
        for b in &skel.bones {
            by_name.insert(b.name.as_str(), b);
            bone_name_by_hash.insert(fnv1a32_hi(&b.name), b.name.clone());
        }
        let bcn_by_hash = skel.ball_contact_nodes.iter().map(|(n, d)| (fnv1a32_hi(n), (n.clone(), d.clone()))).collect();
        let bone_bind_local = build_bone_bind_locals(&skel.bones);

        let (hips_p, hips_q) = (bone_pos(&by_name, "Character_Hips"), bone_rot(&by_name, "Character_Hips"));
        let hips_off = q_rot(q_conj(hips_q), v_sub(hips_p, bk_vec3(&skel.bind_keys, 9, hips_p)));
        let is_female = skel.height.map(|h| h < 1.73).unwrap_or(hips_off[2] > 0.02);
        let torso_bk = bk_vec3(&skel.bind_keys, 12, [0.0, 0.0, 1.435]);

        let left_leg = build_leg(&by_name, &skel.bind_keys, LegBuildSpec {
            is_female, hips_p, hips_q, side_sign: -1.0, toe_slot: 10,
            names: ["Character_LeftUpLeg", "Character_LeftLeg", "Character_LeftFoot", "Character_LeftToeBase"],
        });
        let right_leg = build_leg(&by_name, &skel.bind_keys, LegBuildSpec {
            is_female, hips_p, hips_q, side_sign: 1.0, toe_slot: 11,
            names: ["Character_RightUpLeg", "Character_RightLeg", "Character_RightFoot", "Character_RightToeBase"],
        });
        let left_arm = build_arm(&by_name, torso_bk, -1.0, ["Character_LeftShoulder", "Character_LeftArm", "Character_LeftForeArm", "Character_LeftHand"]);
        let right_arm = build_arm(&by_name, torso_bk, 1.0, ["Character_RightShoulder", "Character_RightArm", "Character_RightForeArm", "Character_RightHand"]);

        let sp = [bone_pos(&by_name, "Character_Spine"), bone_pos(&by_name, "Character_Spine1"), bone_pos(&by_name, "Character_Spine2"), bone_pos(&by_name, "Character_Spine3")];
        let sp3_q = bone_rot(&by_name, "Character_Spine3");
        let (l0, l1, l2) = (v_len(v_sub(sp[1], sp[0])), v_len(v_sub(sp[2], sp[1])), v_len(v_sub(sp[3], sp[2])));
        let sp_tot = (l0 + l1 + l2).max(1e-4);

        let (n0, n1, hd) = (bone_pos(&by_name, "Character_Neck"), bone_pos(&by_name, "Character_Neck1"), bone_pos(&by_name, "Character_Head"));
        let hd_q = bone_rot(&by_name, "Character_Head");
        let n_l0 = v_len(v_sub(n1, n0));
        let n_tot = (n_l0 + v_len(v_sub(hd, n1))).max(1e-4);

        Self {
            skel, is_female, hips_off, bone_name_by_hash, bcn_by_hash, bone_bind_local,
            left_leg, right_leg, left_arm, right_arm,
            sp0_off: q_rot(q_conj(hips_q), v_sub(sp[0], hips_p)),
            sp3_off: v_sub(sp[3], torso_bk),
            sp3_bind_q: sp3_q,
            sp_ts: [0.0, l0 / sp_tot, (l0 + l1) / sp_tot, 1.0],
            sp_t0_local: q_rot(q_conj(hips_q), v_scale(v_norm(v_sub(sp[1], sp[0])), sp_tot)),
            sp_t1_local: q_rot(q_conj(sp3_q), v_scale(v_norm(v_sub(sp[3], sp[2])), sp_tot)),
            neck0_off: v_sub(n0, torso_bk),
            neck_t: n_l0 / n_tot,
            neck_t0_local: v_scale(v_norm(v_sub(n1, n0)), n_tot),
            neck_t1_local: q_rot(q_conj(hd_q), v_scale(v_norm(v_sub(hd, n1)), n_tot)),
            head_bind_q: hd_q,
        }
    }

    pub fn bk3(&self, slot: usize) -> Vec3 { bk_vec3(&self.skel.bind_keys, slot, [0.0, 0.0, 0.0]) }
    pub fn bk2(&self, slot: usize) -> [f64; 2] { bk_vec2(&self.skel.bind_keys, slot, [0.0, 0.0]) }
    pub fn bk1(&self, slot: usize) -> f64 { bk_scalar(&self.skel.bind_keys, slot, 0.0) }

    pub fn resolve_bone_world_si(
        &self,
        bone_name: &str,
        si_pos: &HashMap<String, Vec3>,
        si_rot: &HashMap<String, Quat>,
        root: (Vec3, Quat),
    ) -> Option<(Vec3, Quat)> {
        if let (Some(&p), Some(&q)) = (si_pos.get(bone_name), si_rot.get(bone_name)) {
            return Some((p, q));
        }
        if bone_name == "Character_Root" {
            return Some(root);
        }
        let local = self.bone_bind_local.get(bone_name)?;
        let parent_name = local.parent_name.as_deref()?;
        let (pp, pq) = self.resolve_bone_world_si(parent_name, si_pos, si_rot, root)?;
        Some((v_add(pp, q_rot(pq, local.local_pos)), q_norm(q_mul(pq, local.local_rot))))
    }

    pub fn resolve_contact_world_si(
        &self,
        node_name: &str,
        mirror: bool,
        si_pos: &HashMap<String, Vec3>,
        si_rot: &HashMap<String, Quat>,
        root: (Vec3, Quat),
    ) -> Option<Vec3> {
        let bcn = self.skel.ball_contact_nodes.get(node_name)?;
        let orig_bone = self.bone_name_by_hash.get(&bcn.attach_bone_id)?;
        let target_bone = if mirror { swap_bone_side_name(orig_bone) } else { orig_bone.clone() };
        let (bp, bq) = self.resolve_bone_world_si(&target_bone, si_pos, si_rot, root)?;
        let [ox, oy, oz] = bcn.position_offset;
        let off = if mirror {
            if orig_bone.contains("Left") || orig_bone.contains("Right") {
                [-ox, -oy, -oz]
            } else if orig_bone.contains("Spine") || orig_bone.contains("Neck") {
                [ox, oy, -oz]
            } else {
                [-ox, oy, oz]
            }
        } else {
            [ox, oy, oz]
        };
        Some(v_add(bp, q_rot(bq, off)))
    }
}
