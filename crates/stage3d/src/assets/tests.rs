//! Unit tests and env-gated real FM27 UnityFS extraction + cache roundtrip tests.

use super::bcn::{decode_bc1, decode_bc3, flip_vertical_rgba8, resize_rgba8, unpack_dxt5nm_inplace};
use super::cache::{BundleStamp, load_assets_cache, save_assets_cache};
use super::extract::{REQUIRED_BUNDLES, extract_fm27_assets};
use super::resolve_aa_dir;
use super::serialized::SerializedFile;
use super::skeleton::{compute_world_and_ibms, mat4_mul, trs_to_mat4};
use super::unityfs::{UnityFsBundle, lz4_decompress_block};
use super::types::{
    CharacterModel3d, FM27_AA_BUNDLE_REL_PATH_MACOS, FM27_AA_REL_PATH, FM27_AA_REL_PATH_MACOS,
    Fm27Assets3d, PartKind, SkinnedSubMesh, StaticMesh3d, TextureRgba8,
};
use std::fs;
use std::path::PathBuf;
use std::time::Instant;

#[test]
fn resolve_aa_dir_accepts_install_app_and_direct_bundle_paths() {
    let root = std::env::temp_dir().join(format!("fm27_aa_layouts_{}", std::process::id()));
    fs::create_dir(&root).unwrap();
    for relative in [FM27_AA_REL_PATH, FM27_AA_REL_PATH_MACOS] {
        let bundles = root.join(relative);
        fs::create_dir_all(&bundles).unwrap();
        fs::write(bundles.join(REQUIRED_BUNDLES[0]), []).unwrap();
        assert_eq!(resolve_aa_dir(&root), bundles);
        assert_eq!(resolve_aa_dir(&bundles), bundles);
        if relative == FM27_AA_REL_PATH_MACOS {
            assert_eq!(resolve_aa_dir(&root.join("fm.app")), bundles);
        }
        fs::remove_dir_all(bundles).unwrap();
    }
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn resolve_aa_dir_prefers_native_layout_and_defaults_to_it() {
    let root = std::env::temp_dir().join(format!("fm27_aa_order_{}", std::process::id()));
    fs::create_dir(&root).unwrap();
    let native = if cfg!(target_os = "macos") { FM27_AA_REL_PATH_MACOS } else { FM27_AA_REL_PATH };
    assert_eq!(resolve_aa_dir(&root), root.join(native));
    fs::create_dir_all(root.join(FM27_AA_BUNDLE_REL_PATH_MACOS)).unwrap();
    fs::create_dir_all(root.join(FM27_AA_REL_PATH_MACOS)).unwrap();
    assert_eq!(resolve_aa_dir(&root), root.join(FM27_AA_REL_PATH_MACOS));
    fs::create_dir_all(root.join(FM27_AA_REL_PATH)).unwrap();
    assert_eq!(resolve_aa_dir(&root), root.join(native));
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn lz4_decompress_literals_and_overlapping_rle() {
    let encoded = [0x1Eu8, b'A', 0x01, 0x00, 0x20, b'B', b'C'];
    let out = lz4_decompress_block(&encoded, 21).expect("lz4 decode");
    let mut expected = vec![b'A'; 19];
    expected.extend_from_slice(b"BC");
    assert_eq!(out, expected);
    assert!(lz4_decompress_block(&[0x10, b'A', 0x05, 0x00], 10).is_err());
}

#[test]
fn unityfs_flags_end_and_padding_lazy_range() {
    let blk0 = b"HelloUnityFS!!".to_vec();
    let blk1_raw = vec![b'Z'; 20];
    let blk1_lz4 = vec![0x1Fu8, b'Z', 0x01, 0x00, 0x00];

    let mut bi = vec![0u8; 16];
    bi.extend_from_slice(&2u32.to_be_bytes());
    bi.extend_from_slice(&(blk0.len() as u32).to_be_bytes());
    bi.extend_from_slice(&(blk0.len() as u32).to_be_bytes());
    bi.extend_from_slice(&0u16.to_be_bytes());
    bi.extend_from_slice(&(blk1_raw.len() as u32).to_be_bytes());
    bi.extend_from_slice(&(blk1_lz4.len() as u32).to_be_bytes());
    bi.extend_from_slice(&3u16.to_be_bytes());
    bi.extend_from_slice(&1u32.to_be_bytes());
    bi.extend_from_slice(&0u64.to_be_bytes());
    bi.extend_from_slice(&((blk0.len() + blk1_raw.len()) as u64).to_be_bytes());
    bi.extend_from_slice(&4u32.to_be_bytes());
    bi.extend_from_slice(b"CAB-test\0");

    let mut buf = Vec::new();
    buf.extend_from_slice(b"UnityFS\0");
    buf.extend_from_slice(&8u32.to_be_bytes());
    buf.extend_from_slice(b"5.x.x\06000.3.0\0");
    let size_pos = buf.len();
    buf.extend_from_slice(&0u64.to_be_bytes());
    buf.extend_from_slice(&(bi.len() as u32).to_be_bytes());
    buf.extend_from_slice(&(bi.len() as u32).to_be_bytes());
    buf.extend_from_slice(&(0x2C0u32).to_be_bytes());
    while buf.len() % 16 != 0 {
        buf.push(0);
    }
    buf.extend_from_slice(&blk0);
    buf.extend_from_slice(&blk1_lz4);
    buf.extend_from_slice(&bi);
    let total = buf.len() as u64;
    buf[size_pos..size_pos + 8].copy_from_slice(&total.to_be_bytes());

    let mut bundle = UnityFsBundle::from_bytes(buf).expect("parse synthetic UnityFS");
    let node = bundle.find_serialized_node().expect("CAB-test node");
    assert_eq!(node.path, "CAB-test");
    let cross = bundle.read_node_range(&node, 10, 10).expect("lazy cross-block read");
    assert_eq!(&cross, b"FS!!ZZZZZZ");
}

#[test]
fn serialized_v22_typetree_and_align4() {
    let mut meta = Vec::new();
    meta.extend_from_slice(&0u32.to_be_bytes());
    meta.extend_from_slice(&0u32.to_be_bytes());
    meta.extend_from_slice(&22u32.to_be_bytes());
    meta.extend_from_slice(&0u32.to_be_bytes());
    meta.extend_from_slice(&[0u8; 4]);
    let meta_sz_pos = meta.len();
    meta.extend_from_slice(&0u32.to_be_bytes());
    let file_sz_pos = meta.len();
    meta.extend_from_slice(&0u64.to_be_bytes());
    let data_off_pos = meta.len();
    meta.extend_from_slice(&0u64.to_be_bytes());
    meta.extend_from_slice(&0u64.to_be_bytes());

    meta.extend_from_slice(b"6000.3.0\0");
    meta.extend_from_slice(&19i32.to_le_bytes());
    meta.push(1);
    meta.extend_from_slice(&1i32.to_le_bytes());
    meta.extend_from_slice(&28i32.to_le_bytes());
    meta.push(0);
    meta.extend_from_slice(&(-1i16).to_le_bytes());
    meta.extend_from_slice(&[0u8; 16]);

    let str_buf = b"m_Flag\0";
    let push_node = |dst: &mut Vec<u8>, lv: u8, toff: u32, noff: u32, bsz: i32, mfl: i32| {
        dst.extend_from_slice(&1u16.to_le_bytes());
        dst.push(lv);
        dst.push(0);
        dst.extend_from_slice(&toff.to_le_bytes());
        dst.extend_from_slice(&noff.to_le_bytes());
        dst.extend_from_slice(&bsz.to_le_bytes());
        dst.extend_from_slice(&0i32.to_le_bytes());
        dst.extend_from_slice(&mfl.to_le_bytes());
        dst.extend_from_slice(&0u64.to_le_bytes());
    };
    meta.extend_from_slice(&4i32.to_le_bytes());
    meta.extend_from_slice(&(str_buf.len() as i32).to_le_bytes());
    push_node(&mut meta, 0, 0x8000_0000 | 874, 0x8000_0000 | 55, -1, 0);
    push_node(&mut meta, 1, 0x8000_0000 | 840, 0x8000_0000 | 427, -1, 0);
    push_node(&mut meta, 1, 0x8000_0000 | 76, 0, 1, 0x4000);
    push_node(&mut meta, 1, 0x8000_0000 | 222, 0x8000_0000 | 795, 4, 0);
    meta.extend_from_slice(str_buf);
    meta.extend_from_slice(&0i32.to_le_bytes());

    let mut obj_bytes = Vec::new();
    obj_bytes.extend_from_slice(&5i32.to_le_bytes());
    obj_bytes.extend_from_slice(b"Grass\0\0\0");
    obj_bytes.extend_from_slice(&[1, 0, 0, 0]);
    obj_bytes.extend_from_slice(&512i32.to_le_bytes());

    meta.extend_from_slice(&1i32.to_le_bytes());
    while meta.len() % 4 != 0 {
        meta.push(0);
    }
    meta.extend_from_slice(&42i64.to_le_bytes());
    meta.extend_from_slice(&0u64.to_le_bytes());
    meta.extend_from_slice(&(obj_bytes.len() as u32).to_le_bytes());
    meta.extend_from_slice(&0i32.to_le_bytes());

    let data_off = meta.len() as u64;
    meta.extend_from_slice(&obj_bytes);
    let total_sz = meta.len() as u64;
    meta[meta_sz_pos..meta_sz_pos + 4].copy_from_slice(&((data_off - 48) as u32).to_be_bytes());
    meta[file_sz_pos..file_sz_pos + 8].copy_from_slice(&total_sz.to_be_bytes());
    meta[data_off_pos..data_off_pos + 8].copy_from_slice(&data_off.to_be_bytes());

    let sf = SerializedFile::parse_from_bytes(&meta).expect("parse v22");
    let val = sf.read_object_slice(&meta, &sf.objects[0]).expect("decode object");
    assert_eq!(val.get("m_Name").and_then(|v| v.as_str()), Some("Grass"));
    assert_eq!(val.get("m_Flag").and_then(|v| v.as_i64()), Some(1));
    assert_eq!(val.get("size").and_then(|v| v.as_i64()), Some(512));
}

#[test]
fn bcn_decoders_dxt5nm_flip_and_resize() {
    let mut bc1 = [0u8; 8];
    bc1[0..2].copy_from_slice(&0xF800u16.to_le_bytes());
    bc1[2..4].copy_from_slice(&0x001Fu16.to_le_bytes());
    bc1[4..8].copy_from_slice(&0x5555_0000u32.to_le_bytes());
    let mut tex1 = decode_bc1(&bc1, 4, 4).expect("decode bc1");
    assert_eq!(&tex1.rgba[0..4], &[255, 0, 0, 255]);
    assert_eq!(&tex1.rgba[15 * 4..16 * 4], &[0, 0, 255, 255]);
    flip_vertical_rgba8(&mut tex1);
    assert_eq!(&tex1.rgba[0..4], &[0, 0, 255, 255]);

    let mut bc3 = [0u8; 16];
    bc3[0] = 128;
    bc3[1] = 128;
    bc3[8..10].copy_from_slice(&0x0400u16.to_le_bytes());
    bc3[10..12].copy_from_slice(&0x0400u16.to_le_bytes());
    let mut nm = decode_bc3(&bc3, 4, 4).expect("decode bc3");
    unpack_dxt5nm_inplace(&mut nm);
    assert!((i16::from(nm.rgba[0]) - 128).abs() <= 2);
    assert!((i16::from(nm.rgba[1]) - 128).abs() <= 2);
    assert!(nm.rgba[2] >= 253);
    assert_eq!(nm.rgba[3], 255);

    let resized = resize_rgba8(&tex1, 2, 2);
    assert_eq!((resized.width, resized.height, resized.rgba.len()), (2, 2, 16));
}

#[test]
fn skeleton_ibm_and_hair_rigid_attachment() {
    let parents = [-1, 0, 1];
    let pos = [[0.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.65, 0.02]];
    let s = (0.3f32 / 2.0).sin();
    let c = (0.3f32 / 2.0).cos();
    let rot = [[0.0, 0.0, 0.0, 1.0], [0.0, s, 0.0, c], [0.0, 0.0, 0.0, 1.0]];
    let scale = [[1.0; 3]; 3];
    let (worlds, ibms) = compute_world_and_ibms(&parents, &pos, &rot, &scale).expect("ibms");
    for i in 0..3 {
        let mut ibm_row = [[0.0f64; 4]; 4];
        for r in 0..4 {
            for col in 0..4 {
                ibm_row[r][col] = f64::from(ibms[i][col][r]);
            }
        }
        let prod = mat4_mul(&worlds[i], &ibm_row);
        for r in 0..4 {
            for col in 0..4 {
                let target = if r == col { 1.0 } else { 0.0 };
                assert!((prod[r][col] - target).abs() < 1e-5);
            }
        }
    }
    let moved_head = trs_to_mat4([0.2, 1.7, -0.1], [0.1, 0.0, 0.0, 0.9949874], [1.0; 3]);
    let v_char = [0.03f64, 1.72, 0.04, 1.0];
    let mut ibm_head = [[0.0f64; 4]; 4];
    for r in 0..4 {
        for col in 0..4 {
            ibm_head[r][col] = f64::from(ibms[2][col][r]);
        }
    }
    let skin_mat = mat4_mul(&moved_head, &ibm_head);
    let mut moved_v = [0.0f64; 3];
    for r in 0..3 {
        moved_v[r] = skin_mat[r][0] * v_char[0]
            + skin_mat[r][1] * v_char[1]
            + skin_mat[r][2] * v_char[2]
            + skin_mat[r][3];
    }
    assert!(moved_v.iter().all(|v| v.is_finite()));
}

#[test]
fn cache_roundtrip_and_corruption_recovery() {
    let tex = TextureRgba8 { width: 2, height: 2, rgba: vec![10, 20, 30, 255, 40, 50, 60, 255, 70, 80, 90, 255, 100, 110, 120, 255] };
    let mesh = SkinnedSubMesh {
        part: PartKind::Shirt,
        positions: vec![[0.0, 1.0, 0.0]],
        normals: vec![[0.0, 0.0, 1.0]],
        uvs: vec![[0.5, 0.5]],
        joints: vec![[0, 1, 0, 0]],
        weights: vec![[0.75, 0.25, 0.0, 0.0]],
        indices: vec![0, 0, 0],
    };
    let char_model = CharacterModel3d {
        bone_names: vec!["Character_Root".into(), "Character_Head".into()],
        bone_parents: vec![-1, 0],
        rest_local_pos: vec![[0.0; 3], [0.0, 1.6, 0.0]],
        rest_local_rot: vec![[0.0, 0.0, 0.0, 1.0]; 2],
        rest_local_scale: vec![[1.0; 3]; 2],
        inverse_bind_matrices: vec![[[1.0, 0.0, 0.0, 0.0], [0.0, 1.0, 0.0, 0.0], [0.0, 0.0, 1.0, 0.0], [0.0, 0.0, 0.0, 1.0]]; 2],
        head_bone_index: 1,
        parts: vec![mesh],
        kit_ao: tex.clone(),
        kit_normal: tex.clone(),
        skins: vec![tex.clone()],
        boots_ao: tex.clone(),
    };
    let assets = Fm27Assets3d {
        male: char_model.clone(),
        female: char_model,
        ball_mesh: StaticMesh3d {
            positions: vec![[0.1112, 0.0, 0.0]],
            normals: vec![[1.0, 0.0, 0.0]],
            uvs: vec![[0.0, 0.0]],
            indices: vec![0, 0, 0],
        },
        ball_texture: tex.clone(),
        pitch_grass: tex,
    };
    let stamps = vec![BundleStamp { name: "b.bundle".into(), size: 1234, mtime_secs: 99, mtime_nanos: 7 }];
    let path = std::env::temp_dir().join(format!("fm27_stage3d_cache_test_{}.bin", std::process::id()));
    save_assets_cache(&path, &stamps, &assets).expect("save cache");
    let loaded = load_assets_cache(&path, &stamps).expect("load cache").expect("cache hit");
    assert_eq!(loaded, assets);

    let wrong = vec![BundleStamp { name: "b.bundle".into(), size: 9999, mtime_secs: 99, mtime_nanos: 7 }];
    assert!(load_assets_cache(&path, &wrong).expect("stamp mismatch").is_none());

    let mut corrupted = std::fs::read(&path).expect("read cache");
    let last = corrupted.len() - 1;
    corrupted[last] ^= 0xFF;
    std::fs::write(&path, &corrupted).expect("write corrupted");
    assert!(load_assets_cache(&path, &stamps).expect("corrupt cache").is_none());
    let _ = std::fs::remove_file(&path);
}

fn assert_non_uniform_rgba8(tex: &TextureRgba8, w: u32, h: u32, label: &str) {
    assert_eq!((tex.width, tex.height), (w, h), "{label} dimensions");
    assert_eq!(tex.rgba.len(), (w as usize) * (h as usize) * 4, "{label} byte len");
    let (mut min_v, mut max_v) = (255u8, 0u8);
    for px in tex.rgba.chunks_exact(4) {
        for &c in &px[..3] {
            min_v = min_v.min(c);
            max_v = max_v.max(c);
        }
    }
    assert!(max_v > min_v + 4, "{label} looks uniform: min={min_v} max={max_v}");
}

#[test]
fn real_fm27_bundle_extract_and_cache_roundtrip() {
    check_real_bundle_extract_and_cache("FM27_AA_DIR");
}

#[test]
fn real_macos_standalone_osx_extract_and_cache_roundtrip() {
    check_real_bundle_extract_and_cache("FM27_MACOS_AA_DIR");
}

fn check_real_bundle_extract_and_cache(env_key: &str) {
    let Some(aa_raw) = std::env::var_os(env_key) else {
        return;
    };
    let aa_dir = resolve_aa_dir(&PathBuf::from(aa_raw));
    let t0 = Instant::now();
    let (assets, diag) = extract_fm27_assets(&aa_dir).expect("real FM27 bundle extraction");
    let extract_ms = t0.elapsed().as_millis();

    for (label, ch) in [("male", &assets.male), ("female", &assets.female)] {
        assert_eq!(ch.bone_names.len(), 86, "{label} bone count");
        assert_eq!(ch.inverse_bind_matrices.len(), 86, "{label} ibm count");
        assert_eq!(ch.bone_names[ch.head_bone_index], "Character_Head", "{label} head bone");
        assert_eq!(ch.parts.len(), 9, "{label} expected 8 LOD0 parts + hair");
        for part in &ch.parts {
            assert!(!part.positions.is_empty(), "{label} {:?} positions empty", part.part);
            assert!(!part.indices.is_empty(), "{label} {:?} indices empty", part.part);
            assert_eq!(part.positions.len(), part.joints.len());
            assert_eq!(part.positions.len(), part.weights.len());
            assert!(part.positions.iter().flatten().all(|v| v.is_finite()));
            assert!(part.normals.iter().flatten().all(|v| v.is_finite()));
            assert!(part.uvs.iter().flatten().all(|v| v.is_finite()));
            assert!(part.joints.iter().flatten().all(|&j| (j as usize) < 86));
            assert!(part.weights.iter().all(|w| ((w[0] + w[1] + w[2] + w[3]) - 1.0).abs() < 1e-4));
            if part.part == PartKind::Hair {
                assert!(part.joints.iter().all(|j| j[0] as usize == ch.head_bone_index));
            }
        }
        assert_non_uniform_rgba8(&ch.kit_ao, 512, 512, &format!("{label}_kit_ao"));
        assert_non_uniform_rgba8(&ch.kit_normal, 512, 512, &format!("{label}_kit_normal"));
        assert_eq!(ch.skins.len(), 4, "{label} skin count");
        for (i, s) in ch.skins.iter().enumerate() {
            assert_non_uniform_rgba8(s, 256, 256, &format!("{label}_skin_{i}"));
        }
        assert_non_uniform_rgba8(&ch.boots_ao, 256, 256, &format!("{label}_boots_ao"));
    }

    assert!(
        diag.male_ibm_checked >= 60 && diag.male_ibm_max_err < 1e-4,
        "male IBM checked={} err={}",
        diag.male_ibm_checked,
        diag.male_ibm_max_err
    );
    assert!(
        diag.female_ibm_checked >= 60 && diag.female_ibm_max_err < 1e-4,
        "female IBM checked={} err={}",
        diag.female_ibm_checked,
        diag.female_ibm_max_err
    );

    assert!(!assets.ball_mesh.positions.is_empty() && !assets.ball_mesh.indices.is_empty());
    let ball_rad = assets
        .ball_mesh
        .positions
        .iter()
        .map(|p| (p[0] * p[0] + p[1] * p[1] + p[2] * p[2]).sqrt())
        .fold(0.0f32, f32::max);
    assert!((ball_rad - 0.1112).abs() < 1e-3, "ball radius {ball_rad}");
    assert_non_uniform_rgba8(&assets.ball_texture, 512, 512, "ball_texture");
    assert_non_uniform_rgba8(&assets.pitch_grass, 512, 512, "pitch_grass");

    let stamps = super::cache::collect_bundle_stamps(&aa_dir).expect("stamps");
    let cache_path = std::env::temp_dir().join(format!("fm27_real_cache_rt_{env_key}_{}.bin", std::process::id()));
    let ts = Instant::now();
    save_assets_cache(&cache_path, &stamps, &assets).expect("save real cache");
    let save_ms = ts.elapsed().as_millis();
    let tl = Instant::now();
    let reloaded = load_assets_cache(&cache_path, &stamps).expect("load").expect("hit");
    let load_ms = tl.elapsed().as_millis();
    let cache_bytes = std::fs::metadata(&cache_path).map(|m| m.len()).unwrap_or(0);
    let _ = std::fs::remove_file(&cache_path);
    assert_eq!(reloaded, assets, "cache roundtrip mismatch");

    let mv: usize = assets.male.parts.iter().map(|p| p.positions.len()).sum();
    let mt: usize = assets.male.parts.iter().map(|p| p.indices.len() / 3).sum();
    let fv: usize = assets.female.parts.iter().map(|p| p.positions.len()).sum();
    let ft: usize = assets.female.parts.iter().map(|p| p.indices.len() / 3).sum();
    eprintln!(
        "FM27 REAL EXTRACT OK ({env_key}): extract={extract_ms}ms save={save_ms}ms load={load_ms}ms cache={}KiB | male({mv}v,{mt}tri,ibm_err={:.2e}/{}) female({fv}v,{ft}tri,ibm_err={:.2e}/{}) ball({}v,{}tri,r={:.4}m)",
        cache_bytes / 1024,
        diag.male_ibm_max_err,
        diag.male_ibm_checked,
        diag.female_ibm_max_err,
        diag.female_ibm_checked,
        assets.ball_mesh.positions.len(),
        assets.ball_mesh.indices.len() / 3,
        ball_rad
    );
}
