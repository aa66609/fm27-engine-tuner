//! Malformed-input bounds, cycle protection, cache concurrency, and TRS math regression tests.

use super::bcn::{decode_texture_rgba8, resize_rgba8};
use super::cache::{BundleStamp, load_assets_cache, save_assets_cache};
use super::extract_media::decode_tex2d_array_slice;
use super::mesh::decode_unity_mesh;
use super::serialized::SerializedFile;
use super::skeleton::{compute_world_and_ibms, mat4_mul, quat_to_mat4, trs_to_mat4};
use super::types::{
    CharacterModel3d, Fm27Assets3d, PartKind, SkinnedSubMesh, StaticMesh3d, TextureRgba8,
};
use super::unity_value::UnityValue;
use super::unityfs::UnityFsBundle;
use std::fs;
use std::sync::Arc;
use std::thread;

fn build_synthetic_unityfs(bi_payload: &[u8], cbs_override: Option<u32>) -> Vec<u8> {
    let mut out = Vec::new();
    out.extend_from_slice(b"UnityFS\0");
    out.extend_from_slice(&8u32.to_be_bytes());
    out.extend_from_slice(b"5.x.x\0");
    out.extend_from_slice(b"2022.3\0");
    let cbs = cbs_override.unwrap_or(bi_payload.len() as u32);
    let ubs = bi_payload.len() as u32;
    let total = 64u64 + bi_payload.len() as u64;
    out.extend_from_slice(&total.to_be_bytes());
    out.extend_from_slice(&cbs.to_be_bytes());
    out.extend_from_slice(&ubs.to_be_bytes());
    out.extend_from_slice(&0u32.to_be_bytes());
    while out.len() % 16 != 0 {
        out.push(0);
    }
    out.extend_from_slice(bi_payload);
    out
}

fn empty_valid_bundle() -> UnityFsBundle {
    let mut bi = vec![0u8; 16];
    bi.extend_from_slice(&0u32.to_be_bytes());
    bi.extend_from_slice(&0u32.to_be_bytes());
    UnityFsBundle::from_bytes(build_synthetic_unityfs(&bi, None)).expect("empty bundle")
}

#[test]
fn unityfs_rejects_unbounded_header_and_table_counts_without_oom() {
    let mut bi_blocks = vec![0u8; 16];
    bi_blocks.extend_from_slice(&u32::MAX.to_be_bytes());
    bi_blocks.extend_from_slice(&0u32.to_be_bytes());
    assert!(UnityFsBundle::from_bytes(build_synthetic_unityfs(&bi_blocks, None)).is_err());

    let mut bi_nodes = vec![0u8; 16];
    bi_nodes.extend_from_slice(&0u32.to_be_bytes());
    bi_nodes.extend_from_slice(&u32::MAX.to_be_bytes());
    assert!(UnityFsBundle::from_bytes(build_synthetic_unityfs(&bi_nodes, None)).is_err());

    assert!(UnityFsBundle::from_bytes(build_synthetic_unityfs(&[0u8; 24], Some(u32::MAX))).is_err());
}

#[test]
fn serialized_file_rejects_truncated_v22_and_huge_counts() {
    let mut truncated_v22 = vec![0u8; 48];
    truncated_v22[8..12].copy_from_slice(&22u32.to_be_bytes());
    assert!(SerializedFile::parse_from_bytes(&truncated_v22).is_err());

    let mut huge_types = vec![0u8; 80];
    huge_types[8..12].copy_from_slice(&22u32.to_be_bytes());
    huge_types[32..40].copy_from_slice(&80u64.to_be_bytes());
    huge_types[48] = 0;
    huge_types[49..53].copy_from_slice(&5i32.to_le_bytes());
    huge_types[53] = 0;
    huge_types[54..58].copy_from_slice(&i32::MAX.to_le_bytes());
    assert!(SerializedFile::parse_from_bytes(&huge_types).is_err());

    let mut huge_objs = vec![0u8; 80];
    huge_objs[8..12].copy_from_slice(&22u32.to_be_bytes());
    huge_objs[32..40].copy_from_slice(&80u64.to_be_bytes());
    huge_objs[48] = 0;
    huge_objs[49..53].copy_from_slice(&5i32.to_le_bytes());
    huge_objs[53] = 0;
    huge_objs[54..58].copy_from_slice(&0i32.to_le_bytes());
    huge_objs[58..62].copy_from_slice(&i32::MAX.to_le_bytes());
    assert!(SerializedFile::parse_from_bytes(&huge_objs).is_err());

    let mut zero_arr = vec![0u8; 48];
    zero_arr[8..12].copy_from_slice(&22u32.to_be_bytes());
    zero_arr.push(0);
    zero_arr.extend_from_slice(&5i32.to_le_bytes());
    zero_arr.push(1);
    zero_arr.extend_from_slice(&1i32.to_le_bytes());
    zero_arr.extend_from_slice(&1i32.to_le_bytes());
    zero_arr.push(0);
    zero_arr.extend_from_slice(&(-1i16).to_le_bytes());
    zero_arr.extend_from_slice(&[0u8; 16]);
    zero_arr.extend_from_slice(&3i32.to_le_bytes());
    let str_buf = b"Empty\0";
    zero_arr.extend_from_slice(&(str_buf.len() as i32).to_le_bytes());
    let push_node = |dst: &mut Vec<u8>, lvl: u8, ty_off: u32, nm_off: u32, bs: i32| {
        dst.extend_from_slice(&0u16.to_le_bytes());
        dst.push(lvl);
        dst.push(0);
        dst.extend_from_slice(&ty_off.to_le_bytes());
        dst.extend_from_slice(&nm_off.to_le_bytes());
        dst.extend_from_slice(&bs.to_le_bytes());
        dst.extend_from_slice(&0i32.to_le_bytes());
        dst.extend_from_slice(&0i32.to_le_bytes());
        dst.extend_from_slice(&0u64.to_le_bytes());
    };
    push_node(&mut zero_arr, 0, 0x8000_0000 | 49, 0x8000_0000 | 49, -1);
    push_node(&mut zero_arr, 1, 0x8000_0000 | 222, 0x8000_0000 | 222, 4);
    push_node(&mut zero_arr, 1, 0, 0, 0);
    zero_arr.extend_from_slice(str_buf);
    zero_arr.extend_from_slice(&0i32.to_le_bytes());
    zero_arr.extend_from_slice(&0i32.to_le_bytes());
    let data_off = zero_arr.len() as u64;
    zero_arr[32..40].copy_from_slice(&data_off.to_be_bytes());
    let sf = SerializedFile::parse_from_bytes(&zero_arr).expect("valid synthetic SF");
    let err = sf.decode_object_bytes(0, &i32::MAX.to_le_bytes());
    assert!(err.is_err() && err.unwrap_err().to_string().contains("zero-byte"));
}

#[test]
fn mesh_and_texture_bounds_return_err_instead_of_panicking() {
    let mut bundle = empty_valid_bundle();
    let bad_tex = UnityValue::Map(vec![
        ("m_Width".to_owned(), UnityValue::UInt(4)),
        ("m_Height".to_owned(), UnityValue::UInt(4)),
        ("m_Depth".to_owned(), UnityValue::UInt(1)),
        ("m_Format".to_owned(), UnityValue::Int(12)),
        ("image data".to_owned(), UnityValue::Bytes(vec![0u8; 8])),
    ]);
    assert!(decode_tex2d_array_slice(&bad_tex, &mut bundle, 0, false).is_err());
    assert!(decode_texture_rgba8(&[], 0, 4, 4, false).is_err());

    let empty_tex = TextureRgba8 { width: 0, height: 4, rgba: Vec::new() };
    let resized = resize_rgba8(&empty_tex, 4, 4);
    assert_eq!(resized.rgba.len(), 64);

    let bad_mesh = UnityValue::Map(vec![(
        "m_VertexData".to_owned(),
        UnityValue::Map(vec![
            ("m_VertexCount".to_owned(), UnityValue::UInt(u64::from(u32::MAX))),
            ("m_DataSize".to_owned(), UnityValue::Bytes(vec![0u8; 16])),
            (
                "m_Channels".to_owned(),
                UnityValue::Array(vec![UnityValue::Map(vec![
                    ("stream".to_owned(), UnityValue::UInt(0)),
                    ("offset".to_owned(), UnityValue::UInt(0)),
                    ("format".to_owned(), UnityValue::UInt(0)),
                    ("dimension".to_owned(), UnityValue::UInt(3)),
                ])]),
            ),
        ]),
    )]);
    assert!(decode_unity_mesh(&bad_mesh, &mut bundle, false).is_err());
}

#[test]
fn cyclic_skeleton_returns_err_and_trs_applies_t_r_s_order() {
    let err_self = compute_world_and_ibms(
        &[0],
        &[[0.0, 0.0, 0.0]],
        &[[0.0, 0.0, 0.0, 1.0]],
        &[[1.0, 1.0, 1.0]],
    );
    assert!(err_self.is_err());
    assert!(err_self.unwrap_err().to_string().contains("cyclic"));

    let err_pair = compute_world_and_ibms(
        &[1, 0],
        &[[0.0; 3]; 2],
        &[[0.0, 0.0, 0.0, 1.0]; 2],
        &[[1.0; 3]; 2],
    );
    assert!(err_pair.is_err());

    let half_angle = std::f32::consts::FRAC_PI_4;
    let q = [0.0, 0.0, half_angle.sin(), half_angle.cos()];
    let t = [1.0, -2.0, 3.0];
    let s = [2.0, 3.0, 4.0];
    let got = trs_to_mat4(t, q, s);
    let mut t_mat = [
        [1.0, 0.0, 0.0, 1.0],
        [0.0, 1.0, 0.0, -2.0],
        [0.0, 0.0, 1.0, 3.0],
        [0.0, 0.0, 0.0, 1.0],
    ];
    let r_mat = quat_to_mat4(q);
    let s_mat = [
        [2.0, 0.0, 0.0, 0.0],
        [0.0, 3.0, 0.0, 0.0],
        [0.0, 0.0, 4.0, 0.0],
        [0.0, 0.0, 0.0, 1.0],
    ];
    t_mat = mat4_mul(&mat4_mul(&t_mat, &r_mat), &s_mat);
    for r in 0..4 {
        for c in 0..4 {
            assert!((got[r][c] - t_mat[r][c]).abs() < 1e-9, "TRS mismatch at ({r},{c})");
        }
    }
}

fn tiny_assets_for_cache() -> Fm27Assets3d {
    let tex = TextureRgba8 { width: 1, height: 1, rgba: vec![12, 34, 56, 255] };
    let sub = SkinnedSubMesh {
        part: PartKind::Shirt,
        positions: vec![[0.0, 1.0, 0.0]],
        normals: vec![[0.0, 0.0, 1.0]],
        uvs: vec![[0.5, 0.5]],
        joints: vec![[0; 4]],
        weights: vec![[1.0, 0.0, 0.0, 0.0]],
        indices: vec![0, 0, 0],
    };
    let chr = CharacterModel3d {
        bone_names: vec!["Character_Head".to_owned()],
        bone_parents: vec![-1],
        rest_local_pos: vec![[0.0; 3]],
        rest_local_rot: vec![[0.0, 0.0, 0.0, 1.0]],
        rest_local_scale: vec![[1.0; 3]],
        inverse_bind_matrices: vec![[[1.0, 0.0, 0.0, 0.0], [0.0, 1.0, 0.0, 0.0], [0.0, 0.0, 1.0, 0.0], [0.0, 0.0, 0.0, 1.0]]],
        head_bone_index: 0,
        parts: vec![sub],
        kit_ao: tex.clone(),
        kit_normal: tex.clone(),
        skins: vec![tex.clone()],
        boots_ao: tex.clone(),
    };
    Fm27Assets3d {
        male: chr.clone(),
        female: chr,
        ball_mesh: StaticMesh3d {
            positions: vec![[0.0, 0.1, 0.0]],
            normals: vec![[0.0, 1.0, 0.0]],
            uvs: vec![[0.0, 0.0]],
            indices: vec![0, 0, 0],
        },
        ball_texture: tex.clone(),
        pitch_grass: tex,
    }
}

#[test]
fn cache_rejects_overflow_header_and_handles_concurrent_saves() {
    let dir = std::env::temp_dir().join(format!("fm27_cache_bounds_{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).expect("mkdir");
    let cache_path = dir.join("assets.bin");

    let mut corrupt = Vec::with_capacity(24);
    corrupt.extend_from_slice(b"FM273D01");
    corrupt.extend_from_slice(&u64::MAX.to_le_bytes());
    corrupt.extend_from_slice(&0u64.to_le_bytes());
    fs::write(&cache_path, &corrupt).expect("write corrupt");
    assert_eq!(load_assets_cache(&cache_path, &[]).expect("no panic"), None);

    let stamps = Arc::new(vec![BundleStamp {
        name: "bundle.bundle".to_owned(),
        size: 1234,
        mtime_secs: 42,
        mtime_nanos: 7,
    }]);
    let assets = Arc::new(tiny_assets_for_cache());
    let mut joins = Vec::new();
    for _ in 0..4 {
        let p = cache_path.clone();
        let s = Arc::clone(&stamps);
        let a = Arc::clone(&assets);
        joins.push(thread::spawn(move || save_assets_cache(&p, &s, &a)));
    }
    for j in joins {
        j.join().expect("thread").expect("concurrent save");
    }
    let loaded = load_assets_cache(&cache_path, &stamps).expect("reload");
    assert_eq!(loaded.as_ref(), Some(assets.as_ref()));
    let leftover_tmps = fs::read_dir(&dir)
        .expect("read_dir")
        .filter_map(|e| e.ok())
        .filter(|e| e.file_name().to_string_lossy().contains(".tmp."))
        .count();
    assert_eq!(leftover_tmps, 0);
    let _ = fs::remove_dir_all(&dir);
}
