use super::*;
use crate::app::EditTarget;
use crate::hero_roster::PresetMenu;
use crate::hero_tune::{TuneField, TuneValue};
use fm27_tuner_core::{HeroFileIoStep, HeroPresetKind::*};
use fm27_tuner_core::{HeroFileState, HeroPlayerEntry, read_snapshot};
use std::fs;
use std::time::UNIX_EPOCH;

struct Game(PathBuf);

impl Game {
    fn new() -> Self {
        let nanos = SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_nanos();
        let dir = std::env::temp_dir().join(format!(
            "fm27-heroes-{}-{:?}-{nanos}",
            std::process::id(),
            std::thread::current().id()
        ));
        fs::create_dir(&dir).unwrap();
        fs::write(dir.join("fm.exe"), b"").unwrap();
        Self(dir)
    }

    fn path(&self) -> PathBuf {
        self.0.join("BepInEx/plugins/FM27EngineTuner/heroes.cfg")
    }

    fn install_launcher(&self, desk: &mut HeroDesk) -> PathBuf {
        if !cfg!(target_os = "macos") {
            desk.path_resolver = |dir| {
                crate::packager::bepinex_root_for(dir, true).join("plugins/FM27EngineTuner/heroes.cfg")
            };
        }
        assert!(!desk.sync_game_dir_path());
        let nested = self.0.join("FM27-BepInEx/BepInEx/plugins/FM27EngineTuner/heroes.cfg");
        fs::create_dir_all(nested.parent().unwrap()).unwrap();
        nested
    }

    fn installed(data: Option<&[u8]>) -> (Self, HeroDesk) {
        let game = Self::new();
        fs::create_dir_all(game.path().parent().unwrap()).unwrap();
        if let Some(bytes) = data {
            fs::write(game.path(), bytes).unwrap();
        }
        let desk = game.open();
        (game, desk)
    }

    fn open(&self) -> HeroDesk {
        let mut desk = HeroDesk::for_game_dir(Some(&self.0));
        let read = desk.begin_reload().unwrap();
        desk.finish_read(&read, read.run(Lang::En), SystemTime::now());
        desk
    }

    fn check_disk(&self, desk: &HeroDesk) {
        let snapshot = read_snapshot(&self.path(), Lang::En).unwrap();
        assert_eq!(desk.fingerprint(), Some(&snapshot.fingerprint));
        assert_eq!(
            snapshot.state,
            HeroFileState::Valid(desk.config().unwrap().clone())
        );
    }
}

impl Drop for Game {
    fn drop(&mut self) {
        fs::remove_dir_all(&self.0).unwrap();
    }
}

fn submit(desk: &mut HeroDesk, job: WriteJob) {
    match desk.finish_write(&job, job.run(Lang::En)) {
        Completion::Read(refresh) => {
            assert!(matches!(
                desk.finish_read(&refresh, refresh.run(Lang::En), SystemTime::now()),
                Completion::Done
            ));
        }
        Completion::Ignored => panic!("write completion ignored"),
        Completion::Done => {}
    }
    assert!(desk.busy().is_none());
}

fn assert_conflict(desk: &HeroDesk) {
    let dialog = desk.feedback.dialog.as_ref().unwrap();
    assert_eq!(
        dialog.message(Lang::ZhTw, desk.file()),
        "檔案已被其他程式修改，已重新讀取，請再操作一次"
    );
}

#[test]
fn external_preset_change_blocks_note_and_loads_new_bytes() {
    let (game, mut desk) = Game::installed(Some(b"hero_player 7 steady # first"));
    let external = b"hero_player 7 overload # external\r\n";
    fs::write(game.path(), external).unwrap();
    let job = desk.plan_set_note(7, "mine").unwrap();
    submit(&mut desk, job);
    assert_conflict(&desk);
    assert_eq!(fs::read(game.path()).unwrap(), external);
    game.check_disk(&desk);
    assert_eq!(desk.config().unwrap().players[0].preset, Overload);
    assert_eq!(
        desk.config().unwrap().players[0].note.as_deref(),
        Some("external")
    );
}

#[test]
fn external_add_remove_and_delete_never_merge_or_recreate() {
    let (game, mut desk) = Game::installed(None);
    let external = b"hero_player 9 overload # other";
    fs::write(game.path(), external).unwrap();
    let add = desk.plan_add("9", "mine", Steady).unwrap();
    submit(&mut desk, add);
    assert_conflict(&desk);
    assert_eq!(fs::read(game.path()).unwrap(), external);
    game.check_disk(&desk);
    assert!(desk.plan_set_note(9, "").is_none());
    assert!(desk.close_dialog().is_none());
    fs::write(game.path(), b"hero_mode observe").unwrap();
    let edit = desk.plan_set_note(9, "").unwrap();
    submit(&mut desk, edit);
    assert_conflict(&desk);
    assert_eq!(fs::read(game.path()).unwrap(), b"hero_mode observe");
    assert_eq!(desk.count().0, 0);
    game.check_disk(&desk);
    assert!(desk.plan_set_mode(HeroMode::On).is_none());
    assert!(desk.close_dialog().is_none());
    fs::remove_file(game.path()).unwrap();
    let mode = desk.plan_set_mode(HeroMode::On).unwrap();
    submit(&mut desk, mode);
    let dialog = desk.feedback.dialog.as_ref().unwrap();
    assert_eq!(dialog.error, HeroFileError::Conflict);
    assert_eq!(
        dialog.message(Lang::ZhTw, desk.file()),
        DeskFile::Missing.message(Lang::ZhTw).unwrap()
    );
    assert_eq!(desk.file(), &DeskFile::Missing);
    assert!(!game.path().exists());
}

#[test]
fn only_executable_needs_apply_and_creates_nothing() {
    let mut desk = HeroDesk::default();
    assert_eq!(desk.file(), &DeskFile::NoFolder);
    assert!(desk.begin_reload().is_none());
    assert!(desk.plan_set_mode(HeroMode::On).is_none());
    assert!(desk.plan_add("1", "", Showman).is_none());
    let game = Game::new();
    let mut desk = game.open();
    assert_eq!(desk.file(), &DeskFile::NoPluginDir);
    assert!(desk.file().message(Lang::En).unwrap().contains("Apply to FM27"));
    assert!(desk.plan_add("1", "", Showman).is_none());
    assert!(desk.plan_set_mode(HeroMode::On).is_none());
    assert!(desk.fingerprint().is_none());
    assert_eq!(fs::read_dir(&game.0).unwrap().count(), 1);
    assert!(!game.0.join("BepInEx").exists());
}

#[test]
fn late_macos_launcher_replaces_stale_missing_plugin_path() {
    let game = Game::new();
    let mut desk = game.open();
    assert_eq!(desk.file(), &DeskFile::NoPluginDir);
    desk.refresh_deploy(Lang::En);
    assert!(desk.deploy.is_some());
    let read = desk.begin_reload().unwrap();
    let nested = game.install_launcher(&mut desk);
    assert!(!desk.sync_game_dir_path());
    assert_eq!(desk.path(), Some(game.path().as_path()));
    desk.finish_read(&read, read.run(Lang::En), SystemTime::now());
    assert_eq!(desk.file(), &DeskFile::NoPluginDir);
    assert!(desk.sync_game_dir_path());
    assert_eq!(desk.path(), Some(nested.as_path()));
    assert_eq!(desk.file(), &DeskFile::Pending);
    assert!(desk.deploy.is_none());
    let read = desk.after_deploy(Lang::En).unwrap();
    assert_eq!(read.path, nested);
    desk.finish_read(&read, read.run(Lang::En), SystemTime::now());
    assert_eq!(desk.file(), &DeskFile::Missing);
}

#[test]
fn dialog_reload_switches_to_the_new_launcher_before_reading() {
    let (game, mut desk) = busy_tune();
    let nested = game.install_launcher(&mut desk);
    assert!(desk.feedback.dialog.is_some());
    assert!(!desk.sync_game_dir_path());
    let read = desk.begin_reload().unwrap();
    assert!(desk.feedback.dialog.is_none());
    assert_eq!(desk.path(), Some(nested.as_path()));
    assert_eq!(read.path, nested);
    assert!(matches!(read.reason, ReadReason::Reload));
}

#[test]
fn launcher_change_rejects_write_and_invalidates_the_old_snapshot() {
    let original = b"hero_mode off";
    let (game, mut desk) = Game::installed(Some(original));
    desk.refresh_deploy(Lang::En);
    let nested = game.install_launcher(&mut desk);
    assert!(desk.plan_set_mode(HeroMode::On).is_none());
    assert_eq!(desk.path(), Some(nested.as_path()));
    assert_eq!(desk.file(), &DeskFile::Pending);
    assert!(desk.fingerprint().is_none());
    assert!(desk.deploy.is_none());
    assert!(desk.busy().is_none());
    assert_eq!(fs::read(game.path()).unwrap(), original);
    assert!(!nested.exists());
}

#[test]
fn launcher_sync_reloads_once_and_deploy_reads_the_new_path_while_busy() {
    use crate::hero_bundle::DeployHeroesRow;

    let (game, mut desk) = Game::installed(Some(b"hero_mode off"));
    assert!(desk.sync_and_reload().is_none());
    let nested = game.install_launcher(&mut desk);
    fs::write(&nested, b"hero_mode on\nhero_player 7 steady").unwrap();
    let read = desk.sync_and_reload().unwrap();
    assert_eq!(read.path, nested);
    desk.refresh_deploy(Lang::En);
    assert_eq!(
        desk.deploy.as_ref().unwrap().row,
        DeployHeroesRow::Kept { players: 1, mode: HeroMode::On }
    );
    assert!(matches!(desk.busy(), Some(Request::Read(active)) if Arc::ptr_eq(active, &read)));
    assert!(matches!(
        desk.finish_read(&read, read.run(Lang::En), UNIX_EPOCH),
        Completion::Done
    ));
    assert_eq!(desk.config().unwrap().mode, HeroMode::On);
    assert!(desk.sync_and_reload().is_none());
    assert!(desk.busy().is_none());
}

#[test]
fn switching_installations_only_reads_and_drops_old_selection() {
    let original = b"hero_player 3 overload # original\n";
    let (a, mut desk) = Game::installed(Some(original));
    let b = Game::new();
    desk.roster.selected = Some(3);
    for target in [&b.0, &a.0] {
        assert!(desk.change_folder(target, false));
        let read = desk.begin_reload().unwrap();
        desk.finish_read(&read, read.run(Lang::En), SystemTime::now());
        assert!(desk.roster.selected.is_none());
        if target == &b.0 {
            assert_eq!(desk.file(), &DeskFile::NoPluginDir);
            assert!(desk.plan_set_note(3, "x").is_none());
        }
    }
    a.check_disk(&desk);
    assert_eq!(fs::read(a.path()).unwrap(), original);
    assert_eq!(fs::read_dir(a.path().parent().unwrap()).unwrap().count(), 1);
    assert_eq!(fs::read_dir(&b.0).unwrap().count(), 1);
}

#[test]
fn invalid_and_unreadable_are_not_missing() {
    for bytes in [b"unknown 77".as_slice(), b"\xff\xfe", b"# x\rhero_mode on"] {
        let (game, mut desk) = Game::installed(Some(bytes));
        assert!(matches!(desk.file(), DeskFile::Invalid(_)));
        assert!(desk.config().is_none());
        assert!(desk.feedback.dialog.is_none());
        assert!(desk.plan_set_mode(HeroMode::Observe).is_none());
        assert!(desk.plan_add("1", "", Showman).is_none());
        assert_eq!(fs::read(game.path()).unwrap(), bytes);
        assert_eq!(fs::read_dir(game.path().parent().unwrap()).unwrap().count(), 1);
    }
    let (game, _) = Game::installed(None);
    fs::create_dir(game.path()).unwrap();
    let mut desk = game.open();
    assert!(matches!(desk.file(), DeskFile::ReadError(HeroFileError::Io(_))));
    assert!(desk.plan_add("7", "x", Steady).is_none());
}

#[test]
fn switching_languages_uses_the_current_parse_diagnostics() {
    let (game, mut desk) = Game::installed(Some(b"unknown 77"));
    let read = desk.begin_reload().unwrap();
    desk.finish_read(&read, read.run(Lang::ZhTw), UNIX_EPOCH);
    for (old, lang) in [(Lang::ZhTw, Lang::En), (Lang::En, Lang::Ko)] {
        assert!(desk.language_changed(old, old).is_none());
        let read = desk.language_changed(old, lang).unwrap();
        assert!(desk.language_changed(lang, lang).is_none());
        assert!(matches!(desk.file(), DeskFile::Invalid(_)));
        assert!(matches!(
            desk.finish_read(&read, read.run(lang), UNIX_EPOCH),
            Completion::Done
        ));
        let expected = read_snapshot(&game.path(), lang).unwrap();
        let HeroFileState::Invalid(reason) = expected.state else {
            panic!("expected invalid syntax")
        };
        assert_eq!(desk.file().message(lang).unwrap(), reason.message(lang));
        assert!(desk.plan_set_mode(HeroMode::On).is_none());
    }
    assert_eq!(fs::read(game.path()).unwrap(), b"unknown 77");
}

#[test]
fn language_change_during_read_defers_diagnostics_until_completion() {
    let (game, mut desk) = Game::installed(Some(b"unknown 77"));
    let read = desk.begin_reload().unwrap();
    assert!(desk.language_changed(Lang::En, Lang::Ko).is_none());
    let Completion::Read(fresh) = desk.finish_read(&read, read.run(Lang::En), UNIX_EPOCH) else {
        panic!("missing deferred diagnostic read")
    };
    assert!(matches!(
        desk.finish_read(&fresh, fresh.run(Lang::Ko), UNIX_EPOCH),
        Completion::Done
    ));
    let HeroFileState::Invalid(reason) = read_snapshot(&game.path(), Lang::Ko).unwrap().state else {
        panic!("expected invalid syntax");
    };
    assert_eq!(desk.file().message(Lang::Ko).unwrap(), reason.message(Lang::Ko));
}

#[test]
fn cancelling_a_folder_change_runs_the_deferred_diagnostics_once() {
    let (game, mut desk) = Game::installed(Some(b"unknown 77"));
    desk.roster.uid_input = "9".into();
    assert!(!desk.change_folder(Path::new("B"), false));
    assert!(desk.language_changed(Lang::En, Lang::Ja).is_none());
    assert!(desk.busy().is_none());
    assert!(desk.pending_language_read().is_none());
    assert_eq!(desk.take_folder().as_deref(), Some(Path::new("B")));
    let read = desk.pending_language_read().unwrap();
    assert!(matches!(
        desk.finish_read(&read, read.run(Lang::Ja), UNIX_EPOCH),
        Completion::Done
    ));
    let HeroFileState::Invalid(reason) = read_snapshot(&game.path(), Lang::Ja).unwrap().state else {
        panic!()
    };
    assert_eq!(desk.file().message(Lang::Ja).unwrap(), reason.message(Lang::Ja));
    assert_eq!(desk.roster.uid_input, "9");
    assert!(desk.pending_language_read().is_none());
}

#[test]
fn translated_invalid_diagnostics_stay_with_the_saved_snapshot() {
    let (game, mut desk) = Game::installed(Some(b"hero_mode off"));
    let job = desk.plan_set_mode(HeroMode::On).unwrap();
    let Completion::Read(read) = desk.finish_write(&job, job.run(Lang::En)) else {
        panic!()
    };
    fs::write(game.path(), "unknown 77").unwrap();
    desk.finish_read(&read, read.run(Lang::En), UNIX_EPOCH);
    let saved = desk.fingerprint().unwrap().clone();
    let read = desk.language_changed(Lang::En, Lang::Ja).unwrap();
    assert!(desk.language_changed(Lang::Ja, Lang::Ko).is_none());
    let Completion::Read(next) = desk.finish_read(&read, read.run(Lang::Ja), SystemTime::now()) else {
        panic!("missing deferred translation")
    };
    assert!(matches!(
        desk.finish_read(&next, next.run(Lang::Ko), SystemTime::now()),
        Completion::Done
    ));
    let HeroFileState::Invalid(invalid) = read_snapshot(&game.path(), Lang::Ko).unwrap().state else {
        panic!()
    };
    assert_eq!(desk.file(), &DeskFile::SavedInvalid(invalid.clone()));
    assert!(!desk.file().message(Lang::Ko).unwrap().contains("변경하지"));
    fs::write(game.path(), "other 8").unwrap();
    let read = desk.language_changed(Lang::Ko, Lang::ZhTw).unwrap();
    desk.finish_read(&read, read.run(Lang::ZhTw), SystemTime::now());
    assert_eq!(desk.file(), &DeskFile::SavedInvalid(invalid));
    assert_eq!(desk.fingerprint(), Some(&saved));
    assert_eq!(desk.read_at(), Some(UNIX_EPOCH));
    assert_eq!(fs::read(game.path()).unwrap(), b"other 8");
}

#[test]
fn read_only_refuses_write_and_keeps_original_bytes() {
    let original = b"hero_player 3 showman # old";
    let (game, mut desk) = Game::installed(Some(original));
    let permissions = fs::metadata(game.path()).unwrap().permissions();
    let mut locked = permissions.clone();
    locked.set_readonly(true);
    fs::set_permissions(game.path(), locked).unwrap();
    let job = desk.plan_set_note(3, "new").unwrap();
    submit(&mut desk, job);
    fs::set_permissions(game.path(), permissions).unwrap();
    assert_eq!(fs::read(game.path()).unwrap(), original);
    game.check_disk(&desk);
    let [HeroToast::Error(HeroFileError::Io(io))] = &desk.feedback.toasts[..] else {
        panic!("missing read-only error");
    };
    assert_eq!(io.step, HeroFileIoStep::TargetReadOnly);
}

#[test]
fn first_add_observes_only_when_missing() {
    for bytes in [None, Some(b"".as_slice()), Some(b"# handwritten\n")] {
        let (game, mut desk) = Game::installed(bytes);
        if bytes.is_none() {
            assert_eq!(desk.file(), &DeskFile::Missing);
            assert!(desk.plan_set_mode(HeroMode::On).is_none());
            assert!(desk.plan_set_preset(1, Overload).is_none());
            assert!(desk.plan_set_note(1, "first").is_none());
            assert!(!game.path().exists());
        }
        let add = desk.plan_add("8", "first", Showman).unwrap();
        submit(&mut desk, add);
        game.check_disk(&desk);
        let first = desk.config().unwrap();
        assert_eq!(first.players[0].note.as_deref(), Some("first"));
        if bytes.is_none() {
            assert_eq!(first.mode, HeroMode::Observe);
            assert_eq!(desk.feedback.toasts, [HeroToast::Created(HeroMode::Observe)]);
        } else {
            assert_eq!(first.mode, HeroMode::Off);
            assert!(matches!(
                desk.feedback.toasts.as_slice(),
                [HeroToast::Added(8, Showman)]
            ));
        }
        let next = desk.plan_add("2", "", Steady).unwrap();
        submit(&mut desk, next);
        game.check_disk(&desk);
        assert_eq!(desk.feedback.toasts, [HeroToast::Added(2, Steady)]);
        assert_eq!(desk.config().unwrap().players[1].uid, 2);
    }
}

#[test]
fn edits_preserve_custom_fields_and_readd_only_restores_preset_and_note() {
    let original = b"# custom\nhero_player 3 steady carry=1 # old\nhero_player 9 showman";
    let (game, mut desk) = Game::installed(Some(original));
    let bak = game.path().with_extension("cfg.bak");
    fs::write(&bak, b"previous").unwrap();
    let preset = desk.plan_set_preset(3, Overload).unwrap();
    submit(&mut desk, preset);
    game.check_disk(&desk);
    let player = &desk.config().unwrap().players[0];
    assert_eq!(player.preset, Overload);
    assert!(player.carry);
    assert_eq!(player.note.as_deref(), Some("old"));
    assert_eq!(desk.feedback.toasts, [HeroToast::KeptExisting]);
    assert_eq!(fs::read(&bak).unwrap(), b"previous");
    for (note, expected) in [("", None), ("new", Some("new"))] {
        let edit = desk.plan_set_note(3, note).unwrap();
        submit(&mut desk, edit);
        game.check_disk(&desk);
        let player = &desk.config().unwrap().players[0];
        assert_eq!(player.note.as_deref(), expected);
        assert!(player.carry);
        assert_eq!(player.preset, Overload);
    }
    let mode = desk.plan_set_mode(HeroMode::On).unwrap();
    submit(&mut desk, mode);
    game.check_disk(&desk);
    assert_eq!(desk.config().unwrap().mode, HeroMode::On);
    let now = Instant::now();
    assert!(desk.press_remove(3, now).is_none());
    let rm = desk.press_remove(3, now).unwrap();
    submit(&mut desk, rm);
    game.check_disk(&desk);
    assert_eq!(desk.config().unwrap().players, [HeroPlayerEntry::new(9, Showman)]);
    let readd = desk.readd_op().unwrap();
    submit(&mut desk, readd);
    game.check_disk(&desk);
    let mut restored = HeroPlayerEntry::new(3, Overload);
    restored.note = Some("new".into());
    assert_eq!(
        desk.config().unwrap().players,
        [HeroPlayerEntry::new(9, Showman), restored]
    );
    assert!(desk.readd_op().is_none());
}

#[test]
fn tune_round_trip_reuses_the_roster_refresh_and_refuses_external_changes() {
    use crate::hero_tune::{TuneField as F, TuneValue as V};
    use fm27_tuner_core::HeroArchetype::Samba;

    let original = b"hero_mode on\nhero_player 7 steady ft=3 drib=10 # original\nhero_player 8 showman";
    let (game, mut desk) = Game::installed(Some(original));
    let read = desk.open_tune(7).unwrap();
    desk.finish_read(&read, read.run(Lang::En), SystemTime::now());
    desk.set_tune(V::Archetype(Samba));
    desk.reset_tune(F::Ft);
    desk.set_tune(V::Ppm(0));
    desk.set_tune(V::Flair(95, 105));
    let preset = desk.plan_set_preset(7, Overload).unwrap();
    submit(&mut desk, preset);
    assert!(
        desk.tune()
            .unwrap()
            .refreshed_note(Lang::En)
            .unwrap()
            .contains('4')
    );
    let save = desk.plan_save_tune().unwrap();
    submit(&mut desk, save);
    game.check_disk(&desk);
    let expected = HeroConfig::parse_strict(
        "hero_mode on\n\
         hero_player 7 overload archetype=samba drib=10 ppm=none flair=95..105 # original\n\
         hero_player 8 showman",
    )
    .unwrap();
    assert_eq!(game.open().config(), Some(&expected));
    assert!(!desk.tune().unwrap().is_dirty());
    assert_eq!(desk.tune_view().unwrap().row(F::Ft).value, V::Ft(6));
    let external = b"hero_player 7 steady ft=6 # external\r\nhero_player 9 overload\r\n";
    desk.set_tune(V::Ft(7));
    let save = desk.plan_save_tune().unwrap();
    fs::write(game.path(), external).unwrap();
    submit(&mut desk, save);
    assert_conflict(&desk);
    assert_eq!(fs::read(game.path()).unwrap(), external);
    game.check_disk(&desk);
    assert_eq!(desk.note_seed(7), "external");
    assert_eq!(desk.tune_view().unwrap().row(F::Ft).value, V::Ft(7));
    assert!(desk.tune().unwrap().is_dirty());
}

const BEFORE_BUSY: &[u8] = b"hero_player 7 steady ft=3 # original\nhero_player 8 showman\n";

fn opened_tune() -> (Game, HeroDesk) {
    let (game, mut desk) = Game::installed(Some(BEFORE_BUSY));
    let read = desk.open_tune(7).unwrap();
    desk.finish_read(&read, read.run(Lang::En), SystemTime::now());
    desk.roster.menu = Some(PresetMenu::open(None, Overload));
    (game, desk)
}

fn busy_tune() -> (Game, HeroDesk) {
    let (game, mut desk) = opened_tune();
    desk.set_tune(TuneValue::Ft(10));
    desk.set_tune(TuneValue::Drib(12));
    let save = desk.plan_save_tune().unwrap();
    desk.finish_write(&save, Err(HeroFileError::Busy));
    assert_eq!(desk.feedback.dialog.as_ref().unwrap().error, HeroFileError::Busy);
    (game, desk)
}

fn assert_busy_inputs_locked(desk: &mut HeroDesk) {
    let draft = desk.tune().unwrap().clone();
    desk.set_tune(TuneValue::Drib(18));
    assert_eq!(desk.tune(), Some(&draft));
    desk.reset_tune(TuneField::Ft);
    assert_eq!(desk.tune(), Some(&draft));
    desk.discard_tune();
    assert_eq!(desk.tune(), Some(&draft));
    assert!(!desk.close_tune(true));
    assert!(desk.open_tune(8).is_none());
    assert!(desk.plan_save_tune().is_none());
    assert!(desk.press_remove(8, Instant::now()).is_none());
    assert!(desk.roster.armed.is_none());
    assert!(desk.plan_add("9", "new", Steady).is_none());
    assert!(desk.plan_set_note(8, "edited").is_none());
    assert!(desk.plan_set_preset(8, Overload).is_none());
    assert!(desk.plan_set_mode(HeroMode::On).is_none());
    assert!(desk.choose_preset().is_none());
    assert_eq!(desk.roster.menu, Some(PresetMenu::open(None, Overload)));
    assert_eq!(desk.roster.add_preset, Showman);
    for target in [
        EditTarget::HeroUid,
        EditTarget::HeroAddNote,
        EditTarget::HeroNote(7),
    ] {
        assert!(!target.can_begin(desk));
        target.sync_hero(desk, "9");
    }
    assert!(desk.roster.uid_input.is_empty());
    assert!(desk.roster.note_input.is_empty());
    assert_eq!(desk.note_seed(7), "original");
    assert_eq!(desk.tune(), Some(&draft));
    assert!(desk.busy().is_none());
    assert!(desk.input_locked());
    assert!(desk.feedback.toasts.is_empty());
    assert_eq!(desk.feedback.dialog.as_ref().unwrap().error, HeroFileError::Busy);
}

#[test]
fn busy_remove_locks_inputs_and_retries_only_the_confirmed_removal() {
    let (game, mut desk) = opened_tune();
    let now = Instant::now();
    assert!(desk.press_remove(7, now).is_none());
    let remove = desk.press_remove(7, now).unwrap();
    desk.finish_write(&remove, Err(HeroFileError::Busy));
    assert_busy_inputs_locked(&mut desk);
    assert_eq!(fs::read(game.path()).unwrap(), BEFORE_BUSY);
    let retry = desk.retry_busy().unwrap();
    submit(&mut desk, retry);
    game.check_disk(&desk);
    let expected = HeroConfig::parse_strict("hero_player 8 showman").unwrap();
    assert_eq!(game.open().config(), Some(&expected));
    assert!(desk.tune().is_none());
    assert!(matches!(desk.feedback.toasts.as_slice(), [HeroToast::Removed(p)] if p.uid == 7));
    assert!(!desk.input_locked());
}

#[test]
fn closing_busy_dialog_keeps_the_drawer_and_unlocks_edits_without_writing() {
    let (game, mut desk) = busy_tune();
    let draft = desk.tune().unwrap().clone();
    assert!(!desk.close_tune(true));
    assert!(desk.close_dialog().is_none());
    assert_eq!(desk.tune(), Some(&draft));
    assert!(!desk.input_locked());
    assert!(desk.retry_busy().is_none());
    assert!(desk.feedback.dialog.is_none());
    assert!(desk.busy().is_none());
    desk.set_tune(TuneValue::Ft(11));
    assert_eq!(
        desk.tune_view().unwrap().row(TuneField::Ft).value,
        TuneValue::Ft(11)
    );
    assert!(desk.close_tune(true));
    assert_eq!(fs::read(game.path()).unwrap(), BEFORE_BUSY);
}

#[test]
fn busy_tune_retry_locks_inputs_and_saves_both_original_fields() {
    let (game, mut desk) = busy_tune();
    assert_busy_inputs_locked(&mut desk);
    assert_eq!(fs::read(game.path()).unwrap(), BEFORE_BUSY);
    let retry = desk.retry_busy().unwrap();
    submit(&mut desk, retry);
    game.check_disk(&desk);
    let expected =
        HeroConfig::parse_strict("hero_player 7 steady ft=10 drib=12 # original\nhero_player 8 showman")
            .unwrap();
    assert_eq!(game.open().config(), Some(&expected));
    assert!(!desk.tune().unwrap().is_dirty());
    assert!(!desk.input_locked());
}

#[test]
fn busy_tune_blocks_discard_and_reload_keeps_the_draft_without_retrying() {
    let (game, mut desk) = busy_tune();
    let draft = desk.tune().unwrap().clone();
    desk.discard_tune();
    assert_eq!(desk.tune(), Some(&draft));
    let read = desk.begin_reload().unwrap();
    assert!(desk.input_locked());
    desk.finish_read(&read, read.run(Lang::En), SystemTime::now());
    assert_eq!(desk.tune(), Some(&draft));
    assert!(!desk.input_locked());
    assert!(desk.retry_busy().is_none());
    assert!(desk.feedback.dialog.is_none());
    assert!(desk.busy().is_none());
    assert_eq!(fs::read(game.path()).unwrap(), BEFORE_BUSY);
}

#[test]
fn busy_tune_ignores_invalid_input_until_dismissed() {
    let (game, mut desk) = busy_tune();
    desk.set_tune(TuneValue::Ft(13));
    assert_eq!(
        desk.tune_view().unwrap().row(TuneField::Ft).value,
        TuneValue::Ft(10)
    );
    assert!(desk.tune().unwrap().errors(Lang::En).is_empty());
    assert!(desk.close_dialog().is_none());
    desk.set_tune(TuneValue::Ft(13));
    assert!(desk.plan_save_tune().is_none());
    assert!(desk.retry_busy().is_none());
    assert!(desk.feedback.dialog.is_none());
    assert!(!desk.tune().unwrap().errors(Lang::En).is_empty());
    assert_eq!(fs::read(game.path()).unwrap(), BEFORE_BUSY);
}

#[test]
fn tuning_second_player_preserves_every_field_of_the_first() {
    let original = b"hero_player 7 steady ft=3 drib=12 carry=1 # first\nhero_player 8 overload ft=5";
    let (game, mut desk) = Game::installed(Some(original));
    let mut expected = desk.config().unwrap().players.clone();
    expected[1].ft_floor_override = Some(10);
    let read = desk.open_tune(8).unwrap();
    desk.finish_read(&read, read.run(Lang::En), SystemTime::now());
    desk.set_tune(TuneValue::Ft(10));
    let save = desk.plan_save_tune().unwrap();
    submit(&mut desk, save);
    assert_eq!(game.open().config().unwrap().players, expected);
}
