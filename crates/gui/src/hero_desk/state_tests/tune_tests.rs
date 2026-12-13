use super::*;
use crate::hero_tune::{TuneField as F, TuneSource as S, TuneValue as V};
use fm27_tuner_core::{
    ALLOWED_HERO_PPM_MASK, ALLOWED_HERO_ZONE_MASK, HERO_PPM_PMOK, HERO_PPM_PMOO, HERO_PPM_PMPO,
    HERO_PPM_PMRO, HERO_PPM_PMTT, HeroArchetype::*, HeroSaltLockMode::*,
};

const TWO: &str = "hero_player 7 steady\nhero_player 8 overload";
const CUSTOM: &str = "hero_player 7 overload archetype=street carry=1 gk=1 raw_flair=88 flair=1..7 drib=10 ft=9 salt=off rare=42 zone=trailing ppm=PMok";

fn opened(source: &str) -> Desk {
    let mut desk = loaded(source);
    let read = desk.open_tune(7).unwrap();
    desk.finish_read(&read, snapshot(source, "opened"), UNIX_EPOCH);
    desk
}

fn check(desk: &Desk, field: F, value: V, source: S, changed: bool) {
    let row = desk.tune_view().unwrap().row(field);
    assert_eq!((row.value, row.source, row.changed), (value, source, changed));
}

#[test]
fn opens_one_listed_player_and_uses_the_fresh_snapshot() {
    let mut desk = Desk::for_game_dir(Some(Path::new("A")));
    assert!(desk.open_tune(7).is_none());
    let read = desk.begin_reload().unwrap();
    desk.finish_read(
        &read,
        Load::Snapshot(HeroFileState::Missing, "absent"),
        UNIX_EPOCH,
    );
    assert!(desk.open_tune(7).is_none());
    let read = desk.begin_reload().unwrap();
    desk.finish_read(&read, snapshot(TWO, "A"), UNIX_EPOCH);
    assert!(desk.open_tune(6).is_none());
    let read = desk.open_tune(7).unwrap();
    assert!(desk.open_tune(8).is_none());
    desk.finish_read(
        &read,
        snapshot("hero_player 7 steady ft=9\nhero_player 8 overload", "B"),
        UNIX_EPOCH,
    );
    assert_eq!(desk.tune().unwrap().uid(), 7);
    check(&desk, F::Ft, V::Ft(9), S::Custom, false);
    assert!(!desk.roster.has_pending_input());
    let read = desk.open_tune(8).unwrap();
    desk.finish_read(&read, snapshot(TWO, "C"), UNIX_EPOCH);
    assert_eq!(desk.tune().unwrap().uid(), 8);
    check(&desk, F::Ft, V::Ft(6), S::Preset, false);
    assert!(desk.close_tune(false));
    assert!(desk.tune().is_none());
    let write = desk.plan_set_mode(HeroMode::On).unwrap();
    desk.finish_write(&write, Err(io_error()));
    assert_eq!(desk.file(), &DeskFile::Pending);
    assert!(desk.open_tune(7).is_none());
}

#[test]
fn all_fields_distinguish_unchanged_custom_and_explicit_reset() {
    let mut desk = opened(CUSTOM);
    let fields = [
        (F::Archetype, V::Archetype(Street), V::Archetype(Default)),
        (F::Carry, V::Carry(true), V::Carry(false)),
        (F::AllowGk, V::AllowGk(true), V::AllowGk(false)),
        (F::RawFlair, V::RawFlair(88), V::RawFlair(98)),
        (F::Flair, V::Flair(1, 7), V::Flair(95, 105)),
        (F::Drib, V::Drib(10), V::Drib(30)),
        (F::Ft, V::Ft(9), V::Ft(6)),
        (F::Salt, V::Salt(Off), V::Salt(OnBallMod3)),
        (F::Rare, V::Rare(42), V::Rare(75)),
        (F::Zone, V::Zone(1), V::Zone(ALLOWED_HERO_ZONE_MASK)),
        (
            F::Ppm,
            V::Ppm(HERO_PPM_PMOK),
            V::Ppm(ALLOWED_HERO_PPM_MASK & !HERO_PPM_PMRO),
        ),
    ];
    for (field, saved, _) in fields {
        check(&desk, field, saved, S::Custom, false);
    }
    for (field, _, inherited) in fields {
        desk.reset_tune(field);
        check(&desk, field, inherited, S::Preset, true);
    }
    assert!(desk.tune().unwrap().is_dirty());
    for (field, saved, _) in fields {
        desk.set_tune(saved);
        check(&desk, field, saved, S::Custom, false);
    }
    assert!(!desk.tune().unwrap().is_dirty());
    for (field, _, _) in fields {
        desk.reset_tune(field);
    }
    let job = desk.plan_save_tune().unwrap();
    assert_eq!(
        job.prepare(Lang::En).unwrap().players,
        [HeroPlayerEntry::new(7, Overload)]
    );
}

#[test]
fn pack_and_custom_traits_replace_each_other_and_keep_carry_separate() {
    let mut desk = opened("hero_player 7 overload");
    let pack = HERO_PPM_PMTT | HERO_PPM_PMOO | HERO_PPM_PMPO;
    desk.set_tune(V::Archetype(Samba));
    desk.set_tune(V::Carry(true));
    check(&desk, F::Ppm, V::Ppm(pack), S::Pack(Samba), false);
    let view = desk.tune_view().unwrap();
    assert!(!view.pack_replaced());
    assert_eq!(view.resolved.spec.ppm_mask, pack);
    assert!(view.resolved.request_carry_pmro);
    desk.set_tune(V::Ppm(0));
    check(&desk, F::Ppm, V::Ppm(0), S::Custom, true);
    assert!(desk.tune_view().unwrap().pack_replaced());
    assert_eq!(desk.tune_view().unwrap().resolved.spec.ppm_mask, 0);
    desk.set_tune(V::Carry(false));
    assert!(!desk.tune_view().unwrap().resolved.request_carry_pmro);
    desk.set_tune(V::Ppm(HERO_PPM_PMOK | HERO_PPM_PMRO));
    let view = desk.tune_view().unwrap();
    assert_eq!(view.resolved.spec.ppm_mask, HERO_PPM_PMOK);
    assert!(view.resolved.request_carry_pmro);
    check(&desk, F::Carry, V::Carry(false), S::Preset, false);
    check(
        &desk,
        F::Ppm,
        V::Ppm(HERO_PPM_PMOK | HERO_PPM_PMRO),
        S::Custom,
        true,
    );
    desk.reset_tune(F::Ppm);
    check(&desk, F::Ppm, V::Ppm(pack), S::Pack(Samba), false);
    assert!(!desk.tune_view().unwrap().resolved.request_carry_pmro);
    desk.set_tune(V::Archetype(Default));
    assert!(!desk.tune().unwrap().is_dirty());
}

#[test]
fn follows_the_file_preset_and_preserves_custom_values_equal_to_it() {
    let mut desk = opened("hero_preset steady 66 22 50 8 3 off 49 none PMro\nhero_player 7 steady");
    check(&desk, F::Ppm, V::Ppm(HERO_PPM_PMRO), S::Preset, false);
    assert!(desk.tune_view().unwrap().resolved.request_carry_pmro);
    check(&desk, F::RawFlair, V::RawFlair(66), S::Preset, false);
    desk.set_tune(V::RawFlair(66));
    check(&desk, F::RawFlair, V::RawFlair(66), S::Custom, true);
    desk.set_tune(V::Ppm(0));
    assert!(!desk.tune_view().unwrap().resolved.request_carry_pmro);
    let job = desk.plan_save_tune().unwrap();
    let cfg = job.prepare(Lang::En).unwrap();
    assert_eq!(cfg.players[0].raw_flair_override, Some(66));
    assert_eq!(cfg.players[0].ppm_override, Some(0));
}

#[test]
fn invalid_values_stay_visible_and_block_the_job_in_every_language() {
    let mut desk = opened(TWO);
    for (field, value) in [
        (F::RawFlair, V::RawFlair(-1)),
        (F::RawFlair, V::RawFlair(101)),
        (F::RawFlair, V::RawFlair(256)),
        (F::Flair, V::Flair(-1, 4)),
        (F::Flair, V::Flair(5, 4)),
        (F::Flair, V::Flair(100, 106)),
        (F::Drib, V::Drib(-1)),
        (F::Drib, V::Drib(31)),
        (F::Ft, V::Ft(-1)),
        (F::Ft, V::Ft(13)),
        (F::Rare, V::Rare(32)),
        (F::Rare, V::Rare(101)),
        (F::Rare, V::Rare(331)),
        (F::Zone, V::Zone(8)),
        (F::Ppm, V::Ppm(1)),
    ] {
        desk.set_tune(value);
        check(&desk, field, value, S::Custom, true);
        for lang in Lang::ALL {
            let errors = desk.tune().unwrap().errors(lang);
            assert_eq!(errors.len(), 1, "{value:?}");
            assert_eq!(errors[0].0, field);
            assert!(errors[0].1.contains(field.label(lang)));
            assert!(!errors[0].1.contains('{'));
        }
        assert!(desk.plan_save_tune().is_none(), "{value:?}");
        assert!(!desk.input_locked());
        desk.reset_tune(field);
        assert!(desk.tune().unwrap().errors(Lang::En).is_empty());
    }
    desk.set_tune(V::Rare(-1));
    desk.set_tune(V::Flair(2, 1));
    let errors = desk.tune().unwrap().errors(Lang::ZhTw);
    assert_eq!(errors.len(), 2);
    assert!(errors[0].1.contains("下限"));
    assert!(errors[1].1.contains("稀有升級率"));
    assert_eq!(desk.config().unwrap().players[0], HeroPlayerEntry::new(7, Steady));
}

#[test]
fn legal_limits_can_be_saved_including_an_empty_mask_and_a_single_value_band() {
    for (raw, band, drib, ft, rate, zone, ppm) in [
        (0, (0, 0), 0, 0, 33, 0, 0),
        (
            100,
            (105, 105),
            30,
            12,
            100,
            ALLOWED_HERO_ZONE_MASK,
            ALLOWED_HERO_PPM_MASK,
        ),
        (98, (0, 105), 15, 6, 75, 2, HERO_PPM_PMRO),
    ] {
        let mut desk = opened(TWO);
        assert!(desk.plan_save_tune().is_none());
        for value in [
            V::RawFlair(raw),
            V::Flair(band.0, band.1),
            V::Drib(drib),
            V::Ft(ft),
            V::Rare(rate),
            V::Zone(zone),
            V::Ppm(ppm),
            V::Archetype(Acrobat),
            V::Carry(true),
            V::AllowGk(true),
            V::Salt(OnBallMod3),
        ] {
            desk.set_tune(value);
        }
        assert!(desk.tune().unwrap().errors(Lang::En).is_empty());
        let job = desk.plan_save_tune().unwrap();
        let cfg = job.prepare(Lang::En).unwrap();
        let p = &cfg.players[0];
        assert_eq!(p.raw_flair_override, Some(raw as u8));
        assert_eq!(p.flair_band_override, Some(band));
        assert_eq!(p.drib_floor_override, Some(drib));
        assert_eq!(p.ft_floor_override, Some(ft));
        assert_eq!(p.rare_prob_override, Some(rate as u8));
        assert_eq!(p.zone_mask_override, Some(zone));
        assert_eq!(p.ppm_override, Some(ppm));
        assert_eq!(p.archetype, Acrobat);
        assert!(p.carry && p.allow_gk);
        assert_eq!(p.salt_lock_override, Some(OnBallMod3));
        assert_eq!(cfg.players[1], HeroPlayerEntry::new(8, Overload));
    }
}

#[test]
fn closing_switching_and_changing_folders_require_consent_only_for_dirty_input() {
    let mut desk = opened(TWO);
    desk.set_tune(V::Rare(71));
    assert!(desk.roster.has_pending_input());
    assert!(!desk.close_tune(false));
    assert!(desk.open_tune(8).is_none());
    assert!(desk.open_tune(7).is_none());
    assert!(!desk.change_folder(Path::new("B"), false));
    assert_eq!(desk.take_folder().unwrap(), Path::new("B"));
    check(&desk, F::Rare, V::Rare(71), S::Custom, true);
    desk.discard_tune();
    check(&desk, F::Rare, V::Rare(33), S::Preset, false);
    assert!(!desk.roster.has_pending_input());
    desk.set_tune(V::Rare(72));
    assert!(desk.close_tune(true));
    assert!(desk.tune().is_none());
    assert!(!desk.roster.has_pending_input());
    let mut desk = opened(TWO);
    desk.set_tune(V::Rare(73));
    assert!(!desk.change_folder(Path::new("B"), false));
    assert!(desk.change_folder(Path::new("B"), true));
    assert!(desk.tune().is_none());
    assert!(desk.fingerprint().is_none());
    assert!(!desk.roster.has_pending_input());
}

fn assert_locked(desk: &mut Desk) {
    assert!(desk.input_locked());
    desk.reset_tune(F::Drib);
    desk.set_tune(V::Ft(7));
    desk.discard_tune();
    assert!(!desk.close_tune(true));
    assert!(desk.open_tune(8).is_none());
    assert!(desk.plan_save_tune().is_none());
    assert_eq!(desk.tune().unwrap().changed_fields(), [F::Drib]);
}

#[test]
fn locks_inputs_for_writes_reads_and_language_changes_without_losing_edits() {
    let mut desk = opened(TWO);
    desk.set_tune(V::Drib(16));
    let read = desk.begin_reload().unwrap();
    assert_locked(&mut desk);
    desk.finish_read(&read, snapshot(TWO, "B"), UNIX_EPOCH);
    let job = desk.plan_set_preset(7, Showman).unwrap();
    assert_locked(&mut desk);
    assert!(desk.language_changed(Lang::En, Lang::Ko).is_none());
    let read = desk
        .finish_write(&job, Ok(success(&job, HeroBackup::Created)))
        .refresh();
    assert_locked(&mut desk);
    let language = desk
        .finish_read(&read, snapshot("hero_player 7 showman ft=11", "C"), UNIX_EPOCH)
        .refresh();
    assert_locked(&mut desk);
    desk.finish_read(&language, snapshot("hero_player 8 steady", "D"), UNIX_EPOCH);
    assert!(!desk.input_locked());
    check(&desk, F::Drib, V::Drib(16), S::Custom, true);
    check(&desk, F::Ft, V::Ft(11), S::Custom, false);
    check(&desk, F::Flair, V::Flair(85, 100), S::Preset, false);
    assert!(
        desk.tune()
            .unwrap()
            .refreshed_note(Lang::ZhTw)
            .unwrap()
            .contains("1 項")
    );
    let save = desk.plan_save_tune().unwrap();
    assert_eq!(save.expected, "C");
    assert_locked(&mut desk);
    let cfg = save.prepare(Lang::En).unwrap();
    assert_eq!(cfg.players[0].preset, Showman);
    assert_eq!(cfg.players[0].ft_floor_override, Some(11));
    assert_eq!(cfg.players[0].drib_floor_override, Some(16));
}

#[test]
fn busy_tune_retry_keeps_the_folder_and_defers_language_until_completion() {
    let mut desk = opened(TWO);
    desk.set_tune(V::Ft(10));
    let write = desk.plan_save_tune().unwrap();
    desk.finish_write(&write, Err(HeroFileError::Busy));
    assert!(!desk.change_folder(Path::new("B"), false));
    assert!(!desk.change_folder(Path::new("B"), true));
    assert!(desk.take_folder().is_none());
    assert!(desk.language_changed(Lang::En, Lang::Ja).is_none());
    assert!(desk.pending_language_read().is_none());
    assert_eq!(
        desk.feedback.dialog.as_ref().map(|d| &d.error),
        Some(&HeroFileError::Busy)
    );
    let retry = desk.retry_busy().unwrap();
    assert_eq!(retry.request.path, heroes_path(Path::new("A")));
    assert_eq!(retry.prepare(Lang::En), write.prepare(Lang::En));
    assert!(desk.retry_busy().is_none());
    let outcome = success(&retry, HeroBackup::Created);
    let load = Load::Snapshot(HeroFileState::Valid(outcome.config.clone()), "B");
    let read = desk.finish_write(&retry, Ok(outcome)).refresh();
    let language = desk.finish_read(&read, load, UNIX_EPOCH).refresh();
    assert!(matches!(language.reason, ReadReason::Language));
    assert!(desk.input_locked());
    desk.finish_read(&language, snapshot(TWO, "C"), UNIX_EPOCH);
    assert!(!desk.input_locked());
    check(&desk, F::Ft, V::Ft(10), S::Custom, false);
}

#[test]
fn busy_retries_the_same_save_and_success_shows_the_next_read() {
    let mut desk = opened(TWO);
    desk.set_tune(V::Ft(10));
    let write = desk.plan_save_tune().unwrap();
    assert_eq!(write.expected, "opened");
    desk.finish_write(&write, Err(HeroFileError::Busy));
    assert_eq!(desk.feedback.dialog.as_ref().unwrap().error, HeroFileError::Busy);
    check(&desk, F::Ft, V::Ft(10), S::Custom, true);
    let retry = desk.retry_busy().unwrap();
    assert_eq!(write.prepare(Lang::En), retry.prepare(Lang::En));
    let read = desk
        .finish_write(&retry, Ok(success(&retry, HeroBackup::KeptExisting)))
        .refresh();
    assert!(!desk.tune().unwrap().is_dirty());
    assert!(desk.input_locked());
    assert!(desk.plan_save_tune().is_none());
    desk.finish_read(&read, snapshot("hero_player 7 showman ft=5", "new"), UNIX_EPOCH);
    check(&desk, F::Ft, V::Ft(5), S::Custom, false);
    assert!(!desk.roster.has_pending_input());
    assert!(desk.tune().unwrap().refreshed_note(Lang::En).is_none());
    assert_eq!(desk.feedback.toasts, [HeroToast::KeptExisting]);
}

fn conflict(desk: &mut Desk, load: Load<&'static str>) {
    let write = desk.plan_save_tune().unwrap();
    let read = desk.finish_write(&write, Err(HeroFileError::Conflict)).refresh();
    assert!(desk.input_locked());
    desk.finish_read(&read, load, UNIX_EPOCH);
    assert_eq!(
        desk.feedback.dialog.as_ref().unwrap().error,
        HeroFileError::Conflict
    );
    assert!(desk.retry_busy().is_none());
    assert!(desk.input_locked());
    assert!(desk.plan_save_tune().is_none());
    assert!(desk.close_dialog().is_none());
    assert!(!desk.input_locked());
}

#[test]
fn conflict_keeps_only_differences_including_removals_and_never_queues_a_save() {
    let mut desk = opened(CUSTOM);
    desk.reset_tune(F::Ft);
    desk.set_tune(V::Rare(60));
    desk.set_tune(V::Drib(25));
    conflict(
        &mut desk,
        snapshot("hero_player 7 steady ft=8 rare=60 drib=21 # theirs", "C"),
    );
    assert_eq!(desk.tune().unwrap().changed_fields(), [F::Drib, F::Ft]);
    check(&desk, F::Ft, V::Ft(6), S::Preset, true);
    check(&desk, F::Rare, V::Rare(60), S::Custom, false);
    check(&desk, F::Drib, V::Drib(25), S::Custom, true);
    check(&desk, F::RawFlair, V::RawFlair(98), S::Preset, false);
    assert!(desk.tune().unwrap().refreshed_note(Lang::En).is_none());
    let next = desk.plan_save_tune().unwrap();
    assert_eq!(next.expected, "C");
    let expected = HeroConfig::parse_strict("hero_player 7 steady rare=60 drib=25 # theirs").unwrap();
    assert_eq!(next.prepare(Lang::En).unwrap(), expected);
    let read = desk.finish_write(&next, Err(HeroFileError::Conflict)).refresh();
    desk.finish_read(
        &read,
        snapshot("hero_player 7 steady rare=70 drib=25", "D"),
        UNIX_EPOCH,
    );
    check(&desk, F::Rare, V::Rare(70), S::Custom, false);
    assert!(!desk.tune().unwrap().is_dirty());
    assert!(!desk.roster.has_pending_input());
    assert!(desk.close_dialog().is_none());
    assert!(desk.plan_save_tune().is_none());
}

#[test]
fn conflict_reports_exactly_the_skipped_fields_for_a_missing_player_or_file() {
    for load in [
        snapshot("hero_player 8 steady", "B"),
        Load::Snapshot(HeroFileState::Missing, "B"),
    ] {
        let mut desk = opened(CUSTOM);
        desk.reset_tune(F::Archetype);
        desk.set_tune(V::Ppm(0));
        desk.set_tune(V::Rare(72));
        desk.reset_tune(F::Salt);
        conflict(&mut desk, load);
        assert!(desk.tune().is_none());
        assert_eq!(desk.feedback.toasts.len(), 1);
        for lang in Lang::ALL {
            let message = desk.feedback.toasts[0].message(lang);
            assert!(message.contains('7'));
            for field in [F::Archetype, F::Salt, F::Rare, F::Ppm] {
                assert!(message.contains(field.label(lang)), "{message}");
            }
            assert!(!message.contains(F::Drib.label(lang)));
            assert!(!message.contains('{'));
            for code in ["ppm", "archetype", "salt", "Plan A", "Plan B", "UID"] {
                assert!(!message.contains(code), "{message}");
            }
        }
    }
}

#[test]
fn untrusted_reads_keep_the_draft_read_only_until_a_trusted_roster_returns() {
    let invalid = HeroFileInvalid::NotUtf8;
    for load in [
        Load::Error(io_error()),
        Load::Snapshot(HeroFileState::Invalid(invalid), "I"),
        Load::NoPluginDir,
    ] {
        let mut desk = opened(TWO);
        desk.set_tune(V::Drib(16));
        conflict(&mut desk, load);
        assert!(desk.roster.has_pending_input());
        assert!(desk.tune_view().is_none());
        assert!(desk.plan_save_tune().is_none());
        assert!(desk.open_tune(7).is_none());
        desk.set_tune(V::Drib(5));
        desk.reset_tune(F::Drib);
        let read = desk.begin_reload().unwrap();
        desk.finish_read(&read, snapshot("hero_player 7 overload", "C"), UNIX_EPOCH);
        check(&desk, F::Drib, V::Drib(16), S::Custom, true);
        let read = desk.begin_reload().unwrap();
        desk.finish_read(
            &read,
            Load::Snapshot(HeroFileState::Missing, "missing"),
            UNIX_EPOCH,
        );
        assert!(desk.tune().is_none());
        assert!(!desk.roster.has_pending_input());
    }
}

#[test]
fn rejected_save_keeps_edits_and_a_failed_read_after_success_never_resends_them() {
    let mut desk = opened(TWO);
    desk.set_tune(V::Ft(8));
    let job = desk.plan_save_tune().unwrap();
    desk.finish_write(
        &job,
        Err(HeroFileError::Rejected(vec!["first".into(), "second".into()])),
    );
    assert_eq!(desk.feedback.toasts[0].message(Lang::En), "first");
    check(&desk, F::Ft, V::Ft(8), S::Custom, true);
    let job = desk.plan_save_tune().unwrap();
    let read = desk
        .finish_write(&job, Ok(success(&job, HeroBackup::Created)))
        .refresh();
    desk.finish_read(&read, Load::Error(io_error()), UNIX_EPOCH);
    assert!(!desk.tune().unwrap().is_dirty());
    assert!(desk.plan_save_tune().is_none());
    let read = desk.begin_reload().unwrap();
    desk.finish_read(&read, snapshot(TWO, "C"), UNIX_EPOCH);
    check(&desk, F::Ft, V::Ft(6), S::Preset, false);
}

#[test]
fn editing_tune_requires_a_new_removal_warning() {
    let mut desk = opened(TWO);
    let now = Instant::now();
    assert!(desk.press_remove(7, now).is_none());
    desk.set_tune(V::Ft(10));
    assert!(desk.press_remove(7, now + Duration::from_secs(1)).is_none());
    let lines = desk.roster.armed.as_ref().unwrap().player.warnings(Lang::ZhTw);
    assert_eq!(lines[1], "移除後還會捨棄 1 項未儲存的微調。");
    let job = desk.press_remove(7, now + Duration::from_secs(2)).unwrap();
    assert!(job.prepare(Lang::En).unwrap().find_player(7).is_none());
}

#[test]
fn discarding_tune_clears_the_unsaved_removal_warning() {
    let mut desk = opened(TWO);
    let now = Instant::now();
    desk.set_tune(V::Ft(10));
    assert!(desk.press_remove(7, now).is_none());
    desk.discard_tune();
    assert!(desk.press_remove(7, now).is_none());
    let lines = desk.roster.armed.as_ref().unwrap().player.warnings(Lang::ZhTw);
    assert_eq!(lines.len(), 1);
}

#[test]
fn closing_tune_cancels_pending_removal() {
    let mut desk = opened(TWO);
    let now = Instant::now();
    desk.set_tune(V::Ft(10));
    assert!(desk.press_remove(7, now).is_none());
    assert!(desk.close_tune(true));
    assert!(desk.press_remove(7, now).is_none());
    let lines = desk.roster.armed.as_ref().unwrap().player.warnings(Lang::ZhTw);
    assert_eq!(lines.len(), 1);
}

#[test]
fn opening_and_resetting_tune_cancel_pending_removal() {
    let mut desk = loaded(TWO);
    let now = Instant::now();
    assert!(desk.press_remove(7, now).is_none());
    assert!(!desk.close_tune(true));
    assert!(desk.roster.armed.is_some());
    let read = desk.open_tune(7).unwrap();
    desk.finish_read(&read, snapshot(TWO, "opened"), UNIX_EPOCH);
    assert!(desk.roster.armed.is_none());
    desk.set_tune(V::Ft(10));
    assert!(desk.press_remove(7, now).is_none());
    desk.reset_tune(F::Ft);
    assert!(desk.press_remove(7, now).is_none());
    desk.discard_tune();
    assert!(desk.press_remove(7, now).is_some());
}

#[test]
fn unchanged_and_blocked_tuning_preserve_pending_removal() {
    let mut desk = opened(TWO);
    let now = Instant::now();
    desk.set_tune(V::Ft(10));
    assert!(desk.press_remove(7, now).is_none());
    desk.set_tune(V::Ft(10));
    desk.reset_tune(F::Drib);
    assert!(!desk.close_tune(false));
    assert!(desk.open_tune(8).is_none());
    assert!(!desk.change_folder(Path::new("B"), false));
    desk.set_tune(V::Ft(11));
    desk.reset_tune(F::Ft);
    desk.discard_tune();
    assert!(!desk.close_tune(true));
    desk.take_folder();
    assert!(desk.press_remove(7, now).is_some());
}

#[test]
fn removal_warns_about_unsaved_tuning_in_five_languages() {
    let mut desk = opened(TWO);
    desk.set_tune(V::Drib(18));
    desk.set_tune(V::Ft(10));
    assert!(desk.press_remove(7, Instant::now()).is_none());
    let player = &desk.roster.armed.as_ref().unwrap().player;
    for (lang, warning) in [
        (Lang::ZhTw, "移除後還會捨棄 2 項未儲存的微調。"),
        (Lang::ZhCn, "移除后还会丢弃 2 项未保存的微调。"),
        (Lang::En, "Removing this player will also discard unsaved tuning changes (2)."),
        (Lang::Ko, "삭제하면 저장하지 않은 조정 사항 2개도 사라집니다."),
        (Lang::Ja, "削除すると、未保存の調整2件も破棄されます。"),
    ] {
        let lines = player.warnings(lang);
        assert_eq!(lines.len(), 2);
        assert_eq!(lines[1], warning);
    }
}

#[test]
fn removal_warns_separately_about_saved_overrides_and_unsaved_tuning() {
    let mut desk = opened("hero_player 7 steady ft=5 drib=12");
    desk.reset_tune(F::Ft);
    assert!(desk.press_remove(7, Instant::now()).is_none());
    let lines = desk.roster.armed.as_ref().unwrap().player.warnings(Lang::ZhTw);
    assert_eq!(lines.len(), 2);
    assert!(lines[0].contains("2 項自訂設定不會還原"));
    assert_eq!(lines[1], "移除後還會捨棄 1 項未儲存的微調。");
}

#[test]
fn removal_omits_unsaved_tuning_for_another_player_or_a_clean_drawer() {
    let mut desk = opened(TWO);
    desk.set_tune(V::Ft(10));
    assert!(desk.press_remove(8, Instant::now()).is_none());
    let lines = desk.roster.armed.as_ref().unwrap().player.warnings(Lang::ZhTw);
    assert_eq!(lines, ["重新加入會以相同預設組與備註排到名單最後。"]);
    desk.discard_tune();
    assert!(desk.press_remove(7, Instant::now()).is_none());
    assert_eq!(desk.roster.armed.as_ref().unwrap().player.warnings(Lang::ZhTw), lines);
}

#[test]
fn removing_this_player_closes_immediately_and_preserves_other_warnings() {
    for uid in [8, 7] {
        let mut desk = opened(TWO);
        desk.set_tune(V::Drib(18));
        let now = Instant::now();
        assert!(desk.press_remove(uid, now).is_none());
        let job = desk.press_remove(uid, now).unwrap();
        let read = desk
            .finish_write(&job, Ok(success(&job, HeroBackup::KeptExisting)))
            .refresh();
        assert_eq!(desk.tune().is_none(), uid == 7);
        desk.finish_read(&read, Load::Error(io_error()), UNIX_EPOCH);
        assert!(desk.feedback.toasts.contains(&HeroToast::KeptExisting));
        assert!(
            desk.feedback
                .toasts
                .iter()
                .any(|t| matches!(t, HeroToast::Removed(_)))
        );
        assert_eq!(desk.roster.has_pending_input(), uid == 8);
        assert_eq!(
            desk.feedback
                .toasts
                .iter()
                .any(|t| t.message(Lang::ZhTw).contains("盤帶臨場下限")),
            uid == 7
        );
    }
}

#[test]
fn field_names_and_sources_use_five_languages() {
    for (lang, preset, custom, pack) in [
        (Lang::ZhTw, "跟隨預設", "已自訂", "跟隨組合（桑巴）"),
        (Lang::ZhCn, "跟随预设", "已自定义", "跟随组合（桑巴）"),
        (Lang::En, "Preset", "Custom", "From pack (Samba)"),
        (Lang::Ko, "프리셋", "사용자 지정", "특성 묶음 사용 (삼바)"),
        (Lang::Ja, "プリセット", "カスタム", "特性パック（サンバ）"),
    ] {
        assert_eq!(S::Preset.label(lang), preset);
        assert_eq!(S::Custom.label(lang), custom);
        assert_eq!(S::Pack(Samba).label(lang), pack);
        for field in F::ALL {
            let name = field.label(lang);
            assert!(!name.is_empty());
            assert!(!name.contains('{'));
        }
    }
    assert_eq!(F::Drib.label(Lang::En), "Live Dribbling Floor");
    assert_eq!(F::Ft.label(Lang::En), "Live First Touch Floor");
    assert_eq!(F::Archetype.label(Lang::Ja), "特性パック");
    assert_eq!(F::Archetype.label(Lang::Ko), "특성 묶음");
    assert_eq!(S::Pack(Street).label(Lang::ZhCn), "跟随组合（街头）");
    assert_eq!(S::Pack(Acrobat).label(Lang::Ko), "특성 묶음 사용 (아크로뱃)");
    let labels = F::ALL.map(|field| field.label(Lang::ZhTw));
    assert_eq!(
        labels,
        [
            "習慣組合",
            "經常帶球",
            "套用於門將",
            "基礎才華下限",
            "才華臨場區間",
            "盤帶臨場下限",
            "停球臨場下限",
            "稀有花式突破",
            "稀有升級率",
            "關鍵爆發",
            "球員習慣"
        ]
    );
}

#[test]
fn range_guidance_and_skipped_fields_use_readable_names() {
    let mut desk = opened(TWO);
    desk.set_tune(V::RawFlair(-1));
    desk.set_tune(V::Flair(90, 106));
    desk.set_tune(V::Drib(-1));
    desk.set_tune(V::Ft(13));
    for lang in Lang::ALL {
        let errors = desk.tune().unwrap().errors(lang);
        assert_eq!(errors.len(), 4);
        for ((_, message), max) in errors.iter().zip(["100", "105", "30", "12"]) {
            assert!(message.contains(max), "{message}");
        }
    }
    let read = desk.begin_reload().unwrap();
    desk.finish_read(&read, snapshot("hero_player 8 steady", "gone"), UNIX_EPOCH);
    let toast = &desk.feedback.toasts[0];
    assert!(
        toast
            .message(Lang::ZhTw)
            .contains("基礎才華下限、才華臨場區間、盤帶臨場下限、停球臨場下限")
    );
    assert!(
        toast
            .message(Lang::En)
            .contains("Base Flair Floor, Live Flair Band, Live Dribbling Floor, Live First Touch Floor")
    );
}

#[test]
fn an_invalid_edit_survives_a_roster_write_without_entering_the_file() {
    let mut desk = opened(TWO);
    desk.set_tune(V::Rare(31));
    desk.set_tune(V::Carry(true));
    let write = desk.plan_set_note(7, "new").unwrap();
    let expected = HeroConfig::parse_strict("hero_player 7 steady # new\nhero_player 8 overload").unwrap();
    assert_eq!(write.prepare(Lang::En).unwrap(), expected);
    let read = desk
        .finish_write(&write, Ok(success(&write, HeroBackup::Created)))
        .refresh();
    desk.finish_read(
        &read,
        Load::Snapshot(HeroFileState::Valid(expected), "B"),
        UNIX_EPOCH,
    );
    check(&desk, F::Rare, V::Rare(31), S::Custom, true);
    check(&desk, F::Carry, V::Carry(true), S::Custom, true);
    assert!(desk.plan_save_tune().is_none());
    desk.set_tune(V::Rare(45));
    assert!(desk.tune().unwrap().refreshed_note(Lang::En).is_none());
    let save = desk.plan_save_tune().unwrap();
    let saved = save.prepare(Lang::En).unwrap();
    assert_eq!(saved.players[0].rare_prob_override, Some(45));
    assert!(saved.players[0].carry);
    assert_eq!(saved.players[0].note.as_deref(), Some("new"));
}

#[test]
fn clean_removal_and_unchanged_writes_have_no_drawer_notice() {
    let mut desk = opened(TWO);
    desk.set_tune(V::Drib(12));
    let write = desk.plan_set_preset(7, Steady).unwrap();
    let mut outcome = success(&write, HeroBackup::NotNeeded);
    outcome.changed = false;
    let read = desk.finish_write(&write, Ok(outcome)).refresh();
    desk.finish_read(&read, snapshot(TWO, "B"), UNIX_EPOCH);
    check(&desk, F::Drib, V::Drib(12), S::Custom, true);
    assert!(desk.tune().unwrap().refreshed_note(Lang::En).is_none());
    desk.discard_tune();
    let read = desk.begin_reload().unwrap();
    desk.finish_read(&read, snapshot("hero_player 8 overload", "C"), UNIX_EPOCH);
    assert!(desk.tune().is_none());
    assert!(desk.feedback.toasts.is_empty());
}

#[test]
fn rare_boost_and_pack_options_show_localized_values() {
    use crate::hero_text::{pack_name, rare_boost_name};
    for (lang, on, off) in [
        (Lang::ZhTw, "持球啟用", "關閉"),
        (Lang::ZhCn, "持球启用", "关闭"),
        (Lang::En, "On Ball", "Off"),
        (Lang::Ko, "볼 소유 시", "끄기"),
        (Lang::Ja, "保持時オン", "オフ"),
    ] {
        assert_eq!(rare_boost_name(OnBallMod3, lang), on);
        assert_eq!(rare_boost_name(Off, lang), off);
        assert_eq!(pack_name(Default, lang), S::Preset.label(lang));
        for style in [Samba, Street, Acrobat] {
            assert!(S::Pack(style).label(lang).contains(pack_name(style, lang)));
        }
    }
}
