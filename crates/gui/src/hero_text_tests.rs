use super::{HeroText::*, fill, text};
use crate::hero_roster::{Edit, RemovedInfo};
use crate::hero_tune::{TuneDraft, TuneField, TuneValue, clutch_rare_pct, preset_card_lines};
use crate::star_text_fields::tests::{assert_localized, has_cjk_or_fullwidth};
use fm27_tuner_core::{
    HeroConfig, HeroMode, HeroPlayerEntry, HeroPresetKind, HeroPresetSpec, HeroSaltLockMode, Lang,
    vocab::{self, GameTerm, PlayerTrait, ZH_TW_FORBIDDEN_SIMPLIFIED},
};

#[test]
fn five_languages_cover_every_new_template_and_its_arguments() {
    let keys = [
        SaveOverrides,
        BackToPreset,
        SaveNote,
        StyleHint,
        CarryHint,
        ApplyKeeperHint,
        BaseFlairFloorHint,
        FlairBandHint,
        DribFloorHint,
        TouchFloorHint,
        RareBoostHint,
        RareRateHint,
        ClutchBoostHint,
        PlayerTraitsHint,
        DiscardTuneTitle,
        DrawerSub,
        UnsavedCount,
        BusyContext,
        ConflictContext,
        MatchChangeNote,
        NoteHeader,
        RailOnNote,
        RailInvalid,
        Reveal,
        InvalidHookHead,
        InvalidZipHead,
        InvalidZip,
        ChipInvalid,
    ];
    assert_eq!(&super::ALL[SaveOverrides as usize..], keys);
    for key in keys {
        assert_localized(|lang| text(key, lang));
        assert!(
            Lang::ALL
                .iter()
                .any(|&lang| text(key, lang) != text(key, Lang::En))
        );
        for lang in Lang::ALL {
            let args = [
                ("uid", "42"),
                ("preset", "A"),
                ("n", "3"),
                ("secs", "5"),
                ("change", "X"),
                ("apply", vocab::deploy_action(lang)),
            ];
            let rendered = fill(key, lang, &args);
            assert!(!rendered.contains(['{', '}']), "{key:?} {rendered}");
            for word in [
                "archetype",
                "ppm",
                "salt",
                "raw_flair",
                "zone",
                "plan a",
                "plan b",
                "plan_",
            ] {
                assert!(
                    !rendered.to_ascii_lowercase().contains(word),
                    "{key:?} {rendered}"
                );
            }
            if matches!(lang, Lang::En | Lang::Ko) {
                assert!(!has_cjk_or_fullwidth(&rendered), "{key:?} {rendered}");
            }
            if lang == Lang::ZhTw {
                for form in ZH_TW_FORBIDDEN_SIMPLIFIED {
                    assert!(!rendered.contains(form), "{key:?} {rendered}");
                }
            }
        }
    }
}

#[test]
fn drawer_and_rail_use_shared_names() {
    for lang in Lang::ALL {
        let hint = |key| fill(key, lang, &[]);
        assert!(hint(CarryHint).contains(vocab::player_trait_name(PlayerTrait::RunsWithBallOften, lang)));
        assert!(hint(BaseFlairFloorHint).contains(vocab::game_term(GameTerm::Flair, lang)));
        assert!(hint(TouchFloorHint).contains(vocab::game_term(GameTerm::FirstTouch, lang)));
        assert!(hint(PlayerTraitsHint).contains(text(TraitPack, lang)));
        assert!(hint(StyleHint).contains(text(Inherit, lang)));
        assert!(hint(MatchChangeNote).contains(text(Title, lang)));
        assert!(hint(RailOnNote).contains(vocab::hero_mode_name(HeroMode::On, lang)));
        assert!(hint(RailOnNote).contains(vocab::star_flair_feature_name(lang)));
        assert!(hint(RailOnNote).contains(text(Title, lang)));
        assert!(hint(InvalidHookHead).contains(text(Title, lang)));
        assert!(hint(RareBoostHint).contains(text(OnBall, lang)));
        assert!(hint(RareRateHint).contains(TuneField::Salt.label(lang)));
        let drawer = fill(DrawerSub, lang, &[("uid", "42"), ("preset", "Sample")]);
        assert!(drawer.contains(&format!("{} 42", vocab::player_id_label(lang))));
        assert!(drawer.contains("Sample"));
        assert!(fill(UnsavedCount, lang, &[("n", "13")]).contains("13"));
        let busy = fill(BusyContext, lang, &[("secs", "17"), ("change", "{X}")]);
        assert!(busy.contains("17") && busy.contains("{X}") && busy.contains("heroes.cfg.lock"));
        assert!(fill(ConflictContext, lang, &[("change", "{X}")]).contains("{X}"));
        let apply = vocab::deploy_action(lang);
        for key in [InvalidZipHead, InvalidZip] {
            assert!(fill(key, lang, &[("apply", apply)]).contains(apply));
        }
    }
    assert_eq!(
        fill(StyleHint, Lang::En, &[]),
        "Replaces the preset's player traits (Preset = follow the preset)."
    );
    assert_eq!(
        fill(StyleHint, Lang::ZhTw, &[]),
        "取代預設組的球員習慣（跟隨預設＝照預設組）"
    );
}

#[test]
fn summaries_distinguish_each_operation_and_list_all_tuned_fields() {
    let preset = HeroPresetKind::Overload;
    let removed = RemovedInfo::from(&HeroPlayerEntry::new(7, preset));
    let mut draft = TuneDraft::new(7);
    draft.edit(None, TuneField::Flair, Some(TuneValue::Flair(83, 91)));
    draft.edit(Some(TuneValue::Drib(9)), TuneField::Drib, None);
    let cases = [
        (
            Edit::Add {
                uid: 7,
                preset,
                note: String::new(),
            },
            "加入 球員 ID 7 · 全開",
            "Add Player ID 7 · All-Out",
        ),
        (
            Edit::SetPreset(7, preset),
            "球員 ID 7 · 全開",
            "Player ID 7 · All-Out",
        ),
        (
            Edit::SetNote(7, preset, String::new()),
            "球員 ID 7 · 備註",
            "Player ID 7 · Note",
        ),
        (
            Edit::SetMode(HeroMode::Observe),
            "英雄模式 · 僅記日誌",
            "Hero Mode · Log Only",
        ),
        (
            Edit::Remove(removed.clone()),
            "移除 球員 ID 7",
            "Remove Player ID 7",
        ),
        (Edit::Readd(removed), "重新加入 球員 ID 7", "Re-add Player ID 7"),
        (
            Edit::Tune(draft),
            "微調 · 球員 ID 7 · 才華臨場區間、盤帶臨場下限",
            "Tune · Player ID 7 · Live Flair Band, Live Dribbling Floor",
        ),
    ];
    for (edit, tw, en) in cases {
        assert_eq!(edit.summary(Lang::ZhTw), tw);
        assert_eq!(edit.summary(Lang::En), en);
        for lang in Lang::ALL {
            let summary = edit.summary(lang);
            assert!(summary.contains(match edit {
                Edit::SetMode(_) => text(Title, lang),
                _ => vocab::player_id_label(lang),
            }));
        }
    }
}

#[test]
fn clutch_rate_requires_both_features_and_preserves_high_targets() {
    let mut config = HeroConfig::default();
    config
        .players
        .push(HeroPlayerEntry::new(7, HeroPresetKind::Overload));
    let mut hero = config.resolve_player(7).unwrap();
    assert_eq!(clutch_rare_pct(&hero), Some(90));
    hero.spec.rare_prob_pct = 86;
    assert_eq!(clutch_rare_pct(&hero), Some(95));
    hero.spec.rare_prob_pct = 98;
    assert_eq!(clutch_rare_pct(&hero), Some(98));
    hero.spec.zone_mask = 0;
    assert_eq!(clutch_rare_pct(&hero), None);
    hero.spec.zone_mask = vocab::ClutchTrigger::Trailing.bit();
    hero.spec.salt_lock = HeroSaltLockMode::Off;
    assert_eq!(clutch_rare_pct(&hero), None);
}

#[test]
fn preset_cards_follow_custom_numbers_traits_and_active_boosts() {
    let mut spec = HeroPresetSpec::DEFAULT_OVERLOAD;
    let original = preset_card_lines(&spec, Lang::En).join(" ");
    for value in ["95–105", "30", "75%", "Clutch Boost", "Tries Tricks"] {
        assert!(original.contains(value), "{original}");
    }
    spec.flair_rolled_min = 71;
    spec.flair_rolled_max = 92;
    spec.drib_rolled_floor = 17;
    spec.ft_rolled_floor = 11;
    spec.raw_flair_floor = 89;
    spec.rare_prob_pct = 83;
    spec.ppm_mask = PlayerTrait::RunsWithBallOften.bit();
    spec.zone_mask = 0;
    for lang in Lang::ALL {
        let card = preset_card_lines(&spec, lang).join(" ");
        for value in ["71–92", "17", "11", "89", "83%", TuneField::Carry.label(lang)] {
            assert!(card.contains(value), "{card}");
        }
        assert!(!card.contains(TuneField::Zone.label(lang)));
        assert!(!card.contains(vocab::player_trait_name(PlayerTrait::TriesTricks, lang)));
    }
    spec.salt_lock = HeroSaltLockMode::Off;
    spec.ppm_mask = 0;
    let plain = preset_card_lines(&spec, Lang::En).join(" ");
    assert!(!plain.contains('%'));
    assert!(plain.contains("Rare Boost Off"), "{plain}");
    assert!(plain.contains("Player Traits Off"), "{plain}");
}

#[test]
fn v23_hero_strings_enforce_mainland_fm_terms_and_five_lang_consistency() {
    assert_eq!(text(Inherit, Lang::ZhCn), "跟随预设");
    assert_eq!(text(BackToPreset, Lang::ZhCn), "改回预设");
    assert_eq!(text(Samba, Lang::ZhTw), "桑巴");
    assert_eq!(text(SaveOverrides, Lang::En), "Save changes");
    assert_eq!(text(DribFloor, Lang::En), "Live Dribbling Floor");
    assert_eq!(text(TouchFloor, Lang::En), "Live First Touch Floor");
    assert_eq!(text(FlairBand, Lang::Ja), "試合中直観力の範囲");
    assert!(fill(MatchChangeNote, Lang::ZhTw, &[]).contains("重放"));
    assert!(fill(MatchChangeNote, Lang::Ko, &[]).contains("다시 보기"));
    assert!(text(ConflictReloaded, Lang::ZhTw).contains("重新讀取"));
    assert!(text(ConflictReloaded, Lang::ZhCn).contains("重新读取"));
    assert!(!text(InvalidLead, Lang::ZhTw).contains("讀得到，但格式有誤，無法讀取"));
    assert!(!text(ConflictContext, Lang::Ko).contains("서랍"));
    assert!(!text(ConflictContext, Lang::Ja).contains("ドロワー"));
    for &key in super::ALL {
        assert!(!text(key, Lang::ZhCn).contains('「') && !text(key, Lang::ZhCn).contains('」'), "{key:?}");
        assert!(!text(key, Lang::Ja).contains("フォルダー"), "{key:?}");
        assert!(!text(key, Lang::Ko).contains("사용자 설정"), "{key:?}");
    }
}
