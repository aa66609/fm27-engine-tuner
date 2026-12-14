//! Indexing helpers for `pack.cat`, locomotion banks, skeletons, and category summaries.

use super::action_pools::BasePoolSizes;
use super::bitreader::{CatRecord, decode_track, fnv1a32_hi, parse_cat_records, read_record_track_table};
use super::loco_amd::{AmdClipInfo, FrameRange, LocoWindow, parse_amd_clip_info};
use super::locomotion::pick_locomotion_windows;
use super::move_dict::{build_multilang_labels, classify_pack_clip, match_featured_pattern};
use super::pack_cat::{
    action_enum_name, is_genuine_ball_contact, parse_pack_cat_stab, parse_slot91_meta,
};
use super::ppm_hints::loco_ppm_hint;
use super::search_fold::build_search_fold;
use super::skeleton::{SkeletonData, load_skeleton_file, merge_contact_nodes};
use super::types::{
    AnimBankId, AnimCategoryId, AnimCategorySummary, AnimClipMeta, AnimGender, AnimTier,
};
use anyhow::Result;
use fm27_tuner_core::Lang;
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::fs;
use std::path::Path;

pub(crate) struct BankStorage {
    pub buf: Vec<u8>,
    pub records: Vec<CatRecord>,
    pub names: Vec<String>,
    pub amd_runs_by_take: Vec<Vec<FrameRange>>,
    pub void_ranges_by_take: Vec<Vec<FrameRange>>,
}

pub(crate) struct LocoBankSpec {
    pub bank: AnimBankId,
    pub cat_file: &'static str,
    pub amd_file: &'static str,
    pub gender: AnimGender,
    pub global_offset: usize,
    pub label_prefix: &'static str,
}

pub(crate) const LOCO_SPECS: [LocoBankSpec; 3] = [
    LocoBankSpec {
        bank: AnimBankId::LocoMale,
        cat_file: "locomotion_male.cat",
        amd_file: "locomotion_male.amd",
        gender: AnimGender::Male,
        global_offset: 12,
        label_prefix: "男足步態 男足步态",
    },
    LocoBankSpec {
        bank: AnimBankId::LocoFemale,
        cat_file: "locomotion_female.cat",
        amd_file: "locomotion_female.amd",
        gender: AnimGender::Female,
        global_offset: 64,
        label_prefix: "女足步態 女足步态",
    },
    LocoBankSpec {
        bank: AnimBankId::LocoOfficial,
        cat_file: "locomotion_official.cat",
        amd_file: "locomotion_official.amd",
        gender: AnimGender::Official,
        global_offset: 0,
        label_prefix: "裁判步態 裁判步态",
    },
];

pub(crate) fn load_skeletons_and_hashes(
    sianim_dir: &Path,
) -> (Option<SkeletonData>, Option<SkeletonData>, HashMap<u32, String>) {
    let mut hashes = HashMap::new();
    let male_path = sianim_dir.join("skeletons").join("male").join("player_m.json");
    let female_path = sianim_dir.join("skeletons").join("female").join("player_f.json");
    let mut male = load_skeleton_file(&male_path).ok();
    let mut female = load_skeleton_file(&female_path).ok();
    for skel in [male.as_ref(), female.as_ref()].into_iter().flatten() {
        for name in skel.ball_contact_nodes.keys() {
            hashes.insert(fnv1a32_hi(name), name.clone());
        }
    }
    if let (Some(m), Some(f)) = (male.as_mut(), female.as_mut()) {
        merge_contact_nodes(m, f);
    }
    (male, female, hashes)
}

fn index_one_pack_clip(
    buf: &[u8],
    i: usize,
    rec: CatRecord,
    rel_path: String,
    hashes: &HashMap<u32, String>,
    featured_claimed: &mut [bool; 33],
    base_pools: &mut BasePoolSizes,
) -> AnimClipMeta {
    let base_name = rel_path.rsplit('/').next().unwrap_or(&rel_path).to_string();
    let tracks = read_record_track_table(buf, rec.start, rec.end);
    let meta91 = parse_slot91_meta(buf, rec.start, tracks.get(91));

    let mut action_ids = Vec::new();
    let mut contact_frames = Vec::new();
    let mut contact_nodes = Vec::new();
    let decoded = tracks.get(88).and_then(|t| decode_track(buf, rec.start, t));
    let mut action_frames = &[][..];
    if let Some(t88) = decoded.as_ref() {
        if let (Some(frames_arr), Some(act_arr), Some(hash_arr)) = (
            t88.first().and_then(|c| c.as_uint()),
            t88.get(1).and_then(|c| c.as_uint()),
            t88.get(2).and_then(|c| c.as_uint()),
        ) {
            action_frames = frames_arr;
            for k in 0..frames_arr.len().min(act_arr.len()).min(hash_arr.len()) {
                let aid = act_arr[k];
                let hash = hash_arr[k];
                let node_name = hashes.get(&hash).map(String::as_str).unwrap_or("");
                action_ids.push(aid);
                if is_genuine_ball_contact(aid, hash, node_name, &rel_path, meta91.ball_zero_kinematics) {
                    contact_frames.push(frames_arr[k]);
                    contact_nodes.push(node_name.to_string());
                }
            }
        }
    }

    let gender = if rel_path.starts_with("female/") || meta91.gender_byte == 1 {
        AnimGender::Female
    } else if rel_path.contains("referee") || rel_path.contains("linesman") {
        AnimGender::Official
    } else {
        AnimGender::Male
    };
    let rig_gender = if meta91.gender_byte == 1 { AnimGender::Female } else { AnimGender::Male };
    let cls = classify_pack_clip(&rel_path, &action_ids);
    let labels = build_multilang_labels(&rel_path, &base_name, &action_ids, cls.is_hidden);
    let is_featured = match_featured_pattern(&rel_path, featured_claimed);

    let mut seen_act = BTreeSet::new();
    let action_names: Vec<String> = action_ids
        .iter()
        .filter(|&&id| seen_act.insert(id))
        .map(|&id| action_enum_name(id))
        .collect();

    let patch_spec = crate::patch::hidden_patch_spec(i as u32);
    let is_unlockable_hidden = patch_spec.is_some();
    let id_str = i.to_string();
    let (p_tw, p_cn, p_en, p_ko, p_ja, p_tag) = match patch_spec {
        Some(s) => (s.labels.zh_tw, s.labels.zh_cn, s.labels.en, s.labels.ko, s.labels.ja, if cls.is_hidden { "隱藏 隐藏 封存 可解封 hidden unlockable 해금 가능 解除可" } else { "隱藏 隐藏 封存 已解封 hidden unlocked 해금됨 解放済" }),
        None => ("", "", "", "", "", ""),
    };
    let search_fold = build_search_fold(&[
        &labels.label_zh_tw, &labels.label_zh_cn, &labels.label_en, &labels.label_ko,
        &labels.label_ja, p_tw, p_cn, p_en, p_ko, p_ja, p_tag,
        &base_name, &rel_path, &cls.tier_label, &labels.extra_aliases, &id_str,
    ]);
    let clip = AnimClipMeta {
        key: format!("pack:{i}"),
        id: i,
        bank: AnimBankId::Pack,
        path: rel_path,
        name: base_name,
        label_zh_tw: labels.label_zh_tw,
        label_zh_cn: labels.label_zh_cn,
        label_en: labels.label_en,
        label_ko: labels.label_ko,
        label_ja: labels.label_ja,
        category: cls.category,
        sub_category: cls.sub_category,
        gender,
        rig_gender,
        frames: meta91.total_frames,
        start_frame: 0,
        end_frame: meta91.total_frames,
        duration_sec: ((f64::from(meta91.total_frames) / 60.0) * 100.0).round() / 100.0,
        action_ids,
        action_names,
        tier: cls.tier,
        tier_label: cls.tier_label,
        is_hidden: cls.is_hidden,
        is_unlockable_hidden,
        is_featured,
        contact_frames,
        contact_nodes,
        ball_speed_out: (meta91.ball.out_speed * 10.0).round() / 10.0,
        ball_elev_out: meta91.ball.out_elev_deg,
        ppm_hint: cls.ppm_hint,
        ppm_hint_zh_cn: cls.ppm_hint_zh_cn,
        ppm_hint_en: cls.ppm_hint_en,
        ppm_hint_ko: cls.ppm_hint_ko,
        ppm_hint_ja: cls.ppm_hint_ja,
        search_fold,
    };
    base_pools.index_clip(&clip, action_frames);
    clip
}

pub(crate) fn index_pack_bank(
    buf: Vec<u8>,
    hashes: &HashMap<u32, String>,
    clips: &mut Vec<AnimClipMeta>,
    base_pools: &mut BasePoolSizes,
) -> Result<(BankStorage, usize, usize)> {
    let (records, names) = parse_pack_cat_stab(&buf)?;
    let mut featured_claimed = [false; 33];
    let mut hidden_count = 0usize;
    let pack_count = records.len();

    for (i, &rec) in records.iter().enumerate() {
        let rel_path = names.get(i).cloned().unwrap_or_else(|| format!("clip_{i}"));
        let meta = index_one_pack_clip(&buf, i, rec, rel_path, hashes, &mut featured_claimed, base_pools);
        if meta.is_hidden || meta.is_unlockable_hidden {
            hidden_count += 1;
        }
        clips.push(meta);
    }
    Ok((
        BankStorage {
            buf,
            records,
            names,
            amd_runs_by_take: Vec::new(),
            void_ranges_by_take: Vec::new(),
        },
        pack_count,
        hidden_count,
    ))
}

fn loco_role_tag(is_gk: bool, gender: AnimGender, lang: Lang) -> &'static str {
    let row = if is_gk {
        ["門將", "门将", "GK", "골키퍼", "GK"]
    } else if gender == AnimGender::Official {
        ["裁判", "裁判", "Ref", "심판", "審判"]
    } else {
        ["外場", "外场", "Outfield", "필드", "フィールド"]
    };
    match lang {
        Lang::ZhTw => row[0],
        Lang::ZhCn => row[1],
        Lang::En => row[2],
        Lang::Ko => row[3],
        Lang::Ja => row[4],
    }
}

fn build_loco_meta(
    spec: &LocoBankSpec,
    local_idx: usize,
    global_id: usize,
    is_gk: bool,
    w: LocoWindow,
    is_featured: bool,
) -> AnimClipMeta {
    let frames = w.end.saturating_sub(w.start).max(1);
    let key = format!("{}:{}:{}-{}", spec.bank.as_str(), local_idx, w.start, w.end);
    let base_name = format!("{}_take{:02}_f{}", spec.bank.as_str(), local_idx, w.start);
    let fmt_lbl = |lang: Lang| {
        format!(
            "{} · {} #{} ({:.1} m/s)",
            w.style.label(lang),
            loco_role_tag(is_gk, spec.gender, lang),
            local_idx + 1,
            w.avg_speed
        )
    };
    let (tw, cn, en, ko, ja) = (fmt_lbl(Lang::ZhTw), fmt_lbl(Lang::ZhCn), fmt_lbl(Lang::En), fmt_lbl(Lang::Ko), fmt_lbl(Lang::Ja));
    let tier_label = if is_gk {
        "門將步態"
    } else if w.avg_speed >= 5.5 {
        "高速衝刺"
    } else if w.turn_deg >= 110 {
        "急轉變向"
    } else {
        "跑動步態"
    };
    let search_fold = build_search_fold(&[
        &tw, &cn, &en, &ko, &ja, &base_name, spec.label_prefix,
        "跑動 跑动 步態 步态 衝刺 冲刺 慢跑 變向 变向 滑步 locomotion sprint jog turn walk",
    ]);
    AnimClipMeta {
        key,
        id: local_idx,
        bank: spec.bank,
        path: format!("{}#take_{}[{}..{}]", spec.cat_file, local_idx, w.start, w.end),
        name: base_name,
        label_zh_tw: tw,
        label_zh_cn: cn,
        label_en: en,
        label_ko: ko,
        label_ja: ja,
        category: AnimCategoryId::Locomotion,
        sub_category: if is_gk { "gk_locomotion".to_string() } else { format!("{}_locomotion", spec.gender.as_str()) },
        gender: spec.gender,
        rig_gender: if spec.bank == AnimBankId::LocoFemale { AnimGender::Female } else { AnimGender::Male },
        frames,
        start_frame: w.start,
        end_frame: w.end,
        duration_sec: ((f64::from(frames) / 60.0) * 100.0).round() / 100.0,
        action_ids: Vec::new(),
        action_names: vec!["LOCOMOTION".to_string()],
        tier: AnimTier::Loco,
        tier_label: tier_label.to_string(),
        is_hidden: false,
        is_unlockable_hidden: false,
        is_featured,
        contact_frames: Vec::new(),
        contact_nodes: Vec::new(),
        ball_speed_out: 0.0,
        ball_elev_out: 0.0,
        ppm_hint: loco_ppm_hint(global_id, w.avg_speed, w.turn_deg, Lang::ZhTw),
        ppm_hint_zh_cn: loco_ppm_hint(global_id, w.avg_speed, w.turn_deg, Lang::ZhCn),
        ppm_hint_en: loco_ppm_hint(global_id, w.avg_speed, w.turn_deg, Lang::En),
        ppm_hint_ko: loco_ppm_hint(global_id, w.avg_speed, w.turn_deg, Lang::Ko),
        ppm_hint_ja: loco_ppm_hint(global_id, w.avg_speed, w.turn_deg, Lang::Ja),
        search_fold,
    }
}

pub(crate) fn index_loco_bank(
    anim_dir: &Path,
    spec: &LocoBankSpec,
    clips: &mut Vec<AnimClipMeta>,
    featured_flags: &mut [bool; 3],
) -> Option<(BankStorage, usize)> {
    let buf = fs::read(anim_dir.join(spec.cat_file)).ok()?;
    let records = parse_cat_records(&buf, buf.len(), false);
    let amd_info = fs::read(anim_dir.join(spec.amd_file))
        .map(|b| parse_amd_clip_info(&b))
        .unwrap_or_else(|_| AmdClipInfo::default());
    let mut amd_runs_by_take = Vec::with_capacity(records.len());
    let mut void_ranges_by_take = Vec::with_capacity(records.len());
    let mut count = 0usize;

    for (i, rec) in records.iter().enumerate() {
        let global_id = spec.global_offset + i;
        let is_gk = spec.bank != AnimBankId::LocoOfficial && amd_info.gk_clips.contains(&global_id);
        let intervals = amd_info.intervals_by_global_id.get(&global_id).map(Vec::as_slice).unwrap_or(&[]);
        let picked = pick_locomotion_windows(&buf, rec.start, rec.end, is_gk, spec.bank, i, intervals);
        amd_runs_by_take.push(picked.amd_runs);
        void_ranges_by_take.push(picked.void_ranges);
        for w in picked.windows {
            let mut is_featured = false;
            if spec.bank == AnimBankId::LocoMale {
                if !featured_flags[0] && !is_gk && w.avg_speed >= 5.2 {
                    featured_flags[0] = true;
                    is_featured = true;
                } else if !featured_flags[1] && !is_gk && w.turn_deg >= 120 {
                    featured_flags[1] = true;
                    is_featured = true;
                } else if !featured_flags[2] && is_gk && w.avg_speed >= 1.5 {
                    featured_flags[2] = true;
                    is_featured = true;
                }
            }
            clips.push(build_loco_meta(spec, i, global_id, is_gk, w, is_featured));
            count += 1;
        }
    }
    Some((
        BankStorage { buf, records, names: Vec::new(), amd_runs_by_take, void_ranges_by_take },
        count,
    ))
}

pub(crate) fn summarize_categories(clips: &[AnimClipMeta]) -> Vec<AnimCategorySummary> {
    let mut counts: BTreeMap<AnimCategoryId, (usize, usize)> = BTreeMap::new();
    let mut featured = 0usize;
    for c in clips {
        if c.is_featured {
            featured += 1;
        }
        let entry = counts.entry(c.category).or_insert((0, 0));
        entry.0 += 1;
        if c.is_hidden || c.is_unlockable_hidden {
            entry.1 += 1;
        }
    }
    AnimCategoryId::ALL
        .iter()
        .map(|&id| {
            if id == AnimCategoryId::Featured {
                AnimCategorySummary { id, count: featured, hidden_count: 0 }
            } else {
                let (count, hidden_count) = counts.get(&id).copied().unwrap_or((0, 0));
                AnimCategorySummary { id, count, hidden_count }
            }
        })
        .collect()
}
