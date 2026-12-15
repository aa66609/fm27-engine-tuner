use super::*;
use crate::app::EditTarget;
use crate::hero_desk::HeroDesk;
use crate::hero_file_view::Load;
use fm27_tuner_core::{HeroConfig, HeroFileError, HeroFileState, HeroMode, HeroPresetKind};
use std::path::Path;

fn snapshot() -> Load<&'static str> {
    Load::Snapshot(HeroFileState::Valid(HeroConfig::default()), "A")
}

fn loaded() -> HeroDesk<&'static str> {
    let mut desk = HeroDesk::for_game_dir(Some(Path::new("A")));
    let read = desk.begin_reload().unwrap();
    desk.finish_read(&read, snapshot(), SystemTime::UNIX_EPOCH);
    desk
}

#[test]
fn hero_error_commits_only_confirmed_text_and_ends_composition() {
    for error in [HeroFileError::Busy, HeroFileError::Conflict] {
        let mut desk = loaded();
        let job = desk.plan_set_mode(HeroMode::On).unwrap();
        let mut edit = EditState::new(EditTarget::SearchAttr, "前😀後".into());
        edit.replace_range(Some(3..3), "ㄋㄧ", true, Some(1..1));
        let mut editing = Some(edit);
        let mut completion = desk.finish_write(&job, Err(error));
        if let Completion::Read(read) = completion {
            assert!(desk.modal().is_none());
            completion = desk.finish_read(&read, snapshot(), SystemTime::UNIX_EPOCH);
        }
        assert!(matches!(completion, Completion::Done));
        let commit = take_modal_edit(desk.modal(), &mut editing).unwrap();
        assert_eq!(commit.target, EditTarget::SearchAttr);
        assert_eq!(commit.buffer, "前😀後");
        assert!(commit.marked_range_utf16().is_none());
        assert!(editing.is_none());
        assert!(take_modal_edit(desk.modal(), &mut editing).is_none());
    }
}

#[test]
fn toast_only_completion_leaves_composition_in_progress() {
    let mut desk = loaded();
    let job = desk.plan_add("7", "", HeroPresetKind::Steady).unwrap();
    let mut edit = EditState::new(EditTarget::ProfileName, "前".into());
    edit.replace_range(None, "ni", true, Some(2..2));
    let mut editing = Some(edit);
    assert!(matches!(desk.finish_write(&job, Err(HeroFileError::Full)), Completion::Done));
    assert!(take_modal_edit(desk.modal(), &mut editing).is_none());
    let edit = editing.unwrap();
    assert_eq!(edit.buffer, "前ni");
    assert_eq!(edit.marked_range_utf16(), Some(1..3));
}

#[test]
fn folder_confirmation_commits_the_confirmed_note_once() {
    for composition in ["", "ㄋㄧ"] {
        let mut desk = loaded();
        let mut edit = EditState::new(EditTarget::HeroAddNote, "已確定".into());
        edit.replace_range(None, composition, true, None);
        edit.target.sync_hero(&mut desk, &edit.buffer);
        let mut editing = Some(edit);
        assert!(!desk.change_folder(Path::new("B"), false));
        let commit = take_modal_edit(desk.modal(), &mut editing).unwrap();
        commit.target.sync_hero(&mut desk, &commit.buffer);
        assert_eq!(desk.roster.note_input, "已確定");
        assert!(editing.is_none());
        assert!(take_modal_edit(desk.modal(), &mut editing).is_none());
    }
}
