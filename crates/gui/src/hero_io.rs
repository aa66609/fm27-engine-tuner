use crate::app::{EditState, OpenModal, TunerApp};
use crate::hero_desk::{HeroDesk, HeroModal};
use crate::hero_file_view::{Completion, DeskFile, ReadJob, WriteJob};
use gpui::{Bounds, Context, Pixels};
use std::cell::Cell;
use std::time::SystemTime;

fn close_hero_editor(editing: &mut Option<EditState>, bounds: &Cell<Option<Bounds<Pixels>>>) {
    if editing.take_if(|edit| edit.target.is_hero()).is_some() {
        bounds.set(None);
    }
}

fn take_modal_edit(modal: Option<HeroModal>, editing: &mut Option<EditState>) -> Option<EditState> {
    modal?;
    let mut edit = editing.take()?;
    edit.replace_range(None, "", false, None);
    Some(edit)
}

fn advance_hero_toast_gen(gen_id: &mut u64, completion: &Completion) {
    if !matches!(completion, Completion::Ignored) {
        *gen_id = gen_id.wrapping_add(1);
    }
}

impl TunerApp {
    pub(crate) fn finish_edit_for_hero_modal(&mut self) {
        if let Some(edit) = take_modal_edit(self.ws.hero.modal(), &mut self.editing) {
            self.commit_edit_buffer(edit);
        }
    }

    fn hero_completed(&mut self, completion: Completion, cx: &mut Context<Self>) {
        match completion {
            Completion::Ignored => self.sianim_prompt.pending_hero_trigger = false,
            Completion::Done => {
                self.finish_edit_for_hero_modal();
                self.hero_expire_transient(cx);
                if matches!(self.modal, Some(OpenModal::DeployConfirm(_))) {
                    self.ws.hero.refresh_deploy(self.lang);
                    self.reload_pending_heroes(cx);
                }
                self.sandbox_on_hero_settled(cx);
                if std::mem::take(&mut self.sianim_prompt.pending_hero_trigger)
                    && self.ws.hero.config().is_some_and(|cfg| cfg.mode == fm27_tuner_core::HeroMode::On)
                    && self.ws.hero.feedback.dialog.is_none()
                {
                    self.maybe_open_sianim_prompt(crate::ui_sianim_prompt::SianimPromptTrigger::HeroMode, cx);
                }
                cx.notify();
            }
            Completion::Read(read) => self.read_heroes(read, cx),
        }
    }

    pub(crate) fn reload_heroes(&mut self, cx: &mut Context<Self>) {
        if let Some(job) = self.ws.hero.begin_reload() {
            self.read_heroes(job, cx);
        }
    }

    fn reload_pending_heroes(&mut self, cx: &mut Context<Self>) {
        if self.ws.hero.file() == &DeskFile::Pending && self.ws.hero.busy().is_none() {
            self.reload_heroes(cx);
        }
    }

    pub(crate) fn read_heroes(&mut self, job: ReadJob, cx: &mut Context<Self>) {
        close_hero_editor(&mut self.editing, &self.active_edit_bounds);
        if matches!(self.modal, Some(OpenModal::DeployConfirm(_))) && self.ws.hero.deploy.is_none() {
            self.ws.hero.refresh_deploy(self.lang);
        }
        let lang = self.lang;
        let task = cx.background_executor().spawn(async move {
            let load = job.run(lang);
            (job, load, SystemTime::now())
        });
        cx.spawn(async move |this, cx| {
            let (job, load, at) = task.await;
            this.update(cx, |app, cx| {
                let result = app.ws.hero.finish_read(&job, load, at);
                app.hero_completed(result, cx);
            })
        })
        .detach();
        cx.notify();
    }

    /// Returns true only when the write started, not when a path change triggered a reload.
    pub(crate) fn run_hero_op(
        &mut self,
        plan: impl FnOnce(&mut HeroDesk) -> Option<WriteJob>,
        cx: &mut Context<Self>,
    ) -> bool {
        let Some(job) = plan(&mut self.ws.hero) else {
            self.reload_pending_heroes(cx);
            return false;
        };
        close_hero_editor(&mut self.editing, &self.active_edit_bounds);
        let lang = self.lang;
        let task = cx.background_executor().spawn(async move {
            let result = job.run(lang);
            (job, result)
        });
        cx.spawn(async move |this, cx| {
            let (job, result) = task.await;
            this.update(cx, |app, cx| {
                if result.is_err() { app.sianim_prompt.pending_hero_trigger = false; }
                let completion = app.ws.hero.finish_write(&job, result);
                advance_hero_toast_gen(&mut app.hero_toast_gen, &completion);
                app.hero_completed(completion, cx);
            })
        })
        .detach();
        cx.notify();
        true
    }
}

#[cfg(test)]
mod hero_desk_tests;
#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::EditTarget;
    use crate::hero_file_view::Load;
    use fm27_tuner_core::{HeroConfig, HeroFileState, Lang};
    use std::path::Path;

    #[test]
    fn starting_work_closes_even_an_empty_note_editor_for_a_disappearing_player() {
        let mut desk = HeroDesk::for_game_dir(Some(Path::new("A")));
        let read = desk.begin_reload().unwrap();
        let cfg = HeroConfig::parse_strict("hero_player 7 steady # old").unwrap();
        desk.finish_read(
            &read,
            Load::Snapshot(HeroFileState::Valid(cfg), "A"),
            SystemTime::UNIX_EPOCH,
        );
        let unchanged = EditState::new(EditTarget::HeroNote(7), desk.note_seed(7));
        unchanged.target.sync_hero(&mut desk, &unchanged.buffer);
        assert!(!desk.roster.has_pending_input());
        EditTarget::HeroNote(7).sync_hero(&mut desk, "");
        assert!(desk.roster.has_pending_input());
        let mut editing = Some(EditState::new(EditTarget::HeroNote(7), String::new()));
        let read = desk.begin_reload().unwrap();
        close_hero_editor(&mut editing, &Cell::new(None));
        desk.finish_read(
            &read,
            Load::Snapshot(HeroFileState::Valid(HeroConfig::default()), "B"),
            SystemTime::UNIX_EPOCH,
        );
        assert!(editing.is_none());
        assert!(!desk.roster.has_pending_input());
    }

    #[test]
    fn hero_inputs_and_editors_lock_for_every_phase_and_resume_afterwards() {
        use fm27_tuner_core::{HeroBackup, HeroFileOutcome, HeroMode};

        let mut desk = HeroDesk::for_game_dir(Some(Path::new("A")));
        let load = || {
            Load::Snapshot(
                HeroFileState::Valid(HeroConfig::parse_strict("hero_player 7 steady # old").unwrap()),
                "A",
            )
        };
        let read = desk.begin_reload().unwrap();
        desk.finish_read(&read, load(), SystemTime::UNIX_EPOCH);
        let targets = [
            EditTarget::HeroUid,
            EditTarget::HeroAddNote,
            EditTarget::HeroNote(7),
        ];
        let check_locked = |desk: &mut HeroDesk<&str>| {
            assert!(desk.input_locked());
            for target in targets {
                assert!(!target.can_begin(desk));
                let mut editing = Some(EditState::new(target, "before".into()));
                let bounds = Cell::new(Some(Bounds::default()));
                close_hero_editor(&mut editing, &bounds);
                assert!(editing.is_none());
                assert!(bounds.get().is_none());
                target.sync_hero(desk, "ignored");
            }
            assert_eq!(desk.roster.uid_input, "before");
            assert_eq!(desk.roster.note_input, "before");
            assert_eq!(desk.note_seed(7), "before");
            assert!(EditTarget::ProfileName.can_begin(desk));
            let mut editing = Some(EditState::new(EditTarget::ProfileName, "profile".into()));
            let bounds = Cell::new(Some(Bounds::default()));
            close_hero_editor(&mut editing, &bounds);
            assert!(bounds.get().is_some());
            assert_eq!(editing.unwrap().buffer, "profile");
        };
        for target in targets {
            assert!(target.can_begin(&desk));
            target.sync_hero(&mut desk, "before");
        }
        let write = desk.plan_set_mode(HeroMode::Observe).unwrap();
        check_locked(&mut desk);
        let outcome = HeroFileOutcome {
            config: write.prepare(Lang::En).unwrap(),
            changed: true,
            created: false,
            backup: HeroBackup::Created,
        };
        let Completion::Read(read) = desk.finish_write(&write, Ok(outcome)) else {
            panic!()
        };
        check_locked(&mut desk);
        desk.finish_read(&read, load(), SystemTime::UNIX_EPOCH);
        assert!(!desk.input_locked());
        let read = desk.begin_reload().unwrap();
        check_locked(&mut desk);
        desk.finish_read(&read, load(), SystemTime::UNIX_EPOCH);
        assert!(!desk.input_locked());
        for target in targets {
            assert!(target.can_begin(&desk));
            target.sync_hero(&mut desk, "after");
        }
        assert_eq!(desk.roster.uid_input, "after");
        assert_eq!(desk.roster.note_input, "after");
        assert_eq!(desk.note_seed(7), "after");
    }

    #[test]
    fn dismissing_non_transient_toast_preserves_surviving_transient_timer() {
        use crate::hero_feedback::{
            HeroToast, bump_hero_toast_gen_if_idle, expire_transient_hero_toasts_if_visible,
        };
        use crate::hero_roster::RemovedInfo;
        use crate::hero_tune::TuneField;
        use fm27_tuner_core::HeroPresetKind;

        let mut gen_id = 10u64;
        let mut toasts = vec![
            HeroToast::Added(17, HeroPresetKind::Showman),
            HeroToast::KeptExisting,
        ];
        toasts.remove(1);
        bump_hero_toast_gen_if_idle(&mut gen_id, &toasts);
        assert_eq!(gen_id, 10);
        assert_eq!(expire_transient_hero_toasts_if_visible(&mut toasts, gen_id, 10, false), Some(true));
        assert!(toasts.is_empty());

        let mut gen_id = 20u64;
        let cfg = HeroConfig::parse_strict("hero_player 17 showman").unwrap();
        let removed = RemovedInfo::from(&cfg.players[0]);
        let mut toasts = vec![
            HeroToast::Removed(removed),
            HeroToast::TuneSkipped(17, vec![TuneField::Drib]),
        ];
        toasts.retain(|t| !matches!(t, HeroToast::Removed(_)));
        bump_hero_toast_gen_if_idle(&mut gen_id, &toasts);
        assert_eq!(gen_id, 20);
        assert_eq!(expire_transient_hero_toasts_if_visible(&mut toasts, gen_id, 20, false), Some(true));
        assert!(toasts.is_empty());

        let mut gen_id = 30u64;
        let mut toasts = vec![
            HeroToast::Added(17, HeroPresetKind::Showman),
            HeroToast::KeptExisting,
        ];
        toasts.remove(0);
        bump_hero_toast_gen_if_idle(&mut gen_id, &toasts);
        assert_eq!(gen_id, 31);
        assert_eq!(expire_transient_hero_toasts_if_visible(&mut toasts, gen_id, 30, false), Some(false));
        assert_eq!(toasts, vec![HeroToast::KeptExisting]);

        let mut gen_id = 40u64;
        advance_hero_toast_gen(&mut gen_id, &Completion::Ignored);
        assert_eq!(gen_id, 40);
        advance_hero_toast_gen(&mut gen_id, &Completion::Done);
        assert_eq!(gen_id, 41);

        let mut conflict_toasts = vec![HeroToast::TuneSkipped(17, vec![TuneField::Drib])];
        assert_eq!(
            expire_transient_hero_toasts_if_visible(&mut conflict_toasts, 50, 50, true),
            None
        );
        assert_eq!(conflict_toasts.len(), 1);
        assert_eq!(
            expire_transient_hero_toasts_if_visible(&mut conflict_toasts, 50, 50, false),
            Some(true)
        );
        assert!(conflict_toasts.is_empty());
    }
}
