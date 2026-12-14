//! Headless `wgpu` synthetic render tests and env-gated real FM27 86-bone PNG verification.

use super::Stage3dEngine;
use super::math::{MAT4_IDENTITY, camera_frame};
use super::overlay_geo::srgb_hex_to_linear;
use crate::assets::{
    CharacterModel3d, Fm27Assets3d, PartKind, SkinnedSubMesh, StaticMesh3d, TextureRgba8,
    load_or_extract_fm27_assets,
};
use crate::scene::{
    ActorRender3d, BallRender3d, KitStyle3d, OverlayRender3d, RenderedFrameBgra, StageCamera3d,
    StageRenderRequest,
};
use fm27_sandbox::pose::{AnimPlaybackOptions, SianimPoseSolver};
use fm27_sandbox::sianim::{AnimCatalog, AnimGender};
use fm27_sandbox::sim::DangerZone;
use std::path::{Path, PathBuf};

fn kit_tuned() -> KitStyle3d {
    KitStyle3d {
        jersey_rgb: [0.0048, 0.1946, 0.1070], shorts_rgb: [0.9131, 0.8963, 0.8228],
        socks_rgb: [0.0048, 0.1946, 0.1070], trim_rgb: [0.7682, 0.3916, 0.0242],
        skin_idx: 0, hair_rgb: [0.0242, 0.0123, 0.0070], boot_rgb: [0.0110, 0.0152, 0.0130],
        ring_rgb: [0.0086, 0.1470, 0.0612], breathing_aura: true,
    }
}

fn kit_defender(skin_idx: usize, hair_hex: u32) -> KitStyle3d {
    let shorts = [0.0331, 0.0529, 0.0908];
    KitStyle3d {
        jersey_rgb: [0.4851, 0.0116, 0.0116], shorts_rgb: shorts, socks_rgb: shorts, trim_rgb: shorts,
        skin_idx, hair_rgb: srgb_hex_to_linear(hair_hex), boot_rgb: [0.0110, 0.0152, 0.0130],
        ring_rgb: [0.4851, 0.0116, 0.0116], breathing_aura: false,
    }
}

fn kit_solo() -> KitStyle3d {
    KitStyle3d {
        jersey_rgb: [0.0048, 0.1946, 0.1070], shorts_rgb: [0.9301, 0.9387, 0.9131],
        socks_rgb: [0.0048, 0.1946, 0.1070], trim_rgb: [0.9301, 0.9387, 0.9131],
        skin_idx: 1, hair_rgb: [0.0685, 0.0296, 0.0144], boot_rgb: [0.0110, 0.0152, 0.0130],
        ring_rgb: [0.0086, 0.1470, 0.0612], breathing_aura: false,
    }
}

fn box_mesh(part: PartKind, min_p: [f32; 3], max_p: [f32; 3]) -> SkinnedSubMesh {
    let (x0, y0, z0, x1, y1, z1) = (min_p[0], min_p[1], min_p[2], max_p[0], max_p[1], max_p[2]);
    let faces = [
        ([[x0, y0, z0], [x0, y1, z0], [x1, y1, z0], [x1, y0, z0]], [0.0, 0.0, -1.0]),
        ([[x1, y0, z1], [x1, y1, z1], [x0, y1, z1], [x0, y0, z1]], [0.0, 0.0, 1.0]),
        ([[x0, y0, z1], [x0, y1, z1], [x0, y1, z0], [x0, y0, z0]], [-1.0, 0.0, 0.0]),
        ([[x1, y0, z0], [x1, y1, z0], [x1, y1, z1], [x1, y0, z1]], [1.0, 0.0, 0.0]),
        ([[x0, y1, z0], [x0, y1, z1], [x1, y1, z1], [x1, y1, z0]], [0.0, 1.0, 0.0]),
        ([[x0, y0, z1], [x0, y0, z0], [x1, y0, z0], [x1, y0, z1]], [0.0, -1.0, 0.0]),
    ];
    let (mut pos, mut nrm, mut uvs, mut idx) = (Vec::new(), Vec::new(), Vec::new(), Vec::new());
    for (pts, n) in faces {
        let base = pos.len() as u32;
        pos.extend_from_slice(&pts);
        nrm.extend_from_slice(&[n; 4]);
        uvs.extend_from_slice(&[[0.0, 0.0], [0.0, 1.0], [1.0, 1.0], [1.0, 0.0]]);
        idx.extend_from_slice(&[base, base + 2, base + 1, base, base + 3, base + 2]);
    }
    let vc = pos.len();
    SkinnedSubMesh {
        part, positions: pos, normals: nrm, uvs,
        joints: vec![[0; 4]; vc], weights: vec![[1.0, 0.0, 0.0, 0.0]; vc], indices: idx,
    }
}

fn procedural_assets() -> Fm27Assets3d {
    let mut grass = vec![0u8; 16 * 16 * 4];
    for y in 0..16 {
        for x in 0..16 {
            let v = if (x + y) % 2 == 0 { 135u8 } else { 118u8 };
            grass[(y * 16 + x) * 4..(y * 16 + x) * 4 + 4].copy_from_slice(&[88, v, 56, 255]);
        }
    }
    let white = TextureRgba8 { width: 4, height: 4, rgba: vec![240; 64] };
    let flat_nrm = TextureRgba8 { width: 4, height: 4, rgba: [128u8, 128, 255, 255].repeat(16) };
    let skin = TextureRgba8 { width: 4, height: 4, rgba: [0xC9u8, 0x9A, 0x74, 255].repeat(16) };
    let ch = CharacterModel3d {
        bone_names: vec!["Character_Root".into(), "Character_Head".into()],
        bone_parents: vec![-1, 0], rest_local_pos: vec![[0.0; 3], [0.0, 1.6, 0.0]],
        rest_local_rot: vec![[0.0, 0.0, 0.0, 1.0]; 2], rest_local_scale: vec![[1.0; 3]; 2],
        inverse_bind_matrices: vec![MAT4_IDENTITY; 2], head_bone_index: 1,
        parts: vec![
            box_mesh(PartKind::Shirt, [-0.22, 0.85, -0.14], [0.22, 1.48, 0.14]),
            box_mesh(PartKind::Shorts, [-0.20, 0.45, -0.13], [0.20, 0.85, 0.13]),
            box_mesh(PartKind::Skin, [-0.11, 1.50, -0.11], [0.11, 1.74, 0.11]),
        ],
        kit_ao: white.clone(), kit_normal: flat_nrm, skins: vec![skin], boots_ao: white.clone(),
    };
    let b = box_mesh(PartKind::Shirt, [-0.11, -0.11, -0.11], [0.11, 0.11, 0.11]);
    Fm27Assets3d {
        male: ch.clone(), female: ch,
        ball_mesh: StaticMesh3d { positions: b.positions, normals: b.normals, uvs: b.uvs, indices: b.indices },
        ball_texture: white, pitch_grass: TextureRgba8 { width: 16, height: 16, rgba: grass },
    }
}

fn sample_rgb_3x3(frame: &RenderedFrameBgra, cx: u32, cy: u32) -> [u8; 3] {
    let (mut sr, mut sg, mut sb, mut n) = (0u32, 0u32, 0u32, 0u32);
    for dy in -1i32..=1 {
        for dx in -1i32..=1 {
            let x = (cx as i32 + dx).clamp(0, frame.width as i32 - 1) as usize;
            let y = (cy as i32 + dy).clamp(0, frame.height as i32 - 1) as usize;
            let o = (y * frame.width as usize + x) * 4;
            sb += u32::from(frame.bgra[o]);
            sg += u32::from(frame.bgra[o + 1]);
            sr += u32::from(frame.bgra[o + 2]);
            n += 1;
        }
    }
    [(sr / n) as u8, (sg / n) as u8, (sb / n) as u8]
}

fn assert_valid_bgra(frame: &RenderedFrameBgra, exp_w: u32, exp_h: u32, label: &str) {
    assert_eq!((frame.width, frame.height), (exp_w, exp_h), "{label} dims");
    assert_eq!(frame.bgra.len(), (exp_w as usize) * (exp_h as usize) * 4, "{label} len");
    let (mut min_l, mut max_l) = (255u8, 0u8);
    for px in frame.bgra.chunks_exact(4) {
        assert_eq!(px[3], 255, "{label} opaque alpha");
        let l = ((u16::from(px[2]) + u16::from(px[1]) + u16::from(px[0])) / 3) as u8;
        min_l = min_l.min(l);
        max_l = max_l.max(l);
    }
    assert!(max_l > min_l + 25, "{label} looks uniform: min={min_l} max={max_l}");
}

fn write_bgra_png(frame: &RenderedFrameBgra, path: &Path) {
    let mut rgba = Vec::with_capacity(frame.bgra.len());
    for px in frame.bgra.chunks_exact(4) {
        rgba.extend_from_slice(&[px[2], px[1], px[0], px[3]]);
    }
    if let Some(parent) = path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    image::RgbaImage::from_raw(frame.width, frame.height, rgba)
        .expect("rgba image")
        .save(path)
        .expect("save png");
}

#[test]
fn headless_wgpu_synthetic_render_reuses_and_resizes_targets() {
    let mut engine = Stage3dEngine::try_new(&procedural_assets()).expect("init Stage3dEngine");
    let mut req = StageRenderRequest {
        width: 320, height: 240, camera: StageCamera3d::default(),
        actors: vec![ActorRender3d {
            gender: AnimGender::Male, world_anchor_xz: [0.0, 0.0], yaw_rad: 0.0,
            hips_world_xz: [0.0, 0.0], pelvis_height: 0.94, bone_world_local: None, kit: kit_tuned(),
        }],
        ball: Some(BallRender3d {
            pos: [0.35, 0.1112, 0.55], spin_quat: [0.0, 0.0, 0.0, 1.0], opacity: 1.0,
            contact_flash: 0.4, contact_ripple_age_frames: Some(4.0),
            contact_world_xz: Some([0.35, 0.55]),
            flight_arc: vec![[0.0, 0.11, 0.0], [0.2, 0.65, 0.3], [0.35, 0.1112, 0.55]],
        }),
        overlay: OverlayRender3d {
            show_pod_ring: true, show_actor_rings: true, pod_accent_rgb: [0.0086, 0.1470, 0.0612],
            danger_zone: DangerZone::BoxEdgePocket, attacker_xz: Some([0.0, 0.0]),
            exit_angle_deg: 12.0, narrow_veto_active: false,
            defenders_xz: vec![[-1.4, 2.0]], root_trail_xz: vec![[0.0, -0.8], [0.0, 0.0]],
            flash_gate: Some(3),
        },
        anim_time_sec: 0.5,
    };

    let f1 = engine.render_frame(&req).expect("render 320x240");
    assert_valid_bgra(&f1, 320, 240, "synth_320x240");
    let top = sample_rgb_3x3(&f1, 160, 4);
    assert!(top[1] > top[0] && top[1] > top[2] && top[1] > 110, "Broadcast turf green {top:?}");

    req.anim_time_sec = 0.8;
    assert_valid_bgra(&engine.render_frame(&req).expect("reused"), 320, 240, "synth_reused");

    req.width = 160;
    req.height = 120;
    req.ball.as_mut().expect("ball").opacity = 0.55;
    req.camera = StageCamera3d { yaw_deg: 0.0, pitch_deg: 8.0, distance: 8.0, fov_deg: 38.0, target: [0.0, 0.85, 0.0] };
    let sky_f = engine.render_frame(&req).expect("render low-angle sky");
    assert_valid_bgra(&sky_f, 160, 120, "synth_sky");
    let sky_top = sample_rgb_3x3(&sky_f, 80, 2);
    assert!(sky_top[0] > 195 && sky_top[1] > 215 && sky_top[2] > 215, "sky rgb {sky_top:?}");
}

fn render_solo_clip(
    cat: &AnimCatalog,
    solver: &SianimPoseSolver,
    engine: &mut Stage3dEngine,
) -> RenderedFrameBgra {
    let clip = cat.decode_clip_by_key("pack:5091").expect("rainbow flick clip");
    let opts_rm = AnimPlaybackOptions { mirror: false, root_motion: true };
    let solved = solver.evaluate(&clip, 50.0, opts_rm);
    let hips = solved.bone_world_gltf["Character_Hips"].pos;
    let bpos = solved.ball_pos_gltf.unwrap_or([0.0, 0.75, 2.1]);
    let trail: Vec<[f32; 2]> = (0..=50).step_by(5).map(|f| {
        let h = solver.evaluate(&clip, f as f64, opts_rm).bone_world_gltf["Character_Hips"].pos;
        [h[0] as f32, h[2] as f32]
    }).collect();
    let arc: Vec<[f32; 3]> = (36..=62).step_by(2).filter_map(|f| {
        solver.evaluate(&clip, f as f64, opts_rm).ball_pos_gltf.map(|p| [p[0] as f32, p[1] as f32, p[2] as f32])
    }).collect();
    let req = StageRenderRequest {
        width: 640, height: 480,
        camera: StageCamera3d { yaw_deg: 62.0, pitch_deg: 17.0, distance: 7.0, fov_deg: 34.0, target: [hips[0] as f32, 0.96, hips[2] as f32] },
        actors: vec![ActorRender3d {
            gender: AnimGender::Male, world_anchor_xz: [0.0, 0.0], yaw_rad: 0.0,
            hips_world_xz: [hips[0] as f32, hips[2] as f32], pelvis_height: hips[1] as f32,
            bone_world_local: Some(solved.bone_world_gltf), kit: kit_solo(),
        }],
        ball: Some(BallRender3d {
            pos: [bpos[0] as f32, bpos[1] as f32, bpos[2] as f32], spin_quat: [0.2, 0.4, 0.1, 0.8888],
            opacity: 1.0, contact_flash: 0.55, contact_ripple_age_frames: Some(6.0),
            contact_world_xz: Some([hips[0] as f32, hips[2] as f32]), flight_arc: arc,
        }),
        overlay: OverlayRender3d { pod_accent_rgb: [0.0086, 0.1470, 0.0612], root_trail_xz: trail, ..Default::default() },
        anim_time_sec: 0.83,
    };
    let frame = engine.render_frame(&req).expect("render real solo clip");
    assert_valid_bgra(&frame, 640, 480, "real_solo_clip");
    frame
}

fn render_duel_frame(
    cat: &AnimCatalog,
    solver: &SianimPoseSolver,
    engine: &mut Stage3dEngine,
) -> RenderedFrameBgra {
    let clip = cat.decode_clip_by_key("pack:5091").expect("rainbow flick clip");
    let loco = cat.decode_clip_by_key("loco_male:0:126202-126442").expect("loco clip");
    let def1 = solver.evaluate(&loco, 35.0, AnimPlaybackOptions { mirror: false, root_motion: false });
    let def2 = solver.evaluate(&loco, 75.0, AnimPlaybackOptions { mirror: true, root_motion: false });
    let atk = solver.evaluate(&clip, 20.0, AnimPlaybackOptions { mirror: false, root_motion: false });
    let atk_h = atk.bone_world_gltf["Character_Hips"].pos;
    let req = StageRenderRequest {
        width: 640, height: 480, camera: StageCamera3d::default(),
        actors: vec![
            ActorRender3d {
                gender: AnimGender::Male, world_anchor_xz: [0.0, -0.4], yaw_rad: 0.2,
                hips_world_xz: [0.0, -0.4], pelvis_height: atk_h[1] as f32,
                bone_world_local: Some(atk.bone_world_gltf), kit: kit_tuned(),
            },
            ActorRender3d {
                gender: AnimGender::Male, world_anchor_xz: [-1.25, 1.55], yaw_rad: -0.45,
                hips_world_xz: [-1.25, 1.55], pelvis_height: 0.92,
                bone_world_local: Some(def1.bone_world_gltf), kit: kit_defender(2, 0x4A3020),
            },
            ActorRender3d {
                gender: AnimGender::Female, world_anchor_xz: [1.45, 1.20], yaw_rad: 0.55,
                hips_world_xz: [1.45, 1.20], pelvis_height: 0.89,
                bone_world_local: Some(def2.bone_world_gltf), kit: kit_defender(3, 0xA88452),
            },
        ],
        ball: Some(BallRender3d {
            pos: [-0.46, 0.1112, 0.24], spin_quat: [0.0, 0.3, 0.0, 0.9539], opacity: 1.0,
            contact_flash: 0.75, contact_ripple_age_frames: Some(4.0),
            contact_world_xz: Some([-0.46, 0.24]), flight_arc: Vec::new(),
        }),
        overlay: OverlayRender3d {
            show_pod_ring: true, show_actor_rings: true, pod_accent_rgb: [0.0086, 0.1470, 0.0612],
            danger_zone: DangerZone::BoxEdgePocket, attacker_xz: Some([0.0, -0.4]),
            exit_angle_deg: 16.0, narrow_veto_active: false,
            defenders_xz: vec![[-1.25, 1.55], [1.45, 1.20]], root_trail_xz: Vec::new(), flash_gate: Some(3),
        },
        anim_time_sec: 0.35,
    };
    let frame = engine.render_frame(&req).expect("render real duel frame");
    assert_valid_bgra(&frame, 640, 480, "real_duel_frame");
    frame
}

fn render_clip_2871(
    cat: &AnimCatalog,
    solver: &SianimPoseSolver,
    engine: &mut Stage3dEngine,
) -> RenderedFrameBgra {
    let clip = cat.decode_clip_by_key("pack:2871").expect("pack:2871 clip");
    let opts = AnimPlaybackOptions { mirror: false, root_motion: true };
    let solved = solver.evaluate(&clip, 146.0, opts);
    assert!(solved.ball_is_estimated, "pack:2871 must mark ball_is_estimated");
    let bpos = solved.ball_pos_gltf.expect("pack:2871 estimated ball_pos_gltf");
    let hips = solved.bone_world_gltf["Character_Hips"].pos;
    let trail: Vec<[f32; 2]> = (0..=146).step_by(6).map(|f| {
        let h = solver.evaluate(&clip, f as f64, opts).bone_world_gltf["Character_Hips"].pos;
        [h[0] as f32, h[2] as f32]
    }).collect();
    let req = StageRenderRequest {
        width: 640, height: 480,
        camera: StageCamera3d { yaw_deg: 52.0, pitch_deg: 20.0, distance: 6.5, fov_deg: 36.0, target: [hips[0] as f32, 0.90, hips[2] as f32] },
        actors: vec![ActorRender3d {
            gender: AnimGender::Male, world_anchor_xz: [0.0, 0.0], yaw_rad: 0.0,
            hips_world_xz: [hips[0] as f32, hips[2] as f32], pelvis_height: hips[1] as f32,
            bone_world_local: Some(solved.bone_world_gltf), kit: kit_solo(),
        }],
        ball: Some(BallRender3d {
            pos: [bpos[0] as f32, bpos[1] as f32, bpos[2] as f32], spin_quat: [0.0, 0.0, 0.0, 1.0],
            opacity: 1.0, contact_flash: 0.0, contact_ripple_age_frames: None,
            contact_world_xz: None, flight_arc: Vec::new(),
        }),
        overlay: OverlayRender3d { pod_accent_rgb: [0.0086, 0.1470, 0.0612], root_trail_xz: trail, ..Default::default() },
        anim_time_sec: 146.0 / 60.0,
    };
    let frame = engine.render_frame(&req).expect("render pack:2871 frame 146");
    assert_valid_bgra(&frame, 640, 480, "real_clip_2871");
    frame
}

fn verify_spec_telemetry(engine: &mut Stage3dEngine) {
    let check_req = StageRenderRequest {
        width: 640, height: 480, camera: StageCamera3d::default(),
        actors: vec![ActorRender3d {
            gender: AnimGender::Male, world_anchor_xz: [0.0, 0.0], yaw_rad: std::f32::consts::PI,
            hips_world_xz: [0.0, 0.0], pelvis_height: 0.94, bone_world_local: None, kit: kit_tuned(),
        }],
        ball: None, overlay: OverlayRender3d::default(), anim_time_sec: 0.0,
    };
    let check_frame = engine.render_frame(&check_req).expect("render spec check");
    let cf = camera_frame(&check_req.camera, 640.0 / 480.0);
    let chest_px = cf.project_px([0.0, 1.32, -0.10], 640.0, 480.0).expect("chest");
    let light_px = cf.project_px([-2.5, 0.0, 0.5], 640.0, 480.0).expect("light turf");
    let dark_px = cf.project_px([-2.5, 0.0, 5.8333], 640.0, 480.0).expect("dark turf");
    let chest = sample_rgb_3x3(&check_frame, chest_px[0] as u32, chest_px[1] as u32);
    let light = sample_rgb_3x3(&check_frame, light_px[0] as u32, light_px[1] as u32);
    let dark = sample_rgb_3x3(&check_frame, dark_px[0] as u32, dark_px[1] as u32);
    eprintln!(
        "SPEC TELEMETRY: chest=#{:02X}{:02X}{:02X} (#007652) | light=#{:02X}{:02X}{:02X} (#6FA645) | dark=#{:02X}{:02X}{:02X} (#5B9139)",
        chest[0], chest[1], chest[2], light[0], light[1], light[2], dark[0], dark[1], dark[2]
    );
    let within = |got: [u8; 3], exp: [u8; 3], tol: i16| -> bool {
        (0..3).all(|c| (i16::from(got[c]) - i16::from(exp[c])).abs() <= tol)
    };
    assert!(within(chest, [0x00, 0x76, 0x52], 0x0A), "chest {chest:?} outside #007652 +-0x0A");
    assert!(within(light, [0x6F, 0xA6, 0x45], 0x08), "light turf {light:?} outside #6FA645 +-0x08");
    assert!(within(dark, [0x5B, 0x91, 0x39], 0x08), "dark turf {dark:?} outside #5B9139 +-0x08");
}

#[test]
fn env_gated_real_fm27_render_solo_and_duel_frames() {
    let (Some(aa_raw), Some(sianim_raw)) =
        (std::env::var_os("FM27_AA_DIR"), std::env::var_os("FM27_SIANIM_DIR"))
    else {
        return;
    };
    let assets = load_or_extract_fm27_assets(&PathBuf::from(aa_raw)).expect("real FM27 3D assets");
    let cat = AnimCatalog::load_from_sianim_dir(&PathBuf::from(sianim_raw));
    let solver = SianimPoseSolver::new(cat.skeleton(AnimGender::Male).expect("male skel").clone());
    let mut engine = Stage3dEngine::try_new(&assets).expect("real Stage3dEngine");

    let solo_frame = render_solo_clip(&cat, &solver, &mut engine);
    let duel_frame = render_duel_frame(&cat, &solver, &mut engine);
    let clip_2871_frame = render_clip_2871(&cat, &solver, &mut engine);
    verify_spec_telemetry(&mut engine);

    if let Some(out_dir) = std::env::var_os("FM27_RENDER_OUT_DIR") {
        let base = PathBuf::from(out_dir);
        write_bgra_png(&solo_frame, &base.join("real_solo_clip.png"));
        write_bgra_png(&duel_frame, &base.join("real_duel_frame.png"));
        write_bgra_png(&clip_2871_frame, &base.join("real_clip_2871.png"));
    }
}
