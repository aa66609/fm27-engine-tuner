//! CPU math, 86-bone skinning, and 3D tactical overlay geometry unit tests.

use super::math::{
    MAT4_IDENTITY, camera_frame, camera_view_proj, invert_mat4, mul_mat4, mul_mat4_vec4,
};
use super::overlay_geo::{
    bearing_to_xz, build_overlay_vertices, build_shadow_uniforms, srgb_hex_to_linear,
};
use super::skinning::{build_skin_matrices, compute_rest_world_matrices};
use super::textures::build_mip_chain;
use crate::assets::{CharacterModel3d, TextureRgba8};
use crate::scene::{
    ActorRender3d, BallRender3d, KitStyle3d, OverlayRender3d, StageCamera3d, StageRenderRequest,
};
use fm27_sandbox::pose::SolvedBonePose;
use fm27_sandbox::sianim::AnimGender;
use fm27_sandbox::sim::DangerZone;
use std::collections::BTreeMap;

fn stage25d_project_ref(cam: &StageCamera3d, world: [f32; 3], w: f32, h: f32) -> [f32; 2] {
    let f = camera_frame(cam, w / h);
    let c = f.to_cam(world);
    let focal = (h * 0.5) / f.half_tan;
    [w * 0.5 + (c[0] / c[2]) * focal, h * 0.5 - (c[1] / c[2]) * focal]
}

#[test]
fn camera_projection_matches_stage25d_orientation_and_pixels() {
    let presets = [
        StageCamera3d::default(),
        StageCamera3d { yaw_deg: 28.0, pitch_deg: 16.0, distance: 8.0, fov_deg: 34.0, target: [0.0, 0.85, 0.0] },
        StageCamera3d { yaw_deg: 0.0, pitch_deg: 84.0, distance: 24.0, fov_deg: 30.0, target: [0.0, 0.85, 0.0] },
    ];
    let (w, h) = (960.0f32, 540.0f32);
    let fwd_ndc = camera_frame(&presets[0], w / h).project_ndc([0.0, 0.85, 2.0]).expect("fwd");
    let right_ndc = camera_frame(&presets[0], w / h).project_ndc([-2.0, 0.85, 0.0]).expect("right");
    assert!(fwd_ndc[1] > 0.0, "+Z forward must go upward (ndc.y={})", fwd_ndc[1]);
    assert!(right_ndc[0] > 0.0, "-X right must go rightward (ndc.x={})", right_ndc[0]);
    assert!((0.0..=1.0).contains(&fwd_ndc[2]), "wgpu NDC Z must be in [0, 1]");

    for cam in presets {
        let cf = camera_frame(&cam, w / h);
        let vp = camera_view_proj(&cam, w / h);
        assert_eq!(vp, cf.view_proj);
        let id = mul_mat4(&cf.inv_view_proj, &cf.view_proj);
        for c in 0..4 {
            for r in 0..4 {
                let exp = if c == r { 1.0 } else { 0.0 };
                assert!((id[c][r] - exp).abs() < 1e-3, "inv_vp mismatch at ({c},{r})");
            }
        }
        for pt in [[0.0, 0.85, 0.0], [0.0, 0.85, 2.0], [-2.0, 0.85, 0.0], [1.4, 1.75, -1.2]] {
            let got = cf.project_px(pt, w, h).expect("project");
            let ref_px = stage25d_project_ref(&cam, pt, w, h);
            assert!(
                (got[0] - ref_px[0]).abs() < 1e-3 && (got[1] - ref_px[1]).abs() < 1e-3,
                "pixel mismatch got={got:?} ref={ref_px:?}"
            );
        }
    }
}

fn synthetic_test_rig() -> CharacterModel3d {
    let names = vec![
        "Character_LeftHandIndex1".to_owned(),
        "Character_Root".to_owned(),
        "Character_Hips".to_owned(),
        "Character_Spine".to_owned(),
        "Character_Spine1".to_owned(),
        "Character_Spine2".to_owned(),
        "Character_Spine3".to_owned(),
        "Character_Neck".to_owned(),
        "Character_Neck1".to_owned(),
        "Character_Head".to_owned(),
        "Character_LeftShoulder".to_owned(),
        "Character_LeftArm".to_owned(),
        "Character_LeftForeArm".to_owned(),
        "Character_LeftHand".to_owned(),
    ];
    let parents = vec![13, -1, 1, 2, 3, 4, 5, 6, 7, 8, 6, 10, 11, 12];
    let pos = vec![
        [0.08, 0.0, 0.0],
        [0.0, 0.0, 0.0],
        [0.0, 0.95, 0.0],
        [0.0, 0.14, 0.0],
        [0.0, 0.14, 0.0],
        [0.0, 0.14, 0.0],
        [0.0, 0.14, 0.0],
        [0.0, 0.10, 0.0],
        [0.0, 0.05, 0.0],
        [0.0, 0.07, 0.0],
        [0.16, 0.0, 0.0],
        [0.10, 0.0, 0.0],
        [0.25, 0.0, 0.0],
        [0.24, 0.0, 0.0],
    ];
    let rot = vec![[0.0, 0.0, 0.0, 1.0]; names.len()];
    let scale = vec![[1.0, 1.0, 1.0]; names.len()];
    let tex = TextureRgba8 { width: 1, height: 1, rgba: vec![255, 255, 255, 255] };
    let mut model = CharacterModel3d {
        bone_names: names,
        bone_parents: parents,
        rest_local_pos: pos,
        rest_local_rot: rot,
        rest_local_scale: scale,
        inverse_bind_matrices: vec![MAT4_IDENTITY; 14],
        head_bone_index: 9,
        parts: Vec::new(),
        kit_ao: tex.clone(),
        kit_normal: tex.clone(),
        skins: vec![tex.clone()],
        boots_ao: tex,
    };
    let worlds = compute_rest_world_matrices(&model);
    model.inverse_bind_matrices = worlds.iter().map(invert_mat4).collect();
    model
}

#[test]
fn skinning_bind_identity_head_hair_follow_and_finger_preservation() {
    let model = synthetic_test_rig();
    let worlds = compute_rest_world_matrices(&model);
    let mut rest_pose = BTreeMap::new();
    for (i, name) in model.bone_names.iter().enumerate() {
        if name == "Character_LeftHandIndex1" {
            continue;
        }
        let w = worlds[i];
        rest_pose.insert(
            name.clone(),
            SolvedBonePose {
                pos: [f64::from(w[3][0]), f64::from(w[3][1]), f64::from(w[3][2])],
                quat: [0.0, 0.0, 0.0, 1.0],
            },
        );
    }
    let pal = build_skin_matrices(&model, Some(&rest_pose), [0.0, 0.0], 0.0);
    for (i, mat) in pal.iter().enumerate().take(model.bone_names.len()) {
        for c in 0..4 {
            for r in 0..4 {
                let exp = if c == r { 1.0 } else { 0.0 };
                assert!((mat[c][r] - exp).abs() < 1e-4, "bone {i} bind identity failed");
            }
        }
    }

    let mut moved = rest_pose.clone();
    moved.get_mut("Character_Head").expect("head").pos[0] += 0.25;
    moved.get_mut("Character_LeftHand").expect("hand").pos[1] += 0.30;
    let pal2 = build_skin_matrices(&model, Some(&moved), [2.0, -1.0], 0.0);
    let hair_moved = mul_mat4_vec4(&pal2[model.head_bone_index], [0.0, 1.78, 0.0, 1.0]);
    assert!((hair_moved[0] - 2.25).abs() < 1e-4 && (hair_moved[1] - 1.78).abs() < 1e-4);

    let finger_moved = mul_mat4_vec4(&pal2[0], [0.83, 1.51, 0.0, 1.0]);
    assert!((finger_moved[1] - 1.81).abs() < 1e-4, "non-chain finger must inherit parent hand");

    let idle_pal = build_skin_matrices(&model, None, [0.0, 0.0], 0.0);
    let elbow_idle = mul_mat4_vec4(&idle_pal[11], [0.51, 1.51, 0.0, 1.0]);
    assert!(elbow_idle[1] < 1.45, "athletic idle pose must lower LeftArm below rest A-pose");
}

fn overlay_request() -> StageRenderRequest {
    let gold = srgb_hex_to_linear(0xE3A82B);
    let kit = KitStyle3d {
        jersey_rgb: [0.0048, 0.1946, 0.1070],
        shorts_rgb: [0.9131, 0.8963, 0.8228],
        socks_rgb: [0.0048, 0.1946, 0.1070],
        trim_rgb: gold,
        skin_idx: 0,
        hair_rgb: [0.0242, 0.0123, 0.0070],
        boot_rgb: [0.0110, 0.0152, 0.0130],
        ring_rgb: [0.0086, 0.1470, 0.0612],
        breathing_aura: true,
    };
    StageRenderRequest {
        width: 640,
        height: 480,
        camera: StageCamera3d::default(),
        actors: vec![ActorRender3d {
            gender: AnimGender::Male,
            world_anchor_xz: [0.0, 0.0],
            yaw_rad: 0.0,
            hips_world_xz: [0.0, 0.0],
            pelvis_height: 0.92,
            bone_world_local: None,
            kit,
        }],
        ball: Some(BallRender3d {
            pos: [0.4, 0.8, 0.9],
            spin_quat: [0.0, 0.0, 0.0, 1.0],
            opacity: 1.0,
            contact_flash: 0.7,
            contact_ripple_age_frames: Some(5.0),
            contact_world_xz: Some([0.2, 0.4]),
            flight_arc: vec![[0.0, 0.12, 0.0], [0.2, 0.9, 0.5], [0.4, 0.8, 0.9]],
        }),
        overlay: OverlayRender3d {
            show_pod_ring: true,
            show_actor_rings: true,
            pod_accent_rgb: [0.0086, 0.1470, 0.0612],
            danger_zone: DangerZone::BoxEdgePocket,
            attacker_xz: Some([0.0, 0.0]),
            exit_angle_deg: 18.0,
            narrow_veto_active: true,
            defenders_xz: vec![[-1.2, 2.2], [1.6, 1.8]],
            root_trail_xz: vec![[0.0, -1.0], [0.0, 0.0], [0.2, 0.6]],
            flash_gate: Some(2),
        },
        anim_time_sec: 0.4,
    }
}

#[test]
fn solo_actor_ring_is_independent_of_pod_and_root_trail() {
    let mut req = overlay_request();
    req.ball = None;
    req.overlay = OverlayRender3d::default();
    req.actors[0].kit.breathing_aura = false;
    let cf = camera_frame(&req.camera, 640.0 / 480.0);
    let count = |r: &StageRenderRequest| build_overlay_vertices(r, &cf, r.width, r.height).len();
    assert!(!req.overlay.show_pod_ring && req.overlay.show_actor_rings);
    let ring = count(&req);
    assert!(ring > 0);
    req.actors[0].kit.breathing_aura = true;
    let with_aura = count(&req);
    assert!(with_aura > ring);
    req.overlay.show_actor_rings = false;
    assert_eq!(count(&req), 0);
    req.overlay.root_trail_xz = vec![[0.0, -1.0], [0.0, 0.0]];
    let trail = count(&req);
    assert!(trail > 0);
    req.overlay.show_actor_rings = true;
    assert_eq!(count(&req), trail + with_aura);
}

#[test]
fn overlay_geometry_is_finite_and_covers_all_tactical_primitives() {
    let gold = srgb_hex_to_linear(0xE3A82B);
    assert!((gold[0] - 0.7682).abs() < 1e-3 && (gold[1] - 0.3916).abs() < 1e-3);
    let req = overlay_request();
    let cf = camera_frame(&req.camera, 640.0 / 480.0);
    let verts = build_overlay_vertices(&req, &cf, 640, 480);
    assert!(verts.len() > 600 && verts.len().is_multiple_of(3));
    for v in &verts {
        assert!(v.pos.iter().all(|x| x.is_finite()));
        assert!(v.other.iter().all(|x| x.is_finite()));
        assert!(v.color.iter().all(|x| x.is_finite()));
        assert!(v.stroke.iter().all(|x| x.is_finite()));
        assert!(v.dash.iter().all(|x| x.is_finite()));
    }
    let sh = build_shadow_uniforms(&req);
    assert_eq!((sh.counts[0], sh.counts[1]), (1, 1));

    let rear_rgb = srgb_hex_to_linear(0x6F48A8);
    let edge_110 = bearing_to_xz(110.0, 3.0);
    let edge_250 = bearing_to_xz(250.0, 3.0);
    let has_110 = verts.iter().any(|v| {
        (v.color[0] - rear_rgb[0]).abs() < 1e-3
            && (v.pos[0] - edge_110[0]).abs() < 1e-2
            && (v.pos[2] - edge_110[1]).abs() < 1e-2
    });
    let has_250 = verts.iter().any(|v| {
        (v.color[0] - rear_rgb[0]).abs() < 1e-3
            && (v.pos[0] - edge_250[0]).abs() < 1e-2
            && (v.pos[2] - edge_250[1]).abs() < 1e-2
    });
    assert!(has_110 && has_250, "rear pursuit sector must span [110°, 250°]");
}

#[test]
fn srgb_mipmaps_average_in_linear_light_while_linear_mode_averages_bytes() {
    let base = vec![
        8, 8, 8, 100, 8, 8, 8, 100,
        222, 222, 222, 200, 222, 222, 222, 200,
    ];
    let srgb_mips = build_mip_chain(2, 2, base.clone(), true);
    let lin_mips = build_mip_chain(2, 2, base, false);
    assert_eq!(srgb_mips.len(), 2);
    assert_eq!(lin_mips[1].2, vec![115, 115, 115, 150]);
    assert!((160..=166).contains(&srgb_mips[1].2[0]), "got {:?}", srgb_mips[1].2);
    assert_eq!(srgb_mips[1].2[3], 150, "alpha must remain linear");
}
