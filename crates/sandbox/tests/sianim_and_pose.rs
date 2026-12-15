//! Strictly read-only live FM27 `sianim` catalog, 86-bone `SianimPoseSolver`
//! golden parity against `sianimPlayer.ts`, and `pack.cat` patch-offset checks.
//! Gracefully skips when the FM27 installation directory is absent (e.g. CI).

use fm27_sandbox::patch::{
    EXPECTED_PACK_SHA256, EXPECTED_PACK_SIZE, HIDDEN_PATCH_SPECS, SianimDiskStatus,
    SIANIM_REL_DIR_MACOS_APP, SianimPatchConfig, compute_bytes_sha256, compute_file_sha256,
    inspect_sianim_disk_status, is_code_signed_sianim, sianim_dir,
};
use fm27_sandbox::pose::{
    AnimPlaybackOptions, RenderJoint, SianimPoseSolver, Vec3, v_len, v_sub,
};
use fm27_sandbox::sianim::{
    AnimBankId, AnimCatalog, AnimGender, AnimSearchFilter, CatalogLoadStatus,
};
use fm27_sandbox::sim::{
    SandboxEngine, SandboxHeroEvalTarget, SimRequest, player_preset_by_id, scenario_preset_by_id,
};
use fm27_tuner_core::{BuiltinPreset, Lang, LeverConfig, StarFlairMode};
use std::fs;
use std::path::Path;

const DEFAULT_STEAM_SIANIM_DIR: &str =
    "C:/Program Files (x86)/Steam/steamapps/common/Football Manager 27/shared/data/sianim";

fn live_sianim_dir() -> Option<std::path::PathBuf> {
    let dir = std::env::var_os("FM27_SIANIM_DIR")
        .map(std::path::PathBuf::from)
        .unwrap_or_else(|| Path::new(DEFAULT_STEAM_SIANIM_DIR).to_path_buf());
    if dir.is_dir() {
        Some(dir)
    } else {
        eprintln!("skipping live read-only sianim test: set FM27_SIANIM_DIR to run");
        None
    }
}

fn live_fm27_root() -> Option<std::path::PathBuf> {
    let dir = live_sianim_dir()?;
    dir.parent()?.parent()?.parent().map(Path::to_path_buf)
}

struct PoseGoldenCase {
    clip_key: &'static str,
    frame: f64,
    mirror: bool,
    root_motion: bool,
    root_yaw: f64,
    root_off: Vec3,
    flash: f64,
    contact_node: Option<&'static str>,
    ball: Option<Vec3>,
    bones: [(&'static str, Vec3); 8],
}

fn pose_golden_cases() -> Vec<PoseGoldenCase> {
    vec![
        PoseGoldenCase {
            clip_key: "pack:5091", frame: 36.0, mirror: false, root_motion: true,
            root_yaw: -0.556647, root_off: [-0.018346, 0.0, 1.707193],
            flash: 1.0, contact_node: Some("right_foot_inside"),
            ball: Some([-0.289361, 0.1112, 1.647375]),
            bones: [
                ("Character_Root", [-0.018346, 0.0, 1.707193]),
                ("Character_Hips", [0.002467, 0.843255, 1.69951]),
                ("Character_Spine3", [-0.034473, 1.249648, 1.773733]),
                ("Character_Head", [-0.137984, 1.480253, 1.862256]),
                ("Character_LeftFoot", [-0.069604, 0.12114, 1.767032]),
                ("Character_RightFoot", [-0.348447, 0.141106, 1.473702]),
                ("Character_LeftHand", [0.07406, 1.275617, 2.189212]),
                ("Character_RightHand", [-0.33082, 0.938977, 1.717234]),
            ],
        },
        PoseGoldenCase {
            clip_key: "pack:5091", frame: 50.0, mirror: false, root_motion: true,
            root_yaw: -0.527600, root_off: [0.035861, 0.0, 2.353388],
            flash: 1.0, contact_node: Some("left_foot_inside"),
            ball: Some([-0.244401, 0.748555, 2.117773]),
            bones: [
                ("Character_Root", [0.035861, 0.0, 2.353388]),
                ("Character_Hips", [0.050434, 1.007327, 2.303607]),
                ("Character_Spine3", [0.007958, 1.396816, 2.38943]),
                ("Character_Head", [-0.165285, 1.588738, 2.434157]),
                ("Character_LeftFoot", [-0.092998, 0.70249, 2.063264]),
                ("Character_RightFoot", [-0.302897, 0.597724, 2.422967]),
                ("Character_LeftHand", [-0.266686, 1.488801, 2.829927]),
                ("Character_RightHand", [-0.277817, 1.161881, 2.470944]),
            ],
        },
        PoseGoldenCase {
            clip_key: "pack:5091", frame: 50.0, mirror: true, root_motion: true,
            root_yaw: 0.527600, root_off: [-0.035861, 0.0, 2.353388],
            flash: 1.0, contact_node: Some("right_foot_inside"),
            ball: Some([0.244400, 0.748556, 2.117773]),
            bones: [
                ("Character_Root", [-0.035861, 0.0, 2.353388]),
                ("Character_Hips", [-0.050433, 1.007327, 2.303607]),
                ("Character_Spine3", [-0.007958, 1.396816, 2.38943]),
                ("Character_Head", [0.165285, 1.588738, 2.434157]),
                ("Character_LeftFoot", [0.302897, 0.597724, 2.422967]),
                ("Character_RightFoot", [0.092997, 0.70249, 2.063263]),
                ("Character_LeftHand", [0.277817, 1.161881, 2.470944]),
                ("Character_RightHand", [0.266686, 1.488801, 2.829927]),
            ],
        },
        PoseGoldenCase {
            clip_key: "pack:5098", frame: 71.0, mirror: false, root_motion: true,
            root_yaw: -0.044898, root_off: [1.226872, 0.0, 0.951018],
            flash: 1.0, contact_node: Some("right_foot_laces"),
            ball: Some([1.632818, 0.150813, 1.088266]),
            bones: [
                ("Character_Root", [1.226872, 0.0, 0.951018]),
                ("Character_Hips", [1.219392, 0.828774, 0.947365]),
                ("Character_Spine3", [1.104504, 1.15022, 1.158555]),
                ("Character_Head", [1.094066, 1.312891, 1.374457]),
                ("Character_LeftFoot", [1.310966, 0.195201, 0.846529]),
                ("Character_RightFoot", [1.676305, 0.200167, 0.93936]),
                ("Character_LeftHand", [1.591313, 1.00083, 0.921226]),
                ("Character_RightHand", [0.582811, 1.109103, 1.134213]),
            ],
        },
        PoseGoldenCase {
            clip_key: "pack:5098", frame: 97.0, mirror: false, root_motion: false,
            root_yaw: -0.814341, root_off: [0.0, 0.0, 0.0],
            flash: 0.0, contact_node: None,
            ball: Some([-1.201584, 0.1112, 0.821215]),
            bones: [
                ("Character_Root", [0.0, 0.0, 0.0]),
                ("Character_Hips", [0.014091, 0.761772, 0.000681]),
                ("Character_Spine3", [-0.237797, 0.982902, 0.218532]),
                ("Character_Head", [-0.432636, 1.047886, 0.400354]),
                ("Character_LeftFoot", [0.199522, 0.12187, 0.177707]),
                ("Character_RightFoot", [0.254915, 0.217027, -0.384709]),
                ("Character_LeftHand", [0.065047, 0.702571, 0.570233]),
                ("Character_RightHand", [-0.223789, 0.756838, -0.208388]),
            ],
        },
        PoseGoldenCase {
            clip_key: "loco_male:0:126202-126442", frame: 0.0, mirror: false, root_motion: true,
            root_yaw: -3.004080, root_off: [0.0, 0.0, 0.0],
            flash: 0.0, contact_node: None,
            ball: None,
            bones: [
                ("Character_Root", [0.0, 0.0, 0.0]),
                ("Character_Hips", [0.060767, 0.832771, -0.025747]),
                ("Character_Spine3", [0.039858, 1.186876, -0.243515]),
                ("Character_Head", [0.005673, 1.390764, -0.432592]),
                ("Character_LeftFoot", [0.013815, 0.228002, 0.115667]),
                ("Character_RightFoot", [0.270401, 0.188173, 0.299437]),
                ("Character_LeftHand", [-0.220300, 0.953898, 0.080034]),
                ("Character_RightHand", [0.114769, 0.994992, -0.522907]),
            ],
        },
        PoseGoldenCase {
            clip_key: "loco_male:0:126202-126442", frame: 120.0, mirror: false, root_motion: true,
            root_yaw: -2.882849, root_off: [-0.601691, 0.0, -8.012148],
            flash: 0.0, contact_node: None,
            ball: None,
            bones: [
                ("Character_Root", [-0.601691, 0.0, -8.012148]),
                ("Character_Hips", [-0.597306, 0.855904, -8.024618]),
                ("Character_Spine3", [-0.604084, 1.27385, -8.101817]),
                ("Character_Head", [-0.639747, 1.537957, -8.185934]),
                ("Character_LeftFoot", [-0.593224, 0.319493, -7.882271]),
                ("Character_RightFoot", [-0.456223, 0.173945, -7.704633]),
                ("Character_LeftHand", [-0.835037, 1.088415, -8.029934]),
                ("Character_RightHand", [-0.525308, 1.125665, -8.345083]),
            ],
        },
    ]
}

#[test]
fn catalog_indexes_all_pack_and_loco_clips_with_5lang_search() {
    let Some(dir) = live_sianim_dir() else { return; };
    let cat = AnimCatalog::load_from_sianim_dir(&dir);
    assert_eq!(cat.status(), CatalogLoadStatus::Loaded);
    assert_eq!(cat.pack_count(), 5822);
    assert_eq!(cat.locomotion_count(), 127);
    assert_eq!(cat.clips().len(), 5949);
    assert_eq!(cat.skeleton(AnimGender::Male).expect("male skeleton").bones.len(), 86);
    assert_eq!(cat.skeleton(AnimGender::Female).expect("female skeleton").bones.len(), 86);

    for clip in cat.clips() {
        for lang in Lang::ALL {
            assert!(!clip.label(lang).trim().is_empty(), "empty label {lang:?} on {}", clip.key);
        }
    }
    for query in ["彩虹", "rainbow", "牛尾巴", "rabona", "5098", "彩虹过人", "钟摆", "elastico"] {
        let hits = cat.search_and_filter(&AnimSearchFilter {
            query: query.to_string(),
            ..Default::default()
        });
        assert!(!hits.is_empty(), "5-language search returned 0 hits for '{query}'");
    }
    assert!(cat.search_and_filter(&AnimSearchFilter {
        query: "5098".into(), ..Default::default()
    }).iter().any(|c| c.key == "pack:5098"));
    assert!(cat.clips().iter().any(|c| c.bank == AnimBankId::LocoMale));
    assert!(cat.clips().iter().any(|c| c.bank == AnimBankId::LocoFemale));
    assert!(cat.clips().iter().any(|c| c.bank == AnimBankId::LocoOfficial));
}

#[test]
fn pose_solver_matches_sianim_player_ts_bones_and_contacts() {
    let Some(dir) = live_sianim_dir() else { return; };
    let cat = AnimCatalog::load_from_sianim_dir(&dir);
    let male_skel = cat.skeleton(AnimGender::Male).expect("male skeleton").clone();
    let solver = SianimPoseSolver::new(male_skel);

    let rainbow = cat.decode_clip_by_key("pack:5091").expect("decode rainbow");
    assert_eq!(rainbow.total_frames, 101);
    let r_contacts: Vec<(u32, &str)> = rainbow.contacts.iter().map(|c| (c.frame, c.node_name.as_str())).collect();
    assert_eq!(r_contacts, vec![(36, "right_foot_inside"), (50, "left_foot_inside")]);

    let fenomeno = cat.decode_clip_by_key("pack:5098").expect("decode fenomeno");
    assert_eq!(fenomeno.total_frames, 195);
    let f_contacts: Vec<(u32, &str)> = fenomeno.contacts.iter().map(|c| (c.frame, c.node_name.as_str())).collect();
    assert_eq!(f_contacts, vec![(71, "right_foot_laces")]);

    for case in pose_golden_cases() {
        let clip = cat.decode_clip_by_key(case.clip_key).expect("decode clip");
        let opts = AnimPlaybackOptions { mirror: case.mirror, root_motion: case.root_motion };
        let solved = solver.evaluate(&clip, case.frame, opts);
        assert!(
            (solved.root_yaw_gltf - case.root_yaw).abs() < 1e-4,
            "yaw mismatch {} f={} m={} got={} exp={}",
            case.clip_key, case.frame, case.mirror, solved.root_yaw_gltf, case.root_yaw
        );
        let root_off_err = v_len(v_sub(solved.root_offset_gltf, case.root_off));
        assert!(
            root_off_err < 1e-3,
            "root_off mismatch {} f={} m={} err={root_off_err:.6} got={:?} exp={:?}",
            case.clip_key, case.frame, case.mirror, solved.root_offset_gltf, case.root_off
        );
        assert!(
            (solved.contact_flash - case.flash).abs() < 1e-4,
            "flash mismatch {} f={} got={} exp={}",
            case.clip_key, case.frame, solved.contact_flash, case.flash
        );
        assert_eq!(solved.active_contact_node.as_deref(), case.contact_node, "contact node {}", case.clip_key);
        match (solved.ball_pos_gltf, case.ball) {
            (Some(got), Some(exp)) => {
                let err = v_len(v_sub(got, exp));
                assert!(err < 1e-3, "{} f={} ball err={err:.6}", case.clip_key, case.frame);
            }
            (None, None) => {}
            (g, e) => panic!("{} ball presence mismatch got={g:?} exp={e:?}", case.clip_key),
        }
        for (bone_name, exp_pos) in case.bones {
            let got = solved.bone_world_gltf.get(bone_name).unwrap_or_else(|| panic!("missing bone {bone_name}"));
            let err = v_len(v_sub(got.pos, exp_pos));
            assert!(err < 1e-3, "{} f={} m={} {bone_name} err={err:.6} got={:?} exp={:?}",
                case.clip_key, case.frame, case.mirror, got.pos, exp_pos);
        }
        let rf = solver.evaluate_render_frame(&clip, case.frame, opts);
        assert!(rf.joints.iter().all(|j| j.iter().all(|v| v.is_finite())));
        let hips_rf = rf.joint(RenderJoint::Pelvis);
        let exp_hips = case.bones[1].1;
        let rf_err = v_len(v_sub([f64::from(hips_rf[0]), f64::from(hips_rf[1]), f64::from(hips_rf[2])], exp_hips));
        assert!(rf_err < 1e-3, "render frame Pelvis err={rf_err:.6}");
    }
}

#[test]
fn live_macos_depot_loads_signed_sianim_read_only() {
    let Some(root) = std::env::var_os("FM27_MACOS_APP_DIR") else {
        eprintln!("skipping macOS depot test: set FM27_MACOS_APP_DIR to run");
        return;
    };
    let root = Path::new(&root);
    let dir = sianim_dir(root);
    assert!(dir.ends_with(SIANIM_REL_DIR_MACOS_APP), "{}", dir.display());
    let pack = dir.join("animations/pack.cat");
    assert_eq!(fs::metadata(&pack).unwrap().len(), 29_806_868);
    assert_eq!(compute_file_sha256(&pack).unwrap(), EXPECTED_PACK_SHA256);
    assert!(is_code_signed_sianim(root));
    assert_eq!(inspect_sianim_disk_status(root), SianimDiskStatus::CodeSignedReadOnly);
    let cat = AnimCatalog::load_from_sianim_dir(&dir);
    assert_eq!(cat.status(), CatalogLoadStatus::Loaded);
    assert_eq!(cat.pack_count(), 5822);
    assert_eq!(cat.locomotion_count(), 127);
    assert_eq!(cat.clips().len(), 5949);
}

#[test]
fn hidden_patch_specs_match_readonly_pack_cat_and_expected_vanilla_sha256() {
    let Some(root) = live_fm27_root() else { return; };
    let dir = root.join("shared").join("data").join("sianim");
    let pack_path = dir.join("animations").join("pack.cat");
    let mut bytes = fs::read(&pack_path).expect("read pack.cat read-only");
    assert_eq!(bytes.len() as u64, EXPECTED_PACK_SIZE);
    assert_eq!(HIDDEN_PATCH_SPECS.len(), 7);

    let disk_status = inspect_sianim_disk_status(&root);
    assert!(
        matches!(disk_status, SianimDiskStatus::Vanilla2720 | SianimDiskStatus::PatchedByTuner { .. })
            || (disk_status == SianimDiskStatus::CodeSignedReadOnly && is_code_signed_sianim(&root)),
        "unexpected disk status: {disk_status:?}"
    );

    for spec in HIDDEN_PATCH_SPECS {
        for patches in [spec.alt_patches, spec.default_patches] {
            if !patches.is_empty() && patches.iter().all(|p| bytes.get(p.offset).copied() == Some(p.after)) {
                for p in patches {
                    bytes[p.offset] = p.before;
                }
            }
        }
    }
    for spec in HIDDEN_PATCH_SPECS {
        for p in spec.default_patches.iter().chain(spec.alt_patches.iter()) {
            assert_eq!(
                bytes[p.offset], p.before,
                "clip {} offset 0x{:x} vanilla byte mismatch", spec.id, p.offset
            );
        }
    }
    assert_eq!(compute_bytes_sha256(&bytes), EXPECTED_PACK_SHA256);

    let cat = AnimCatalog::load_from_sianim_dir(&dir);
    let engine = SandboxEngine::from_catalog(Some(&cat));
    assert!(!engine.is_synthetic_fallback());
    let profile = player_preset_by_id("superstar", Lang::En).profile;
    let scenario = scenario_preset_by_id("1v1_front", Lang::En).scenario;
    let mut levers = LeverConfig::from_preset(BuiltinPreset::Balanced);
    levers.star_flair.mode = StarFlairMode::BeyondCap;
    let mut patch = SianimPatchConfig::default();
    patch.rare.fallback_cost_threshold = Some(9999.0);
    let sim = engine.run_simulation(&SimRequest {
        profile: &profile, scenario: &scenario, tuned_levers: &levers, tuned_hero: None,
        hero_target: &SandboxHeroEvalTarget::default(), patch_cfg: &patch,
        is_watched_match: true, trials: 2_000, lang: Lang::En,
    });
    assert!(sim.tuned.rare_pct > sim.vanilla.rare_pct);
}
