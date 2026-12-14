use crate::hero_bundle::{DeployHeroes, HeroActivity, HeroEditStatus};
use crate::hero_feedback::{Feedback, HeroToast};
use crate::hero_file_view::{
    CREATE_MODE, Completion, DeskFile, HeroFileView, Load, ReadJob, ReadReason, ReadRequest, Request,
    WriteJob, WriteRequest, heroes_path,
};
use crate::hero_roster::{ArmedRemoval, Edit, RemovedInfo, RosterUi, UidCheck, note_fits};
use crate::profiles::format_short_time;
use crate::star_desk::normalize_fullwidth_digits;
use fm27_tuner_core::{
    HeroConfig, HeroFileError, HeroFileFingerprint, HeroFileIoStep, HeroFileOutcome, HeroMode,
    HeroPresetKind, Lang, MAX_HERO_PLAYERS, is_reserved_hero_uid,
};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant, SystemTime};

pub(crate) enum HeroModal {
    Error,
    Folder,
}

pub struct HeroDesk<F = HeroFileFingerprint> {
    game_dir: Option<PathBuf>,
    #[cfg(test)]
    path_resolver: fn(&Path) -> PathBuf,
    path: Option<PathBuf>,
    view: HeroFileView<F>,
    active: Option<Request>,
    language_pending: bool,
    pub pending_folder: Option<PathBuf>,
    pub roster: RosterUi,
    pub feedback: Feedback,
    pub deploy: Option<DeployHeroes>,
}

impl Default for HeroDesk {
    fn default() -> Self {
        Self::for_game_dir(None)
    }
}

impl HeroDesk {
    pub fn edit_status(&self) -> HeroEditStatus {
        let activity = self.busy().map(|job| match job {
            Request::Read(_) => HeroActivity::Reading,
            Request::Write(_) => HeroActivity::Writing,
        });
        HeroEditStatus { activity, has_draft: self.roster.has_pending_input() }
    }

    pub fn refresh_deploy(&mut self, lang: Lang) {
        self.sync_game_dir_path();
        let previous = self.view.version.as_ref().map(|(fingerprint, at)| {
            let secs = at.duration_since(SystemTime::UNIX_EPOCH).map_or(0, |d| d.as_secs());
            let stamp = format_short_time(secs);
            (fingerprint, stamp.rsplit(' ').next().unwrap().to_owned())
        });
        self.deploy = Some(DeployHeroes::read(self.path(), previous, lang));
    }

    #[must_use]
    pub fn after_deploy(&mut self, lang: Lang) -> Option<ReadJob> {
        self.sync_game_dir_path();
        let path = self.path()?;
        let read = match self.view.state {
            DeskFile::NoPluginDir | DeskFile::Pending if path.parent()?.is_dir() => {
                Some(self.read(path.to_owned(), ReadReason::Reload))
            }
            _ => None,
        };
        self.refresh_deploy(lang);
        read
    }
}

impl<F: Clone> HeroDesk<F> {
    pub fn for_game_dir(game_dir: Option<&Path>) -> Self {
        Self {
            game_dir: game_dir.map(Path::to_path_buf),
            #[cfg(test)]
            path_resolver: heroes_path,
            path: game_dir.map(heroes_path),
            view: HeroFileView::unread(if game_dir.is_some() {
                DeskFile::Pending
            } else {
                DeskFile::NoFolder
            }),
            active: None,
            language_pending: false,
            pending_folder: None,
            roster: RosterUi::default(),
            feedback: Feedback::default(),
            deploy: None,
        }
    }

    /// Re-resolves the plugin directory after the macOS launcher is installed or removed.
    pub fn sync_game_dir_path(&mut self) -> bool {
        #[cfg(test)]
        let resolve = self.path_resolver;
        #[cfg(not(test))]
        let resolve = heroes_path;
        self.sync_game_dir_path_with(resolve)
    }

    fn sync_game_dir_path_with(&mut self, resolve: impl FnOnce(&Path) -> PathBuf) -> bool {
        if self.input_locked() {
            return false;
        }
        let Some(dir) = self.game_dir.as_deref() else { return false };
        let expected = resolve(dir);
        if self.path.as_deref() == Some(expected.as_path()) {
            return false;
        }
        self.path = Some(expected);
        self.view = HeroFileView::unread(DeskFile::Pending);
        self.deploy = None;
        true
    }

    #[must_use]
    pub fn sync_and_reload(&mut self) -> Option<ReadJob> {
        if self.sync_game_dir_path() && !self.blocked() {
            return self.begin_reload();
        }
        None
    }

    pub fn path(&self) -> Option<&Path> {
        self.path.as_deref()
    }

    pub fn file(&self) -> &DeskFile {
        match &self.view.state {
            DeskFile::Valid(_) | DeskFile::Missing if self.view.version.is_none() => &DeskFile::Pending,
            state => state,
        }
    }

    pub fn config(&self) -> Option<&HeroConfig> {
        match &self.view.state {
            DeskFile::Valid(config) => Some(config),
            _ => None,
        }
    }

    pub fn fingerprint(&self) -> Option<&F> {
        self.view.version.as_ref().map(|(fp, _)| fp)
    }

    pub fn read_at(&self) -> Option<SystemTime> {
        self.view.version.as_ref().map(|(_, at)| *at)
    }

    pub fn busy(&self) -> Option<&Request> {
        self.active.as_ref()
    }

    pub(crate) fn modal(&self) -> Option<HeroModal> {
        match (&self.feedback.dialog, &self.pending_folder) {
            (Some(_), _) => Some(HeroModal::Error),
            (None, Some(_)) => Some(HeroModal::Folder),
            (None, None) => None,
        }
    }

    pub fn input_locked(&self) -> bool {
        self.active.is_some() || self.feedback.dialog.is_some()
    }

    pub fn blocked(&self) -> bool {
        self.input_locked() || self.pending_folder.is_some()
    }

    pub fn take_folder(&mut self) -> Option<PathBuf> {
        self.feedback.clear_wait();
        self.pending_folder.take()
    }

    pub fn change_folder(&mut self, new_dir: &Path, discard_confirmed: bool) -> bool {
        if self.input_locked() {
            return false;
        }
        if self.path.is_some() && !discard_confirmed && self.roster.has_pending_input() {
            self.pending_folder = Some(new_dir.to_owned());
            return false;
        }
        *self = Self::for_game_dir(Some(new_dir));
        true
    }

    pub fn count(&self) -> (usize, usize) {
        (self.config().map_or(0, |cfg| cfg.players.len()), MAX_HERO_PLAYERS)
    }

    pub fn warnings(&self, lang: Lang) -> Vec<String> {
        self.config()
            .map_or_else(Vec::new, |cfg| cfg.validate_lang(lang).warnings)
    }

    pub fn uid_check(&self, input: &str) -> UidCheck {
        let input = normalize_fullwidth_digits(input.trim());
        if input.is_empty() {
            return UidCheck::Empty;
        }
        match input.parse::<u32>() {
            Ok(uid) if !input.starts_with('+') => self.check_candidate(uid),
            _ => UidCheck::NotNumber,
        }
    }

    fn check_candidate(&self, uid: u32) -> UidCheck {
        if is_reserved_hero_uid(uid) {
            UidCheck::Reserved(uid)
        } else if self.config().is_some_and(|cfg| cfg.find_player(uid).is_some()) {
            UidCheck::Duplicate(uid)
        } else if self.count().0 == MAX_HERO_PLAYERS {
            UidCheck::Full
        } else {
            UidCheck::Ok(uid)
        }
    }

    pub fn plan_add(&mut self, input: &str, note: &str, preset: HeroPresetKind) -> Option<WriteJob<F>> {
        let UidCheck::Ok(uid) = self.uid_check(input) else {
            return None;
        };
        if !note_fits(note) {
            return None;
        }
        self.begin(Edit::Add {
            uid,
            preset,
            note: note.to_owned(),
        })
    }

    pub fn plan_set_mode(&mut self, mode: HeroMode) -> Option<WriteJob<F>> {
        self.begin(Edit::SetMode(mode))
    }

    pub fn plan_save_tune(&mut self) -> Option<WriteJob<F>> {
        let draft = self.tune().filter(|draft| draft.can_save())?;
        self.begin(Edit::Tune(draft.clone()))
    }

    pub fn plan_set_preset(&mut self, uid: u32, preset: HeroPresetKind) -> Option<WriteJob<F>> {
        self.config()?.find_player(uid)?;
        self.begin(Edit::SetPreset(uid, preset))
    }

    pub fn choose_preset(&mut self) -> Option<WriteJob<F>> {
        if self.blocked() {
            let wait = HeroToast::PresetBusy {
                folder_pending: self.pending_folder.is_some(),
            };
            if self.feedback.dialog.is_none() && !self.feedback.toasts.contains(&wait) {
                self.feedback.toasts.push(wait);
            }
            return None;
        }
        let menu = self.roster.menu.take()?;
        match menu.uid {
            Some(uid) => self.plan_set_preset(uid, menu.highlighted),
            None => {
                self.roster.add_preset = menu.highlighted;
                None
            }
        }
    }

    pub fn plan_set_note(&mut self, uid: u32, note: &str) -> Option<WriteJob<F>> {
        let player = self.config()?.find_player(uid)?;
        if !note_fits(note) {
            return None;
        }
        self.begin(Edit::SetNote(uid, player.preset, note.to_owned()))
    }

    fn snapshot_note(&self, uid: u32) -> Option<&str> {
        Some(self.config()?.find_player(uid)?.note.as_deref().unwrap_or(""))
    }

    pub fn note_seed(&self, uid: u32) -> String {
        match &self.roster.row_note {
            Some((id, note)) if *id == uid => note.clone(),
            _ => self.snapshot_note(uid).unwrap_or("").to_owned(),
        }
    }

    pub(crate) fn note_is_redundant(&self, uid: u32, text: &str) -> bool {
        matches!(self.file(), DeskFile::Valid(_) | DeskFile::Missing)
            && self.snapshot_note(uid).is_none_or(|note| note == text)
    }

    fn reconcile_note(&mut self) {
        if let Some((uid, draft)) = &self.roster.row_note
            && self.note_is_redundant(*uid, draft)
        {
            self.roster.row_note = None;
        }
    }

    fn reconcile_tune(&mut self, reason: &ReadReason) {
        let Some(tune) = &mut self.roster.tune else { return };
        let uid = tune.uid();
        let player = match &self.view.state {
            DeskFile::Valid(cfg) => cfg.find_player(uid),
            DeskFile::Missing => None,
            _ => return,
        };
        match player {
            Some(player) => tune.rebase(player, matches!(reason, ReadReason::Saved { changed: true, .. })),
            None => self.removed_tune(uid),
        }
    }

    pub fn press_remove(&mut self, uid: u32, now: Instant) -> Option<WriteJob<F>> {
        if self.blocked() {
            return None;
        }
        self.fingerprint()?;
        let player = RemovedInfo::from(self.config()?.find_player(uid)?);
        if let Some(armed) = self.roster.armed.take()
            && armed.player.uid == uid
            && now.duration_since(armed.at) <= Duration::from_secs(3)
        {
            return self.begin(Edit::Remove(player));
        }
        self.roster.armed = Some(ArmedRemoval { player: player.with_tune(self.tune()), at: now });
        None
    }

    pub fn readd_op(&mut self) -> Option<WriteJob<F>> {
        let removed = self.roster.last_removed.clone()?;
        if !matches!(self.check_candidate(removed.uid), UidCheck::Ok(_)) {
            return None;
        }
        self.begin(Edit::Readd(removed))
    }

    fn start(&mut self) {
        self.feedback.dialog = None;
        let keep_removed = self.roster.last_removed.is_some();
        self.feedback
            .toasts
            .retain(|t| keep_removed && matches!(t, HeroToast::Removed(_)));
        self.roster.disarm();
    }

    fn begin(&mut self, edit: Edit) -> Option<WriteJob<F>> {
        if self.blocked() || self.sync_game_dir_path() {
            return None;
        }
        let base = match self.file() {
            DeskFile::Valid(cfg) => cfg.clone(),
            DeskFile::Missing if matches!(edit, Edit::Add { .. }) => HeroConfig {
                mode: CREATE_MODE,
                ..HeroConfig::default()
            },
            _ => return None,
        };
        let expected = self.fingerprint()?.clone();
        let request = Arc::new(WriteRequest {
            path: self.path.clone()?,
            edit,
        });
        self.start();
        self.active = Some(Request::Write(request.clone()));
        Some(WriteJob {
            request,
            base,
            expected,
        })
    }

    pub fn retry_busy(&mut self) -> Option<WriteJob<F>> {
        let dialog = self.feedback.dialog.take_if(|d| d.error == HeroFileError::Busy)?;
        self.begin(dialog.edit)
    }

    #[must_use]
    pub fn close_dialog(&mut self) -> Option<ReadJob> {
        self.feedback.dialog = None;
        self.pending_language_read()
    }

    pub fn language_changed(&mut self, previous: Lang, current: Lang) -> Option<ReadJob> {
        self.language_pending |= previous != current;
        self.pending_language_read()
    }

    pub fn pending_language_read(&mut self) -> Option<ReadJob> {
        if self.blocked() || !std::mem::take(&mut self.language_pending) {
            return None;
        }
        Some(self.read(self.path.clone()?, ReadReason::Language))
    }

    fn settled(&mut self) -> Completion {
        self.feedback.clear_wait();
        self.pending_language_read()
            .map_or(Completion::Done, Completion::Read)
    }

    pub fn begin_reload(&mut self) -> Option<ReadJob> {
        if self.active.is_some() || self.pending_folder.is_some() {
            return None;
        }
        self.start();
        self.sync_game_dir_path();
        let path = self.path.clone()?;
        self.roster.menu = None;
        Some(self.read(path, ReadReason::Reload))
    }

    fn read(&mut self, path: PathBuf, reason: ReadReason) -> ReadJob {
        let request = Arc::new(ReadRequest { path, reason });
        self.active = Some(Request::Read(request.clone()));
        request
    }

    fn complete(&mut self, request: Request) -> bool {
        let path = match (&self.active, request) {
            (Some(Request::Read(active)), Request::Read(job)) if Arc::ptr_eq(active, &job) => &active.path,
            (Some(Request::Write(active)), Request::Write(job)) if Arc::ptr_eq(active, &job) => &active.path,
            _ => return false,
        };
        if self.path() != Some(path.as_path()) {
            return false;
        }
        self.active = None;
        true
    }

    pub fn clear_readd(&mut self) -> Option<ReadJob> {
        self.roster.last_removed = None;
        self.feedback
            .toasts
            .retain(|t| !matches!(t, HeroToast::Removed(_)));
        self.feedback
            .dialog
            .as_ref()
            .filter(|dialog| matches!(dialog.edit, Edit::Readd(_)))?;
        self.close_dialog()
    }

    pub fn finish_read(&mut self, job: &ReadJob, load: Load<F>, at: SystemTime) -> Completion
    where
        F: PartialEq,
    {
        if !self.complete(Request::Read(job.clone())) {
            return Completion::Ignored;
        }
        if matches!(job.reason, ReadReason::Language) {
            self.view.refresh_diagnostics(load);
            return self.settled();
        }
        self.view = HeroFileView::from_read(load, at, &job.reason);
        self.reconcile_note();
        self.reconcile_tune(&job.reason);
        if let Some(player) = &self.roster.last_removed
            && matches!(self.check_candidate(player.uid), UidCheck::Duplicate(_))
        {
            self.clear_readd();
        }
        if let ReadReason::Conflict(write) = &job.reason {
            self.feedback.failed(write.edit.clone(), HeroFileError::Conflict);
        }
        match &self.view.state {
            DeskFile::ReadError(error) => self.feedback.toasts.push(HeroToast::Error(error.clone())),
            DeskFile::SavedReadError(io) => self.feedback.toasts.push(HeroToast::SavedReadError(*io)),
            _ => {}
        }
        self.roster.selected = self
            .roster
            .selected
            .filter(|&uid| self.config().is_some_and(|cfg| cfg.find_player(uid).is_some()));
        self.settled()
    }

    pub fn finish_write(
        &mut self,
        job: &WriteJob<F>,
        result: Result<HeroFileOutcome, HeroFileError>,
    ) -> Completion {
        if !self.complete(Request::Write(job.request.clone())) {
            return Completion::Ignored;
        }
        let edit = &job.request.edit;
        let reason = match result {
            Ok(outcome) => {
                if matches!(edit, Edit::Readd(_) | Edit::Remove(_)) {
                    self.clear_readd();
                }
                self.roster.saved(edit);
                self.feedback.saved(edit, &outcome);
                if let Edit::Remove(player) = edit {
                    self.removed_tune(player.uid);
                }
                ReadReason::Saved {
                    write: job.request.clone(),
                    changed: outcome.changed,
                }
            }
            Err(HeroFileError::Conflict) => ReadReason::Conflict(job.request.clone()),
            Err(error) => {
                match &error {
                    HeroFileError::ExistingInvalid(reason) => {
                        self.view = HeroFileView::unread(DeskFile::Invalid(reason.clone()));
                    }
                    HeroFileError::Io(io) if io.step == HeroFileIoStep::Read => self.view.version = None,
                    _ => {}
                }
                if error == HeroFileError::Busy
                    && matches!(edit, Edit::Readd(_))
                    && self.roster.last_removed.is_none()
                {
                    self.feedback.toasts.push(HeroToast::Error(error));
                } else {
                    self.feedback.failed(edit.clone(), error);
                }
                self.reconcile_note();
                return self.settled();
            }
        };
        self.view.version = None;
        Completion::Read(self.read(job.request.path.clone(), reason))
    }
}

#[cfg(test)]
mod disk_tests;
#[cfg(test)]
mod state_tests;
