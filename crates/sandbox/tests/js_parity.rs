//! Golden JS-vs-Rust parity tests verifying `fm27_sandbox::sim` against
//! deterministic vectors extracted from `fm27-kit-preview/server/sandbox_engine.mjs`.

use fm27_sandbox::patch::SianimPatchConfig;
use fm27_sandbox::sim::{
    DefenderProfileKind, DefenderRole, DefenderSlot, DuelRequest, GateStatus,
    Pcg32, PlayerEvalInput, SandboxEngine, SandboxHeroEvalTarget, SimRequest,
    compute_multi_defender_pressure, count_opps_in_cone, player_preset_by_id,
    resolve_player_state, scenario_preset_by_id,
};
use fm27_tuner_core::hero_mode::{HeroConfig, HeroMode, HeroPresetKind};
use fm27_tuner_core::{BuiltinPreset, Lang, LeverConfig, MatchScope, MixTerm, RemapRule, StarFlairMode};

const GOLDEN_U32: [u32; 100] = [
    355248013, 41705475, 3406281715, 4186697710, 483882979, 2766312848, 1713261421, 154902030, 3085534493, 3877580365,
    3182600305, 1184322546, 3558431556, 2371563018, 3880369990, 1936767772, 3115131384, 3484230112, 2218764578, 4050342750,
    2347163720, 3716035715, 3510028266, 2022094614, 3736064035, 2775510717, 1151205162, 816378163, 1605693679, 244073593,
    455288487, 2877266143, 306330552, 3161013302, 1781805217, 1403958414, 3501229167, 129174977, 1034567694, 3997652227,
    3419431189, 1799629074, 2719710194, 2705944630, 3685383500, 4001647129, 306320543, 2608800537, 330651466, 3670785447,
    1852789164, 3140282200, 2752203897, 1386311776, 2189495017, 3127032067, 560712530, 209224093, 1483652719, 3845770805,
    737578223, 717895578, 614244829, 2552483349, 1090169701, 3816997454, 895707205, 3538124932, 2437635107, 1968962396,
    4022725338, 1965719667, 1436730512, 2926927245, 4129906274, 3764823888, 3698314635, 647579846, 204791295, 3915005980,
    4178460746, 1302212306, 823422164, 2245367261, 645003266, 17010689, 2526454406, 137621565, 3509776525, 2861522248,
    4107129836, 1033860565, 3922399141, 53728641, 653642738, 3873642661, 3249837479, 739662971, 2398397536, 800307234,
];

const GOLDEN_BOUND: [(u32, u32); 100] = [
    (1, 0), (2, 0), (3, 2), (6, 5), (10, 1), (25, 16), (30, 11), (50, 1), (65, 46), (85, 76),
    (90, 66), (100, 27), (256, 212), (1000, 552), (100000, 90346), (1, 0), (2, 1), (3, 2), (6, 3), (10, 9),
    (25, 13), (30, 25), (50, 40), (65, 30), (85, 73), (90, 58), (100, 26), (256, 48), (1000, 373), (100000, 5682),
    (1, 0), (2, 1), (3, 0), (6, 4), (10, 4), (25, 8), (30, 24), (50, 1), (65, 15), (85, 79),
    (90, 71), (100, 41), (256, 162), (1000, 630), (100000, 85807), (1, 0), (2, 0), (3, 1), (6, 0), (10, 8),
    (25, 10), (30, 21), (50, 32), (65, 20), (85, 43), (90, 65), (100, 13), (256, 12), (1000, 345), (100000, 89541),
    (1, 0), (2, 0), (3, 0), (6, 3), (10, 2), (25, 22), (30, 6), (50, 41), (65, 36), (85, 38),
    (90, 84), (100, 45), (256, 85), (1000, 681), (100000, 96156), (1, 0), (2, 1), (3, 0), (6, 0), (10, 9),
    (25, 24), (30, 9), (50, 9), (65, 33), (85, 12), (90, 0), (100, 58), (256, 8), (1000, 817), (100000, 66625),
    (1, 0), (2, 0), (3, 2), (6, 0), (10, 1), (25, 22), (30, 22), (50, 8), (65, 36), (85, 15),
];

fn make_opp(id: &str, dist_m: f64, angle_deg: f64) -> DefenderSlot {
    DefenderSlot {
        id: id.into(),
        label: id.into(),
        angle_deg,
        dist_m,
        closing_speed: 3.0,
        role: DefenderRole::Front,
        profile: DefenderProfileKind::Average,
        approach_delay_sec: None,
    }
}

#[test]
fn pcg32_first_100_u32_and_bound_match_js_golden() {
    let mut r_u32 = Pcg32::default();
    for (idx, &expected) in GOLDEN_U32.iter().enumerate() {
        let got = r_u32.next_u32();
        assert_eq!(got, expected, "pcg32 next_u32 mismatch at step {idx}");
    }
    let mut r_bnd = Pcg32::default();
    for (idx, &(n, expected)) in GOLDEN_BOUND.iter().enumerate() {
        let got = r_bnd.bound(n);
        assert_eq!(got, expected, "pcg32 bound({n}) mismatch at step {idx}");
    }
    assert_eq!(r_bnd.bound(0), 0);
}

#[test]
fn cone_widening_and_all_8_scenario_pressures_match_js_golden() {
    let opps = vec![
        make_opp("a", 0.5, 55.0),
        make_opp("b", 1.0, 52.0),
        make_opp("c", 1.5, 48.0),
        make_opp("d", 1.9, 46.0),
        make_opp("e", 2.0, 46.0),
        make_opp("f", 2.5, 14.0),
        make_opp("g", 3.5, -19.0),
        make_opp("h", 5.0, 45.0),
        make_opp("i", 9.5, -45.0),
        make_opp("j", 12.0, 0.0),
    ];
    let cone_cases: [(&str, f64, f64, i32, Option<&str>, f64, usize); 9] = [
        ("widen_45_2m", 0.0, 2.0, -1, None, 45.0, 3),
        ("widen_15_2m", 0.0, 2.0, -1, None, 15.0, 0),
        ("widen_20_4.5m", 0.0, 4.5, -1, None, 20.0, 2),
        ("default_neg_half", 0.0, 5.0, -1, None, -1.0, 2),
        ("range_10m_45", 0.0, 10.0, -1, None, 45.0, 7),
        ("range_20m_45", 0.0, 20.0, -1, None, 45.0, 8),
        ("max_count_0", 0.0, 10.0, 0, None, 45.0, 1),
        ("exclude_a", 0.0, 2.0, -1, Some("a"), 45.0, 2),
        ("heading_50_15", 50.0, 2.0, -1, None, 15.0, 5),
    ];
    for (name, hdg, rng, max_c, excl, half, expected) in cone_cases {
        let got = count_opps_in_cone(&opps, hdg, rng, max_c, excl, half);
        assert_eq!(got, expected, "cone case {name}");
    }
    let edge_opps = vec![make_opp("x", 0.2, 59.0), make_opp("y", 0.2, 60.0)];
    assert_eq!(count_opps_in_cone(&edge_opps, 0.0, 2.0, -1, None, 45.0), 0);

    let golden_scenarios: [(&str, i32, i32, i32, usize, usize, usize, usize, f64, bool, bool, usize, usize, usize); 8] = [
        ("1v1_front", 80, 97, 30, 1, 1, 0, 1, 1.2, true, false, 2, 1, 1),
        ("1v1_rear_chase", 94, 99, 20, 1, 0, 1, 1, 1.05, false, false, 5, 0, 0),
        ("1v1_wing_cut", 66, 93, 28, 1, 1, 0, 1, 1.4, false, false, 5, 0, 0),
        ("1v2_front_rear", 138, 195, 50, 2, 1, 1, 2, 1.1, false, false, 3, 1, 1),
        ("1v3_danger_pocket", 174, 287, 76, 3, 2, 1, 3, 1.15, true, false, 2, 1, 1),
        ("rabona_cross", 44, 85, 22, 1, 1, 0, 1, 1.9, false, false, 3, 1, 1),
        ("overhead_shot", 51, 88, 24, 1, 1, 0, 1, 1.7, false, false, 5, 0, 0),
        ("trivela_pass", 40, 80, 19, 1, 1, 0, 1, 2.2, false, false, 4, 0, 0),
    ];
    for (id, cp, raw_s, cdp, wr, fw, rc, ct, nd, nv, alb, ol, c10, c20) in golden_scenarios {
        let sc = scenario_preset_by_id(id, Lang::En).scenario;
        assert_eq!(sc.preset_id, id);
        let p = compute_multi_defender_pressure(&sc.defenders, sc.exit_angle_deg, sc.danger_zone);
        assert_eq!(
            (p.crowd_pressure, p.raw_pressure_sum, p.close_dir_pressure, p.opps_within_radius,
             p.opps_in_front_wedge, p.rear_chasers, p.close_tacklers, p.narrow_veto_primary,
             p.all_lanes_blocked, p.open_lanes, p.cone_opps_10m, p.cone_opps_20m),
            (cp, raw_s, cdp, wr, fw, rc, ct, nv, alb, ol, c10, c20),
            "scenario pressure mismatch for {id}"
        );
        assert!((p.nearest_dist - nd).abs() < 1e-6, "nearest_dist for {id}");
    }
}

struct GoldenPlayerRow {
    id: &'static str,
    mode: &'static str,
    star_applied: bool,
    hero_applied: bool,
    tier: &'static str,
    raw_flair: i32,
    van_eff_flair: i32,
    eff_flair: i32,
    effs: [i32; 11],
    avg_tech: i32,
    press_cap: i32,
    rare_elig: bool,
    rare_denom: u32,
    ppm: u64,
    hero_band: [i32; 4],
    salt_prob: f64,
}

fn golden_player_rows() -> Vec<GoldenPlayerRow> {
    macro_rules! row {
        ($id:expr, $m:expr, $sa:expr, $ha:expr, $t:expr, $rf:expr, $vf:expr, $ef:expr,
         $ed:expr, $et:expr, $eft:expr, $edec:expr, $ev:expr, $ep:expr, $ec:expr,
         $eb:expr, $ea:expr, $epc:expr, $es:expr, $at:expr, $pc:expr, $re:expr, $rd:expr,
         $ppm:expr, $hmin:expr, $hmax:expr, $hd:expr, $hft:expr, $sp:expr) => {
            GoldenPlayerRow {
                id: $id, mode: $m, star_applied: $sa, hero_applied: $ha, tier: $t,
                raw_flair: $rf, van_eff_flair: $vf, eff_flair: $ef,
                effs: [$ed, $et, $eft, $edec, $ev, $ep, $ec, $eb, $ea, $epc, $es],
                avg_tech: $at, press_cap: $pc, rare_elig: $re, rare_denom: $rd, ppm: $ppm,
                hero_band: [$hmin, $hmax, $hd, $hft], salt_prob: $sp,
            }
        };
    }
    vec![
        row!("low_ability_hero", "van", false, false, "none", 20, 18, 18, 26, 26, 26, 28, 27, 31, 27, 23, 23, 25, 24, 27, 42, false, 0, 0x0, 0, 0, 0, 0, 0.0),
        row!("low_ability_hero", "bal", false, false, "none", 20, 18, 18, 12, 11, 11, 20, 16, 17, 17, 23, 23, 26, 24, 15, 9, false, 0, 0x0, 0, 0, 0, 0, 0.0),
        row!("low_ability_hero", "hero_show", false, true, "HERO", 98, 18, 50, 26, 26, 26, 28, 27, 31, 27, 23, 23, 25, 24, 27, 42, true, 3, 0x800000000, 85, 100, 25, 6, 0.0),
        row!("low_ability_hero", "hero_over_z", false, true, "HERO", 98, 18, 50, 26, 26, 26, 28, 27, 31, 27, 23, 23, 25, 24, 27, 42, true, 3, 0x400808804000, 100, 105, 30, 6, 0.85),
        row!("avg", "van", false, false, "none", 50, 26, 26, 35, 35, 35, 33, 33, 37, 34, 30, 30, 32, 31, 34, 77, false, 0, 0x0, 0, 0, 0, 0, 0.0),
        row!("avg", "bal", false, false, "none", 50, 26, 26, 25, 25, 25, 27, 26, 27, 27, 30, 30, 32, 31, 26, 38, false, 0, 0x0, 0, 0, 0, 0, 0.0),
        row!("avg", "star_vc", false, false, "none", 50, 26, 26, 35, 35, 35, 33, 33, 37, 34, 30, 30, 32, 31, 34, 77, false, 0, 0x0, 0, 0, 0, 0, 0.0),
        row!("winger", "van", false, false, "none", 80, 38, 38, 44, 43, 43, 37, 40, 41, 40, 39, 41, 41, 40, 41, 128, true, 10, 0x8000008000000, 0, 0, 0, 0, 0.0),
        row!("winger", "bal", false, false, "none", 80, 38, 38, 40, 38, 37, 32, 35, 36, 35, 39, 41, 40, 40, 36, 90, true, 10, 0x8000008000000, 0, 0, 0, 0, 0.0),
        row!("winger", "star_vc", true, false, "T1", 80, 38, 38, 44, 43, 43, 37, 40, 41, 40, 39, 41, 41, 40, 41, 128, true, 10, 0x8000008000000, 0, 0, 0, 0, 0.0),
        row!("winger", "star_bc", true, false, "T1", 80, 38, 45, 44, 43, 43, 37, 40, 41, 40, 39, 41, 41, 40, 41, 128, true, 10, 0x8000008000000, 0, 0, 0, 0, 0.0),
        row!("elite_dribbler", "van", false, false, "none", 85, 40, 40, 47, 44, 46, 41, 43, 44, 43, 41, 43, 43, 42, 43, 145, true, 10, 0x8000000, 0, 0, 0, 0, 0.0),
        row!("elite_dribbler", "bal", false, false, "none", 85, 40, 40, 43, 40, 42, 37, 40, 40, 40, 41, 43, 41, 42, 40, 120, true, 10, 0x8000000, 0, 0, 0, 0, 0.0),
        row!("elite_dribbler", "star_vc", true, false, "T2", 88, 40, 50, 47, 44, 46, 41, 43, 44, 43, 41, 43, 43, 42, 43, 145, true, 6, 0x808004000, 0, 0, 0, 0, 0.0),
        row!("elite_dribbler", "star_bc", true, false, "T2", 88, 40, 65, 47, 44, 46, 41, 43, 44, 43, 41, 43, 43, 42, 43, 145, true, 6, 0x808004000, 0, 0, 0, 0, 0.0),
        row!("fenomeno", "van", false, false, "none", 95, 44, 44, 50, 49, 47, 43, 43, 43, 47, 46, 48, 50, 48, 45, 164, true, 6, 0x8400008000000, 0, 0, 0, 0, 0.0),
        row!("fenomeno", "bal", false, false, "none", 95, 44, 44, 49, 48, 46, 40, 40, 40, 44, 46, 48, 47, 48, 43, 145, true, 6, 0x8400008000000, 0, 0, 0, 0, 0.0),
        row!("fenomeno", "star_vc", true, false, "T3", 98, 44, 50, 50, 49, 47, 43, 43, 43, 47, 46, 48, 50, 48, 45, 164, true, 3, 0x8400808804000, 0, 0, 0, 0, 0.0),
        row!("fenomeno", "star_bc", true, false, "T3", 98, 44, 90, 50, 49, 47, 43, 43, 43, 47, 46, 48, 50, 48, 45, 164, true, 3, 0x8400808804000, 0, 0, 0, 0, 0.0),
        row!("superstar", "van", false, false, "none", 100, 50, 50, 49, 49, 49, 43, 47, 47, 47, 43, 48, 43, 43, 47, 184, true, 3, 0x800804000, 0, 0, 0, 0, 0.0),
        row!("superstar", "bal", false, false, "none", 100, 50, 50, 47, 48, 47, 40, 45, 46, 44, 43, 48, 41, 43, 45, 164, true, 3, 0x800804000, 0, 0, 0, 0, 0.0),
        row!("superstar", "star_vc", true, false, "T3", 100, 50, 50, 49, 49, 49, 43, 47, 47, 47, 43, 48, 43, 43, 47, 184, true, 3, 0x800804000, 0, 0, 0, 0, 0.0),
        row!("superstar", "star_bc", true, false, "T3", 100, 50, 90, 49, 49, 49, 43, 47, 47, 47, 43, 48, 43, 43, 47, 184, true, 3, 0x800804000, 0, 0, 0, 0, 0.0),
        row!("superstar", "bal_star_bc", true, false, "T3", 100, 50, 90, 47, 48, 47, 40, 45, 46, 44, 43, 48, 41, 43, 45, 164, true, 3, 0x800804000, 0, 0, 0, 0, 0.0),
        row!("superstar", "hero_show", false, true, "HERO", 100, 50, 50, 49, 49, 49, 43, 47, 47, 47, 43, 48, 43, 43, 47, 184, true, 3, 0x800804000, 85, 100, 25, 6, 0.0),
        row!("gk_sweeper", "van", false, false, "none", 90, 41, 41, 41, 47, 46, 43, 43, 46, 45, 41, 41, 34, 38, 45, 164, true, 6, 0x0, 0, 0, 0, 0, 0.0),
        row!("gk_sweeper", "bal", false, false, "none", 90, 41, 41, 38, 45, 43, 40, 41, 43, 42, 41, 41, 34, 38, 42, 136, true, 6, 0x0, 0, 0, 0, 0, 0.0),
        row!("gk_sweeper", "star_bc", false, false, "none", 90, 41, 41, 41, 47, 46, 43, 43, 46, 45, 41, 41, 34, 38, 45, 164, true, 6, 0x0, 0, 0, 0, 0, 0.0),
        row!("gk_sweeper", "hero_show", false, false, "none", 90, 41, 41, 41, 47, 46, 43, 43, 46, 45, 41, 41, 34, 38, 45, 164, true, 6, 0x0, 0, 0, 0, 0, 0.0),
    ]
}

/// Frozen historical curve fixture matching the archived JS Studio golden rows below.
const LEGACY_JS_GOLDEN_CURVE_FIXTURE: &str = "\
mix 15 15 0.8\nmix 15 38 0.15\nmix 15 25 0.05\nremap 15 1.65 -65.0 -60 100\n\
mix 16 16 0.65\nmix 16 38 0.2\nmix 16 57 0.1\nmix 16 41 0.05\nremap 16 1.65 -65.0 -60 100\n\
mix 17 17 0.7\nmix 17 67 0.15\nmix 17 38 0.1\nmix 17 32 0.05\nremap 17 1.65 -65.0 -60 100\n\
remap 18 1.65 -65.0 -60 100\n\
mix 19 19 0.75\nmix 19 38 0.15\nmix 19 17 0.1\nremap 19 1.65 -65.0 -60 100\n\
mix 22 22 0.75\nmix 22 38 0.15\nmix 22 25 0.1\nremap 22 1.65 -65.0 -60 100\n\
remap 24 1.65 -65.0 -60 100\n\
mix 37 37 0.75\nmix 37 38 0.15\nmix 37 67 0.1\nremap 37 1.65 -65.0 -60 100\n\
remap 38 1.65 -65.0 -60 100\n\
mix 25 25 0.55\nmix 25 22 0.3\nmix 25 38 0.1\nmix 25 33 0.05\nremap 25 1.45 -45.0 -40 100\n\
mix 67 67 0.85\nmix 67 33 0.1\nmix 67 38 0.05\nremap 67 1.45 -45.0 -40 100\n\
remap 20 1.35 -35.0 -30 100\nremap 21 1.35 -35.0 -30 100\n\
mix 32 32 0.55\nmix 32 35 0.15\nmix 32 20 0.15\nmix 32 24 0.1\nmix 32 33 0.05\nremap 32 1.35 -35.0 -30 100\n\
remap 33 1.35 -35.0 -30 100\nremap 35 1.35 -35.0 -30 100\n\
mix 68 68 0.75\nmix 68 35 0.15\nmix 68 20 0.1\nremap 68 1.35 -35.0 -30 100\n\
mix 43 43 0.65\nmix 43 44 0.2\nmix 43 35 0.15\n\
mix 52 52 0.75\nmix 52 44 0.25\n\
remap 49 0.85 9.0 1 100\nremap 53 0.85 9.0 1 100\n\
mix 54 54 0.75\nmix 54 18 0.15\nmix 54 58 0.1\nremap 54 1.0 0.0 1 100\n";

#[test]
fn resolve_player_state_matches_js_golden_across_presets_curves_star_and_hero() {
    let van_levers = LeverConfig::from_preset(BuiltinPreset::VanillaOff);
    let bal_levers = LeverConfig::parse_strict(LEGACY_JS_GOLDEN_CURVE_FIXTURE).unwrap();
    let mut vc_levers = van_levers.clone();
    vc_levers.star_flair.mode = StarFlairMode::VanillaCap;
    let mut bc_levers = van_levers.clone();
    bc_levers.star_flair.mode = StarFlairMode::BeyondCap;
    let mut bal_bc_levers = bal_levers.clone();
    bal_bc_levers.star_flair.mode = StarFlairMode::BeyondCap;
    let hero_on = HeroConfig { mode: HeroMode::On, ..HeroConfig::default() };
    let no_hero = SandboxHeroEvalTarget::default();
    let show_target = SandboxHeroEvalTarget {
        apply_to_sandbox_player: true,
        fallback_preset: HeroPresetKind::Showman,
        ..Default::default()
    };
    let over_zone_target = SandboxHeroEvalTarget {
        apply_to_sandbox_player: true,
        fallback_preset: HeroPresetKind::Overload,
        zone_preview_active: true,
        ..Default::default()
    };

    for exp in golden_player_rows() {
        let profile = player_preset_by_id(exp.id, Lang::En).profile;
        let (levers, hero, target) = match exp.mode {
            "van" => (&van_levers, None, &no_hero),
            "bal" => (&bal_levers, None, &no_hero),
            "star_vc" => (&vc_levers, None, &no_hero),
            "star_bc" => (&bc_levers, None, &no_hero),
            "bal_star_bc" => (&bal_bc_levers, None, &no_hero),
            "hero_show" => (&van_levers, Some(&hero_on), &show_target),
            "hero_over_z" => (&van_levers, Some(&hero_on), &over_zone_target),
            other => panic!("unexpected mode {other}"),
        };
        let got = resolve_player_state(&PlayerEvalInput {
            profile: &profile, levers, hero, hero_target: target, is_watched_match: true,
        });
        let got_effs = [
            got.eff_drib, got.eff_tech, got.eff_ft, got.eff_dec, got.eff_vis,
            got.eff_pass, got.eff_comp, got.eff_bal, got.eff_agi, got.eff_pace, got.eff_str,
        ];
        assert_eq!(got.star_gate_applied, exp.star_applied, "{} {}", exp.id, exp.mode);
        assert_eq!(got.hero_mode_applied, exp.hero_applied, "{} {}", exp.id, exp.mode);
        assert_eq!(got.matched_tier_tag(), exp.tier, "{} {}", exp.id, exp.mode);
        assert_eq!(got.raw_flair, exp.raw_flair, "{} {}", exp.id, exp.mode);
        assert_eq!(got.vanilla_eff_flair, exp.van_eff_flair, "{} {}", exp.id, exp.mode);
        assert_eq!(got.eff_flair, exp.eff_flair, "{} {}", exp.id, exp.mode);
        assert_eq!(got_effs, exp.effs, "eff attrs {} {}", exp.id, exp.mode);
        assert_eq!(got.avg_tech, exp.avg_tech, "{} {}", exp.id, exp.mode);
        assert_eq!(got.press_cap, exp.press_cap, "{} {}", exp.id, exp.mode);
        assert_eq!(got.rare_eligible, exp.rare_elig, "{} {}", exp.id, exp.mode);
        assert_eq!(got.rare_denom, exp.rare_denom, "{} {}", exp.id, exp.mode);
        assert_eq!(got.ppm, exp.ppm, "ppm {} {}", exp.id, exp.mode);
        assert_eq!(
            [got.hero_flair_min, got.hero_flair_max, got.hero_drib_floor, got.hero_ft_floor],
            exp.hero_band,
            "hero band {} {}", exp.id, exp.mode
        );
        assert!((got.hero_salt_lock_prob - exp.salt_prob).abs() < 1e-6, "salt prob {} {}", exp.id, exp.mode);
    }
}

#[test]
fn custom_lever_config_shifts_eff_attrs_respects_scope_and_triggers_divergence() {
    let profile = player_preset_by_id("winger", Lang::En).profile;
    let scenario = scenario_preset_by_id("1v1_front", Lang::En).scenario;
    let van_levers = LeverConfig::from_preset(BuiltinPreset::VanillaOff);
    let bal_levers = LeverConfig::from_preset(BuiltinPreset::Realism);
    let mut custom = van_levers.clone();
    custom.scope = MatchScope::WatchedOnly;
    {
        let ch_drib = custom.ensure_channel(16);
        ch_drib.mixes = vec![MixTerm { src: 16, weight: 0.5 }, MixTerm { src: 38, weight: 0.5 }];
        ch_drib.remap = Some(RemapRule { a: 2.4, b: -140.0, lo: -80, hi: 100 });
        let ch_tech = custom.ensure_channel(38);
        ch_tech.remap = Some(RemapRule { a: 2.2, b: -120.0, lo: -80, hi: 100 });
    }
    let no_hero = SandboxHeroEvalTarget::default();
    let van_s = resolve_player_state(&PlayerEvalInput {
        profile: &profile, levers: &van_levers, hero: None, hero_target: &no_hero, is_watched_match: true,
    });
    let bal_s = resolve_player_state(&PlayerEvalInput {
        profile: &profile, levers: &bal_levers, hero: None, hero_target: &no_hero, is_watched_match: true,
    });
    let cus_s = resolve_player_state(&PlayerEvalInput {
        profile: &profile, levers: &custom, hero: None, hero_target: &no_hero, is_watched_match: true,
    });
    let skipped_s = resolve_player_state(&PlayerEvalInput {
        profile: &profile, levers: &custom, hero: None, hero_target: &no_hero, is_watched_match: false,
    });
    assert!(cus_s.remap_applied && cus_s.levers_mutated_any);
    assert_ne!(cus_s.eff_drib, van_s.eff_drib);
    assert_ne!(cus_s.eff_drib, bal_s.eff_drib);
    assert_ne!(cus_s.eff_tech, van_s.eff_tech);
    assert_ne!(cus_s.eff_tech, bal_s.eff_tech);
    assert!(skipped_s.remap_skipped_by_scope);
    assert_eq!(skipped_s.eff_drib, van_s.eff_drib);

    let engine = SandboxEngine::new_synthetic();
    let patch = SianimPatchConfig::default();
    let sim = engine.run_simulation(&SimRequest {
        profile: &profile, scenario: &scenario, tuned_levers: &custom, tuned_hero: None,
        hero_target: &no_hero, patch_cfg: &patch, is_watched_match: true, trials: 1000, lang: Lang::En,
    });
    assert!(sim.single_duel_divergence_pct > 1.0, "expected measurable divergence, got {}", sim.single_duel_divergence_pct);
    let duel = engine.find_divergent_duel(&DuelRequest {
        profile: &profile, scenario: &scenario, tuned_levers: &custom, tuned_hero: None,
        hero_target: &no_hero, patch_cfg: &patch, is_watched_match: true, lang: Lang::En,
    }, 100, 256);
    assert!(duel.divergent);
    assert_eq!(duel.gate_chain.first_divergent_gate, Some(1));
}

#[test]
fn divergence_gate_chain_pins_first_gate_and_returns_none_when_identical() {
    let engine = SandboxEngine::new_synthetic();
    let profile = player_preset_by_id("superstar", Lang::En).profile;
    let scenario = scenario_preset_by_id("1v1_wing_cut", Lang::En).scenario;
    let van_levers = LeverConfig::from_preset(BuiltinPreset::VanillaOff);
    let no_hero = SandboxHeroEvalTarget::default();
    let empty_patch = SianimPatchConfig::default();

    for lang in Lang::ALL {
        let eq_duel = engine.generate_duel(&DuelRequest {
            profile: &profile, scenario: &scenario, tuned_levers: &van_levers, tuned_hero: None,
            hero_target: &no_hero, patch_cfg: &empty_patch, is_watched_match: true, lang,
        }, 77);
        assert!(!eq_duel.divergent);
        assert_eq!(eq_duel.gate_chain.first_divergent_gate, None);
        assert!(eq_duel.gate_chain.gates.iter().all(|g| g.status == GateStatus::Match));
        assert!(!eq_duel.gate_chain.summary.trim().is_empty());
    }

    let mut schema_only = SianimPatchConfig::default();
    schema_only.rare.fallback_cost_threshold = Some(9999.0);
    schema_only.enabled_hidden_ids.extend([5098, 5099, 5170, 5171, 5130]);
    let g4_duel = engine.find_divergent_duel(&DuelRequest {
        profile: &profile, scenario: &scenario, tuned_levers: &van_levers, tuned_hero: None,
        hero_target: &no_hero, patch_cfg: &schema_only, is_watched_match: true, lang: Lang::En,
    }, 1, 512);
    assert!(g4_duel.divergent, "schema threshold + hidden clips should produce Gate 4 divergence");
    assert_eq!(g4_duel.gate_chain.first_divergent_gate, Some(4));
    assert_eq!(g4_duel.gate_chain.gates[3].status, GateStatus::FirstDivergence);
    assert!(g4_duel.gate_chain.gates[..3].iter().all(|g| g.status == GateStatus::Match));

    let mut bc_levers = van_levers.clone();
    bc_levers.star_flair.mode = StarFlairMode::BeyondCap;
    let g1_duel = engine.find_divergent_duel(&DuelRequest {
        profile: &profile, scenario: &scenario, tuned_levers: &bc_levers, tuned_hero: None,
        hero_target: &no_hero, patch_cfg: &empty_patch, is_watched_match: true, lang: Lang::ZhTw,
    }, 1, 256);
    assert!(g1_duel.divergent);
    assert_eq!(g1_duel.gate_chain.first_divergent_gate, Some(1));
    assert_eq!(g1_duel.gate_chain.gates[0].status, GateStatus::FirstDivergence);
}

#[test]
fn rayon_10k_simulation_is_deterministic_finite_and_sums_cleanly() {
    let engine = SandboxEngine::new_synthetic();
    let profile = player_preset_by_id("fenomeno", Lang::En).profile;
    let scenario = scenario_preset_by_id("1v2_front_rear", Lang::En).scenario;
    let mut levers = LeverConfig::from_preset(BuiltinPreset::Realism);
    levers.star_flair.mode = StarFlairMode::BeyondCap;
    let no_hero = SandboxHeroEvalTarget::default();
    let mut patch = SianimPatchConfig::default();
    patch.rare.fallback_cost_threshold = Some(9999.0);
    patch.enabled_hidden_ids.extend([5098, 5099]);

    let req = SimRequest {
        profile: &profile, scenario: &scenario, tuned_levers: &levers, tuned_hero: None,
        hero_target: &no_hero, patch_cfg: &patch, is_watched_match: true, trials: 10_000, lang: Lang::En,
    };
    let a = engine.run_simulation(&req);
    let b = engine.run_simulation(&req);
    assert_eq!(a.trials, 10_000);
    assert_eq!(a.vanilla, b.vanilla, "rayon 10k vanilla stats must be deterministic");
    assert_eq!(a.tuned, b.tuned, "rayon 10k tuned stats must be deterministic");
    assert_eq!(a.single_duel_divergence_pct, b.single_duel_divergence_pct);
    assert_eq!(a.tier_comparison, b.tier_comparison);
    assert_eq!(a.hero_arena_comparison, b.hero_arena_comparison);

    for (tag, st) in [("vanilla", &a.vanilla), ("tuned", &a.tuned)] {
        let sum = st.rare_pct + st.flair_pct + st.basic_pct + st.special_kick_pct
            + st.hold_up_pct + st.pass_escape_pct + st.dispossessed_pct + st.normal_dribble_pct;
        assert!((99.85..=100.15).contains(&sum), "{tag} bucket sum out of bounds: {sum}");
        for v in [
            st.rare_pct, st.flair_pct, st.basic_pct, st.special_kick_pct, st.hold_up_pct,
            st.pass_escape_pct, st.dispossessed_pct, st.normal_dribble_pct, st.demoted_pct,
            st.rare_demoted_pct, st.defender_slip_pct, st.defender_dummy_pct, st.defender_tackle_pct,
            st.hidden_share_of_rare_pct, st.flair_rolled_mean, st.l707_survival_pct,
            st.l2815_shot_gate_pct, st.lob_coeff_avg_pct,
        ] {
            assert!(v.is_finite() && (0.0..=105.0).contains(&v), "{tag} invalid metric {v}");
        }
    }
    assert!(a.tuned.rare_pct > a.vanilla.rare_pct, "BeyondCap + RARE schema should raise RARE rate");
}
