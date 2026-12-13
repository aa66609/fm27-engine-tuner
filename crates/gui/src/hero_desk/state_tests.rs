use super::*;
use crate::app::EditTarget;
use crate::hero_roster::PresetMenu;
use fm27_tuner_core::{HeroBackup, HeroFileInvalid, HeroFileState, HeroPlayerEntry};
use fm27_tuner_core::{HeroFileIoError, HeroFileIoStep, HeroPresetKind::*};
use std::time::UNIX_EPOCH;

type Desk = HeroDesk<&'static str>;

impl Completion {
    fn refresh(self) -> ReadJob {
        let Self::Read(read) = self else {
            panic!("expected refresh")
        };
        read
    }
}

fn snapshot(source: &str, fp: &'static str) -> Load<&'static str> {
    Load::Snapshot(
        HeroFileState::Valid(HeroConfig::parse_strict(source).unwrap()),
        fp,
    )
}

fn loaded(source: &str) -> Desk {
    let mut desk = Desk::for_game_dir(Some(Path::new("A")));
    let read = desk.begin_reload().unwrap();
    desk.finish_read(&read, snapshot(source, "A"), UNIX_EPOCH);
    desk
}

fn success(job: &WriteJob<&str>, backup: HeroBackup) -> HeroFileOutcome {
    HeroFileOutcome {
        config: job.prepare(Lang::En).unwrap(),
        created: false,
        changed: true,
        backup,
    }
}

fn io_error() -> HeroFileError {
    HeroFileError::Io(HeroFileIoError {
        step: HeroFileIoStep::Read,
        kind: std::io::ErrorKind::PermissionDenied,
        os_code: None,
    })
}

#[test]
fn only_same_read_pairs_are_writable() {
    let mut desk = loaded("hero_mode off");
    let job = desk.plan_set_mode(HeroMode::On).unwrap();
    assert_eq!(
        (desk.config().unwrap().mode, desk.fingerprint()),
        (HeroMode::Off, Some(&"A"))
    );
    assert_eq!(job.prepare(Lang::En).unwrap().mode, HeroMode::On);
    assert_eq!(job.expected, "A");
    let refresh = desk
        .finish_write(&job, Ok(success(&job, HeroBackup::NotNeeded)))
        .refresh();
    assert_eq!(desk.file(), &DeskFile::Pending);
    assert_eq!(
        (desk.config().unwrap().mode, desk.fingerprint(), desk.read_at()),
        (HeroMode::Off, None, None)
    );
    assert!(desk.plan_set_mode(HeroMode::Off).is_none());
    let now = UNIX_EPOCH + Duration::from_secs(1);
    desk.finish_read(&refresh, snapshot("hero_mode observe", "C"), now);
    assert_eq!(desk.read_at(), Some(now));
    assert_eq!(desk.config().unwrap().mode, HeroMode::Observe);
    assert_eq!(desk.fingerprint(), Some(&"C"));
    let next = desk.plan_add("42", "name", Showman).unwrap();
    assert_eq!(next.expected, "C");
    assert_eq!(next.prepare(Lang::En).unwrap().mode, HeroMode::Observe);
    let refresh = desk
        .finish_write(&next, Ok(success(&next, HeroBackup::KeptExisting)))
        .refresh();
    desk.finish_read(&refresh, Load::Error(io_error()), now);
    let HeroFileError::Io(io) = io_error() else {
        unreachable!()
    };
    assert_eq!(desk.file(), &DeskFile::SavedReadError(io));
    assert!(desk.file().message(Lang::ZhTw).unwrap().contains("待重新讀取"));
    assert!(desk.fingerprint().is_none());
    assert!(desk.plan_add("7", "", Showman).is_none());
    assert!(desk.feedback.toasts.contains(&HeroToast::KeptExisting));
    assert!(desk.feedback.toasts.contains(&HeroToast::SavedReadError(io)));
}

#[test]
fn single_flight_rejects_duplicate_and_late_completions() {
    let mut desk = loaded("hero_player 5 steady");
    let job = desk.plan_set_note(5, "A").unwrap();
    let Some(Request::Write(active)) = desk.busy() else {
        panic!("expected write")
    };
    assert_eq!(active.path, heroes_path(Path::new("A")));
    let edit = active.edit.clone();
    assert!(desk.plan_add("2", "", Showman).is_none());
    assert!(desk.plan_set_preset(5, Overload).is_none());
    assert!(desk.begin_reload().is_none());
    let read = desk
        .finish_write(&job, Ok(success(&job, HeroBackup::Created)))
        .refresh();
    let Some(Request::Read(active)) = desk.busy() else {
        panic!("expected refresh")
    };
    assert!(
        matches!(&active.reason, ReadReason::Saved { write, changed: true }
        if Arc::ptr_eq(write, &job.request) && write.edit == edit)
    );
    assert!(matches!(
        desk.finish_write(&job, Err(HeroFileError::Busy)),
        Completion::Ignored
    ));
    assert!(desk.feedback.dialog.is_none());
    assert!(desk.begin_reload().is_none());
    assert!(desk.plan_set_mode(HeroMode::On).is_none());
    desk.finish_read(&read, snapshot("hero_player 5 steady # A", "B"), UNIX_EPOCH);
    let next = desk.plan_set_note(5, "A").unwrap();
    assert!(matches!(
        desk.finish_write(&job, Err(HeroFileError::Conflict)),
        Completion::Ignored
    ));
    assert!(matches!(desk.busy(), Some(Request::Write(active)) if Arc::ptr_eq(active, &next.request)));
    let mut unchanged = success(&next, HeroBackup::NotNeeded);
    unchanged.changed = false;
    let again = desk.finish_write(&next, Ok(unchanged)).refresh();
    desk.finish_read(&read, snapshot("", "wrong"), UNIX_EPOCH);
    assert!(
        matches!(desk.busy(), Some(Request::Read(active)) if matches!(active.reason, ReadReason::Saved { changed: false, .. }))
    );
    desk.finish_read(&again, snapshot("hero_player 5 steady # A", "C"), UNIX_EPOCH);
    desk.finish_read(&again, Load::NoPluginDir, UNIX_EPOCH);
    assert_eq!(desk.fingerprint(), Some(&"C"));
    assert!(desk.busy().is_none());
    assert!(desk.feedback.toasts.is_empty());
}

#[test]
fn all_write_errors_preserve_or_invalidate_as_directed() {
    for error in [
        HeroFileError::Full,
        HeroFileError::ReservedUid(0),
        HeroFileError::Rejected(vec!["bad".into(), "worse".into()]),
        io_error(),
    ] {
        let mut desk = loaded("hero_mode observe");
        let job = desk.plan_set_mode(HeroMode::Off).unwrap();
        assert!(matches!(
            desk.finish_write(&job, Err(error.clone())),
            Completion::Done
        ));
        assert_eq!(desk.config().unwrap().mode, HeroMode::Observe);
        assert_eq!(desk.feedback.toasts, [HeroToast::Error(error.clone())]);
        assert!(!desk.input_locked());
        for lang in Lang::ALL {
            let shown = desk.feedback.toasts[0].message(lang);
            if let HeroFileError::Rejected(messages) = &error {
                assert_eq!(shown, messages[0]);
            } else {
                assert_eq!(shown, error.message(lang));
            }
        }
    }
    for error in [HeroFileError::Busy, HeroFileError::ChangedDuringWrite] {
        let mut desk = loaded("hero_player 2 steady");
        let job = desk.plan_set_note(2, "one").unwrap();
        assert!(matches!(
            desk.finish_write(&job, Err(error.clone())),
            Completion::Done
        ));
        assert!(desk.busy().is_none());
        assert_eq!(desk.config().unwrap().players[0].note, None);
        let dialog = desk.feedback.dialog.as_ref().unwrap();
        assert_eq!(dialog.message(Lang::En, desk.file()), error.message(Lang::En));
        assert_eq!(dialog.edit, Edit::SetNote(2, Steady, "one".into()));
        assert!(desk.input_locked());
        assert!(desk.plan_set_note(2, "two").is_none());
        if error == HeroFileError::Busy {
            let manual = desk.retry_busy().unwrap();
            assert_eq!(
                manual.prepare(Lang::En).unwrap().players[0].note.as_deref(),
                Some("one")
            );
        } else {
            assert!(desk.retry_busy().is_none());
        }
    }
    let mut desk = loaded("hero_mode observe");
    let job = desk.plan_set_mode(HeroMode::Off).unwrap();
    let invalid = HeroFileInvalid::NotUtf8;
    let error = HeroFileError::ExistingInvalid(invalid.clone());
    assert!(matches!(
        desk.finish_write(&job, Err(error.clone())),
        Completion::Done
    ));
    assert_eq!(
        desk.feedback
            .dialog
            .as_ref()
            .unwrap()
            .message(Lang::Ja, desk.file()),
        error.message(Lang::Ja)
    );
    assert_eq!(desk.file(), &DeskFile::Invalid(invalid));
    assert!(desk.input_locked());
    assert!(desk.fingerprint().is_none());
    assert!(desk.close_dialog().is_none());
    assert!(!desk.input_locked());
    assert!(desk.plan_set_mode(HeroMode::On).is_none());
}

#[test]
fn all_error_dialogs_lock_input_until_manual_reload_finishes() {
    for error in [
        HeroFileError::Busy,
        HeroFileError::ExistingInvalid(HeroFileInvalid::NotUtf8),
        HeroFileError::Conflict,
        HeroFileError::ChangedDuringWrite,
    ] {
        let mut desk = loaded("hero_mode off");
        let write = desk.plan_set_mode(HeroMode::On).unwrap();
        if let Completion::Read(read) = desk.finish_write(&write, Err(error.clone())) {
            desk.finish_read(&read, snapshot("hero_mode observe", "B"), UNIX_EPOCH);
        }
        assert_eq!(desk.feedback.dialog.as_ref().unwrap().error, error);
        assert!(desk.busy().is_none());
        assert!(desk.input_locked());
        EditTarget::HeroUid.sync_hero(&mut desk, "17");
        assert!(desk.roster.uid_input.is_empty());
        assert!(desk.plan_add("17", "", Steady).is_none());
        if error != HeroFileError::Busy {
            assert!(desk.retry_busy().is_none());
            assert!(desk.input_locked());
        }
        let read = desk.begin_reload().unwrap();
        assert!(desk.feedback.dialog.is_none());
        assert!(desk.input_locked());
        assert!(desk.retry_busy().is_none());
        desk.finish_read(&read, snapshot("hero_mode off", "C"), UNIX_EPOCH);
        assert!(!desk.input_locked());
        EditTarget::HeroUid.sync_hero(&mut desk, "17");
        assert_eq!(desk.roster.uid_input, "17");
        assert_eq!(desk.plan_add("17", "", Steady).unwrap().expected, "C");
    }
}

#[test]
fn conflict_read_failure_never_claims_reload() {
    let mut desk = loaded("");
    let job = desk.plan_set_mode(HeroMode::On).unwrap();
    let refresh = desk.finish_write(&job, Err(HeroFileError::Conflict)).refresh();
    assert!(desk.feedback.dialog.is_none());
    desk.finish_read(&refresh, Load::Error(io_error()), UNIX_EPOCH);
    let dialog = desk.feedback.dialog.as_ref().unwrap();
    assert_eq!(dialog.error, HeroFileError::Conflict);
    assert_eq!(
        dialog.message(Lang::En, desk.file()),
        DeskFile::ReadError(io_error()).message(Lang::En).unwrap()
    );
    assert!(desk.feedback.toasts.contains(&HeroToast::Error(io_error())));
    assert!(desk.input_locked());
    assert!(desk.close_dialog().is_none());
    assert!(!desk.input_locked());
    assert!(desk.plan_set_mode(HeroMode::On).is_none());
}

#[test]
fn folder_confirmation_is_atomic_and_old_results_never_follow_a_b_a() {
    let a = Path::new("A");
    let b = Path::new("B");
    let now = Instant::now();
    let mut desk = loaded("hero_player 1 steady\nhero_player 7 showman");
    assert!(desk.press_remove(1, now).is_none());
    let rm = desk.press_remove(1, now).unwrap();
    assert!(!desk.change_folder(b, true));
    let old = desk
        .finish_write(&rm, Ok(success(&rm, HeroBackup::KeptExisting)))
        .refresh();
    assert!(!desk.change_folder(b, true));
    desk.finish_read(&old, snapshot("hero_player 7 showman", "new A"), UNIX_EPOCH);
    assert!(desk.roster.last_removed.is_some());
    assert!(desk.press_remove(7, now).is_none());
    assert!(!desk.change_folder(b, false));
    assert_eq!(desk.pending_folder.as_deref(), Some(b));
    assert_eq!(desk.path(), Some(heroes_path(a).as_path()));
    assert_eq!(desk.fingerprint(), Some(&"new A"));
    assert!(desk.roster.armed.is_some());
    assert_eq!(desk.feedback.toasts.len(), 2);
    desk.pending_folder = None;
    desk.roster.disarm();
    desk.roster.uid_input = "8".into();
    assert!(!desk.change_folder(b, false));
    desk.roster.note_input = "note".into();
    desk.roster.selected = Some(7);
    desk.roster.row_note = Some((7, "edit".into()));
    desk.roster.menu = Some(PresetMenu::open(Some(7), Showman));
    desk.press_remove(7, now);
    assert!(desk.change_folder(b, true));
    assert_eq!(desk.path(), Some(heroes_path(b).as_path()));
    assert_eq!(desk.roster, RosterUi::default());
    assert_eq!(desk.feedback, Feedback::default());
    assert!(desk.pending_folder.is_none());
    assert_eq!((desk.fingerprint(), desk.read_at()), (None, None));
    let read_b = desk.begin_reload().unwrap();
    assert!(!desk.change_folder(a, true));
    desk.finish_read(&old, snapshot("", "late A"), UNIX_EPOCH);
    assert_eq!(desk.file(), &DeskFile::Pending);
    desk.finish_read(&read_b, snapshot("hero_mode on", "B"), UNIX_EPOCH);
    assert_eq!(desk.fingerprint(), Some(&"B"));
    assert!(desk.change_folder(a, false));
    let read_a = desk.begin_reload().unwrap();
    desk.finish_read(&old, snapshot("", "old A"), UNIX_EPOCH);
    desk.finish_read(&read_b, Load::NoPluginDir, UNIX_EPOCH);
    assert_eq!(desk.file(), &DeskFile::Pending);
    desk.finish_read(&read_a, snapshot("hero_player 9 steady", "A2"), UNIX_EPOCH);
    assert_eq!(desk.config().unwrap().players[0].uid, 9);
    assert_eq!(desk.fingerprint(), Some(&"A2"));
}

#[test]
fn only_error_and_folder_dialogs_capture_input_across_workspaces() {
    let mut desk = loaded("hero_mode off");
    let job = desk.plan_set_mode(HeroMode::On).unwrap();
    assert!(desk.modal().is_none());
    assert!(EditTarget::SearchAttr.can_begin(&desk));
    desk.finish_write(&job, Err(HeroFileError::Busy));
    assert!(matches!(desk.modal(), Some(HeroModal::Error)));
    assert!(!EditTarget::SearchAttr.can_begin(&desk));
    assert!(desk.close_dialog().is_none());
    assert!(desk.modal().is_none());
    assert!(EditTarget::SearchAttr.can_begin(&desk));

    desk.roster.uid_input = "7".into();
    assert!(!desk.change_folder(Path::new("B"), false));
    assert!(matches!(desk.modal(), Some(HeroModal::Folder)));
    assert!(!EditTarget::SearchAttr.can_begin(&desk));
    assert!(!EditTarget::HeroUid.can_begin(&desk));
    assert_eq!(desk.take_folder(), Some(PathBuf::from("B")));
    assert!(desk.modal().is_none());
    assert!(EditTarget::HeroUid.can_begin(&desk));
}

#[test]
fn pending_input_needs_folder_consent_after_the_dialog_is_closed() {
    for input in 0..3 {
        let mut desk = loaded("hero_player 7 steady # first");
        match input {
            0 => desk.roster.note_input = "second".into(),
            1 => desk.roster.row_note = Some((7, "new".into())),
            _ => {
                EditTarget::HeroUid.sync_hero(&mut desk, "17");
                let edit = desk.plan_set_mode(HeroMode::Observe).unwrap();
                desk.finish_write(&edit, Err(HeroFileError::Busy));
                assert!(!desk.change_folder(Path::new("B"), false));
                assert!(desk.pending_folder.is_none());
                assert!(desk.close_dialog().is_none());
                assert_eq!(desk.roster.uid_input, "17");
            }
        }
        assert!(!desk.change_folder(Path::new("B"), false));
        assert!(desk.plan_add("17", "new", Showman).is_none());
        assert!(desk.begin_reload().is_none());
        assert_eq!(desk.fingerprint(), Some(&"A"));
        desk.pending_folder = None;
        assert_eq!(desk.note_seed(7), if input == 1 { "new" } else { "first" });
        assert!(desk.change_folder(Path::new("B"), true));
        assert_eq!(desk.note_seed(7), "");
        assert!(desk.feedback.dialog.is_none());
    }
}

#[test]
fn changes_keep_other_inputs_and_refresh_the_selected_player() {
    let mut desk = loaded("hero_player 7 steady # old");
    desk.roster.uid_input = "17".into();
    desk.roster.note_input = "second".into();
    desk.roster.row_note = Some((7, "new".into()));
    desk.roster.selected = Some(7);
    assert_eq!(desk.note_seed(7), "new");
    let edit = desk.plan_set_note(7, "new").unwrap();
    assert!(desk.press_remove(7, Instant::now()).is_none());
    assert!(desk.roster.armed.is_none());
    let read = desk
        .finish_write(&edit, Ok(success(&edit, HeroBackup::NotNeeded)))
        .refresh();
    desk.finish_read(&read, snapshot("hero_player 7 steady # other", "C"), UNIX_EPOCH);
    assert_eq!(desk.note_seed(7), "other");
    assert_eq!(desk.roster.selected, Some(7));
    assert_eq!(desk.roster.uid_input, "17");
    assert_eq!(desk.roster.note_input, "second");
    let add = desk.plan_add("17", "second", Showman).unwrap();
    let read = desk
        .finish_write(&add, Ok(success(&add, HeroBackup::KeptExisting)))
        .refresh();
    desk.finish_read(&read, snapshot("hero_player 17 showman", "D"), UNIX_EPOCH);
    assert_eq!(
        desk.feedback.toasts,
        [HeroToast::Added(17, Showman), HeroToast::KeptExisting]
    );
    assert_eq!(desk.roster.selected, None);
    assert!(desk.roster.uid_input.is_empty() && desk.roster.note_input.is_empty());
}

#[test]
fn removal_discloses_losses_and_requires_two_matching_presses() {
    let long = "值".repeat(81);
    let mut desk = loaded(&format!(
        "hero_player 2 overload archetype=samba carry=1 gk=1 raw_flair=99 flair=90..105 drib=25 ft=6 salt=off rare=60 zone=trailing ppm=PMtt # {long}\nhero_player 3 steady"
    ));
    let start = Instant::now();
    let late = start + Duration::from_millis(3001);
    assert!(desk.press_remove(2, start).is_none());
    let info = desk.roster.armed.as_ref().unwrap();
    assert_eq!(info.player.lost_overrides, 11);
    let warnings = info.player.warnings(Lang::ZhTw);
    assert!(warnings[0].contains("11") && warnings[0].contains("最後"));
    assert!(warnings[1].contains("80"));
    assert!(desk.press_remove(2, late).is_none());
    assert!(desk.press_remove(3, late).is_none());
    desk.roster.disarm();
    assert!(desk.press_remove(3, late).is_none());
    assert!(desk.press_remove(2, late).is_none());
    let rm = desk.press_remove(2, late + Duration::from_secs(3)).unwrap();
    assert!(desk.roster.armed.is_none());
    assert_eq!(rm.prepare(Lang::En).unwrap().players[0].uid, 3);
    assert!(desk.roster.last_removed.is_none());
    let refresh = desk
        .finish_write(&rm, Ok(success(&rm, HeroBackup::KeptExisting)))
        .refresh();
    desk.finish_read(&refresh, snapshot("hero_player 3 steady", "B"), UNIX_EPOCH);
    assert!(matches!(
        desk.feedback.toasts.as_slice(),
        [HeroToast::Removed(_), HeroToast::KeptExisting]
    ));
    let readd = desk.readd_op().unwrap();
    let mut player = HeroPlayerEntry::new(2, Overload);
    player.note = Some("值".repeat(80));
    assert_eq!(
        readd.prepare(Lang::En).unwrap().players,
        [HeroPlayerEntry::new(3, Steady), player]
    );
}

#[test]
fn reserved_and_externally_restored_players_cannot_be_readded() {
    for uid in [1145176065, 42] {
        let mut desk = loaded(&format!("hero_player {uid} steady carry=1"));
        let now = Instant::now();
        desk.press_remove(uid, now);
        let info = &desk.roster.armed.as_ref().unwrap().player;
        assert_eq!(info.lost_overrides, 1);
        if uid == 1145176065 {
            assert!(info.warnings(Lang::En)[0].contains("cannot"));
        }
        let rm = desk.press_remove(uid, now).unwrap();
        let read = desk
            .finish_write(&rm, Ok(success(&rm, HeroBackup::AlreadyBackedUp)))
            .refresh();
        desk.finish_read(&read, snapshot("hero_player 42 overload", "B"), UNIX_EPOCH);
        if uid == 1145176065 {
            assert!(matches!(desk.feedback.toasts.as_slice(), [HeroToast::Removed(_)]));
        } else {
            assert!(desk.feedback.toasts.is_empty());
        }
        assert!(desk.roster.last_removed.is_none());
        assert!(desk.readd_op().is_none());
        assert!(desk.busy().is_none());
    }
}

#[test]
fn validates_ids_capacity_and_unicode_note_length_before_writing() {
    let mut desk = loaded("hero_player 42 steady");
    for (input, expected) in [
        ("", UidCheck::Empty),
        ("12a", UidCheck::NotNumber),
        ("+42", UidCheck::NotNumber),
        ("4294967296", UidCheck::NotNumber),
        ("0", UidCheck::Reserved(0)),
        ("4294967295", UidCheck::Reserved(u32::MAX)),
        ("1145176065", UidCheck::Reserved(1145176065)),
        ("0042", UidCheck::Duplicate(42)),
    ] {
        assert_eq!(desk.uid_check(input), expected);
        assert!(desk.plan_add(input, "", Overload).is_none());
    }
    assert_eq!(desk.uid_check("１"), UidCheck::Ok(1));
    assert_eq!(desk.uid_check("4294967294"), UidCheck::Ok(4294967294));
    let note = "⚽".repeat(80);
    assert!(desk.plan_add("7", &format!("{note}x"), Showman).is_none());
    assert!(desk.plan_set_note(42, &format!("x{note}")).is_none());
    assert!(desk.plan_set_note(99, "").is_none());
    assert!(desk.plan_set_preset(99, Steady).is_none());
    let add = desk.plan_add("7", &note, Showman).unwrap();
    assert_eq!(
        add.prepare(Lang::En).unwrap().players[1].note.as_ref(),
        Some(&note)
    );
    let full: String = (1..=64)
        .map(|uid| format!("hero_player {uid} steady\n"))
        .collect();
    let mut desk = loaded(&full);
    assert_eq!(desk.count(), (64, 64));
    assert_eq!(desk.uid_check("65"), UidCheck::Full);
    assert!(desk.plan_add("65", "", Showman).is_none());
    assert!(desk.plan_set_preset(64, Showman).is_some());
}

#[test]
fn menu_stops_at_both_ends_and_distinguishes_the_add_row() {
    let mut desk = loaded("hero_player 5 overload # note");
    let mut menu = PresetMenu::open(None, Showman);
    assert_eq!(menu.highlighted, Showman);
    menu.move_up();
    menu.move_up();
    assert_eq!(menu.highlighted, Steady);
    desk.roster.menu = Some(menu);
    assert!(desk.choose_preset().is_none());
    assert_eq!(desk.roster.add_preset, Steady);
    assert!(desk.roster.menu.is_none());
    let mut menu = PresetMenu::open(Some(5), Steady);
    menu.move_down();
    assert_eq!(menu.highlighted, Showman);
    menu.move_down();
    menu.move_down();
    assert_eq!(menu.highlighted, Overload);
    menu.move_up();
    assert_eq!(menu.highlighted, Showman);
    desk.roster.menu = Some(menu);
    let job = desk.choose_preset().unwrap();
    assert_eq!(job.prepare(Lang::En).unwrap().players[0].preset, Showman);
    assert_eq!(
        job.prepare(Lang::En).unwrap().players[0].note.as_deref(),
        Some("note")
    );
}

#[test]
fn warnings_keep_every_core_message_in_order() {
    for (mode, count) in [("on", 2), ("observe", 1)] {
        let mut source = format!("hero_mode {mode}\nhero_player 1 steady carry=1\n");
        for uid in 2..=6 {
            source.push_str(&format!("hero_player {uid} steady\n"));
        }
        let desk = loaded(&source);
        for lang in Lang::ALL {
            let warnings = desk.warnings(lang);
            assert_eq!(warnings.len(), count);
            assert_eq!(warnings, desk.config().unwrap().validate_lang(lang).warnings);
        }
    }
}

#[test]
fn localized_roster_messages_keep_core_names_and_actions() {
    use crate::hero_text::preset_description;
    use fm27_tuner_core::vocab::{self, Mechanic, PlayerTrait};
    for lang in Lang::ALL {
        assert_eq!(UidCheck::Empty.message(lang), None);
        assert_eq!(UidCheck::Ok(1).message(lang), None);
        assert_eq!(
            UidCheck::Full.message(lang).unwrap(),
            HeroFileError::Full.message(lang)
        );
        assert_eq!(
            UidCheck::Reserved(0).message(lang).unwrap(),
            HeroFileError::ReservedUid(0).message(lang)
        );
        assert!(UidCheck::NotNumber.message(lang).unwrap().contains("4294967294"));
        assert!(!UidCheck::Duplicate(1).message(lang).unwrap().is_empty());
        assert!(
            DeskFile::NoFolder
                .message(lang)
                .unwrap()
                .contains(vocab::deploy_action(lang))
        );
        assert!(
            DeskFile::Missing
                .message(lang)
                .unwrap()
                .contains(vocab::hero_mode_name(HeroMode::Observe, lang))
        );
        assert!(DeskFile::Valid(HeroConfig::default()).message(lang).is_none());
        assert_eq!(
            DeskFile::Invalid(HeroFileInvalid::NotUtf8).message(lang).unwrap(),
            HeroFileInvalid::NotUtf8.message(lang)
        );
        assert!(!DeskFile::Pending.message(lang).unwrap().is_empty());
        assert!(preset_description(Steady, lang).contains(vocab::mechanic_name(Mechanic::RareBoost, lang)));
        assert!(
            preset_description(Showman, lang)
                .contains(vocab::player_trait_name(PlayerTrait::TriesTricks, lang))
        );
        assert!(
            preset_description(Overload, lang).contains(vocab::mechanic_name(Mechanic::ClutchBoost, lang))
        );
        assert!(
            HeroToast::Created(HeroMode::Observe)
                .message(lang)
                .contains(vocab::hero_mode_name(HeroMode::Observe, lang))
        );
        assert!(
            HeroToast::Added(7, Steady)
                .message(lang)
                .contains(vocab::hero_preset_name(Steady, lang))
        );
        assert!(HeroToast::KeptExisting.message(lang).contains("heroes.cfg.bak"));
        let removed = RemovedInfo::from(&HeroPlayerEntry::new(17, Showman));
        assert!(HeroToast::Removed(removed).message(lang).contains("17"));
    }
}

#[test]
fn removal_without_a_note_uses_the_player_id_as_the_name() {
    let unnamed = RemovedInfo::from(&HeroPlayerEntry::new(17, Showman));
    assert_eq!(
        HeroToast::Removed(unnamed).message(Lang::En),
        "Removed Player ID 17."
    );
    let mut named = HeroPlayerEntry::new(7, Steady);
    named.note = Some("A {uid}".into());
    assert_eq!(
        HeroToast::Removed(RemovedInfo::from(&named)).message(Lang::En),
        "Removed A {uid} (Player ID 7)."
    );
}

#[test]
fn conflicts_keep_only_different_notes_for_players_still_listed() {
    for operation in 0..6 {
        for (source, expected, seed) in [
            ("hero_player 7 steady # external", Some("mine"), "mine"),
            ("hero_player 7 steady # mine", None, "mine"),
            ("hero_player 8 steady", None, ""),
        ] {
            let mut desk = loaded("hero_player 7 steady # first\nhero_player 8 showman");
            let now = Instant::now();
            desk.press_remove(8, now);
            let remove = desk.press_remove(8, now).unwrap();
            let read = desk
                .finish_write(&remove, Ok(success(&remove, HeroBackup::Created)))
                .refresh();
            desk.finish_read(&read, snapshot("hero_player 7 steady # first", "A2"), UNIX_EPOCH);
            EditTarget::HeroNote(7).sync_hero(&mut desk, "mine");
            let job = match operation {
                0 => desk.plan_set_note(7, "mine"),
                1 => desk.plan_set_mode(HeroMode::On),
                2 => desk.plan_set_preset(7, Overload),
                3 => desk.plan_add("8", "", Showman),
                4 => desk.readd_op(),
                _ => {
                    desk.press_remove(7, now);
                    desk.press_remove(7, now)
                }
            }
            .unwrap();
            let read = desk.finish_write(&job, Err(HeroFileError::Conflict)).refresh();
            desk.finish_read(&read, snapshot(source, "B"), UNIX_EPOCH);
            assert_eq!(desk.roster.row_note, expected.map(|note| (7, note.to_owned())));
            assert_eq!(desk.note_seed(7), seed);
            assert!(desk.input_locked());
            assert!(desk.close_dialog().is_none());
            assert_eq!(desk.change_folder(Path::new("B"), false), expected.is_none());
        }
    }
}

#[test]
fn reload_without_a_valid_roster_preserves_the_draft() {
    let source = "hero_player 7 steady # old";
    for load in [
        Load::Error(io_error()),
        Load::Snapshot(HeroFileState::Invalid(HeroFileInvalid::NotUtf8), "B"),
    ] {
        let mut desk = loaded(source);
        EditTarget::HeroNote(7).sync_hero(&mut desk, "mine");
        let read = desk.begin_reload().unwrap();
        desk.finish_read(&read, load, UNIX_EPOCH);
        let read = desk.begin_reload().unwrap();
        desk.finish_read(&read, snapshot(source, "A"), UNIX_EPOCH);
        assert_eq!(desk.note_seed(7), "mine");
    }
}

#[test]
fn reload_of_a_missing_file_clears_the_row_draft() {
    let mut desk = loaded("hero_player 7 steady # old");
    EditTarget::HeroNote(7).sync_hero(&mut desk, "mine");
    assert_eq!(desk.note_seed(7), "mine");
    let read = desk.begin_reload().unwrap();
    desk.finish_read(&read, Load::Snapshot(HeroFileState::Missing, "B"), UNIX_EPOCH);
    assert!(!desk.roster.has_pending_input());
    assert_eq!(desk.note_seed(7), "");
}

#[test]
fn only_changed_text_on_another_row_replaces_the_draft() {
    let mut desk = loaded("hero_player 7 steady # old\nhero_player 8 showman # other");
    EditTarget::HeroNote(7).sync_hero(&mut desk, "mine");
    EditTarget::HeroNote(8).sync_hero(&mut desk, "other");
    assert_eq!(desk.note_seed(7), "mine");
    EditTarget::HeroNote(8).sync_hero(&mut desk, "new");
    assert_eq!(desk.note_seed(7), "old");
    assert_eq!(desk.note_seed(8), "new");
    EditTarget::HeroNote(8).sync_hero(&mut desk, "other");
    assert!(!desk.roster.has_pending_input());
}

#[test]
fn reloading_drops_a_note_that_matches_the_new_snapshot() {
    let mut desk = loaded("hero_player 7 steady # first");
    EditTarget::HeroNote(7).sync_hero(&mut desk, "mine");
    let read = desk.begin_reload().unwrap();
    desk.finish_read(
        &read,
        snapshot("hero_player 7 steady # external", "C"),
        UNIX_EPOCH,
    );
    assert_eq!(desk.note_seed(7), "mine");
    assert!(desk.roster.has_pending_input());
    let read = desk.begin_reload().unwrap();
    desk.finish_read(&read, snapshot("hero_player 7 steady # mine", "B"), UNIX_EPOCH);
    assert_eq!(desk.note_seed(7), "mine");
    assert!(desk.change_folder(Path::new("B"), false));
}

#[test]
fn removing_another_player_keeps_the_draft_after_refresh() {
    let mut desk = loaded("hero_player 7 steady # old\nhero_player 8 showman");
    EditTarget::HeroNote(7).sync_hero(&mut desk, "mine");
    let now = Instant::now();
    desk.press_remove(8, now);
    let job = desk.press_remove(8, now).unwrap();
    let read = desk
        .finish_write(&job, Ok(success(&job, HeroBackup::Created)))
        .refresh();
    desk.finish_read(&read, snapshot("hero_player 7 steady # old", "B"), UNIX_EPOCH);
    assert_eq!(desk.note_seed(7), "mine");
}

#[test]
fn removal_or_disappearance_forgets_the_draft_even_if_the_id_returns() {
    for removed in [true, false] {
        let mut desk = loaded("hero_player 7 steady # first");
        desk.roster.row_note = Some((7, "mine".into()));
        let read = if removed {
            let now = Instant::now();
            desk.press_remove(7, now);
            let job = desk.press_remove(7, now).unwrap();
            let read = desk
                .finish_write(&job, Ok(success(&job, HeroBackup::Created)))
                .refresh();
            assert_eq!(desk.note_seed(7), "first");
            assert!(!desk.roster.has_pending_input());
            read
        } else {
            desk.begin_reload().unwrap()
        };
        desk.finish_read(&read, snapshot("", "B"), UNIX_EPOCH);
        assert!(!desk.roster.has_pending_input());
        let read = desk.begin_reload().unwrap();
        desk.finish_read(
            &read,
            snapshot("hero_player 7 showman # returned", "C"),
            UNIX_EPOCH,
        );
        assert_eq!(desk.note_seed(7), "returned");
    }
}

#[test]
fn failed_read_during_write_blocks_valid_and_missing_until_reload() {
    for missing in [false, true] {
        let mut desk = loaded("hero_mode observe");
        if missing {
            let read = desk.begin_reload().unwrap();
            desk.finish_read(
                &read,
                Load::Snapshot(HeroFileState::Missing, "missing"),
                UNIX_EPOCH,
            );
        }
        let job = desk.plan_add("7", "first", Showman).unwrap();
        assert!(matches!(
            desk.finish_write(&job, Err(io_error())),
            Completion::Done
        ));
        assert!(desk.plan_add("8", "", Steady).is_none());
        assert!(desk.plan_set_mode(HeroMode::On).is_none());
        assert_eq!(desk.fingerprint(), None);
        assert_eq!(desk.read_at(), None);
        assert!(desk.file().message(Lang::En).unwrap().contains("Reload required"));
        let read = desk.begin_reload().unwrap();
        desk.finish_read(&read, snapshot("", "updated"), UNIX_EPOCH);
        assert_eq!(desk.plan_add("8", "", Steady).unwrap().expected, "updated");
    }
}

#[test]
fn saved_but_unreadable_explains_both_steps_and_keeps_backup_warning() {
    let mut desk = loaded("hero_mode off");
    let job = desk.plan_set_mode(HeroMode::On).unwrap();
    let read = desk
        .finish_write(&job, Ok(success(&job, HeroBackup::KeptExisting)))
        .refresh();
    desk.finish_read(&read, Load::Error(io_error()), UNIX_EPOCH);
    assert_eq!(desk.feedback.toasts[0], HeroToast::KeptExisting);
    for (lang, phrase) in Lang::ALL.into_iter().zip([
        "已寫入 heroes.cfg，但重新讀取失敗",
        "已写入 heroes.cfg，但重新读取失败",
        "Saved heroes.cfg, but reloading failed",
        "heroes.cfg를 저장했지만 다시 불러오지 못했습니다",
        "heroes.cfg に書き込みましたが、再読み込みに失敗しました",
    ]) {
        let state = desk.file().message(lang).unwrap();
        let toast = desk.feedback.toasts[1].message(lang);
        for msg in [state, toast] {
            assert!(msg.contains(phrase), "{msg}");
            assert!(!msg.contains(&io_error().message(lang)));
            assert!(msg.contains("PermissionDenied"));
        }
    }
    assert!(desk.plan_set_mode(HeroMode::Off).is_none());
}

fn removed_player() -> Desk {
    let mut desk = loaded("hero_player 7 overload # back");
    let now = Instant::now();
    desk.press_remove(7, now);
    let rm = desk.press_remove(7, now).unwrap();
    let read = desk
        .finish_write(&rm, Ok(success(&rm, HeroBackup::Created)))
        .refresh();
    desk.finish_read(&read, snapshot("", "B"), UNIX_EPOCH);
    desk
}

#[test]
fn readd_survives_conflict_and_failure_without_resubmitting() {
    for error in [
        HeroFileError::Conflict,
        HeroFileError::Busy,
        HeroFileError::ChangedDuringWrite,
    ] {
        let mut desk = removed_player();
        let removed = desk.roster.last_removed.clone().unwrap();
        let job = desk.readd_op().unwrap();
        let read = desk.finish_write(&job, Err(error.clone()));
        if error == HeroFileError::Conflict {
            desk.finish_read(&read.refresh(), snapshot("hero_player 8 steady", "C"), UNIX_EPOCH);
        } else {
            assert!(matches!(read, Completion::Done));
        }
        assert!(desk.busy().is_none());
        assert_eq!(desk.roster.last_removed, Some(removed.clone()));
        assert!(desk.feedback.toasts.contains(&HeroToast::Removed(removed)));
        assert!(desk.readd_op().is_none());
        assert!(desk.close_dialog().is_none());
        let again = desk.readd_op().unwrap();
        let config = again.prepare(Lang::En).unwrap();
        let player = config.players.last().unwrap();
        assert_eq!(
            (player.uid, player.preset, player.note.as_deref()),
            (7, Overload, Some("back"))
        );
        let read = desk
            .finish_write(&again, Ok(success(&again, HeroBackup::Created)))
            .refresh();
        desk.finish_read(&read, snapshot("hero_player 7 overload # back", "D"), UNIX_EPOCH);
        assert!(desk.readd_op().is_none());
        assert_eq!(desk.feedback.toasts, [HeroToast::Added(7, Overload)]);
    }
}

#[test]
fn readd_does_not_revive_expired_or_ineligible_actions() {
    let full: String = (8..72).map(|uid| format!("hero_player {uid} steady\n")).collect();
    for target in ["", "hero_player 7 steady", &full] {
        let mut desk = removed_player();
        let job = desk.readd_op().unwrap();
        if target.is_empty() {
            desk.clear_readd();
        }
        let read = desk.finish_write(&job, Err(HeroFileError::Conflict)).refresh();
        desk.finish_read(&read, snapshot(target, "C"), UNIX_EPOCH);
        assert!(desk.close_dialog().is_none());
        assert!(desk.readd_op().is_none());
        if target == full {
            assert_eq!(desk.roster.last_removed.as_ref().unwrap().uid, 7);
            assert!(matches!(desk.feedback.toasts.as_slice(), [HeroToast::Removed(_)]));
        } else {
            assert!(desk.feedback.toasts.is_empty());
            assert!(desk.roster.last_removed.is_none());
        }
        let read = desk.begin_reload().unwrap();
        desk.finish_read(&read, snapshot("", "D"), UNIX_EPOCH);
        assert_eq!(desk.readd_op().is_some(), target == full);
    }
}

#[test]
fn completing_add_clears_both_locked_fields_even_for_normalized_ids() {
    let mut desk = loaded("");
    desk.roster.uid_input = "００７".into();
    desk.roster.note_input = "first".into();
    let job = desk.plan_add("００７", "first", Steady).unwrap();
    let read = desk
        .finish_write(&job, Ok(success(&job, HeroBackup::Created)))
        .refresh();
    assert!(desk.roster.uid_input.is_empty());
    assert!(desk.roster.note_input.is_empty());
    desk.finish_read(&read, snapshot("hero_player 7 steady # first", "B"), UNIX_EPOCH);
    assert_eq!(desk.note_seed(7), "first");
    assert!(!desk.roster.has_pending_input());
}

#[test]
fn completing_note_clears_only_the_saved_players_draft() {
    for uid in [7, 8] {
        let mut desk = loaded("hero_player 7 steady\nhero_player 8 overload");
        EditTarget::HeroNote(uid).sync_hero(&mut desk, "first");
        let job = desk.plan_set_note(7, "first").unwrap();
        EditTarget::HeroNote(uid).sync_hero(&mut desk, "second");
        let read = desk
            .finish_write(&job, Ok(success(&job, HeroBackup::Created)))
            .refresh();
        assert_eq!(desk.roster.has_pending_input(), uid == 8);
        desk.finish_read(
            &read,
            snapshot("hero_player 7 steady # first\nhero_player 8 overload", "B"),
            UNIX_EPOCH,
        );
        assert_eq!(desk.note_seed(uid), "first");
        assert_eq!(desk.roster.has_pending_input(), uid == 8);
    }
}

#[test]
fn first_folder_selection_can_continue_deployment_with_pending_input() {
    let mut desk = Desk::for_game_dir(None);
    desk.roster.uid_input = "7".into();
    desk.roster.note_input = "draft".into();
    assert!(desk.change_folder(Path::new("A"), false));
    assert!(desk.pending_folder.is_none());
    assert_eq!(desk.path(), Some(heroes_path(Path::new("A")).as_path()));
    assert!(desk.begin_reload().is_some());
}

#[test]
fn reads_keep_the_previous_roster_visible_but_block_writes() {
    let source = "hero_player 7 steady # old";
    for conflict in [false, true] {
        let mut desk = loaded(source);
        let reload = desk.begin_reload().unwrap();
        assert_eq!(desk.count().0, 1);
        assert!(desk.plan_set_note(7, "next").is_none());
        desk.finish_read(&reload, snapshot(source, "B"), UNIX_EPOCH);
        let job = desk.plan_set_note(7, "next").unwrap();
        let result = if conflict {
            Err(HeroFileError::Conflict)
        } else {
            Ok(success(&job, HeroBackup::Created))
        };
        let read = desk.finish_write(&job, result).refresh();
        assert_eq!(desk.count().0, 1);
        assert_eq!(desk.note_seed(7), "old");
        assert_eq!(desk.fingerprint(), None);
        assert!(desk.plan_set_mode(HeroMode::On).is_none());
        desk.finish_read(&read, snapshot("hero_player 8 steady", "C"), UNIX_EPOCH);
        assert_eq!(desk.config().unwrap().players[0].uid, 8);
    }
}

#[test]
fn busy_preset_confirmation_keeps_the_highlight_and_explains_why() {
    for uid in [Some(7), None] {
        let mut desk = loaded("hero_player 7 steady");
        let job = desk.plan_set_mode(HeroMode::On).unwrap();
        desk.roster.menu = Some(PresetMenu::open(uid, Overload));
        assert!(desk.choose_preset().is_none());
        assert_eq!(desk.roster.menu, Some(PresetMenu::open(uid, Overload)));
        assert!(desk.feedback.toasts[0].message(Lang::En).contains("busy"));
        let read = desk
            .finish_write(&job, Ok(success(&job, HeroBackup::Created)))
            .refresh();
        assert!(desk.choose_preset().is_none());
        assert_eq!(desk.roster.menu, Some(PresetMenu::open(uid, Overload)));
        desk.finish_read(&read, snapshot("hero_player 7 steady", "B"), UNIX_EPOCH);
        let next = desk.choose_preset();
        if uid.is_some() {
            assert_eq!(
                next.unwrap().prepare(Lang::En).unwrap().players[0].preset,
                Overload
            );
        } else {
            assert_eq!(desk.roster.add_preset, Overload);
        }
    }
}

#[test]
fn conflicts_without_a_valid_roster_describe_the_actual_state() {
    for load in [
        Load::Snapshot(HeroFileState::Missing, "missing"),
        Load::Snapshot(HeroFileState::Invalid(HeroFileInvalid::NotUtf8), "invalid"),
        Load::Error(io_error()),
        Load::NoPluginDir,
    ] {
        let mut desk = loaded("hero_mode on");
        let job = desk.plan_set_mode(HeroMode::Off).unwrap();
        let read = desk.finish_write(&job, Err(HeroFileError::Conflict)).refresh();
        desk.finish_read(&read, load, UNIX_EPOCH);
        let dialog = desk.feedback.dialog.as_ref().unwrap();
        assert_eq!(dialog.error, HeroFileError::Conflict);
        for lang in Lang::ALL {
            assert_eq!(
                dialog.message(lang, desk.file()),
                desk.file().message(lang).unwrap()
            );
        }
    }
}

#[test]
fn removal_without_overrides_omits_the_zero_loss_warning() {
    for uid in [7, 1145176065] {
        let info = RemovedInfo::from(&HeroPlayerEntry::new(uid, Showman));
        for lang in Lang::ALL {
            let lines = info.warnings(lang);
            assert_eq!(lines.len(), 1);
            assert!(!lines[0].contains('0'), "{}", lines[0]);
        }
        assert!(info.warnings(Lang::En)[0].contains(if uid == 7 { "end of the list" } else { "cannot" }));
    }
}

#[test]
fn language_change_keeps_rejection_and_does_not_repeat_the_write() {
    let mut desk = loaded("hero_player 7 steady");
    let job = desk.plan_set_mode(HeroMode::Observe).unwrap();
    assert!(desk.language_changed(Lang::ZhTw, Lang::En).is_none());
    let read = desk
        .finish_write(&job, Err(HeroFileError::Rejected(vec!["舊語言".into()])))
        .refresh();
    assert!(matches!(read.reason, ReadReason::Language));
    assert_eq!(desk.feedback.toasts[0].message(Lang::En), "舊語言");
    assert_eq!(desk.count().0, 1);
    desk.finish_read(&read, snapshot("hero_player 7 steady", "A"), UNIX_EPOCH);
    assert_eq!(desk.feedback.toasts[0].message(Lang::En), "舊語言");
    assert!(desk.busy().is_none());
    assert_eq!(desk.config().unwrap().mode, HeroMode::Off);
    assert!(desk.language_changed(Lang::En, Lang::En).is_none());
}

#[test]
fn unchanged_and_reverted_notes_after_a_failed_write_are_not_drafts() {
    let mut desk = loaded("hero_player 7 steady # old");
    EditTarget::HeroNote(7).sync_hero(&mut desk, "old");
    assert!(!desk.roster.has_pending_input());
    EditTarget::HeroNote(7).sync_hero(&mut desk, "sent");
    let job = desk.plan_set_note(7, "sent").unwrap();
    EditTarget::HeroNote(7).sync_hero(&mut desk, "old");
    desk.finish_write(&job, Err(HeroFileError::Rejected(vec!["bad".into()])));
    assert_eq!(desk.note_seed(7), "sent");
    assert!(desk.roster.has_pending_input());
    EditTarget::HeroNote(7).sync_hero(&mut desk, "old");
    assert_eq!(desk.note_seed(7), "old");
    assert!(desk.change_folder(Path::new("B"), false));
}

#[test]
fn busy_readd_can_be_retried_before_expiry() {
    let mut desk = removed_player();
    let job = desk.readd_op().unwrap();
    desk.finish_write(&job, Err(HeroFileError::Busy));
    let retry = desk.retry_busy().unwrap();
    assert!(desk.language_changed(Lang::En, Lang::Ja).is_none());
    let outcome = success(&retry, HeroBackup::Created);
    let load = Load::Snapshot(HeroFileState::Valid(outcome.config.clone()), "C");
    let read = desk.finish_write(&retry, Ok(outcome)).refresh();
    let language = desk.finish_read(&read, load, UNIX_EPOCH).refresh();
    assert!(matches!(language.reason, ReadReason::Language));
    assert!(matches!(
        desk.finish_read(&language, snapshot("", "B"), UNIX_EPOCH),
        Completion::Done
    ));
    assert_eq!(desk.note_seed(7), "back");
    assert_eq!(desk.feedback.toasts, [HeroToast::Added(7, Overload)]);
    assert!(desk.feedback.dialog.is_none());
}

#[test]
fn busy_readd_after_expiry_reports_failure_without_retry() {
    let mut desk = removed_player();
    let job = desk.readd_op().unwrap();
    desk.clear_readd();
    desk.finish_write(&job, Err(HeroFileError::Busy));
    assert!(desk.feedback.dialog.is_none());
    assert!(desk.retry_busy().is_none());
    assert_eq!(desk.feedback.toasts, [HeroToast::Error(HeroFileError::Busy)]);
}

#[test]
fn readd_busy_dialog_expires_with_the_original_removal() {
    let mut desk = removed_player();
    let job = desk.readd_op().unwrap();
    desk.finish_write(&job, Err(HeroFileError::Busy));
    assert!(desk.input_locked());
    assert!(desk.clear_readd().is_none());
    assert!(!desk.input_locked());
    assert!(desk.feedback.dialog.is_none());
    assert!(desk.retry_busy().is_none());
    assert!(desk.feedback.toasts.is_empty());
}

#[test]
fn expiring_the_readd_dialog_releases_deferred_diagnostics() {
    let mut desk = removed_player();
    let job = desk.readd_op().unwrap();
    desk.finish_write(&job, Err(HeroFileError::Busy));
    assert!(desk.language_changed(Lang::En, Lang::Ja).is_none());
    let read = desk.clear_readd().unwrap();
    assert!(matches!(read.reason, ReadReason::Language));
    assert!(desk.retry_busy().is_none());
    assert!(matches!(
        desk.finish_read(&read, snapshot("", "B"), UNIX_EPOCH),
        Completion::Done
    ));
    assert!(!desk.input_locked());
    assert!(desk.readd_op().is_none());
}

#[test]
fn readd_expiry_keeps_an_unrelated_busy_dialog() {
    let mut desk = removed_player();
    let job = desk.plan_set_mode(HeroMode::On).unwrap();
    desk.finish_write(&job, Err(HeroFileError::Busy));
    desk.clear_readd();
    let retry = desk.retry_busy().unwrap();
    assert_eq!(retry.prepare(Lang::En).unwrap().mode, HeroMode::On);
}

#[test]
fn readd_after_a_read_failure_waits_for_a_fresh_valid_snapshot() {
    for source in ["", "hero_player 7 showman"] {
        let mut desk = removed_player();
        let job = desk.readd_op().unwrap();
        desk.finish_write(&job, Err(io_error()));
        assert!(desk.readd_op().is_none());
        let read = desk.begin_reload().unwrap();
        desk.finish_read(&read, snapshot(source, "C"), UNIX_EPOCH);
        if source.is_empty() {
            let job = desk.readd_op().unwrap();
            assert_eq!(job.expected, "C");
            assert_eq!(
                job.prepare(Lang::En).unwrap().players[0].note.as_deref(),
                Some("back")
            );
        } else {
            assert!(desk.readd_op().is_none());
        }
    }
}

#[test]
fn a_conflict_never_reuses_the_old_snapshot_as_a_later_edit() {
    let mut desk = loaded("hero_player 7 steady # old");
    EditTarget::HeroNote(7).sync_hero(&mut desk, "old");
    let job = desk.plan_set_note(7, "sent").unwrap();
    let read = desk.finish_write(&job, Err(HeroFileError::Conflict)).refresh();
    desk.finish_read(
        &read,
        snapshot("hero_player 7 steady # external", "B"),
        UNIX_EPOCH,
    );
    assert_eq!(desk.note_seed(7), "external");
    assert!(!desk.roster.has_pending_input());
}

#[test]
fn unsuccessful_refresh_of_a_noop_does_not_claim_a_write() {
    let mut desk = loaded("hero_mode off");
    let job = desk.plan_set_mode(HeroMode::Off).unwrap();
    let mut outcome = success(&job, HeroBackup::NotNeeded);
    outcome.changed = false;
    let read = desk.finish_write(&job, Ok(outcome)).refresh();
    desk.finish_read(&read, Load::Error(io_error()), UNIX_EPOCH);
    assert_eq!(desk.file(), &DeskFile::ReadError(io_error()));
    assert_eq!(desk.feedback.toasts, [HeroToast::Error(io_error())]);
    let read = desk.begin_reload().unwrap();
    desk.finish_read(&read, snapshot("hero_mode off", "B"), UNIX_EPOCH);
    let job = desk.plan_set_mode(HeroMode::Off).unwrap();
    let mut outcome = success(&job, HeroBackup::NotNeeded);
    outcome.changed = false;
    let read = desk.finish_write(&job, Ok(outcome)).refresh();
    let invalid = HeroFileInvalid::NotUtf8;
    desk.finish_read(
        &read,
        Load::Snapshot(HeroFileState::Invalid(invalid.clone()), "C"),
        UNIX_EPOCH,
    );
    assert_eq!(desk.file(), &DeskFile::Invalid(invalid));
    assert!(desk.feedback.toasts.is_empty());
}

#[test]
fn conflict_keeps_the_original_draft_and_ignores_edits_to_either_player() {
    for uid in [7, 8] {
        let mut desk = loaded("hero_player 7 steady # old\nhero_player 8 overload");
        EditTarget::HeroNote(7).sync_hero(&mut desk, "sent");
        let job = desk.plan_set_note(7, "sent").unwrap();
        EditTarget::HeroNote(uid).sync_hero(&mut desk, "next");
        let read = desk.finish_write(&job, Err(HeroFileError::Conflict)).refresh();
        EditTarget::HeroNote(uid).sync_hero(&mut desk, "after conflict");
        desk.finish_read(
            &read,
            snapshot("hero_player 7 steady # external\nhero_player 8 overload", "B"),
            UNIX_EPOCH,
        );
        assert_eq!(desk.note_seed(7), "sent");
        assert_eq!(desk.note_seed(8), "");
    }
}

#[test]
fn submitting_unchanged_text_during_refresh_cannot_restore_the_old_note() {
    let mut desk = loaded("hero_player 7 steady # old");
    let job = desk.plan_set_note(7, "sent").unwrap();
    let read = desk
        .finish_write(&job, Ok(success(&job, HeroBackup::Created)))
        .refresh();
    EditTarget::HeroNote(7).sync_hero(&mut desk, "old");
    desk.finish_read(&read, snapshot("hero_player 7 steady # sent", "B"), UNIX_EPOCH);
    assert_eq!(desk.note_seed(7), "sent");
    assert!(!desk.roster.has_pending_input());
}

#[test]
fn write_io_failures_keep_the_snapshot_unless_reading_failed() {
    let mut desk = loaded("hero_mode off");
    let job = desk.plan_set_mode(HeroMode::On).unwrap();
    let error = HeroFileError::Io(HeroFileIoError {
        step: HeroFileIoStep::Replace,
        kind: std::io::ErrorKind::PermissionDenied,
        os_code: Some(5),
    });
    desk.finish_write(&job, Err(error.clone()));
    assert_eq!(desk.feedback.toasts, [HeroToast::Error(error)]);
    let job = desk.plan_set_mode(HeroMode::On).unwrap();
    assert_eq!(job.expected, "A");
    let read = desk
        .finish_write(&job, Ok(success(&job, HeroBackup::Created)))
        .refresh();
    let io = HeroFileIoError {
        step: HeroFileIoStep::Read,
        kind: std::io::ErrorKind::PermissionDenied,
        os_code: Some(5),
    };
    desk.finish_read(&read, Load::Error(HeroFileError::Io(io)), UNIX_EPOCH);
    assert!(
        desk.file()
            .message(Lang::En)
            .unwrap()
            .contains("PermissionDenied, os error 5")
    );
}

#[test]
fn readd_survives_manual_reload_changed_during_write_and_invalid_files() {
    for error in [
        None,
        Some(HeroFileError::ChangedDuringWrite),
        Some(HeroFileError::ExistingInvalid(HeroFileInvalid::NotUtf8)),
    ] {
        let mut desk = removed_player();
        if let Some(error) = error {
            let job = desk.readd_op().unwrap();
            desk.finish_write(&job, Err(error));
        }
        let read = desk.begin_reload().unwrap();
        desk.finish_read(&read, snapshot("hero_player 8 steady", "C"), UNIX_EPOCH);
        assert!(matches!(desk.feedback.toasts.as_slice(), [HeroToast::Removed(_)]));
        let job = desk.readd_op().unwrap();
        assert_eq!(job.expected, "C");
        assert_eq!(
            job.prepare(Lang::En).unwrap().players[1].note.as_deref(),
            Some("back")
        );
    }
}

#[test]
fn expired_removal_is_not_revived_when_a_delayed_read_finishes() {
    let mut desk = loaded("hero_player 7 steady");
    let now = Instant::now();
    desk.press_remove(7, now);
    let job = desk.press_remove(7, now).unwrap();
    let read = desk
        .finish_write(&job, Ok(success(&job, HeroBackup::Created)))
        .refresh();
    assert!(matches!(desk.feedback.toasts.as_slice(), [HeroToast::Removed(_)]));
    desk.clear_readd();
    desk.finish_read(&read, snapshot("", "B"), UNIX_EPOCH);
    assert!(desk.feedback.toasts.is_empty());
    assert!(desk.readd_op().is_none());
}

#[test]
fn a_second_removal_replaces_the_action_only_once_it_succeeds() {
    let mut desk = removed_player();
    let read = desk.begin_reload().unwrap();
    desk.finish_read(&read, snapshot("hero_player 8 steady # new", "C"), UNIX_EPOCH);
    let now = Instant::now();
    desk.press_remove(8, now);
    let job = desk.press_remove(8, now).unwrap();
    desk.finish_write(&job, Err(HeroFileError::Busy));
    assert_eq!(desk.roster.last_removed.as_ref().unwrap().uid, 7);
    let job = desk.retry_busy().unwrap();
    let read = desk
        .finish_write(&job, Ok(success(&job, HeroBackup::Created)))
        .refresh();
    desk.finish_read(&read, snapshot("", "D"), UNIX_EPOCH);
    assert!(matches!(desk.feedback.toasts.as_slice(), [HeroToast::Removed(p)] if p.uid == 8));
    let restored = desk.readd_op().unwrap().prepare(Lang::En).unwrap();
    assert_eq!(
        (restored.players[0].uid, restored.players[0].note.as_deref()),
        (8, Some("new"))
    );
}

#[test]
fn removals_in_fresh_desks_for_the_same_folder_have_distinct_ids() {
    let first = removed_player();
    let second = removed_player();
    assert_eq!(first.path(), second.path());
    assert_ne!(first.roster.removal_id(), second.roster.removal_id());
}

#[test]
fn removing_the_same_player_again_after_readd_counts_as_a_new_removal() {
    let mut desk = removed_player();
    let first = (desk.roster.removal_id(), desk.roster.last_removed.clone());
    let job = desk.readd_op().unwrap();
    let read = desk
        .finish_write(&job, Ok(success(&job, HeroBackup::Created)))
        .refresh();
    desk.finish_read(&read, snapshot("hero_player 7 overload # back", "C"), UNIX_EPOCH);
    let now = Instant::now();
    desk.press_remove(7, now);
    let rm = desk.press_remove(7, now).unwrap();
    let read = desk
        .finish_write(&rm, Ok(success(&rm, HeroBackup::Created)))
        .refresh();
    desk.finish_read(&read, snapshot("", "D"), UNIX_EPOCH);
    assert_eq!(desk.roster.last_removed, first.1);
    assert_ne!(desk.roster.removal_id(), first.0);
}

#[test]
fn failed_refresh_after_remove_or_readd_conflict_keeps_the_original_action() {
    for conflict in [true, false] {
        for load in [
            Load::Error(io_error()),
            Load::Snapshot(HeroFileState::Invalid(HeroFileInvalid::NotUtf8), "invalid"),
            Load::Snapshot(HeroFileState::Missing, "missing"),
            Load::NoPluginDir,
        ] {
            let mut desk = loaded("hero_player 7 overload # back");
            let now = Instant::now();
            desk.press_remove(7, now);
            let job = desk.press_remove(7, now).unwrap();
            let mut read = desk
                .finish_write(&job, Ok(success(&job, HeroBackup::Created)))
                .refresh();
            if conflict {
                desk.finish_read(&read, snapshot("", "B"), UNIX_EPOCH);
                let job = desk.readd_op().unwrap();
                read = desk.finish_write(&job, Err(HeroFileError::Conflict)).refresh();
            }
            desk.finish_read(&read, load, UNIX_EPOCH);
            assert_eq!(desk.input_locked(), conflict);
            assert!(desk.close_dialog().is_none());
            assert!(desk.readd_op().is_none());
            let read = desk.begin_reload().unwrap();
            desk.finish_read(&read, snapshot("", "C"), UNIX_EPOCH);
            let job = desk.readd_op().unwrap();
            assert_eq!(job.expected, "C");
            let cfg = job.prepare(Lang::En).unwrap();
            assert_eq!((cfg.players[0].uid, cfg.players[0].preset), (7, Overload));
            assert_eq!(cfg.players[0].note.as_deref(), Some("back"));
            let read = desk
                .finish_write(&job, Ok(success(&job, HeroBackup::Created)))
                .refresh();
            desk.finish_read(&read, Load::Error(io_error()), UNIX_EPOCH);
            assert!(desk.roster.last_removed.is_none());
            assert!(
                !desk
                    .feedback
                    .toasts
                    .iter()
                    .any(|t| matches!(t, HeroToast::Removed(_)))
            );
        }
    }
}

#[test]
fn language_refresh_only_updates_diagnostics() {
    let mut desk = removed_player();
    let read = desk.begin_reload().unwrap();
    desk.finish_read(&read, snapshot("hero_player 8 steady # old", "C"), UNIX_EPOCH);
    let job = desk.plan_set_mode(HeroMode::Observe).unwrap();
    desk.finish_write(&job, Err(HeroFileError::Rejected(vec!["bad".into()])));
    EditTarget::HeroNote(8).sync_hero(&mut desk, "mine");
    let now = Instant::now();
    desk.press_remove(8, now);
    desk.roster.menu = Some(PresetMenu::open(Some(8), Overload));
    desk.roster.selected = Some(8);
    let read = desk.language_changed(Lang::En, Lang::Ja).unwrap();
    assert!(desk.roster.armed.is_some());
    desk.finish_read(
        &read,
        snapshot("hero_player 7 showman", "external"),
        SystemTime::now(),
    );
    assert_eq!(desk.fingerprint(), Some(&"C"));
    assert_eq!(desk.read_at(), Some(UNIX_EPOCH));
    assert_eq!(desk.note_seed(8), "mine");
    assert_eq!(desk.roster.armed.as_ref().unwrap().at, now);
    assert_eq!(desk.roster.menu, Some(PresetMenu::open(Some(8), Overload)));
    assert_eq!(desk.roster.selected, Some(8));
    assert_eq!(desk.roster.last_removed.as_ref().unwrap().uid, 7);
    assert!(matches!(
        desk.feedback.toasts.as_slice(),
        [HeroToast::Removed(_), HeroToast::Error(_)]
    ));
    assert_eq!(desk.feedback.toasts[1].message(Lang::Ja), "bad");
}

#[test]
fn language_refresh_waits_for_invalid_dialog_closure_and_preserves_the_write_block() {
    let mut desk = loaded("");
    let job = desk.plan_set_mode(HeroMode::On).unwrap();
    let old = HeroFileInvalid::Parse(HeroConfig::parse_strict_lang("bad 77", Lang::En).unwrap_err());
    let error = HeroFileError::ExistingInvalid(old);
    desk.finish_write(&job, Err(error.clone()));
    assert!(desk.language_changed(Lang::En, Lang::Ja).is_none());
    assert_eq!(desk.feedback.dialog.as_ref().unwrap().error, error);
    assert!(desk.input_locked());
    let read = desk.close_dialog().unwrap();
    assert!(matches!(read.reason, ReadReason::Language));
    let current = HeroFileInvalid::Parse(HeroConfig::parse_strict_lang("bad 77", Lang::Ja).unwrap_err());
    desk.finish_read(
        &read,
        Load::Snapshot(HeroFileState::Invalid(current.clone()), "B"),
        UNIX_EPOCH,
    );
    assert_eq!(desk.file(), &DeskFile::Invalid(current));
    assert!(desk.feedback.dialog.is_none());
    assert!(!desk.input_locked());
    assert!(desk.fingerprint().is_none());
    assert!(desk.plan_set_mode(HeroMode::On).is_none());
}

#[test]
fn saved_then_invalid_reports_the_write_and_keeps_the_diagnosis() {
    for invalid in [
        HeroFileInvalid::NotUtf8,
        HeroFileInvalid::LoneCarriageReturn,
        HeroFileInvalid::Parse(HeroConfig::parse_strict("unknown 77").unwrap_err()),
    ] {
        let mut desk = loaded("hero_mode off");
        let job = desk.plan_set_mode(HeroMode::On).unwrap();
        let read = desk
            .finish_write(&job, Ok(success(&job, HeroBackup::KeptExisting)))
            .refresh();
        desk.finish_read(
            &read,
            Load::Snapshot(HeroFileState::Invalid(invalid.clone()), "B"),
            UNIX_EPOCH,
        );
        for (lang, phrase) in Lang::ALL.into_iter().zip([
            "已寫入 heroes.cfg，但重新讀取時內容無效",
            "已写入 heroes.cfg，但重新读取时内容无效",
            "Saved heroes.cfg, but its contents were invalid on reload",
            "heroes.cfg를 저장했지만 다시 불러온 내용이 올바르지 않습니다",
            "heroes.cfg に書き込みましたが、再読み込み時に内容が無効でした",
        ]) {
            let msg = desk.file().message(lang).unwrap();
            assert!(msg.contains(phrase), "{msg}");
            assert!(!msg.contains(&invalid.message(lang)));
            match &invalid {
                HeroFileInvalid::Parse(errors) => assert!(msg.contains(&errors[0].message)),
                HeroFileInvalid::NotUtf8 => assert!(msg.contains("UTF-8")),
                HeroFileInvalid::LoneCarriageReturn => assert!(msg.contains("CR")),
            }
        }
        assert_eq!(desk.fingerprint(), Some(&"B"));
        assert_eq!(desk.feedback.toasts[0], HeroToast::KeptExisting);
        assert!(desk.plan_set_mode(HeroMode::Off).is_none());
    }
}

#[test]
fn unwritable_rosters_never_arm_a_removal() {
    let mut desk = loaded("hero_player 7 steady");
    let job = desk.plan_set_mode(HeroMode::On).unwrap();
    desk.finish_write(&job, Err(io_error()));
    assert_eq!(desk.count().0, 1);
    for load in [
        None,
        Some(Load::Error(io_error())),
        Some(Load::Snapshot(
            HeroFileState::Invalid(HeroFileInvalid::NotUtf8),
            "invalid",
        )),
        Some(Load::NoPluginDir),
    ] {
        if let Some(load) = load {
            let read = desk.begin_reload().unwrap();
            desk.finish_read(&read, load, UNIX_EPOCH);
        }
        assert!(desk.press_remove(7, Instant::now()).is_none());
        assert!(desk.roster.armed.is_none());
        assert!(!desk.roster.has_pending_input());
    }
}

#[test]
fn preset_wait_message_is_unique_and_cleared_on_completion() {
    for failure in [true, false] {
        let mut desk = loaded("hero_player 7 steady");
        desk.roster.menu = Some(PresetMenu::open(Some(7), Overload));
        let job = desk.plan_set_mode(HeroMode::On).unwrap();
        for _ in 0..2 {
            assert!(desk.choose_preset().is_none());
            assert_eq!(
                desk.feedback.toasts,
                [HeroToast::PresetBusy {
                    folder_pending: false
                }]
            );
        }
        if failure {
            desk.finish_write(&job, Err(HeroFileError::Busy));
            assert!(desk.feedback.toasts.is_empty());
        } else {
            let read = desk
                .finish_write(&job, Ok(success(&job, HeroBackup::KeptExisting)))
                .refresh();
            desk.choose_preset();
            desk.choose_preset();
            assert_eq!(
                desk.feedback
                    .toasts
                    .iter()
                    .filter(|t| matches!(t, HeroToast::PresetBusy { .. }))
                    .count(),
                1
            );
            desk.finish_read(&read, snapshot("hero_player 7 steady", "B"), UNIX_EPOCH);
            assert_eq!(desk.feedback.toasts, [HeroToast::KeptExisting]);
        }
        assert_eq!(desk.roster.menu, Some(PresetMenu::open(Some(7), Overload)));
    }
}

#[test]
fn preset_while_waiting_for_a_folder_explains_the_confirmation() {
    let mut desk = loaded("hero_player 7 steady");
    EditTarget::HeroNote(7).sync_hero(&mut desk, "mine");
    desk.roster.menu = Some(PresetMenu::open(Some(7), Overload));
    assert!(!desk.change_folder(Path::new("B"), false));
    desk.choose_preset();
    desk.choose_preset();
    assert!(desk.feedback.toasts[0].message(Lang::En).contains("folder"));
    assert_eq!(desk.feedback.toasts.len(), 1);
    assert_eq!(desk.roster.menu, Some(PresetMenu::open(Some(7), Overload)));
    desk.take_folder();
    assert!(desk.feedback.toasts.is_empty());
    assert_eq!(
        desk.choose_preset().unwrap().prepare(Lang::En).unwrap().players[0].preset,
        Overload
    );
}

#[test]
fn language_changes_during_write_and_refresh_queue_only_one_diagnostic_read() {
    let mut desk = loaded("hero_player 7 steady");
    let job = desk.plan_set_mode(HeroMode::On).unwrap();
    assert!(desk.language_changed(Lang::En, Lang::Ja).is_none());
    let Completion::Read(refresh) = desk.finish_write(&job, Ok(success(&job, HeroBackup::Created))) else {
        panic!()
    };
    assert!(matches!(refresh.reason, ReadReason::Saved { .. }));
    assert!(desk.language_changed(Lang::Ja, Lang::Ko).is_none());
    let Completion::Read(language) = desk.finish_read(&refresh, snapshot("hero_mode on", "B"), UNIX_EPOCH)
    else {
        panic!()
    };
    assert!(matches!(language.reason, ReadReason::Language));
    assert!(matches!(
        desk.finish_read(&language, snapshot("hero_mode on", "B"), UNIX_EPOCH),
        Completion::Done
    ));
    assert!(desk.busy().is_none());
    assert_eq!(desk.config().unwrap().mode, HeroMode::On);
}

#[test]
fn stale_or_duplicate_completions_never_release_deferred_work_or_notify() {
    let mut desk = loaded("");
    let old = desk.begin_reload().unwrap();
    assert!(matches!(
        desk.finish_read(&old, snapshot("", "B"), UNIX_EPOCH),
        Completion::Done
    ));
    let job = desk.plan_set_mode(HeroMode::On).unwrap();
    assert!(desk.language_changed(Lang::En, Lang::Ja).is_none());
    assert!(matches!(
        desk.finish_read(&old, Load::NoPluginDir, UNIX_EPOCH),
        Completion::Ignored
    ));
    assert!(matches!(
        desk.finish_write(&job, Err(HeroFileError::Busy)),
        Completion::Done
    ));
    assert!(matches!(
        desk.finish_write(&job, Err(HeroFileError::Full)),
        Completion::Ignored
    ));
    assert_eq!(desk.feedback.dialog.as_ref().unwrap().error, HeroFileError::Busy);
    assert!(desk.pending_language_read().is_none());
    let language = desk.close_dialog().unwrap();
    assert!(matches!(language.reason, ReadReason::Language));
    assert!(matches!(
        desk.finish_read(&language, snapshot("", "B"), UNIX_EPOCH),
        Completion::Done
    ));
    assert!(matches!(
        desk.finish_read(&language, Load::NoPluginDir, UNIX_EPOCH),
        Completion::Ignored
    ));
    assert!(matches!(
        desk.finish_write(&job, Err(HeroFileError::Conflict)),
        Completion::Ignored
    ));
    assert!(desk.feedback.dialog.is_none());
    assert!(desk.feedback.toasts.is_empty());
    assert!(desk.active.is_none());
}

mod tune_tests;
