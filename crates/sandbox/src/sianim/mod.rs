//! FM27 `27.2.0` `sianim` binary archive parser, motion catalog, and 5-language move dictionary.

pub(crate) mod action_pools;
pub mod bitreader;
pub mod catalog;
mod catalog_index;
pub mod loco_amd;
pub mod locomotion;
pub mod move_dict;
pub mod move_rules;
pub mod pack_cat;
pub mod ppm_hints;
pub mod search_fold;
pub mod skeleton;
pub mod types;

pub use bitreader::{
    CatRecord, ChannelData, DECODED_SPLINE_SLOTS, TrackEntry, decode_spline_track, decode_track,
    fnv1a32_hi, pack_record_slice, parse_cat_records, read_bits, read_record_track_table,
    slice_spline_track,
};
pub use catalog::{AnimCatalog, DEFAULT_SIANIM_REL_PATH};
pub use loco_amd::{
    AmdClipInfo, AmdInterval, FrameRange, LocoStyle, LocoWindow, PickedLocomotion,
    build_contiguous_amd_runs, extract_locomotion_void_ranges, parse_amd_clip_info, ranges_overlap,
};
pub use locomotion::pick_locomotion_windows;
pub use move_dict::{
    ClipClassification, MoveLabels, build_multilang_labels, classify_pack_clip,
    match_featured_pattern,
};
pub use pack_cat::{
    ACTION_ENUM_NAMES, Slot91Meta, action_enum_name, is_genuine_ball_contact,
    is_off_ball_none_path, parse_pack_cat_stab, parse_slot91_meta,
};
pub use ppm_hints::{PpmHintKind, loco_ppm_hint};
pub use search_fold::{build_search_fold, fold_search_text, fold_trad_to_simp, matches_search_fold};
pub use skeleton::{
    BallContactNode, BoneDef, BoneTransform, FeatureWeight, SchemaDef, SkeletonData,
    builtin_vanilla_schema, load_schema_file, load_skeleton_file, load_vanilla_schemas,
};
pub use types::{
    AnimBankId, AnimCategoryId, AnimCategorySummary, AnimClipData, AnimClipMeta, AnimContactEvent,
    AnimGender, AnimSearchFilter, AnimTier, BallKinematics, CatalogLoadStatus, DecodedTrack,
};

#[cfg(test)]
mod tests {
    use super::*;
    use fm27_tuner_core::Lang;
    use std::path::Path;

    fn has_cjk(s: &str) -> bool {
        s.chars().any(|c| ('\u{4E00}'..='\u{9FFF}').contains(&c))
    }

    #[test]
    fn fnv1a32_and_bitreader_bounds_match_expected() {
        assert_eq!(fnv1a32_hi("Character_Head"), 4_211_153_739);
        assert_eq!(fnv1a32_hi("Character_Left_Prop"), 4_217_186_104);
        assert_eq!(fnv1a32_hi("Character_LeftHand"), 4_147_908_841);
        assert_eq!(fnv1a32_hi("character_head"), fnv1a32_hi("Character_Head"));
        let bytes = [0b1011_0101u8, 0b0110_1100u8, 0b1100_0011u8];
        assert_eq!(read_bits(&bytes, 0, 5), 0b1_0101);
        assert_eq!(read_bits(&bytes, 5, 6), 0b100_101);
        assert_eq!(read_bits(&bytes, 0, 16), u32::from(u16::from_le_bytes([bytes[0], bytes[1]])));

        let bad_bits = [5u8, 64, 0, 0, 0, 0, 0, 0, 0, 0];
        let tr_bits = TrackEntry { sample_count: 1, channels_offset: 0, channel_count: 1 };
        assert!(decode_track(&bad_bits, 0, &tr_bits).is_none());
        let bad_oom = [2u8, 8, 0, 0];
        let tr_oom = TrackEntry { sample_count: u32::MAX, channels_offset: 0, channel_count: 1 };
        assert!(decode_track(&bad_oom, 0, &tr_oom).is_none());
        let truncated = [2u8, 8];
        assert!(decode_track(&truncated, 0, &tr_bits).is_none());
        let bad_kind = [9u8, 8, 0, 0];
        assert!(decode_track(&bad_kind, 0, &tr_bits).is_none());

        let huge_t = [
            ChannelData::Uint(vec![u32::MAX]),
            ChannelData::Float { dim: 1, data: vec![0.0] },
            ChannelData::Float { dim: 1, data: vec![0.0] },
        ];
        assert!(slice_spline_track(8, &huge_t, 0, 10, false).is_none());
        let ok_t = [
            ChannelData::Uint(vec![0]),
            ChannelData::Float { dim: 1, data: vec![0.0] },
            ChannelData::Float { dim: 1, data: vec![0.0] },
        ];
        assert!(slice_spline_track(8, &ok_t, u32::MAX, u32::MAX, true).is_none());
    }

    #[test]
    fn move_rules_ppm_hints_and_schemas_pass_five_language_and_1_to_6_checks() {
        assert!(move_rules::SKILL_NAME_RULES.len() >= 90);
        for (idx, r) in move_rules::SKILL_NAME_RULES.iter().enumerate() {
            for (tag, val) in [("tw", r.zh_tw), ("cn", r.zh_cn), ("en", r.en), ("ko", r.ko), ("ja", r.ja)] {
                assert!(!val.trim().is_empty(), "rule {idx} empty {tag}");
            }
            for bad in fm27_tuner_core::vocab::ZH_TW_FORBIDDEN_SIMPLIFIED {
                assert!(!r.zh_tw.contains(bad), "simplified {bad} in zh_tw rule {idx}: {}", r.zh_tw);
            }
            assert!(!has_cjk(r.en), "CJK leaked into en rule {idx}: {}", r.en);
            assert!(!has_cjk(r.ko), "CJK leaked into ko rule {idx}: {}", r.ko);
            for ch in r.zh_cn.chars() {
                assert_eq!(fold_trad_to_simp(ch), ch, "traditional char '{ch}' leaked into zh_cn rule {idx}: {}", r.zh_cn);
            }
            if r.zh_tw != "解圍大腳" {
                assert_eq!(fold_search_text(r.zh_tw), fold_search_text(r.zh_cn), "TC->SC fold drift on rule {idx}");
            }
        }
        for hint in PpmHintKind::ALL {
            for lang in Lang::ALL {
                let s = hint.text(lang);
                assert!(!s.trim().is_empty(), "empty hint {hint:?} {lang:?}");
                assert!(!s.contains("PMoh"), "typo PMoh in {hint:?} {lang:?}");
                if matches!(lang, Lang::En | Lang::Ko) {
                    assert!(!has_cjk(s), "CJK leaked into {hint:?} {lang:?}: {s}");
                }
            }
            for bad in fm27_tuner_core::vocab::ZH_TW_FORBIDDEN_SIMPLIFIED {
                assert!(!hint.text(Lang::ZhTw).contains(bad), "simplified {bad} in zh_tw {hint:?}");
            }
            let cn = hint.text(Lang::ZhCn);
            for ch in cn.chars() {
                assert_eq!(fold_trad_to_simp(ch), ch, "traditional char '{ch}' leaked into zh_cn {hint:?}: {cn}");
            }
            assert_eq!(fold_search_text(hint.text(Lang::ZhTw)), fold_search_text(cn), "TC->SC fold drift on {hint:?}");
        }
        for lang in Lang::ALL {
            let lh = loco_ppm_hint(7, 4.2, 45, lang);
            if matches!(lang, Lang::En | Lang::Ko) {
                assert!(!has_cjk(&lh), "CJK leaked into loco_ppm_hint {lang:?}: {lh}");
            }
        }
        assert_eq!(
            fold_search_text(&loco_ppm_hint(7, 4.2, 45, Lang::ZhTw)),
            fold_search_text(&loco_ppm_hint(7, 4.2, 45, Lang::ZhCn)),
        );
        for aid in 1u32..=6 {
            let sc = builtin_vanilla_schema(aid).expect("built-in schema");
            assert_eq!(sc.features.len(), 16);
            if aid <= 3 {
                assert!(sc.fallback_cost_threshold.is_infinite());
            } else {
                assert!((sc.fallback_cost_threshold - 150.0).abs() < 1e-9);
            }
        }
        let no_thresh: SchemaDef = serde_json::from_str(r#"{"features":[{"name":"Ball Height","weight":4.0}]}"#).expect("parse without threshold");
        assert!(no_thresh.fallback_cost_threshold.is_infinite());
    }

    #[test]
    fn search_fold_handles_tc_sc_fullwidth_and_extended_latin() {
        let fold = build_search_fold(&[
            "羅納爾多鐘擺過人",
            "門將魚躍抱球",
            "門將魚躍飛撲抱球",
            "主教練 主帥",
            "邊線界外球 手榴彈",
            "沒收",
            "Ødegaard",
            "Rabona",
            "pack:5098",
        ]);
        assert!(matches_search_fold(&fold, "罗纳尔多 钟摆"));
        assert!(matches_search_fold(&fold, "鱼跃抱球"));
        assert!(matches_search_fold(&fold, "鱼跃 抱球"));
        assert!(matches_search_fold(&fold, "主帅"));
        assert!(matches_search_fold(&fold, "手榴弹"));
        assert!(matches_search_fold(&fold, "没收"));
        assert!(matches_search_fold(&fold, "odegaard"));
        assert!(matches_search_fold(&fold, "ｒａｂōｎａ"));
        assert!(matches_search_fold(&fold, "5098"));
        assert!(!matches_search_fold(&fold, "nonexistent_token"));
    }

    #[test]
    fn featured_rule_21_requires_tackle_after_stand_prefix() {
        let mut claimed = [false; 33];
        assert!(!match_featured_pattern("male/actions/tackle/stand/block_left_01a", &mut claimed));
        assert!(match_featured_pattern("male/actions/tackle/stand/stand_tackle_front_01a", &mut claimed));
        assert!(claimed[21]);
    }

    #[test]
    fn graceful_degradation_on_missing_dir() {
        let cat = AnimCatalog::load_from_sianim_dir(Path::new("/nonexistent/fm27/sianim"));
        assert_eq!(cat.status(), CatalogLoadStatus::MissingDir);
        assert!(cat.clips().is_empty());
        assert_eq!(cat.vanilla_schemas().len(), 6);
    }

    #[test]
    fn live_readonly_sianim_catalog_indexes_and_decodes() {
        let dir = std::env::var_os("FM27_SIANIM_DIR")
            .map(std::path::PathBuf::from)
            .unwrap_or_else(|| Path::new("C:/Program Files (x86)/Steam/steamapps/common/Football Manager 27/shared/data/sianim").to_path_buf());
        if !dir.is_dir() {
            return;
        }
        let cat = AnimCatalog::load_from_sianim_dir(&dir);
        assert_eq!(cat.status(), CatalogLoadStatus::Loaded);
        assert_eq!(cat.pack_count(), 5822);
        assert_eq!(cat.locomotion_count(), 127);
        assert_eq!(cat.clips().len(), 5949);
        assert_eq!(cat.vanilla_schemas().len(), 6);
        assert!(cat.vanilla_schemas()[&1].fallback_cost_threshold.is_infinite());
        assert!((cat.vanilla_schemas()[&6].fallback_cost_threshold - 150.0).abs() < 1e-9);
        assert!(cat.skeleton(AnimGender::Male).is_some_and(|s| s.bones.len() == 86));
        assert!(cat.skeleton(AnimGender::Female).is_some_and(|s| s.bones.len() == 86));

        for query in ["彩虹", "rainbow", "牛尾巴", "rabona", "5098", "没收", "主帅", "鱼跃抱球", "手榴弹", "ｒａｉｎｂｏｗ", "rabōna"] {
            let hits = cat.search_and_filter(&AnimSearchFilter {
                query: query.to_string(),
                ..Default::default()
            });
            assert!(!hits.is_empty(), "expected hits for query {query}");
        }
        assert!(!cat.clip_meta("pack:5247").expect("pack:5247").is_featured);
        assert!(cat.clip_meta("pack:5267").expect("pack:5267").is_featured);
        for q in ["unlocked", "已解封"] {
            let hits = cat.search_and_filter(&AnimSearchFilter {
                query: q.to_string(),
                hidden_only: true,
                ..Default::default()
            });
            for h in &hits {
                assert!(!h.is_hidden, "query '{q}' must not match still-locked clip {}", h.key);
            }
        }
        let all_hidden = cat.search_and_filter(&AnimSearchFilter { hidden_only: true, ..Default::default() });
        for id in [5098usize, 5099, 5170, 5171, 5130, 4716, 5253] {
            let key = format!("pack:{id}");
            assert!(all_hidden.iter().any(|m| m.key == key), "unlockable {key} must stay in hidden_only");
        }
        let clip = cat.decode_clip_by_key("pack:5091").expect("decode rainbow");
        assert!(clip.total_frames > 30);
        assert!(clip.tracks.contains_key(&8));
        assert!(clip.tracks.contains_key(&9));
        let elbow = cat.decode_clip_by_key("pack:1166").expect("decode non-ball elbow clip");
        assert_eq!(elbow.genuine_contacts().count(), 0, "pack:1166 ELBOW must not yield genuine ball contacts");
        let blk = cat.decode_clip_by_key("pack:5267").expect("decode tackle_block_HEa");
        assert!(blk.genuine_contacts().all(|c| c.action_id != 36), "pack:5267 GET_TACKLED_JUMP must be filtered");
    }
}
