use crate::hero_desk::HeroDesk;
use crate::hero_feedback::HeroToast;
use crate::hero_file_view::{DeskFile, ReadJob};
use crate::hero_tune::{TuneDraft, TuneField, TuneValue, TuneView};

impl<F: Clone> HeroDesk<F> {
    pub fn tune(&self) -> Option<&TuneDraft> {
        self.roster.tune.as_ref()
    }

    pub fn tune_view(&self) -> Option<TuneView<'_>> {
        let DeskFile::Valid(cfg) = self.file() else {
            return None;
        };
        Some(self.tune()?.view(cfg))
    }

    pub fn open_tune(&mut self, uid: u32) -> Option<ReadJob> {
        let DeskFile::Valid(cfg) = self.file() else {
            return None;
        };
        cfg.find_player(uid)?;
        if self.feedback.dialog.is_some() || self.tune().is_some_and(TuneDraft::is_dirty) {
            return None;
        }
        let read = self.begin_reload()?;
        self.roster.tune = Some(TuneDraft::new(uid));
        Some(read)
    }

    pub fn close_tune(&mut self, discard_confirmed: bool) -> bool {
        if self.blocked() || (!discard_confirmed && self.tune().is_some_and(TuneDraft::is_dirty)) {
            return false;
        }
        let closed = self.roster.tune.take().is_some();
        if closed {
            self.roster.disarm();
        }
        closed
    }

    pub fn discard_tune(&mut self) {
        if !self.blocked()
            && let Some(tune) = &mut self.roster.tune
            && tune.is_dirty()
        {
            tune.discard();
            self.roster.disarm();
        }
    }

    pub fn set_tune(&mut self, value: TuneValue) {
        self.edit_tune(value.field(), Some(value));
    }

    pub fn reset_tune(&mut self, field: TuneField) {
        self.edit_tune(field, None);
    }

    fn edit_tune(&mut self, field: TuneField, value: Option<TuneValue>) {
        if self.blocked() {
            return;
        }
        if let (Some(tune), DeskFile::Valid(cfg)) = (self.tune(), self.file()) {
            let stored = field.stored(cfg.find_player(tune.uid()).unwrap());
            let before = tune.clone();
            let draft = self.roster.tune.as_mut().unwrap();
            draft.edit(stored, field, value);
            if *draft != before {
                self.roster.disarm();
            }
        }
    }

    pub(crate) fn removed_tune(&mut self, uid: u32) {
        if let Some(tune) = self.roster.tune.take_if(|t| t.uid() == uid)
            && tune.is_dirty()
        {
            self.feedback
                .toasts
                .push(HeroToast::TuneSkipped(uid, tune.changed_fields()));
        }
    }
}
