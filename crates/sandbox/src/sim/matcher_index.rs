//! Motion-Matcher bank indexing from real FM27 `pack.cat` archives via
//! [`AnimCatalog`] + [`SianimPoseSolver`], with calibrated synthetic fallback
//! pools when FM27 `sianim` assets are absent on disk.

use std::collections::{BTreeMap, BTreeSet};

use crate::patch::{
    HIDDEN_PATCH_SPECS, PassSkillTarget, SchemaTier, SianimPatchConfig, SkillFeature, SkillSchema, SkillsLongMode,
    builtin_vanilla_schema, hidden_patch_spec,
};
use crate::pose::{
    BALL_RADIUS, ContactWorldSi, SianimPoseSolver, eval_spline_scalar, eval_spline_vec2,
    native_vel_si, v_scale, v_sub,
};
use crate::sianim::action_pools::{BasePoolSizes, matcher_frame_limit};
use crate::sianim::{
    AnimBankId, AnimCatalog, AnimGender, CatalogLoadStatus, DECODED_SPLINE_SLOTS, DecodedTrack,
    SchemaDef, builtin_vanilla_schema as sianim_builtin_vanilla_schema, decode_spline_track,
    decode_track, parse_slot91_meta, read_record_track_table,
};

pub use super::pcg32::ClipLabels;

use super::matcher_features::{
    ActionSet, CARRY_TO_ROOT_SPEED, EXIT_TO_ROOT_TURN, MatcherEntry, MotionEvent, action_set_config,
    build_action_set, extract_features, mirror_event,
};
use super::pcg32::{Pcg32, angle_diff, round_dec, wrap_pi};

/// Scenario controls inferred from the highest-tier active contact of a clip.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ClipTriggerHint {
    pub action_id: u32,
    pub dribble_speed_mps: f32,
    pub exit_angle_deg: f32,
    pub ball_height_m: f32,
}

impl ClipTriggerHint {
    /// Undo square-root speeds and incoming-ball yaw alignment. Keep slow flair and
    /// rare approaches outside the forced-basic speed/turn gates in `run_skill_motion_match`.
    pub(super) fn from_entry(entry: &MatcherEntry) -> Self {
        let f = &entry.feats;
        let root_speed = (f[10].powi(2) + f[13].powi(2)) * 0.5;
        let mut carry = (root_speed + f[1].powi(2)) * 0.5 / CARRY_TO_ROOT_SPEED;
        // Negate SI angle diff (+SI angle = SI -X = glTF +X = LEFT) to match Stage +exit_angle_deg = RIGHT.
        let mut exit = -angle_diff(f[2], f[4]).to_degrees() / EXIT_TO_ROOT_TURN;
        if entry.action_id >= 5 {
            if carry < 2.5 / 0.6 { exit = exit.clamp(-44.0, 44.0); }
            carry = carry.max(if exit.abs() < 30.0 { 2.6 } else { 1.8 });
        }
        Self {
            action_id: entry.action_id,
            dribble_speed_mps: carry.clamp(1.5, 8.5) as f32,
            exit_angle_deg: exit.clamp(-180.0, 180.0) as f32,
            ball_height_m: f[0].clamp(0.11, 1.80) as f32,
        }
    }
}

/// Pre-indexed 16-D Motion-Matcher bank supporting both real `pack.cat` and synthetic fallback.
pub struct MotionMatcherBank {
    is_synthetic: bool,
    female_scale: f64,
    vanilla_schemas: BTreeMap<u32, SkillSchema>,
    base_entries: BTreeMap<u32, Vec<MatcherEntry>>,
    hidden_entries_by_key: BTreeMap<(u32, u8), Vec<MatcherEntry>>,
    vanilla_sets: BTreeMap<u32, ActionSet>,
}

struct ClipExtractCtx<'a> {
    catalog: &'a AnimCatalog,
    solver_m: Option<&'a SianimPoseSolver>,
    solver_f: Option<&'a SianimPoseSolver>,
    female_scale: f64,
}

fn schema_def_to_skill_schema(def: &SchemaDef) -> SkillSchema {
    SkillSchema {
        fallback_cost_threshold: def.fallback_cost_threshold,
        features: def.features.iter().map(|f| SkillFeature { name: f.name.clone(), weight: f.weight }).collect(),
    }
}

fn build_vanilla_schema_map(catalog: Option<&AnimCatalog>) -> BTreeMap<u32, SkillSchema> {
    let mut map = BTreeMap::new();
    map.insert(4, builtin_vanilla_schema(SchemaTier::Basic));
    map.insert(5, builtin_vanilla_schema(SchemaTier::Flair));
    map.insert(6, builtin_vanilla_schema(SchemaTier::Rare));
    let rare_fallback = map[&6].clone();
    for aid in [1u32, 2, 3] {
        let schema = catalog
            .and_then(|cat| cat.vanilla_schemas().get(&aid))
            .map(schema_def_to_skill_schema)
            .or_else(|| sianim_builtin_vanilla_schema(aid).as_ref().map(schema_def_to_skill_schema))
            .unwrap_or_else(|| rare_fallback.clone());
        map.insert(aid, schema);
    }
    map
}

fn clip_labels_for(catalog: &AnimCatalog, clip_id: usize, base_name: &str) -> ClipLabels {
    if let Some(m) = catalog.clip_meta(&format!("pack:{clip_id}")) {
        ClipLabels::new(&m.label_zh_tw, &m.label_zh_cn, &m.label_en, &m.label_ko, &m.label_ja)
    } else if let Some(sp) = hidden_patch_spec(clip_id as u32) {
        ClipLabels::new(sp.labels.zh_tw, sp.labels.zh_cn, sp.labels.en, sp.labels.ko, sp.labels.ja)
    } else {
        ClipLabels::new(base_name, base_name, base_name, base_name, base_name)
    }
}

fn extract_clip_entries(
    ctx: &ClipExtractCtx<'_>,
    clip_id: usize,
    override_actions: Option<&[u32]>,
    is_hidden_unlock: bool,
) -> Vec<MatcherEntry> {
    let Some(buf) = ctx.catalog.bank_buf(AnimBankId::Pack) else { return Vec::new(); };
    let Some(&rec) = ctx.catalog.bank_records(AnimBankId::Pack).and_then(|r| r.get(clip_id)) else { return Vec::new(); };
    let tracks = read_record_track_table(buf, rec.start, rec.end);
    let Some(t88) = tracks.get(88).and_then(|te| decode_track(buf, rec.start, te)) else { return Vec::new(); };
    if t88.len() < 3 { return Vec::new(); }
    let (Some(frames), Some(raw_act), Some(hashes)) = (t88[0].as_uint(), t88[1].as_uint(), t88[2].as_uint()) else {
        return Vec::new();
    };
    let actions: &[u32] = override_actions.unwrap_or(raw_act);
    let n = frames.len().min(actions.len()).min(hashes.len());
    if n == 0 { return Vec::new(); }

    let meta91 = parse_slot91_meta(buf, rec.start, tracks.get(91));
    let dur = f64::from(meta91.total_frames) / 60.0;
    let solver = if meta91.gender_byte == 1 { ctx.solver_f.or(ctx.solver_m) } else { ctx.solver_m.or(ctx.solver_f) };
    let bk8 = solver.and_then(|s| s.skeleton().bind_keys.get(8)).map(|v| [v.first().copied().unwrap_or(0.0), v.get(1).copied().unwrap_or(0.0)]).unwrap_or([0.0, 0.0]);
    let bk47 = solver.and_then(|s| s.skeleton().bind_keys.get(47)).and_then(|v| v.first().copied()).unwrap_or(0.0);

    let mut decoded = BTreeMap::<usize, DecodedTrack>::new();
    for &slot in &DECODED_SPLINE_SLOTS {
        if let Some(dt) = tracks.get(slot).and_then(|te| decode_spline_track(buf, rec.start, te, slot)) {
            decoded.insert(slot, dt);
        }
    }
    let markers: Vec<u32> = tracks.get(82).and_then(|te| decode_track(buf, rec.start, te))
        .and_then(|ch| ch.first().and_then(|c| c.as_uint().map(|s| s.to_vec()))).unwrap_or_default();
    let v_in_91 = native_vel_si(meta91.ball.in_speed, meta91.ball.in_dir_deg, meta91.ball.in_elev_deg, false);
    let v_out_91 = native_vel_si(meta91.ball.out_speed, meta91.ball.out_dir_deg, meta91.ball.out_elev_deg, false);
    let sample_root = |t_sec: f64| -> [f64; 3] {
        let f = (t_sec * 60.0).clamp(0.0, f64::from(meta91.total_frames));
        let xy = eval_spline_vec2(decoded.get(&8), f, bk8);
        [xy[0], xy[1], eval_spline_scalar(decoded.get(&47), f, bk47, true)]
    };

    let c_pts: Vec<ContactWorldSi> = (0..n).map(|k| {
        solver.map(|s| s.resolve_contact_world_si_for_tracks(&decoded, f64::from(frames[k]), hashes[k]))
            .unwrap_or_else(|| ContactWorldSi { pos: [0.0, 0.35, BALL_RADIUS], side: 1, part: 0, node_name: String::new() })
    }).collect();

    let rel_path = ctx.catalog.pack_clip_path(clip_id).unwrap_or("clip");
    let base_name = rel_path.rsplit('/').next().unwrap_or(rel_path).to_string();
    let labels = clip_labels_for(ctx.catalog, clip_id, &base_name);
    let scale = if meta91.gender_byte == 1 { ctx.female_scale } else { 1.0 };
    let mut out = Vec::with_capacity(n * 2);

    for k in 0..n {
        let aid = actions[k];
        if !(1..=6).contains(&aid) { continue; }
        let mut lead_idx = k;
        while lead_idx > 0 && actions[lead_idx - 1] == 46 { lead_idx -= 1; }
        let t_contact = f64::from(frames[k]) / 60.0;
        let t_prev = if lead_idx == 0 { 0.0 } else { f64::from(frames[lead_idx - 1]) / 60.0 };
        let t_next = if k + 1 < n { f64::from(frames[k + 1]) / 60.0 } else { dur };
        let t_blend_in = markers.iter().rev().find(|&&m| m <= frames[lead_idx]).map(|&m| t_prev.max(f64::from(m) / 60.0)).unwrap_or(t_prev);
        let t_blend_out = markers.iter().find(|&&m| m > frames[k]).map(|&m| t_next.min(f64::from(m) / 60.0)).unwrap_or(t_next);
        let (t_in, t_out) = (t_prev.max(t_contact - 0.75), t_next.min(t_contact + 0.75));
        let ball_vel_in = if lead_idx == 0 { v_in_91 } else {
            v_scale(v_sub(c_pts[k].pos, c_pts[lead_idx - 1].pos), 1.0 / (f64::from(frames[k].saturating_sub(frames[lead_idx - 1])) / 60.0).max(1e-6))
        };
        let ball_vel_out = if k + 1 < n {
            v_scale(v_sub(c_pts[k + 1].pos, c_pts[k].pos), 1.0 / (f64::from(frames[k + 1].saturating_sub(frames[k])) / 60.0).max(1e-6))
        } else { v_out_91 };
        let ev = MotionEvent {
            t_contact, t_in, t_out,
            root_c: sample_root(t_contact), root_in: sample_root(t_in), root_out: sample_root(t_out),
            ball_pos: c_pts[k].pos, ball_vel_in, ball_vel_out,
            side_spin: if k + 1 < n { 0.0 } else { meta91.ball.out_side_spin },
            side: c_pts[k].side.clamp(-1, 1) as i8,
        };
        let mev = mirror_event(&ev);
        for (mirror, e_src) in [(false, ev), (true, mev)] {
            out.push(MatcherEntry {
                clip_id: clip_id as u32, base_name: base_name.clone(), labels: labels.clone(),
                action_id: aid, frame: frames[k], total_frames: meta91.total_frames,
                duration_sec: round_dec(dur, 2), t_contact, t_blend_in, t_blend_out,
                side: e_src.side, gender_byte: meta91.gender_byte, mirror, is_hidden_unlock,
                feats: extract_features(&e_src, scale),
            });
        }
    }
    out
}

fn make_synthetic_pair(
    clip_id: u32,
    action_id: u32,
    labels: ClipLabels,
    rng: &mut Pcg32,
    is_hidden: bool,
    lead_in_sec: f64,
    gender_byte: u8,
) -> (MatcherEntry, MatcherEntry) {
    let dt = 0.75;
    let r_in = 1.6 + rng.next_float() * 4.5;
    let r_out = (r_in + rng.next_normal() * 0.8).clamp(0.8, 7.2);
    let r_out_d = wrap_pi(rng.next_normal() * if action_id == 6 { 0.45 } else { 0.65 });
    let b_out = (r_out * 1.35 + 1.2 + rng.next_float() * 2.5).clamp(1.5, 13.0);
    let ev = MotionEvent {
        t_contact: 0.65 + lead_in_sec, t_in: (0.65 + lead_in_sec - dt).max(0.0), t_out: 0.65 + lead_in_sec + dt,
        root_c: [0.0, 0.0, 0.0],
        root_in: [0.0, -r_in * dt, wrap_pi(rng.next_normal() * 0.25)],
        root_out: [-r_out_d.sin() * r_out * dt, r_out_d.cos() * r_out * dt, wrap_pi(r_out_d * 0.7)],
        ball_pos: [rng.next_normal() * 0.18, 0.25 + rng.next_float() * 0.35, if action_id == 3 { 1.65 } else { BALL_RADIUS }],
        ball_vel_in: [0.0, r_in * 0.9, 0.0],
        ball_vel_out: [-r_out_d.sin() * b_out, r_out_d.cos() * b_out, if action_id == 3 { 3.5 } else { 0.0 }],
        side_spin: 0.0, side: if rng.bound(2) == 0 { 1 } else { -1 },
    };
    let mev = mirror_event(&ev);
    let base_name = format!("synthetic_{action_id}_{clip_id}");
    let frame = ((ev.t_contact * 60.0).round() as u32).max(20);
    let total_frames = frame + 90;
    let make = |mirror: bool, src: MotionEvent| MatcherEntry {
        clip_id, base_name: base_name.clone(), labels: labels.clone(), action_id, frame, total_frames,
        duration_sec: round_dec(f64::from(total_frames) / 60.0, 2),
        t_contact: src.t_contact, t_blend_in: (src.t_contact - lead_in_sec).max(0.0), t_blend_out: src.t_contact + 1.1,
        side: src.side, gender_byte, mirror, is_hidden_unlock: is_hidden, feats: extract_features(&src, 1.0),
    };
    (make(false, ev), make(true, mev))
}

const SYNTHETIC_POOLS: BasePoolSizes = BasePoolSizes { kick: 14, rare: 8, lunge: 1 };

/// Candidate shares in `HIDDEN_PATCH_SPECS` order, not query-dependent selection probabilities.
/// Each unlocked move adds one contact (both mirrors) or one defender clip to its target pool.
pub fn compute_hidden_move_pool_shares(
    cfg: &SianimPatchConfig, catalog: Option<&AnimCatalog>,
) -> [(u32, f32); 7] {
    let live = catalog.filter(|c| c.status() == CatalogLoadStatus::Loaded);
    let base = live.map_or(SYNTHETIC_POOLS, AnimCatalog::base_pool_sizes);
    let targets: [(u32, u8); 7] = std::array::from_fn(|i| {
        let spec = &HIDDEN_PATCH_SPECS[i];
        let enabled = cfg.is_hidden_enabled(spec.id) && live.is_none_or(|cat| {
            cat.clip_meta(spec.clip_key).is_some_and(|c| c.action_ids.len() >= usize::from(spec.sample_count))
        });
        (spec.id, if enabled { spec.target_action_id(cfg.pass_skill_target) } else { 0 })
    });
    targets.map(|(id, target)| {
        let vanilla = match target {
            1 => base.kick,
            6 => base.rare,
            30 => base.lunge.max(SYNTHETIC_POOLS.lunge),
            _ => return (id, 0.0),
        };
        let extra = targets.iter().filter(|&&(_, action)| action == target).count();
        (id, 100.0 / (vanilla + extra) as f32)
    })
}

fn build_synthetic_bank(vanilla_schemas: BTreeMap<u32, SkillSchema>) -> MotionMatcherBank {
    let mut rng = Pcg32::new(0x51a4_2720_0000_0001, 0x9e37_79b9_7f4a_7c15);
    let mut base_entries: BTreeMap<u32, Vec<MatcherEntry>> = (1..=6).map(|a| (a, Vec::new())).collect();
    let specs: [(u32, u32, usize, (&str, &str, &str, &str, &str)); 6] = [
        (1, 2800, SYNTHETIC_POOLS.kick, ("常規盤帶過人", "常规盘带过人", "Standard Dribble", "기본 드리블", "標準ドリブル")),
        (2, 3880, 6, ("插花腳傳中", "插花脚传中", "Rabona Cross", "라보나 크로스", "ラボーナクロス")),
        (3, 3970, 6, ("倒掛金鉤射門", "倒挂金钩射门", "Overhead Kick", "오버헤드킥", "オーバーヘッド")),
        (4, 5010, 16, ("基礎踩單車變向", "基础踩单车变向", "Basic Stepover", "기본 헛다리", "基本シザース")),
        (5, 5050, 14, ("華麗牛尾巴過人", "华丽牛尾巴过人", "Flair Elastico", "화려한 엘라스티코", "華麗エラシコ")),
        (6, 5090, SYNTHETIC_POOLS.rare, ("彩虹過人", "彩虹过人", "Rainbow Flick", "레인보우 플릭", "レインボーフリック")),
    ];
    for (aid, base_id, count, (tw, cn, en, ko, ja)) in specs {
        let lbl = ClipLabels::new(tw, cn, en, ko, ja);
        for i in 0..count {
            let (orig, mir) = make_synthetic_pair(base_id + i as u32, aid, lbl.clone(), &mut rng, false, 0.35, (i % 2) as u8);
            base_entries.get_mut(&aid).unwrap().extend([orig, mir]);
        }
    }
    let mut hidden_entries_by_key = BTreeMap::new();
    for &(id, mk, aid, lead) in &[
        (5098u32, 0u8, 6u32, 0.35), (5099, 0, 6, 0.38), (5170, 0, 6, 0.32), (5171, 0, 6, 0.32),
        (5130, 0, 6, 0.37), (5130, 1, 6, 5.60), (4716, 0, 6, 0.42), (4716, 1, 1, 0.42),
    ] {
        let lbl = hidden_patch_spec(id)
            .map(|sp| ClipLabels::new(sp.labels.zh_tw, sp.labels.zh_cn, sp.labels.en, sp.labels.ko, sp.labels.ja))
            .unwrap_or_else(|| ClipLabels::new("隱藏動作", "隐藏动作", "Hidden Skill", "숨김 개인기", "隠しスキル"));
        let (orig, mir) = make_synthetic_pair(id, aid, lbl, &mut rng, true, lead, 0);
        hidden_entries_by_key.insert((id, mk), vec![orig, mir]);
    }
    let vanilla_sets = build_sets_map(&base_entries, &vanilla_schemas, &BTreeMap::new());
    MotionMatcherBank {
        is_synthetic: true, female_scale: 1.69 / 1.77, vanilla_schemas, base_entries,
        hidden_entries_by_key, vanilla_sets,
    }
}

fn build_sets_map(
    base_entries: &BTreeMap<u32, Vec<MatcherEntry>>,
    schemas: &BTreeMap<u32, SkillSchema>,
    extras: &BTreeMap<u32, Vec<MatcherEntry>>,
) -> BTreeMap<u32, ActionSet> {
    let mut out = BTreeMap::new();
    for aid in 1..=6u32 {
        let mut seen = BTreeSet::new();
        let mut merged = Vec::new();
        for src in [base_entries.get(&aid), extras.get(&aid)].into_iter().flatten() {
            for e in src {
                if seen.insert((e.clip_id, e.frame, e.mirror)) {
                    merged.push(e.clone());
                }
            }
        }
        out.insert(aid, build_action_set(aid, merged, &schemas[&aid], action_set_config(aid)));
    }
    out
}

impl MotionMatcherBank {
    /// Builds a motion-matcher bank from an optional loaded [`AnimCatalog`].
    /// Falls back cleanly to built-in synthetic entries when FM27 `sianim` is absent.
    pub fn from_catalog(catalog: Option<&AnimCatalog>) -> Self {
        let vanilla_schemas = build_vanilla_schema_map(catalog);
        let Some(cat) = catalog.filter(|c| c.status() == CatalogLoadStatus::Loaded) else {
            return build_synthetic_bank(vanilla_schemas);
        };
        let male_skel = cat.skeleton(AnimGender::Male);
        let female_skel = cat.skeleton(AnimGender::Female).or(male_skel);
        let female_scale = female_skel.and_then(|s| s.height).unwrap_or(1.69)
            / male_skel.and_then(|s| s.height).unwrap_or(1.77);
        let solver_m = male_skel.cloned().map(SianimPoseSolver::new);
        let solver_f = female_skel.cloned().map(SianimPoseSolver::new);
        let ctx = ClipExtractCtx { catalog: cat, solver_m: solver_m.as_ref(), solver_f: solver_f.as_ref(), female_scale };

        let mut base_entries: BTreeMap<u32, Vec<MatcherEntry>> = (1..=6).map(|a| (a, Vec::new())).collect();
        for c in cat.clips() {
            let Some(limit) = matcher_frame_limit(c) else { continue };
            for e in extract_clip_entries(&ctx, c.id, None, false) {
                if e.frame > limit { continue; }
                if let Some(bucket) = base_entries.get_mut(&e.action_id) { bucket.push(e); }
            }
        }

        let mut hidden_entries_by_key = BTreeMap::new();
        for &(id, mk, ov, target_aid) in &[
            (5098u32, 0u8, &[6u32][..], 6u32), (5099, 0, &[6][..], 6), (5170, 0, &[6][..], 6), (5171, 0, &[6][..], 6),
            (5130, 0, &[0, 0, 0, 0, 0, 0, 0, 6][..], 6), (5130, 1, &[46, 46, 46, 46, 46, 46, 46, 6][..], 6),
            (4716, 0, &[46, 46, 46, 6][..], 6), (4716, 1, &[46, 46, 46, 1][..], 1),
        ] {
            let evs = extract_clip_entries(&ctx, id as usize, Some(ov), true).into_iter().filter(|e| e.action_id == target_aid).collect();
            hidden_entries_by_key.insert((id, mk), evs);
        }

        let vanilla_sets = build_sets_map(&base_entries, &vanilla_schemas, &BTreeMap::new());
        Self { is_synthetic: false, female_scale, vanilla_schemas, base_entries, hidden_entries_by_key, vanilla_sets }
    }

    /// Returns `true` when running on built-in synthetic pools without on-disk `sianim`.
    pub fn is_synthetic_fallback(&self) -> bool { self.is_synthetic }

    /// Female-to-male skeleton height ratio used for 16-D normalization.
    pub fn female_scale(&self) -> f64 { self.female_scale }

    /// Returns the prebuilt vanilla FM27 action sets (`1..=6`).
    pub fn vanilla_sets(&self) -> &BTreeMap<u32, ActionSet> { &self.vanilla_sets }

    /// Number of indexed candidate entries (including mirrors) for `action_id`.
    pub fn base_entry_count(&self, action_id: u32) -> usize {
        self.base_entries.get(&action_id).map(Vec::len).unwrap_or(0)
    }

    fn hidden_entries(&self, id: u32, cfg: &SianimPatchConfig) -> &[MatcherEntry] {
        let mode = match id {
            5130 => u8::from(cfg.skills_long_mode == SkillsLongMode::ModeA),
            4716 => u8::from(cfg.pass_skill_target == PassSkillTarget::Kick),
            _ => 0,
        };
        self.hidden_entries_by_key.get(&(id, mode)).map_or(&[], Vec::as_slice)
    }

    /// Look up an active clip without rebuilding or cloning the tuned action sets.
    pub fn clip_trigger_hint(&self, clip_id: u32, patch_cfg: &SianimPatchConfig) -> Option<ClipTriggerHint> {
        let enabled = patch_cfg.is_hidden_enabled(clip_id);
        if clip_id == 5253 {
            return enabled.then_some(ClipTriggerHint {
                action_id: 30, dribble_speed_mps: 5.5, exit_angle_deg: 0.0, ball_height_m: 0.12,
            });
        }
        let extra = if enabled { self.hidden_entries(clip_id, patch_cfg) } else { &[] };
        [6, 5, 4, 2, 3, 1].into_iter().find_map(|aid| {
            self.base_entries.get(&aid)?.iter().find(|e| e.clip_id == clip_id)
                .or_else(|| extra.iter().find(|e| e.action_id == aid))
                .map(ClipTriggerHint::from_entry)
        })
    }

    /// Builds tuned action sets applying `SianimPatchConfig` schema overrides and unlocked hidden clips.
    pub fn build_tuned_sets(&self, patch_cfg: &SianimPatchConfig) -> BTreeMap<u32, ActionSet> {
        let mut schemas = self.vanilla_schemas.clone();
        schemas.insert(4, patch_cfg.effective_schema(SchemaTier::Basic, self.vanilla_schemas.get(&4)));
        schemas.insert(5, patch_cfg.effective_schema(SchemaTier::Flair, self.vanilla_schemas.get(&5)));
        schemas.insert(6, patch_cfg.effective_schema(SchemaTier::Rare, self.vanilla_schemas.get(&6)));

        let mut extras: BTreeMap<u32, Vec<MatcherEntry>> = BTreeMap::new();
        let mut seen = BTreeSet::new();
        for &id in &patch_cfg.enabled_hidden_ids {
            if !seen.insert(id) || id == 5253 { continue; }
            for e in self.hidden_entries(id, patch_cfg) {
                extras.entry(e.action_id).or_default().push(e.clone());
            }
        }
        build_sets_map(&self.base_entries, &schemas, &extras)
    }
}
