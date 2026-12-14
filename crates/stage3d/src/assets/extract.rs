//! High-level read-only FM27 Unity Addressables 3D character, football, and pitch extractor.

use super::extract_media::{
    extract_ball, extract_character_textures, extract_hair_mesh, extract_pitch_grass,
};
use super::mesh::decode_unity_mesh;
use super::serialized::{ObjectInfo, SerializedFile};
use super::skeleton::{compute_world_and_ibms, max_bind_pose_error};
use super::unity_value::UnityValue;
use super::unityfs::{BundleNode, UnityFsBundle};
use super::types::{CharacterModel3d, Fm27Assets3d, PartKind, SkinnedSubMesh, TextureRgba8};
use anyhow::{Context, Result, bail, ensure};
use std::collections::{HashMap, HashSet, VecDeque};
use std::path::Path;

/// Bundle filenames inside `<fm27_dir>/fm_Data/StreamingAssets/aa/StandaloneWindows64`.
pub const REQUIRED_BUNDLES: [&str; 6] = [
    "art-characters-male-player_assets_all.bundle",
    "art-characters-male-hair_assets_hairshortmale_02.bundle",
    "art-characters-female-player_assets_all.bundle",
    "art-characters-female-hair_assets_hairshortfemale_02.bundle",
    "art-props-sportsaccessories_assets_changingroomscutscenes.bundle",
    "art-stadiums-pitch_assets_all.bundle",
];

const MALE_PARTS: [(&str, &str, PartKind); 8] = [
    ("shirt_short", "KitShirtShortSleevesMeso_Male_01", PartKind::Shirt),
    ("shorts", "KitShortsMeso_Male_01", PartKind::Shorts),
    ("socks", "KitSocksMeso_Male_01", PartKind::Socks),
    ("arms_hands", "PlayerArmsHandsMeso_Male_01", PartKind::Skin),
    ("legs", "PlayerLegsMeso_Male_01", PartKind::Skin),
    ("face", "Face_Male_01", PartKind::Skin),
    ("eyes", "Eyes_Male_01", PartKind::Eyes),
    ("boots", "FootBoots_Male_01", PartKind::Boots),
];

const FEMALE_PARTS: [(&str, &str, PartKind); 8] = [
    ("shirt_short", "KitShirtShortSleevesMeso_Female_01", PartKind::Shirt),
    ("shorts", "KitShortsMeso_Female_01", PartKind::Shorts),
    ("socks", "KitSocksMeso_Female_01", PartKind::Socks),
    ("arms_hands", "PlayerArmsHandsMeso_Female_01", PartKind::Skin),
    ("legs", "PlayerLegsMeso_Female_01", PartKind::Skin),
    ("face", "Face_Female_01", PartKind::Skin),
    ("eyes", "PlayerEyes_Female_01", PartKind::Eyes),
    ("boots", "FootBoots_Female_01", PartKind::Boots),
];

struct TransformRec {
    go_pid: i64,
    father_pid: i64,
    children: Vec<i64>,
    pos: [f32; 3],
    rot: [f32; 4],
    scale: [f32; 3],
}

struct SceneGraph {
    go_names: HashMap<i64, String>,
    transforms: HashMap<i64, TransformRec>,
    go_to_mesh_pid: HashMap<i64, i64>,
    bone_pids: Vec<i64>,
}

/// Diagnostic metrics emitted during full FM27 asset extraction.
#[derive(Debug, Clone, Copy)]
pub struct ExtractDiagnostics {
    pub male_ibm_checked: usize,
    pub male_ibm_max_err: f32,
    pub female_ibm_checked: usize,
    pub female_ibm_max_err: f32,
}

/// Extracts male/female 86-bone players, football, and pitch grass from `<aa_dir>`.
pub fn extract_fm27_assets(aa_dir: &Path) -> Result<(Fm27Assets3d, ExtractDiagnostics)> {
    let (male, male_chk, male_err) = extract_character(
        aa_dir,
        REQUIRED_BUNDLES[0],
        REQUIRED_BUNDLES[1],
        "CapHairShort_Male_02_LOD0",
        &MALE_PARTS,
        false,
        None,
    )?;
    let (female, fem_chk, fem_err) = extract_character(
        aa_dir,
        REQUIRED_BUNDLES[2],
        REQUIRED_BUNDLES[3],
        "CapHairShort_Female_02_LOD0",
        &FEMALE_PARTS,
        true,
        Some(&male.kit_ao),
    )?;
    let (ball_mesh, ball_texture) = extract_ball(aa_dir, REQUIRED_BUNDLES[4])?;
    let pitch_grass = extract_pitch_grass(aa_dir, REQUIRED_BUNDLES[5])?;

    let assets = Fm27Assets3d {
        male,
        female,
        ball_mesh,
        ball_texture,
        pitch_grass,
    };
    let diag = ExtractDiagnostics {
        male_ibm_checked: male_chk,
        male_ibm_max_err: male_err,
        female_ibm_checked: fem_chk,
        female_ibm_max_err: fem_err,
    };
    Ok((assets, diag))
}

fn extract_character(
    aa_dir: &Path,
    bundle_name: &str,
    hair_bundle_name: &str,
    hair_mesh_name: &str,
    part_specs: &[(&str, &str, PartKind)],
    fuzzy_prefabs: bool,
    fallback_kit_ao: Option<&TextureRgba8>,
) -> Result<(CharacterModel3d, usize, f32)> {
    let mut bundle = UnityFsBundle::open(&aa_dir.join(bundle_name))?;
    let cab = bundle
        .find_serialized_node()
        .with_context(|| format!("missing CAB node in {bundle_name}"))?;
    let sf = SerializedFile::parse_from_bundle(&mut bundle, &cab)?;
    let graph = load_scene_graph(&sf, &mut bundle, &cab)?;

    let pid_to_idx: HashMap<i64, usize> =
        graph.bone_pids.iter().enumerate().map(|(i, &p)| (p, i)).collect();
    let (mut bone_names, mut bone_parents) = (Vec::with_capacity(86), Vec::with_capacity(86));
    let (mut rest_pos, mut rest_rot, mut rest_scale) =
        (Vec::with_capacity(86), Vec::with_capacity(86), Vec::with_capacity(86));
    for &pid in &graph.bone_pids {
        let tr = graph
            .transforms
            .get(&pid)
            .with_context(|| format!("missing bone Transform {pid}"))?;
        bone_names.push(graph.go_names.get(&tr.go_pid).cloned().unwrap_or_default());
        bone_parents.push(pid_to_idx.get(&tr.father_pid).map_or(-1, |&idx| idx as i32));
        rest_pos.push([-tr.pos[0], tr.pos[1], tr.pos[2]]);
        rest_rot.push([tr.rot[0], -tr.rot[1], -tr.rot[2], tr.rot[3]]);
        rest_scale.push(tr.scale);
    }

    let (_worlds, ibms) = compute_world_and_ibms(&bone_parents, &rest_pos, &rest_rot, &rest_scale)?;
    let head_bone_index = bone_names
        .iter()
        .position(|n| n == "Character_Head")
        .context("Character_Head bone missing from 86-bone rig")?;

    let mut root_by_name: HashMap<String, i64> = HashMap::new();
    for (&tr_pid, tr) in &graph.transforms {
        if tr.father_pid == 0
            && let Some(name) = graph.go_names.get(&tr.go_pid)
        {
            root_by_name.insert(name.clone(), tr_pid);
        }
    }
    let mesh_by_pid: HashMap<i64, ObjectInfo> = sf
        .objects
        .iter()
        .filter(|o| o.class_id == 43)
        .map(|&o| (o.path_id, o))
        .collect();

    let mut parts = Vec::with_capacity(part_specs.len() + 1);
    let mut verified_bones = [false; 86];
    let mut ibm_max_err = 0.0f32;
    for &(slot, cand, kind) in part_specs {
        let prefab = resolve_prefab_name(&root_by_name, slot, cand, fuzzy_prefabs)
            .with_context(|| format!("prefab not found for {slot} ({cand}) in {bundle_name}"))?;
        let mesh_obj = find_lod0_mesh_obj(
            &sf,
            &mut bundle,
            &cab,
            &prefab,
            &root_by_name,
            &graph,
            &mesh_by_pid,
        )?;
        let mesh_val = sf.read_object(&mut bundle, &cab, &mesh_obj)?;
        let err = max_bind_pose_error(&mesh_val, &ibms, &mut verified_bones)?;
        ibm_max_err = ibm_max_err.max(err);
        let dec = decode_unity_mesh(&mesh_val, &mut bundle, false)?;
        let vcount = dec.positions.len();
        parts.push(SkinnedSubMesh {
            part: kind,
            positions: dec.positions,
            normals: dec.normals,
            uvs: dec.uvs,
            joints: dec.joints.unwrap_or_else(|| vec![[0; 4]; vcount]),
            weights: dec.weights.unwrap_or_else(|| vec![[1.0, 0.0, 0.0, 0.0]; vcount]),
            indices: dec.indices,
        });
    }
    let ibm_checked = verified_bones.iter().filter(|&&b| b).count();

    if let Some(hair) = extract_hair_mesh(aa_dir, hair_bundle_name, hair_mesh_name, head_bone_index)? {
        parts.push(hair);
    }

    let (kit_ao, kit_normal, skins, boots_ao) =
        extract_character_textures(&sf, &mut bundle, &cab, fallback_kit_ao)?;

    Ok((
        CharacterModel3d {
            bone_names,
            bone_parents,
            rest_local_pos: rest_pos,
            rest_local_rot: rest_rot,
            rest_local_scale: rest_scale,
            inverse_bind_matrices: ibms,
            head_bone_index,
            parts,
            kit_ao,
            kit_normal,
            skins,
            boots_ao,
        },
        ibm_checked,
        ibm_max_err,
    ))
}

fn load_scene_graph(
    sf: &SerializedFile,
    bundle: &mut UnityFsBundle,
    cab: &BundleNode,
) -> Result<SceneGraph> {
    let mut ordered: Vec<&ObjectInfo> = sf
        .objects
        .iter()
        .filter(|o| matches!(o.class_id, 1 | 4 | 33 | 114 | 137))
        .collect();
    ordered.sort_by_key(|o| o.data_offset);

    let (mut go_names, mut transforms, mut go_to_mesh_pid) =
        (HashMap::new(), HashMap::new(), HashMap::new());
    let mut bone_pids: Option<Vec<i64>> = None;

    for obj in ordered {
        match obj.class_id {
            1 => {
                let v = sf.read_object(bundle, cab, obj)?;
                if let Some(name) = v.get("m_Name").and_then(UnityValue::as_str) {
                    go_names.insert(obj.path_id, name.to_owned());
                }
            }
            4 => {
                let v = sf.read_object(bundle, cab, obj)?;
                let children = v
                    .get("m_Children")
                    .and_then(UnityValue::as_slice)
                    .map(|arr| arr.iter().filter_map(UnityValue::pptr_path_id).collect())
                    .unwrap_or_default();
                transforms.insert(
                    obj.path_id,
                    TransformRec {
                        go_pid: v.get("m_GameObject").and_then(UnityValue::pptr_path_id).unwrap_or(0),
                        father_pid: v.get("m_Father").and_then(UnityValue::pptr_path_id).unwrap_or(0),
                        children,
                        pos: v.get("m_LocalPosition").and_then(UnityValue::vec3).unwrap_or([0.0; 3]),
                        rot: v.get("m_LocalRotation").and_then(UnityValue::quat).unwrap_or([0.0, 0.0, 0.0, 1.0]),
                        scale: v.get("m_LocalScale").and_then(UnityValue::vec3).unwrap_or([1.0; 3]),
                    },
                );
            }
            33 | 137 => {
                let v = sf.read_object(bundle, cab, obj)?;
                if let (Some(go_pid), Some(mesh_pid)) = (
                    v.get("m_GameObject").and_then(UnityValue::pptr_path_id),
                    v.get("m_Mesh").and_then(UnityValue::pptr_path_id),
                ) {
                    go_to_mesh_pid.insert(go_pid, mesh_pid);
                }
            }
            114 if bone_pids.is_none()
                && sf.types.get(obj.type_index).is_some_and(|t| t.has_field("m_boneMapping")) =>
            {
                let v = sf.read_object(bundle, cab, obj)?;
                if let Some(arr) = v.get("m_boneMapping").and_then(UnityValue::as_slice)
                    && arr.len() == 86
                {
                    bone_pids = Some(arr.iter().filter_map(UnityValue::pptr_path_id).collect());
                }
            }
            _ => {}
        }
    }

    let bone_pids = bone_pids.context("missing 86-bone MonoBehaviour m_boneMapping")?;
    ensure!(bone_pids.len() == 86, "expected 86 bones, got {}", bone_pids.len());
    Ok(SceneGraph {
        go_names,
        transforms,
        go_to_mesh_pid,
        bone_pids,
    })
}

fn resolve_prefab_name(
    roots: &HashMap<String, i64>,
    slot: &str,
    cand: &str,
    fuzzy: bool,
) -> Option<String> {
    if roots.contains_key(cand) || !fuzzy {
        return Some(cand.to_owned());
    }
    let mut keys: Vec<&String> = roots.keys().collect();
    keys.sort();
    for key in keys {
        let rl = key.to_ascii_lowercase();
        let matched = match slot {
            "shirt_short" => {
                rl.contains("short") && rl.contains("shirt") && rl.contains("meso") && !rl.contains("tucked")
            }
            "shorts" => rl.contains("shorts") && rl.contains("meso"),
            "socks" => rl.contains("socks") && rl.contains("meso"),
            "boots" => rl.contains("boots"),
            "arms_hands" => rl.contains("armshands") && rl.contains("meso"),
            "legs" => rl.contains("legs") && rl.contains("meso"),
            "face" => rl.contains("face"),
            "eyes" => rl.contains("eyes"),
            _ => false,
        };
        if matched {
            return Some(key.clone());
        }
    }
    None
}

fn find_lod0_mesh_obj(
    sf: &SerializedFile,
    bundle: &mut UnityFsBundle,
    cab: &BundleNode,
    prefab: &str,
    root_by_name: &HashMap<String, i64>,
    graph: &SceneGraph,
    mesh_by_pid: &HashMap<i64, ObjectInfo>,
) -> Result<ObjectInfo> {
    if let Some(&rpid) = root_by_name.get(prefab) {
        let mut queue = VecDeque::from([rpid]);
        let mut seen = HashSet::from([rpid]);
        while let Some(cur) = queue.pop_front() {
            let Some(tr) = graph.transforms.get(&cur) else {
                continue;
            };
            if graph.go_names.get(&tr.go_pid).is_some_and(|n| n.ends_with("LOD0"))
                && let Some(&mpid) = graph.go_to_mesh_pid.get(&tr.go_pid)
                && let Some(&mobj) = mesh_by_pid.get(&mpid)
            {
                return Ok(mobj);
            }
            for &child in &tr.children {
                if graph.transforms.contains_key(&child) && seen.insert(child) {
                    queue.push_back(child);
                }
            }
        }
    }
    let lod0_name = format!("{prefab}_LOD0");
    for obj in &sf.objects {
        if obj.class_id == 43
            && let Some(nm) = sf.peek_object_name(bundle, cab, obj)?
            && (nm == lod0_name || nm == prefab)
        {
            return Ok(*obj);
        }
    }
    bail!("LOD0 mesh not found for prefab {prefab}")
}
