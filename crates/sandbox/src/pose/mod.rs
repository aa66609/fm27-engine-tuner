//! Pure-Rust 86-bone `SianimPoseSolver`, 60fps Cubic Hermite math, 2-bone IK, and 25-joint render frames.

pub mod ik;
pub mod math3d;
pub mod solver;
mod solver_ball;
mod solver_cache;
mod solver_pose;
mod solver_rig;
pub mod spline;
pub mod types;

pub use ik::{IkInput, IkResult, solve_2bone_ik};
pub use math3d::{
    BALL_RADIUS, BOUNCE_RESTITUTION, BallSpinStep, GRAVITY, Quat, TURF_DECEL, Vec3, basis8c0,
    compute_ball_spin_step, q_conj, q_from_axis_angle, q_from_euler_zyx, q_from_mat_cols,
    q_from_to, q_mul, q_norm, q_rot, q_slerp, q_to_cols, sample_ball_spin_table,
    sample_ball_spin_table_f32, sample_quat_table_f32, si_pos_to_gltf, si_quat_to_gltf,
    step_ball_spin_quat, v_add, v_cross, v_dot, v_len, v_norm, v_scale, v_sub, wrap_angle_pi,
};
pub use solver::SianimPoseSolver;
pub use solver_rig::mirror_contact_node_name;
pub use spline::{
    eval_damped_bounce, eval_spline, eval_spline_scalar, eval_spline_vec2, eval_spline_vec3,
    native_vel_si, smoothstep,
};
pub use types::{
    AnimPlaybackOptions, BallContactSummaryEntry, ContactWorldSi, RENDER_JOINT_COUNT, RenderJoint,
    RenderSkeletonFrame, SianimBallContactSummary, SolvedBonePose, SolvedFrameResult,
};

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sianim::{AnimCatalog, AnimGender, DecodedTrack};
    use std::path::Path;

    #[test]
    fn math3d_and_ik_invariants_hold() {
        let q = q_from_euler_zyx(0.3, -0.5, 0.8);
        let q_len = (q[0] * q[0] + q[1] * q[1] + q[2] * q[2] + q[3] * q[3]).sqrt();
        assert!((q_len - 1.0).abs() < 1e-12);

        let cols = basis8c0([1.0, 2.0, 0.5], [0.0, 0.0, 1.0]);
        assert!(v_dot(cols[0], cols[1]).abs() < 1e-12);
        assert!(v_dot(cols[1], cols[2]).abs() < 1e-12);
        assert!((v_len(cols[2]) - 1.0).abs() < 1e-12);

        let align = q_from_to([0.0, 1.0, 0.0], [0.0, 0.0, 1.0]);
        let rotated = q_rot(align, [0.0, 1.0, 0.0]);
        assert!(v_len(v_sub(rotated, [0.0, 0.0, 1.0])) < 1e-10);

        let ik = solve_2bone_ik(&IkInput {
            l1: 0.45,
            l2: 0.43,
            parent_cols: [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]],
            root_pos: [0.0, 0.0, 0.9],
            target_pos: [0.0, 0.1, 0.1],
            side_sign: 1.0,
            pole_sign: 1.0,
            swivel_rad: 0.0,
        });
        assert!((v_len(v_sub(ik.mid_pos, [0.0, 0.0, 0.9])) - 0.45).abs() < 1e-3);
        assert!((v_len(v_sub(ik.clamped_target, ik.mid_pos)) - 0.43).abs() < 1e-3);

        let tr = DecodedTrack {
            slot: 8,
            dim: 2,
            times: vec![0, 60],
            values: vec![0.0, 0.0, 2.0, 4.0],
            tangents: vec![2.0, 4.0, 2.0, 4.0],
        };
        let mid = eval_spline_vec2(Some(&tr), 30.0, [0.0, 0.0]);
        assert!((mid[0] - 1.0).abs() < 1e-9);
        assert!((mid[1] - 2.0).abs() < 1e-9);

        assert_eq!(wrap_angle_pi(f64::NAN), 0.0);
        assert_eq!(wrap_angle_pi(f64::INFINITY), 0.0);
        assert_eq!(wrap_angle_pi(f64::NEG_INFINITY), 0.0);
        for huge in [1e20, -1e20, 1e12, -1e12] {
            let w = wrap_angle_pi(huge);
            assert!(w.is_finite() && (-std::f64::consts::PI..=std::f64::consts::PI).contains(&w));
        }
        assert!((wrap_angle_pi(std::f64::consts::PI) - std::f64::consts::PI).abs() < 1e-12);
        assert!((wrap_angle_pi(-std::f64::consts::PI) + std::f64::consts::PI).abs() < 1e-12);
    }

    #[test]
    fn live_readonly_pose_solver_evaluates_rainbow_fenomeno_and_loco() {
        let dir = std::env::var_os("FM27_SIANIM_DIR")
            .map(std::path::PathBuf::from)
            .unwrap_or_else(|| Path::new("C:/Program Files (x86)/Steam/steamapps/common/Football Manager 27/shared/data/sianim").to_path_buf());
        if !dir.is_dir() {
            return;
        }
        let cat = AnimCatalog::load_from_sianim_dir(&dir);
        let skel = cat.skeleton(AnimGender::Male).expect("male skeleton").clone();
        let solver = SianimPoseSolver::new(skel);

        let golden: [(&str, f64, bool, bool, Vec3, Vec3, Vec3, Vec3, Vec3); 6] = [
            ("pack:5091", 20.0, false, true, [0.001884, 0.831026, 0.865456], [-0.142166, 1.466606, 1.058770], [0.104342, 0.165378, 0.958480], [-0.415195, 0.974505, 0.869417], [-0.289361, 0.111200, 1.007375]),
            ("pack:5091", 50.0, false, true, [0.050434, 1.007327, 2.303607], [-0.165285, 1.588738, 2.434157], [-0.092998, 0.702490, 2.063264], [-0.277817, 1.161881, 2.470944], [-0.244401, 0.748555, 2.117773]),
            ("pack:5091", 50.0, true, true, [-0.050433, 1.007327, 2.303607], [0.165285, 1.588738, 2.434157], [0.302897, 0.597724, 2.422967], [0.266686, 1.488801, 2.829927], [0.244400, 0.748556, 2.117773]),
            ("pack:5098", 71.0, false, true, [1.219392, 0.828774, 0.947365], [1.094066, 1.312891, 1.374457], [1.310966, 0.195201, 0.846529], [0.582811, 1.109103, 1.134213], [1.632818, 0.150813, 1.088266]),
            ("pack:3017", 100.0, false, true, [2.012824, 0.785162, 2.698848], [2.126534, 1.252124, 3.187974], [1.716548, 0.227841, 2.444205], [1.710118, 0.883919, 3.116782], [1.816022, 0.803360, 3.174678]),
            ("pack:3933", 65.0, false, true, [-0.395128, 0.771074, 2.147963], [-0.415861, 1.435266, 2.207161], [-0.542785, 0.132325, 2.517355], [-0.734072, 0.793624, 2.081288], [-0.718707, 0.741983, 2.390635]),
        ];
        for (key, frame, mirror, root_motion, exp_hips, exp_head, exp_lfoot, exp_rhand, exp_ball) in golden {
            let clip = cat.decode_clip_by_key(key).expect("decode clip");
            let res = solver.evaluate(&clip, frame, AnimPlaybackOptions { mirror, root_motion });
            let check = |label: &str, got: Vec3, exp: Vec3| {
                let err = v_len(v_sub(got, exp));
                assert!(err < 1e-4, "{key} f={frame} m={mirror} {label}: err={err:.6} got={got:?} exp={exp:?}");
            };
            check("hips", res.bone_world_gltf["Character_Hips"].pos, exp_hips);
            check("head", res.bone_world_gltf["Character_Head"].pos, exp_head);
            check("lfoot", res.bone_world_gltf["Character_LeftFoot"].pos, exp_lfoot);
            check("rhand", res.bone_world_gltf["Character_RightHand"].pos, exp_rhand);
            check("ball", res.ball_pos_gltf.expect("ball"), exp_ball);
            let rf = solver.evaluate_render_frame(&clip, frame, AnimPlaybackOptions { mirror, root_motion });
            assert!((f64::from(rf.pelvis_height) - exp_hips[1]).abs() < 1e-4);
            assert!(rf.joint(RenderJoint::LeftToeEnd)[1].is_finite());
        }
        let loco_clip = cat.decode_clip_by_key("loco_male:0:126202-126442").expect("decode loco");
        let loco_res = solver.evaluate(&loco_clip, 120.0, AnimPlaybackOptions::default());
        assert!(v_len(v_sub(loco_res.root_offset_gltf, [-0.601691, 0.0, -8.012148])) < 1e-4);
        let rf = solver.evaluate_render_frame(&loco_clip, 120.0, AnimPlaybackOptions::default());
        assert!(rf.pelvis_height > 0.4 && rf.pelvis_height < 1.4);

        let c5267 = cat.decode_clip_by_key("pack:5267").expect("decode pack:5267");
        let opts = AnimPlaybackOptions { mirror: false, root_motion: true };
        let q_seek = solver.sample_solo_ball_spin(&c5267, 12.0, opts);
        let _ = solver.sample_solo_ball_spin(&c5267, 120.0, opts);
        let q_again = solver.sample_solo_ball_spin(&c5267, 12.0, opts);
        assert_eq!(q_seek, [0.0, 0.0, 0.0, 1.0], "stationary F0..F12 ball must stay at identity");
        assert_eq!(q_seek, q_again, "solo ball spin must be scrub-history invariant");
        assert_eq!(solver.sample_solo_ball_spin(&loco_clip, 60.0, AnimPlaybackOptions::default()), [0.0, 0.0, 0.0, 1.0]);

        let c5098 = cat.decode_clip_by_key("pack:5098").expect("decode pack:5098");
        let q_mov = solver.sample_solo_ball_spin(&c5098, 60.0, opts);
        let _ = solver.sample_solo_ball_spin(&c5098, 5.0, opts);
        let q_mov_again = solver.sample_solo_ball_spin(&c5098, 60.0, opts);
        assert!((1.0 - q_mov[3].abs()) > 0.1, "moving ball clip must accumulate non-identity spin");
        assert_eq!(q_mov, q_mov_again, "moving ball spin must be scrub-history invariant");

        let c1701 = cat.decode_clip_by_key("pack:1701").expect("decode pack:1701");
        let f131 = solver.evaluate(&c1701, 131.0, opts).ball_pos_gltf.expect("b131");
        let f132 = solver.evaluate(&c1701, 132.0, opts).ball_pos_gltf.expect("b132");
        let (dx, dz) = (f132[0] - f131[0], f132[2] - f131[2]);
        let horiz = dx.hypot(dz);
        let half_ang = (horiz / BALL_RADIUS) * 0.72 * 0.5;
        let q131 = solver.sample_solo_ball_spin(&c1701, 131.0, opts);
        let q131_5 = solver.sample_solo_ball_spin(&c1701, 131.5, opts);
        let exp = q_norm(q_mul(
            q_from_axis_angle([dz / horiz, 0.0, -dx / horiz], half_ang),
            [f64::from(q131[0]), f64::from(q131[1]), f64::from(q131[2]), f64::from(q131[3])],
        ));
        let dot = (f64::from(q131_5[0]) * exp[0] + f64::from(q131_5[1]) * exp[1] + f64::from(q131_5[2]) * exp[2] + f64::from(q131_5[3]) * exp[3]).abs();
        assert!(dot > 0.999, "fast kick half-frame spin must not reverse (dot={dot:.4})");

        let c3973 = cat.decode_clip_by_key("pack:3973").expect("decode pack:3973");
        let c_frame = c3973.genuine_contacts().next().expect("contact").frame as f64;
        let r0 = solver.evaluate_render_frame(&c3973, c_frame, opts).contact_world_xz.expect("r0");
        let r12 = solver.evaluate_render_frame(&c3973, c_frame + 12.0, opts).contact_world_xz.expect("r12");
        assert!((r0[0] - r12[0]).hypot(r0[1] - r12[1]) < 1e-4, "solo ripple XZ must stay pinned at impact");

        for id in [2578, 4450, 1769, 1785, 2771, 3900, 3537, 5481, 2981, 3162, 5364, 3054, 3507, 3550, 5272, 5280] {
            let clip = cat.decode_clip_by_key(&format!("pack:{id}")).expect("decode clip");
            let sol = if clip.rig_gender == AnimGender::Female {
                SianimPoseSolver::new(cat.skeleton(AnimGender::Female).expect("f skel").clone())
            } else {
                SianimPoseSolver::new(cat.skeleton(AnimGender::Male).expect("m skel").clone())
            };
            assert!(sol.evaluate(&clip, 20.0, opts).ball_pos_gltf.is_some(), "pack:{id} must render ball");
        }
        for id in [2404, 5733, 5781, 855, 856, 857] {
            let m = cat.clip_meta(&format!("pack:{id}")).expect("meta");
            assert_eq!(m.category, crate::sianim::AnimCategoryId::Other, "pack:{id} must be Other");
            assert!(!m.is_hidden, "pack:{id} must not be Hidden");
        }
        let f_solver = SianimPoseSolver::new(cat.skeleton(AnimGender::Female).expect("f skel").clone());
        let c1726 = cat.decode_clip_by_key("pack:1726").expect("pack:1726");
        assert_eq!(f_solver.sample_solo_ball_spin(&c1726, 61.5, opts), [0.0, 0.0, 0.0, 1.0]);
        assert_eq!(f_solver.sample_solo_ball_spin(&c1726, 62.0, opts), [0.0, 0.0, 0.0, 1.0]);
        assert!((1.0 - f_solver.sample_solo_ball_spin(&c1726, 63.0, opts)[3].abs()) > 1e-4);

        let c4716 = cat.decode_clip_by_key("pack:4716").expect("pack:4716");
        let rm_off = AnimPlaybackOptions { mirror: false, root_motion: false };
        let r160 = solver.evaluate_render_frame(&c4716, 160.0, rm_off).contact_world_xz.expect("r160");
        let r170 = solver.evaluate_render_frame(&c4716, 170.0, rm_off).contact_world_xz.expect("r170");
        assert!((r160[0] - r170[0]).hypot(r160[1] - r170[1]) < 1e-4, "root_motion=false ripple drifted");

        for id in [3162, 2981, 2515] {
            let clip = cat.decode_clip_by_key(&format!("pack:{id}")).expect("hand hold clip");
            let sol = if clip.rig_gender == AnimGender::Female { &f_solver } else { &solver };
            let mut prev: Option<[f64; 3]> = None;
            for f in 0..=clip.total_frames {
                let bp = sol.evaluate(&clip, f64::from(f), opts).ball_pos_gltf.expect("ball");
                if let Some(p) = prev {
                    assert!(v_len(v_sub(bp, p)) < 0.25, "pack:{id} F{f} teleported");
                }
                prev = Some(bp);
            }
        }
        let c3552 = cat.decode_clip_by_key("pack:3552").expect("pack:3552");
        assert!(solver.evaluate(&c3552, 20.0, opts).ball_pos_gltf.is_none(), "off-ball pack:3552 must have no ball");

        for id in [5750, 5751] {
            let m = cat.clip_meta(&format!("pack:{id}")).expect("ref meta");
            assert!(m.label_en.contains("Referee Signal"), "pack:{id} label={}", m.label_en);
        }
        for id in [737, 738, 479, 480, 878] {
            let m = cat.clip_meta(&format!("pack:{id}")).expect("non-signal meta");
            assert!(!m.label_en.contains("Referee Signal"), "pack:{id} mislabeled={}", m.label_en);
        }
        for id in [417, 2412] {
            assert!(!cat.clip_meta(&format!("pack:{id}")).unwrap().label_en.contains("Hold Up"));
        }
        for id in [186, 293] {
            assert!(!cat.clip_meta(&format!("pack:{id}")).unwrap().label_en.contains("Turn on Ball"));
        }
    }
}
