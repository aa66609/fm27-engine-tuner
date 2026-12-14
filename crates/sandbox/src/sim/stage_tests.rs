//! Comprehensive unit and live-`sianim` parity tests for warm-up classification,
//! 8 estimated-ball clips, `evaluate_full_and_render`, and `ResolvedDuelRuntime`.

use super::*;
use crate::patch::SianimPatchConfig;
use crate::pose::{
    AnimPlaybackOptions, BALL_RADIUS, RenderJoint, SianimPoseSolver, SolvedBonePose, v_len, v_sub,
};
use crate::sianim::{
    AnimCatalog, AnimCategoryId, AnimGender, CatalogLoadStatus, PpmHintKind, classify_pack_clip,
};
use fm27_tuner_core::hero_mode::{HeroConfig, HeroMode, HeroPresetKind};
use fm27_tuner_core::{BuiltinPreset, Lang, LeverConfig, StarFlairMode};
use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};
use std::sync::Arc;

fn live_sianim_dir() -> Option<PathBuf> {
    let dir = std::env::var_os("FM27_SIANIM_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(|| {
            Path::new("C:/Program Files (x86)/Steam/steamapps/common/Football Manager 27/shared/data/sianim")
                .to_path_buf()
        });
    dir.is_dir().then_some(dir)
}

#[test]
fn warmup_clips_classify_before_hold_up_dribbling_rule() {
    let c417 = classify_pack_clip(
        "cutscene/cutscene/female_cutscene/warm_ups/f_cutscene_player_warm_up_stand_leg_hold_up_front_and_back_30a",
        &[],
    );
    assert_eq!(c417.category, AnimCategoryId::Other);
    assert!(!c417.is_hidden);
    assert_eq!(c417.ppm_hint_kind, PpmHintKind::CutsceneManager);

    let c2412 = classify_pack_clip(
        "female/actions/substitute/warmups/f_stand_warm_up_hold_up_each_leg_24a",
        &[],
    );
    assert_eq!(c2412.category, AnimCategoryId::Other);
    assert!(!c2412.is_hidden);

    let hold = classify_pack_clip("male/actions/dribbling/hold_up_ball/stand_hold_up_01a", &[8]);
    assert_eq!(hold.category, AnimCategoryId::Dribbling);
    assert_eq!(hold.ppm_hint_kind, PpmHintKind::HoldUpBall);
}

#[test]
fn stage_pose_math_cylinder_separation_hermite_and_spin_invariants() {
    let mut prev = BTreeMap::new();
    let mut cur = BTreeMap::new();
    let world_pt = [1.2_f64, 0.9, -0.4];
    let yaw_a = 0.6_f64;
    let yaw_b = -0.9_f64;
    let anc_a = [0.5_f64, 0.3];
    let anc_b = [-0.2_f64, 0.8];
    let (lax, laz) = rotate_xz(world_pt[0] - anc_a[0], world_pt[2] - anc_a[1], -yaw_a);
    let (lbx, lbz) = rotate_xz(world_pt[0] - anc_b[0], world_pt[2] - anc_b[1], -yaw_b);
    prev.insert("Character_Hips".into(), SolvedBonePose { pos: [lax, world_pt[1], laz], quat: [0.0, 0.0, 0.0, 1.0] });
    cur.insert("Character_Hips".into(), SolvedBonePose { pos: [lbx, world_pt[1], lbz], quat: [0.0, 0.0, 0.0, 1.0] });
    let mid = blend_bone_poses(&prev, anc_a, yaw_a, &cur, anc_b, yaw_b, 0.5);
    let bh = mid["Character_Hips"];
    let (rx, rz) = rotate_xz(bh.pos[0], bh.pos[2], yaw_b);
    assert!(((anc_b[0] + rx) - world_pt[0]).abs() < 1e-9);
    assert!(((anc_b[1] + rz) - world_pt[2]).abs() < 1e-9);

    let mut cyl = vec![
        CylinderActorEntry { slot: ActorSlot::Attacker, hips_x: 0.0, hips_z: 0.0, push_x: 0.0, push_z: 0.0 },
        CylinderActorEntry { slot: ActorSlot::Def1, hips_x: 0.1, hips_z: 0.0, push_x: 0.0, push_z: 0.0 },
        CylinderActorEntry { slot: ActorSlot::Def2, hips_x: 0.15, hips_z: 0.05, push_x: 0.0, push_z: 0.0 },
    ];
    solve_pod_cylinder_separation(&mut cyl, false, Some(ActorSlot::Def1));
    let d01 = ((cyl[1].hips_x + cyl[1].push_x) - (cyl[0].hips_x + cyl[0].push_x))
        .hypot((cyl[1].hips_z + cyl[1].push_z) - (cyl[0].hips_z + cyl[0].push_z));
    let d12 = ((cyl[2].hips_x + cyl[2].push_x) - (cyl[1].hips_x + cyl[1].push_x))
        .hypot((cyl[2].hips_z + cyl[2].push_z) - (cyl[1].hips_z + cyl[1].push_z));
    assert!(d01 >= 0.679, "att-def sep {d01}");
    assert!(d12 >= 0.719, "def-def sep {d12}");

    let mut steal_cyl = vec![
        CylinderActorEntry { slot: ActorSlot::Attacker, hips_x: 0.0, hips_z: 0.0, push_x: 0.0, push_z: 0.0 },
        CylinderActorEntry { slot: ActorSlot::Def1, hips_x: 0.2, hips_z: 0.0, push_x: 0.0, push_z: 0.0 },
    ];
    solve_pod_cylinder_separation(&mut steal_cyl, true, Some(ActorSlot::Def1));
    let d_steal = ((steal_cyl[1].hips_x + steal_cyl[1].push_x) - (steal_cyl[0].hips_x + steal_cyl[0].push_x)).abs();
    assert!((d_steal - 0.54).abs() < 1e-4, "steal sep {d_steal}");

    assert!((evaluate_ball_opacity([0.0, BALL_RADIUS, 4.5]) - 1.0).abs() < 1e-9);
    assert!(evaluate_ball_opacity([5.4, BALL_RADIUS, 0.0]) > 0.1 && evaluate_ball_opacity([5.4, BALL_RADIUS, 0.0]) < 0.9);
    assert!(evaluate_ball_opacity([6.05, BALL_RADIUS, 0.0]) < 1e-6);

    let h = make_optimal_arrival_hermite(0.5, 1.1, [0.0, BALL_RADIUS, 0.0], [0.0, 0.0, 3.0], [0.4, BALL_RADIUS, 2.2]);
    assert!(v_len(v_sub(evaluate_hermite_seg(&h, 0.5), h.p0)) < 1e-9);
    assert!(v_len(v_sub(evaluate_hermite_seg(&h, 1.1), h.p1)) < 1e-9);

    let q1 = step_ball_spin_quat([0.0, 0.0, 0.0, 1.0], [0.0, BALL_RADIUS, 0.0], [0.0, BALL_RADIUS, 0.25], 1.0 / 60.0, 4.0);
    let qn = (q1[0] * q1[0] + q1[1] * q1[1] + q1[2] * q1[2] + q1[3] * q1[3]).sqrt();
    assert!((qn - 1.0).abs() < 1e-9 && q1[3] < 0.999);
}

#[test]
fn synthetic_resolved_duel_runtime_is_finite_and_scrub_deterministic() {
    let eng = SandboxEngine::new_synthetic();
    let profile = player_preset_by_id("superstar", Lang::En).profile;
    let scenario = scenario_preset_by_id("1v2_box_edge", Lang::En).scenario;
    let mut levers = LeverConfig::from_preset(BuiltinPreset::Balanced);
    levers.star_flair.mode = StarFlairMode::BeyondCap;
    let duel = eng.find_divergent_duel(&DuelRequest {
        profile: &profile, scenario: &scenario, tuned_levers: &levers, tuned_hero: None,
        hero_target: &SandboxHeroEvalTarget::default(), patch_cfg: &SianimPatchConfig::default(),
        is_watched_match: true, lang: Lang::En,
    }, 17, 128);
    let rt = ResolvedDuelRuntime::build(&duel, &HashMap::new(), None);
    let f1 = rt.step_pod(PodVariant::Tuned, 1.25, None);
    let _ = rt.step_pod(PodVariant::Tuned, 0.1, None);
    let f2 = rt.step_pod(PodVariant::Tuned, 1.25, None);
    assert_eq!(f1.actors.len(), duel.tuned.actors.len());
    assert_eq!(f1.attacker_xz, f2.attacker_xz);
    assert_eq!(f1.ball.as_ref().map(|b| b.pos_world), f2.ball.as_ref().map(|b| b.pos_world));
    for a in &f1.actors {
        assert!(a.hips_world_xz.iter().all(|v| v.is_finite()));
        assert!(a.skeleton_world.joints.iter().all(|j| j.iter().all(|v| v.is_finite())));
    }
    let b = f1.ball.expect("synthetic ball present");
    let ql = (b.spin_quat[0].powi(2) + b.spin_quat[1].powi(2) + b.spin_quat[2].powi(2) + b.spin_quat[3].powi(2)).sqrt();
    assert!((ql - 1.0).abs() < 1e-4);

    let triv_duel = eng.generate_duel(&DuelRequest {
        profile: &profile, scenario: &scenario_preset_by_id("trivela_pass", Lang::En).scenario,
        tuned_levers: &levers, tuned_hero: None, hero_target: &SandboxHeroEvalTarget::default(),
        patch_cfg: &SianimPatchConfig::default(), is_watched_match: true, lang: Lang::En,
    }, 17);
    let triv_rt = ResolvedDuelRuntime::build(&triv_duel, &HashMap::new(), None);
    let mid_t = 0.5 * (triv_duel.tuned.ball_plan.contact_sec + triv_duel.tuned.ball_plan.release_end_sec);
    let triv_b = triv_rt.step_pod(PodVariant::Tuned, mid_t, None).ball.expect("trivela ball");
    assert!(triv_b.pos_world[0].abs() > 1.0 && triv_b.pos_world[1] > 0.5 && !triv_b.flight_arc.is_empty());
}

#[test]
fn dispossessed_ball_handoff_is_continuous_under_cylinder_separation() {
    let eng = SandboxEngine::new_synthetic();
    let profile = player_preset_by_id("avg", Lang::En).profile;
    let scenario = scenario_preset_by_id("1v1_front", Lang::En).scenario;
    let levers = LeverConfig::from_preset(BuiltinPreset::VanillaOff);
    let base = eng.generate_duel(&DuelRequest {
        profile: &profile, scenario: &scenario, tuned_levers: &levers, tuned_hero: None,
        hero_target: &SandboxHeroEvalTarget::default(), patch_cfg: &SianimPatchConfig::default(),
        is_watched_match: true, lang: Lang::En,
    }, 5);
    for kind in [DispossessionKind::FoulLoose, DispossessionKind::Steal] {
        let mut duel = base.clone();
        duel.vanilla.is_dispossessed = true;
        duel.vanilla.dispossession_kind = Some(kind);
        duel.vanilla.tackle_contact_sec = Some(0.5);
        duel.vanilla.tackler_slot = Some(ActorSlot::Def1);
        for actor in &mut duel.vanilla.actors {
            let pos = if actor.slot == ActorSlot::Attacker { [0.0, 0.0] } else { [0.0, 0.34] };
            actor.segments = vec![ActorSegment {
                clip_key: String::new(),
                start_sec: 0.0,
                duration_sec: 1.4,
                mirror: false,
                root_motion: false,
                start_pos: pos,
                start_yaw_deg: 0.0,
                velocity_xz: None,
                hide_ball: false,
                role_tag: "hold".into(),
                playback_rate: 1.0,
                clip_speed_mps: None,
                align_yaw: false,
                dynamic_track_attacker: false,
                stop_radius_m: None,
                loop_crossfade_sec: None,
            }];
        }
        let rt = ResolvedDuelRuntime::build(&duel, &HashMap::new(), None);
        let t_steal = rt.pod_ball_plan(PodVariant::Vanilla).and_then(|p| p.dispossession.as_ref()).expect("dp").t_steal;
        let pre = rt.step_pod(PodVariant::Vanilla, t_steal - 1e-4, None).ball.expect("pre");
        let post = rt.step_pod(PodVariant::Vanilla, t_steal + 1e-4, None).ball.expect("post");
        let jump = (post.pos_world[0] - pre.pos_world[0]).hypot(post.pos_world[2] - pre.pos_world[2]);
        assert!(jump < 2e-3, "{kind:?} handoff snap {jump:.4}m across t_steal={t_steal}");
    }
}

#[test]
fn live_readonly_warmups_estimated_balls_and_combined_solver_parity() {
    let Some(dir) = live_sianim_dir() else { return; };
    let cat = AnimCatalog::load_from_sianim_dir(&dir);
    assert_eq!(cat.status(), CatalogLoadStatus::Loaded);

    for key in ["pack:417", "pack:2412"] {
        let meta = cat.clip_meta(key).expect("warmup clip");
        assert_eq!(meta.category, AnimCategoryId::Other, "{key} must not be Dribbling");
        assert!(!meta.is_hidden, "{key} must not be hidden");
    }
    for c in cat.clips() {
        let low = c.path.to_ascii_lowercase();
        if low.contains("warm_up") || low.contains("warmup") {
            assert_ne!(c.category, AnimCategoryId::Dribbling, "misclassified warmup {}", c.key);
        }
    }

    let solver = SianimPoseSolver::new(cat.skeleton(AnimGender::Male).expect("male skel").clone());
    let expected_8 = [
        "pack:2871", "pack:2872", "pack:5117", "pack:5124",
        "pack:5125", "pack:5128", "pack:5131", "pack:5157",
    ];
    let mut est_candidates = Vec::new();
    for c in cat.clips() {
        let low = c.path.to_ascii_lowercase();
        let on_ball = (low.contains("dribbling/") || low.contains("/skills/"))
            && !["warm_up", "warmup", "cutscene", "off_ball"].iter().any(|k| low.contains(k));
        if on_ball && c.contact_frames.is_empty() {
            est_candidates.push(c.key.as_str());
        }
    }
    assert_eq!(est_candidates, expected_8, "exact 8 hidden clips without slot[88] contacts");

    for key in expected_8 {
        let clip = cat.decode_clip_by_key(key).expect("decode hidden clip");
        let opts = AnimPlaybackOptions { mirror: false, root_motion: true };
        let (full, render) = solver.evaluate_full_and_render(&clip, 30.0, opts);
        let eval_only = solver.evaluate(&clip, 30.0, opts);
        let render_only = solver.evaluate_render_frame(&clip, 30.0, opts);
        assert_eq!(full, eval_only, "{key} evaluate_full_and_render full mismatch");
        assert_eq!(render, render_only, "{key} evaluate_full_and_render render mismatch");
        assert!(full.ball_is_estimated && render.ball_is_estimated, "{key} must mark ball_is_estimated");
        let bp = full.ball_pos_gltf.expect("estimated ball pos");
        assert!((bp[1] - BALL_RADIUS).abs() < 1e-6, "{key} ball must be grounded on turf");

        let mut prev_b = solver.evaluate(&clip, 0.0, opts).ball_pos_gltf.expect("b0");
        let mut moved_total = 0.0_f64;
        for f in 1..=clip.total_frames.min(120) {
            let cur_b = solver.evaluate(&clip, f64::from(f), opts).ball_pos_gltf.expect("bf");
            let step = v_len(v_sub(cur_b, prev_b));
            assert!(step < 0.28, "{key} estimated ball jump {step:.3}m at f={f}");
            assert!((cur_b[1] - BALL_RADIUS).abs() < 1e-6);
            moved_total += step;
            prev_b = cur_b;
        }
        assert!(moved_total > 0.35, "{key} moving estimated ball must track clip motion");

        let opts_m = AnimPlaybackOptions { mirror: true, root_motion: true };
        let bp_m = solver.evaluate(&clip, 30.0, opts_m).ball_pos_gltf.expect("mirrored ball");
        assert!((bp[0] + bp_m[0]).abs() < 1e-4 && (bp[2] - bp_m[2]).abs() < 1e-4, "{key} mirror symmetry");
    }

    let mut synth_stat = cat.decode_clip_by_key("pack:5157").expect("template clip");
    synth_stat.key = "pack:999901".into();
    synth_stat.tracks.remove(&8);
    let sb0 = solver.evaluate(&synth_stat, 0.0, AnimPlaybackOptions::default());
    let sb60 = solver.evaluate(&synth_stat, 60.0, AnimPlaybackOptions::default());
    assert!(sb0.ball_is_estimated && sb60.ball_is_estimated);
    let p0 = sb0.ball_pos_gltf.expect("stat b0");
    let p60 = sb60.ball_pos_gltf.expect("stat b60");
    assert!(v_len(v_sub(p0, p60)) < 1e-6, "stationary <=0.35m clip must anchor ball on turf");
    assert!((p0[1] - BALL_RADIUS).abs() < 1e-6);

    for key in ["pack:5091", "pack:5098", "loco_male:0:126202-126442"] {
        let clip = cat.decode_clip_by_key(key).expect("decode regular clip");
        let (full, render) = solver.evaluate_full_and_render(&clip, 40.0, AnimPlaybackOptions::default());
        assert!(!full.ball_is_estimated && !render.ball_is_estimated, "{key} must not be estimated");
        let eval_only = solver.evaluate(&clip, 40.0, AnimPlaybackOptions::default());
        let render_only = solver.evaluate_render_frame(&clip, 40.0, AnimPlaybackOptions::default());
        assert_eq!(full, eval_only);
        assert_eq!(render, render_only);
        let toe_l = solver.resolve_bone_gltf_pos("Character_LeftToeBase_END", &full.bone_world_gltf).expect("toe_l");
        let rf_toe = render.joint(RenderJoint::LeftToeEnd);
        assert!(v_len(v_sub(toe_l, [f64::from(rf_toe[0]), f64::from(rf_toe[1]), f64::from(rf_toe[2])])) < 1e-4);
    }
}

fn decode_duel_clips(cat: &AnimCatalog, duel: &DuelPayload) -> HashMap<String, Arc<crate::sianim::AnimClipData>> {
    let mut map = HashMap::new();
    for k in &duel.clip_keys_needed {
        if let Ok(clip) = cat.decode_clip_by_key(k) {
            map.insert(k.clone(), Arc::new(clip));
        }
    }
    map
}

#[test]
fn live_readonly_resolved_duel_runtime_parity_across_all_ball_modes() {
    let Some(dir) = live_sianim_dir() else { return; };
    let cat = AnimCatalog::load_from_sianim_dir(&dir);
    let solver = SianimPoseSolver::new(cat.skeleton(AnimGender::Male).expect("male skel").clone());
    let eng = SandboxEngine::from_catalog(Some(&cat));
    let sup = player_preset_by_id("superstar", Lang::En).profile;
    let avg = player_preset_by_id("avg", Lang::En).profile;
    let van_levers = LeverConfig::from_preset(BuiltinPreset::VanillaOff);
    let mut tun_levers = LeverConfig::from_preset(BuiltinPreset::Balanced);
    tun_levers.star_flair.mode = StarFlairMode::BeyondCap;
    let hero = HeroConfig { mode: HeroMode::On, ..HeroConfig::default() };
    let hero_target = SandboxHeroEvalTarget {
        apply_to_sandbox_player: true,
        fallback_preset: HeroPresetKind::Showman,
        ..Default::default()
    };

    let front_duel = eng.find_divergent_duel(&DuelRequest {
        profile: &sup, scenario: &scenario_preset_by_id("1v1_front", Lang::En).scenario,
        tuned_levers: &tun_levers, tuned_hero: Some(&hero), hero_target: &hero_target,
        patch_cfg: &SianimPatchConfig::default(), is_watched_match: true, lang: Lang::En,
    }, 42, 256);
    let front_clips = decode_duel_clips(&cat, &front_duel);
    let front_rt = ResolvedDuelRuntime::build(&front_duel, &front_clips, Some(&solver));
    let plan = front_rt.pod_ball_plan(PodVariant::Tuned).expect("tuned ball plan");
    assert_eq!(plan.mode, PodBallMode::PossessionHermite);

    let mut prev_att: Option<[f32; 2]> = None;
    let mut prev_ball: Option<[f32; 3]> = None;
    let steps = (front_rt.total_sec() * 60.0).ceil() as usize;
    for f in 0..=steps {
        let t = (f as f64 / 60.0).min(front_rt.total_sec());
        let frame = front_rt.step_pod(PodVariant::Tuned, t, Some(&solver));
        if let Some(pa) = prev_att {
            let jump = (frame.attacker_xz[0] - pa[0]).hypot(frame.attacker_xz[1] - pa[1]);
            assert!(jump < 0.25, "attacker seam jump {jump:.3}m at f={f}");
        }
        prev_att = Some(frame.attacker_xz);
        if let Some(b) = frame.ball.as_ref() {
            if let Some(pb) = prev_ball {
                let bjump = ((b.pos_world[0] - pb[0]).powi(2) + (b.pos_world[1] - pb[1]).powi(2) + (b.pos_world[2] - pb[2]).powi(2)).sqrt();
                assert!(bjump < 0.60, "ball jump {bjump:.3}m at f={f}");
            }
            prev_ball = Some(b.pos_world);
        }
        for d in &frame.defenders_xz {
            let sep = (d[0] - frame.attacker_xz[0]).hypot(d[1] - frame.attacker_xz[1]);
            assert!(sep >= 0.52, "att-def cylinder breach {sep:.3}m at f={f}");
        }
    }
    let scrub_a = front_rt.step_pod(PodVariant::Tuned, 1.37, Some(&solver));
    let _ = front_rt.step_pod(PodVariant::Tuned, 0.25, Some(&solver));
    let scrub_b = front_rt.step_pod(PodVariant::Tuned, 1.37, Some(&solver));
    assert_eq!(scrub_a.attacker_xz, scrub_b.attacker_xz);
    assert_eq!(scrub_a.ball.as_ref().map(|b| b.spin_quat), scrub_b.ball.as_ref().map(|b| b.spin_quat));

    let same_req = DuelRequest {
        profile: &avg, scenario: &scenario_preset_by_id("1v1_front", Lang::En).scenario,
        tuned_levers: &van_levers, tuned_hero: None, hero_target: &SandboxHeroEvalTarget::default(),
        patch_cfg: &SianimPatchConfig::default(), is_watched_match: true, lang: Lang::En,
    };
    let same_duel = eng.generate_duel(&same_req, 12);
    let same_clips = decode_duel_clips(&cat, &same_duel);
    let same_rt = ResolvedDuelRuntime::build(&same_duel, &same_clips, Some(&solver));
    let v_fr = same_rt.step_pod(PodVariant::Vanilla, 1.1, Some(&solver));
    let t_fr = same_rt.step_pod(PodVariant::Tuned, 1.1, Some(&solver));
    assert_eq!(v_fr.attacker_xz, t_fr.attacker_xz);
    assert_eq!(v_fr.ball.as_ref().map(|b| b.pos_world), t_fr.ball.as_ref().map(|b| b.pos_world));

    let rear_req = DuelRequest {
        profile: &avg, scenario: &scenario_preset_by_id("1v1_rear_chase", Lang::En).scenario,
        tuned_levers: &van_levers, tuned_hero: None, hero_target: &SandboxHeroEvalTarget::default(),
        patch_cfg: &SianimPatchConfig::default(), is_watched_match: true, lang: Lang::En,
    };
    let disp_duel = (1..200u32).map(|s| eng.generate_duel(&rear_req, s)).find(|d| d.vanilla.is_dispossessed).expect("dispossessed");
    let disp_clips = decode_duel_clips(&cat, &disp_duel);
    let disp_rt = ResolvedDuelRuntime::build(&disp_duel, &disp_clips, Some(&solver));
    let dplan = disp_rt.pod_ball_plan(PodVariant::Vanilla).expect("disp plan");
    assert_eq!(dplan.mode, PodBallMode::Dispossessed);
    let t_steal = dplan.dispossession.as_ref().expect("dp").t_steal;
    assert!((disp_rt.primary_contact_sec(PodVariant::Vanilla) - t_steal).abs() < 1e-6);
    let at_steal = disp_rt.step_pod(PodVariant::Vanilla, t_steal, Some(&solver));
    let at_b = at_steal.ball.as_ref().expect("steal ball");
    assert!(at_b.contact_flash > 0.99 && at_b.contact_ripple_age_frames == Some(0.0));

    let pkt_req = DuelRequest {
        profile: &avg, scenario: &scenario_preset_by_id("1v3_danger_pocket", Lang::En).scenario,
        tuned_levers: &LeverConfig::from_preset(BuiltinPreset::Balanced), tuned_hero: None,
        hero_target: &SandboxHeroEvalTarget::default(), patch_cfg: &SianimPatchConfig::default(),
        is_watched_match: true, lang: Lang::En,
    };
    let pkt_duel = eng.generate_duel(&pkt_req, 0x11);
    let pkt_clips = decode_duel_clips(&cat, &pkt_duel);
    let pkt_rt = ResolvedDuelRuntime::build(&pkt_duel, &pkt_clips, Some(&solver));
    let pkt_dp = pkt_rt.pod_ball_plan(PodVariant::Tuned).and_then(|p| p.dispossession.as_ref()).expect("pkt dp");
    assert_eq!(pkt_dp.kind, DispossessionKind::Steal);
    let pkt_fr = pkt_rt.step_pod(PodVariant::Tuned, pkt_dp.t_steal, Some(&solver));
    let pkt_b = pkt_fr.ball.as_ref().expect("pkt steal ball");
    let t_slot = pkt_duel.tuned.tackler_slot.expect("tackler slot");
    let tackler = pkt_fr.actors.iter().find(|a| a.slot == t_slot).expect("tackler frame");
    let foot_d = [RenderJoint::LeftFoot, RenderJoint::RightFoot, RenderJoint::LeftToeEnd, RenderJoint::RightToeEnd]
        .into_iter()
        .map(|j| { let p = tackler.skeleton_world.joint(j); (p[0] - pkt_b.pos_world[0]).hypot(p[2] - pkt_b.pos_world[2]) })
        .fold(f32::INFINITY, f32::min);
    assert!(pkt_b.contact_flash > 0.99 && foot_d < 0.75, "tackler {t_slot:?} foot_d={foot_d:.3}m at t_steal");

    let chase_duel = eng.generate_duel(&DuelRequest {
        profile: &avg, scenario: &scenario_preset_by_id("1v1_rear_chase", Lang::En).scenario,
        tuned_levers: &LeverConfig::from_preset(BuiltinPreset::Balanced), tuned_hero: None,
        hero_target: &SandboxHeroEvalTarget::default(), patch_cfg: &SianimPatchConfig::default(),
        is_watched_match: true, lang: Lang::En,
    }, 0x28);
    let chase_clips = decode_duel_clips(&cat, &chase_duel);
    let chase_rt = ResolvedDuelRuntime::build(&chase_duel, &chase_clips, Some(&solver));
    let chase_t = chase_rt.primary_contact_sec(PodVariant::Tuned);
    let chase_fr = chase_rt.step_pod(PodVariant::Tuned, chase_t, Some(&solver));
    let chase_b = chase_fr.ball.as_ref().expect("chase contact ball");
    assert!(chase_b.contact_flash > 0.99 && chase_b.contact_ripple_age_frames == Some(0.0));

    let oh_req = DuelRequest {
        profile: &sup, scenario: &scenario_preset_by_id("overhead_shot", Lang::En).scenario,
        tuned_levers: &tun_levers, tuned_hero: Some(&hero), hero_target: &hero_target,
        patch_cfg: &SianimPatchConfig::default(), is_watched_match: true, lang: Lang::En,
    };
    let oh_duel = (1..128u32)
        .map(|s| eng.generate_duel(&oh_req, s))
        .find(|d| !d.tuned.is_dispossessed && d.tuned.use_aerial_cross_in)
        .expect("overhead duel");
    let oh_clips = decode_duel_clips(&cat, &oh_duel);
    let oh_rt = ResolvedDuelRuntime::build(&oh_duel, &oh_clips, Some(&solver));
    let oplan = oh_rt.pod_ball_plan(PodVariant::Tuned).expect("aerial plan");
    assert_eq!(oplan.mode, PodBallMode::AerialCross);
    let pre_oh = oh_rt.step_pod(PodVariant::Tuned, 0.2, Some(&solver));
    assert_eq!(pre_oh.ball.as_ref().map_or(0, |b| b.flight_arc.len()), 15);
}

#[test]
fn live_sianim_r4_steal_and_primary_contact_regressions() {
    let Some(dir) = live_sianim_dir() else { return; };
    let cat = AnimCatalog::load_from_sianim_dir(&dir);
    let solver = SianimPoseSolver::new(cat.skeleton(AnimGender::Male).expect("male skel").clone());
    let eng = SandboxEngine::from_catalog(Some(&cat));
    let avg = player_preset_by_id("avg", Lang::En).profile;
    let sup = player_preset_by_id("superstar", Lang::En).profile;
    let bal = LeverConfig::from_preset(BuiltinPreset::Balanced);
    let mut bcap = bal.clone();
    bcap.star_flair.mode = StarFlairMode::BeyondCap;

    let min_foot_d = |pod: &DuelPod, rt: &ResolvedDuelRuntime, variant: PodVariant, t: f64| {
        let fr = rt.step_pod(variant, t, Some(&solver));
        let b = fr.ball.as_ref().expect("steal ball");
        let slot = pod.tackler_slot.expect("tackler slot");
        let tk = fr.actors.iter().find(|a| a.slot == slot).expect("tackler");
        let d = [RenderJoint::LeftFoot, RenderJoint::RightFoot, RenderJoint::LeftToeEnd, RenderJoint::RightToeEnd]
            .into_iter()
            .map(|j| { let p = tk.skeleton_world.joint(j); (p[0] - b.pos_world[0]).hypot(p[2] - b.pos_world[2]) })
            .fold(f32::INFINITY, f32::min);
        (b.contact_flash, d)
    };
    let check_approaches = |pod: &DuelPod, scen: &super::presets::SandboxScenarioConfig| {
        for (idx, a) in pod.actors.iter().filter(|a| a.slot != ActorSlot::Attacker).enumerate() {
            let cap = (scen.defenders[idx].closing_speed.max(3.6) * 1.15).min(5.6);
            let tac = a.segments.iter().find(|s| !s.clip_key.starts_with("loco_"));
            for s in a.segments.iter().filter(|s| s.role_tag == "approach") {
                let v = s.velocity_xz.unwrap_or([0.0, 0.0]);
                let spd = v[0].hypot(v[1]);
                assert!(spd <= cap + 0.01, "approach spd {spd:.3} > {cap:.3}");
                if let Some(tseg) = tac {
                    let mut dy = (s.start_yaw_deg - tseg.start_yaw_deg) % 360.0;
                    if dy > 180.0 { dy -= 360.0; } else if dy < -180.0 { dy += 360.0; }
                    assert!(dy.abs() < 75.0, "backwards U-turn {dy:.1}deg");
                }
            }
        }
    };

    let pkt_scen = scenario_preset_by_id("1v3_danger_pocket", Lang::En).scenario;
    let pkt_req = DuelRequest {
        profile: &avg, scenario: &pkt_scen, tuned_levers: &bal, tuned_hero: None,
        hero_target: &SandboxHeroEvalTarget::default(), patch_cfg: &SianimPatchConfig::default(),
        is_watched_match: true, lang: Lang::En,
    };
    for seed in [0x21E_u32, 0xB1F, 0x47] {
        let duel = eng.generate_duel(&pkt_req, seed);
        check_approaches(&duel.tuned, &pkt_scen);
        let clips = decode_duel_clips(&cat, &duel);
        let rt = ResolvedDuelRuntime::build(&duel, &clips, Some(&solver));
        let dp = rt.pod_ball_plan(PodVariant::Tuned).and_then(|p| p.dispossession.as_ref()).expect("dp");
        let (flash, fd) = min_foot_d(&duel.tuned, &rt, PodVariant::Tuned, dp.t_steal);
        assert!(flash > 0.99 && fd < 0.75, "seed {seed:#x} flash={flash:.2} fd={fd:.3}");
        if seed == 0x47 {
            let slot = duel.tuned.tackler_slot.expect("slot");
            let tseg = duel.tuned.actors.iter().find(|a| a.slot == slot).unwrap()
                .segments.iter().find(|s| !s.clip_key.starts_with("loco_")).unwrap();
            let clip_t = (dp.t_steal - tseg.start_sec) * tseg.playback_rate;
            assert!((clip_t - 1.6333).abs() < 0.015, "seed 0x47 clip_t={clip_t:.4}");
        }
    }

    let mut patch_5253 = SianimPatchConfig::default();
    patch_5253.enabled_hidden_ids.push(5253);
    let rear_scen = scenario_preset_by_id("1v1_rear_chase", Lang::En).scenario;
    let d20 = eng.generate_duel(&DuelRequest {
        profile: &avg, scenario: &rear_scen, tuned_levers: &bal, tuned_hero: None,
        hero_target: &SandboxHeroEvalTarget::default(), patch_cfg: &patch_5253,
        is_watched_match: true, lang: Lang::En,
    }, 20);
    check_approaches(&d20.tuned, &rear_scen);

    let fr_scen = scenario_preset_by_id("1v2_front_rear", Lang::En).scenario;
    let d24 = eng.generate_duel(&DuelRequest {
        profile: &avg, scenario: &fr_scen, tuned_levers: &bal, tuned_hero: None,
        hero_target: &SandboxHeroEvalTarget::default(), patch_cfg: &SianimPatchConfig::default(),
        is_watched_match: true, lang: Lang::En,
    }, 24);
    check_approaches(&d24.vanilla, &fr_scen);

    for (scen_id, prof, lev, seed) in [
        ("1v1_wing_cut", &avg, &bal, 0x10_u32),
        ("1v1_front", &sup, &bal, 37),
        ("1v1_rear_chase", &sup, &bcap, 12),
        ("1v1_front", &avg, &bal, 0x70),
        ("1v1_front", &avg, &bal, 288),
        ("1v1_wing_cut", &sup, &bcap, 670),
        ("1v1_rear_chase", &sup, &bal, 5470),
    ] {
        let scen = scenario_preset_by_id(scen_id, Lang::En).scenario;
        let duel = eng.generate_duel(&DuelRequest {
            profile: prof, scenario: &scen, tuned_levers: lev, tuned_hero: None,
            hero_target: &SandboxHeroEvalTarget::default(), patch_cfg: &SianimPatchConfig::default(),
            is_watched_match: true, lang: Lang::En,
        }, seed);
        let clips = decode_duel_clips(&cat, &duel);
        let rt = ResolvedDuelRuntime::build(&duel, &clips, Some(&solver));
        for var in [PodVariant::Vanilla, PodVariant::Tuned] {
            let pc = rt.primary_contact_sec(var);
            let fr = rt.step_pod(var, pc, Some(&solver));
            let b = fr.ball.as_ref().unwrap_or_else(|| panic!("{scen_id} seed {seed} {var:?} invisible at {pc:.3}"));
            assert!(b.contact_flash > 0.99 && b.contact_ripple_age_frames == Some(0.0), "{scen_id} seed {seed} {var:?}");
        }
    }

    let mut patch_4716 = SianimPatchConfig::default();
    patch_4716.enabled_hidden_ids.push(4716);
    patch_4716.pass_skill_target = crate::patch::PassSkillTarget::Kick;
    let wing_scen = scenario_preset_by_id("1v1_wing_cut", Lang::En).scenario;
    let van_lev = LeverConfig::from_preset(BuiltinPreset::VanillaOff);
    for (lev, seed) in [(&van_lev, 8261_u32), (&bal, 8261_u32)] {
        let req = DuelRequest {
            profile: &sup, scenario: &wing_scen, tuned_levers: lev, tuned_hero: None,
            hero_target: &SandboxHeroEvalTarget::default(), patch_cfg: &patch_4716,
            is_watched_match: true, lang: Lang::En,
        };
        let d = eng.generate_duel(&req, seed);
        assert_eq!(d.divergent, d.gate_chain.first_divergent_gate.is_some());
    }
    let fd = eng.find_divergent_duel(&DuelRequest {
        profile: &sup, scenario: &wing_scen, tuned_levers: &van_lev, tuned_hero: None,
        hero_target: &SandboxHeroEvalTarget::default(), patch_cfg: &patch_4716,
        is_watched_match: true, lang: Lang::En,
    }, 24993, 512);
    assert!(fd.divergent && fd.gate_chain.first_divergent_gate.is_some());
}

#[test]
fn live_sianim_reverify_r1_fk_handoff_and_mc_regressions() {
    let Some(dir) = live_sianim_dir() else { return; };
    let cat = AnimCatalog::load_from_sianim_dir(&dir);
    let solver_m = SianimPoseSolver::new(cat.skeleton(AnimGender::Male).expect("m skel").clone());
    let solver_f = SianimPoseSolver::new(cat.skeleton(AnimGender::Female).expect("f skel").clone());
    let eng = SandboxEngine::from_catalog(Some(&cat));
    let avg = player_preset_by_id("avg", Lang::En).profile;
    let sup = player_preset_by_id("superstar", Lang::En).profile;
    let van_lev = LeverConfig::from_preset(BuiltinPreset::VanillaOff);
    let default_patch = SianimPatchConfig::default();

    let d1 = eng.generate_duel(&DuelRequest {
        profile: &avg, scenario: &scenario_preset_by_id("1v1_wing_cut", Lang::En).scenario,
        tuned_levers: &van_lev, tuned_hero: None, hero_target: &SandboxHeroEvalTarget::default(),
        patch_cfg: &default_patch, is_watched_match: true, lang: Lang::En,
    }, 1);
    let rt1 = ResolvedDuelRuntime::build(&d1, &decode_duel_clips(&cat, &d1), Some(&solver_m));
    let fr130 = rt1.step_pod(PodVariant::Vanilla, 130.0 / 60.0, Some(&solver_m));
    let k1 = fr130.actors[0].skeleton_world.joint(RenderJoint::LeftLeg);
    let a1 = fr130.actors[0].skeleton_world.joint(RenderJoint::LeftFoot);
    let shin = ((k1[0] - a1[0]).powi(2) + (k1[1] - a1[1]).powi(2) + (k1[2] - a1[2]).powi(2)).sqrt();
    assert!((shin - 0.3883).abs() < 0.01, "male shin collapsed to {shin:.4}m");

    let mut sup_f = sup.clone();
    sup_f.gender = super::player_eval::PlayerGender::Female;
    let d20 = eng.generate_duel(&DuelRequest {
        profile: &sup_f, scenario: &scenario_preset_by_id("1v1_front", Lang::En).scenario,
        tuned_levers: &van_lev, tuned_hero: None, hero_target: &SandboxHeroEvalTarget::default(),
        patch_cfg: &default_patch, is_watched_match: true, lang: Lang::En,
    }, 20);
    let rt20 = ResolvedDuelRuntime::build(&d20, &decode_duel_clips(&cat, &d20), Some(&solver_f));
    let fr56 = rt20.step_pod(PodVariant::Vanilla, 56.0 / 60.0, Some(&solver_f));
    let e2 = fr56.actors[0].skeleton_world.joint(RenderJoint::RightForeArm);
    let h2 = fr56.actors[0].skeleton_world.joint(RenderJoint::RightHand);
    let fa = ((e2[0] - h2[0]).powi(2) + (e2[1] - h2[1]).powi(2) + (e2[2] - h2[2]).powi(2)).sqrt();
    assert!((fa - 0.2178).abs() < 0.01, "female forearm collapsed to {fa:.4}m");

    let doh = eng.generate_duel(&DuelRequest {
        profile: &avg, scenario: &scenario_preset_by_id("overhead_shot", Lang::En).scenario,
        tuned_levers: &van_lev, tuned_hero: None, hero_target: &SandboxHeroEvalTarget::default(),
        patch_cfg: &default_patch, is_watched_match: true, lang: Lang::En,
    }, 11);
    let rtoh = ResolvedDuelRuntime::build(&doh, &decode_duel_clips(&cat, &doh), Some(&solver_m));
    let t_end = rtoh.pod_ball_plan(PodVariant::Vanilla).unwrap().aerial_cross.unwrap().t_end;
    let b_pre = rtoh.step_pod(PodVariant::Vanilla, t_end - 1e-5, Some(&solver_m)).ball.unwrap().pos_world;
    let b_post = rtoh.step_pod(PodVariant::Vanilla, t_end + 1e-5, Some(&solver_m)).ball.unwrap().pos_world;
    let oh_jump = ((b_pre[0] - b_post[0]).powi(2) + (b_pre[1] - b_post[1]).powi(2) + (b_pre[2] - b_post[2]).powi(2)).sqrt();
    assert!(oh_jump < 0.01, "aerial handoff jump {oh_jump:.4}m");

    let mut patch_5253 = SianimPatchConfig::default();
    patch_5253.enabled_hidden_ids.push(5253);
    let sim_5253 = eng.run_simulation(&super::monte_carlo::SimRequest {
        profile: &sup, scenario: &scenario_preset_by_id("1v2_front_rear", Lang::En).scenario,
        tuned_levers: &van_lev, tuned_hero: None, hero_target: &SandboxHeroEvalTarget::default(),
        patch_cfg: &patch_5253, is_watched_match: true, trials: 10_000, lang: Lang::En,
    });
    assert!((sim_5253.single_duel_divergence_pct - 9.13).abs() < 0.005, "5253 split pct={}", sim_5253.single_duel_divergence_pct);
    assert!(sim_5253.scenario_divergence_note.as_deref().is_none_or(|n| !n.contains("0% divergence")));

    let mut patch_4716 = SianimPatchConfig::default();
    patch_4716.enabled_hidden_ids.push(4716);
    patch_4716.pass_skill_target = crate::patch::PassSkillTarget::Kick;
    let reel = eng.generate_divergent_reel(
        &DuelRequest {
            profile: &sup, scenario: &scenario_preset_by_id("1v1_wing_cut", Lang::En).scenario,
            tuned_levers: &van_lev, tuned_hero: None, hero_target: &SandboxHeroEvalTarget::default(),
            patch_cfg: &patch_4716, is_watched_match: true, lang: Lang::En,
        },
        0x0000_3C47,
        3,
        super::choreography::DuelMode::Divergent,
    );
    assert_eq!(reel.duels.len(), 3);
    assert!(!reel.duels[0].divergent && reel.duels[0].scanned_trials == 512);
    assert!(reel.duels[1].divergent && reel.duels[1].scanned_trials < 512, "item 1 scanned={}", reel.duels[1].scanned_trials);
}
