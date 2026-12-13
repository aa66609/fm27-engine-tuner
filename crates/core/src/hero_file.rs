//! The one write path for `heroes.cfg`.
//!
//! Two programs edit the Hero roster: the in-game panel (through the hook DLL) and the desktop
//! GUI. Both must go through this module, never through `fs::write`:
//!
//! - **Operations, not whole files.** [`apply_op`] takes the sibling lock file
//!   `heroes.cfg.lock`, re-reads and re-parses `heroes.cfg` inside the lock, applies one
//!   [`HeroFileOp`], validates and writes. Two writers therefore never overwrite each other's
//!   change. [`replace_if_unchanged`] is the whole-file variant: it refuses unless the file still
//!   holds exactly the bytes the caller read with [`read_snapshot`] (it reads the file again
//!   inside the lock to decide that).
//! - **`heroes.cfg` is only ever replaced by rename.** The new text goes to `heroes.cfg.tmp`,
//!   is flushed with `sync_all`, then renamed over the target. Nothing in this module writes,
//!   truncates, copies onto or deletes `heroes.cfg` itself, so a reader (the hook hot-reloader
//!   polls it every second) sees the old complete file or the new complete file. An empty or
//!   line-truncated `heroes.cfg` would parse as "Hero Mode off" and switch every hero off
//!   mid-match, which is why there is no in-place fallback.
//! - **A file this module cannot read is never overwritten.** Content that is not UTF-8, that
//!   holds a carriage return without a line feed after it (CR-only line endings), or that does
//!   not parse is reported as [`HeroFileError::ExistingInvalid`] by [`apply_op`] and
//!   [`replace_if_unchanged`], as [`HeroFileState::Invalid`] by [`read_snapshot`], and left
//!   byte-for-byte untouched. The CR rule exists only here, not in the parser: the parser splits
//!   lines at LF, so it reads a CR-only file as one line (a comment, when the file starts with
//!   one) and would report an empty roster for a file that shows a full one.
//! - **Idempotent.** "No change" has one definition for both entry points: the canonical text
//!   (`serialize`) of the new configuration equals the canonical text of the configuration the
//!   file parses to. Then nothing is written: the bytes and the modification time stay as they
//!   were and no `heroes.cfg.bak` is made, also when the file is hand-written and not canonical.
//! - **A write by a program that ignores the lock is not overwritten.** The lock only binds the
//!   callers of this module. Right before the rename `heroes.cfg` is read once more; when it no
//!   longer holds the bytes read inside the lock (a text editor saved it), the write is
//!   abandoned at once: [`replace_if_unchanged`] returns [`HeroFileError::Conflict`] and
//!   [`apply_op`] returns [`HeroFileError::ChangedDuringWrite`]. `heroes.cfg` is left to that
//!   program, the temp file is removed and a backup made by this call is taken back. Neither
//!   function tries again: what such a program leaves in the middle of its save (an empty file
//!   it fills later, or no file before it renames its own in) is not content to build on. The
//!   caller decides whether to try again.
//! - **Bounded waiting.** `timeout` is one budget shared by waiting for the lock and by the
//!   retries of a rename blocked by another program, and it is capped at [`MAX_HERO_FILE_WAIT`]:
//!   no call waits forever. It does not bound the file I/O itself (a read, a small write,
//!   `sync_all`).
//!
//! `serialize` drops free-form comment lines. Before a file whose rewrite would drop content is
//! rewritten, its bytes are saved once as `heroes.cfg.bak` (see [`HeroBackup`]). A file that
//! differs from its canonical text only by a BOM, CRLF line endings, blank space at the end of
//! lines or blank lines at the end of the file loses nothing and is not backed up; neither is an
//! empty or all-blank file.
//!
//! The parent directory must exist; it is never created here. The lock file is never deleted.
//! The lock is an advisory `std` file lock: on Windows the lock file is opened without
//! `FILE_SHARE_DELETE`, so it cannot be deleted or renamed away while a writer holds it.
//!
//! Note for the hook: it detects changes by `(mtime, length)`, and two same-length rewrites can
//! land on one mtime tick. A caller inside the hook process should install
//! [`HeroFileOutcome::config`] directly instead of waiting for the poll to notice.

use std::fs::{self, File, OpenOptions, TryLockError};
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::thread;
use std::time::{Duration, Instant};

use crate::Lang;
use crate::hero_mode::{
    HeroConfig, HeroMode, HeroParseError, HeroPlayerEntry, HeroPresetKind, MAX_HERO_PLAYERS,
    sanitize_note,
};

/// UIDs the write path refuses to add: `0` and `u32::MAX` are sentinels, and `0x44420001` is the
/// constant type tag that `PersonReference.get_ID()` returns on match-day UI objects, which is
/// easily mistaken for a player UID. [`HeroConfig::parse_strict`] is unchanged: a hand-written
/// `hero_player 1145176065` still loads and can be removed with [`HeroFileOp::Remove`].
pub const HERO_FILE_RESERVED_UIDS: [u32; 3] = [0, u32::MAX, 0x4442_0001];

/// Longest note (in characters) [`HeroFileOp::SetPreset`] stores; longer notes are cut here.
pub const MAX_HERO_NOTE_CHARS: usize = 80;

/// Upper bound of the `timeout` any call honours. The callers sit on a UI thread (the in-game
/// panel runs on the game's main thread), so even `Duration::MAX` must come back.
pub const MAX_HERO_FILE_WAIT: Duration = Duration::from_secs(30);

const LOCK_SUFFIX: &str = ".lock";
const TMP_SUFFIX: &str = ".tmp";
const BAK_SUFFIX: &str = ".bak";
const LOCK_POLL_INTERVAL: Duration = Duration::from_millis(5);
const RENAME_RETRY_INTERVAL: Duration = Duration::from_millis(10);

/// One edit of `heroes.cfg`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum HeroFileOp {
    /// Designates `uid` with `preset`. A UID that is already listed keeps its position and every
    /// hand-written per-player override; only the preset and the note change. A new UID is
    /// appended.
    ///
    /// `note`: `None` keeps the existing note, `Some("")` (or only blanks / control characters)
    /// clears it, anything else replaces it after control characters are collapsed to spaces and
    /// the text is cut to [`MAX_HERO_NOTE_CHARS`].
    SetPreset {
        uid: u32,
        preset: HeroPresetKind,
        note: Option<String>,
    },
    /// Removes `uid` from the roster. Removing a UID that is not listed is a no-op. Reserved UIDs
    /// are accepted here so a hand-written one can be removed.
    Remove { uid: u32 },
    /// Sets the global `hero_mode`.
    SetMode(HeroMode),
}

/// Why the existing `heroes.cfg` cannot be edited.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum HeroFileInvalid {
    /// The bytes are not UTF-8 (for example a file saved as UTF-16).
    NotUtf8,
    /// The text holds a carriage return that is not followed by a line feed (for example a file
    /// saved with CR-only "classic Mac" line endings). The parser splits lines at LF only, so it
    /// would join the lines around that CR and report a roster that is not the one the file
    /// shows.
    LoneCarriageReturn,
    /// The text does not pass [`HeroConfig::parse_strict_lang`].
    Parse(Vec<HeroParseError>),
}

/// The file-system step that failed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HeroFileIoStep {
    /// Reading `heroes.cfg`.
    Read,
    /// Creating, opening or locking `heroes.cfg.lock`.
    Lock,
    /// Writing `heroes.cfg.bak`.
    Backup,
    /// Writing `heroes.cfg.tmp`.
    WriteTemp,
    /// Renaming `heroes.cfg.tmp` over `heroes.cfg` (still blocked when the time budget ran out).
    Replace,
    /// `heroes.cfg` carries the read-only attribute.
    TargetReadOnly,
}

/// A failed file-system step. It keeps the error kind and the raw OS code, not the OS message,
/// because that message is in the language of the operating system.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct HeroFileIoError {
    pub step: HeroFileIoStep,
    pub kind: io::ErrorKind,
    pub os_code: Option<i32>,
}

/// Why `heroes.cfg` was not written. In every case the file is left byte-for-byte as it was.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum HeroFileError {
    /// Another writer held the lock until the time budget ran out.
    Busy,
    /// The existing file is not UTF-8, uses CR-only line endings (a carriage return without a
    /// line feed after it) or does not parse. See [`HeroFileInvalid`].
    ExistingInvalid(HeroFileInvalid),
    /// The UID is one of [`HERO_FILE_RESERVED_UIDS`].
    ReservedUid(u32),
    /// The resulting configuration failed validation (messages already in the caller's language).
    Rejected(Vec<String>),
    /// The roster already holds [`MAX_HERO_PLAYERS`] players.
    Full,
    /// [`replace_if_unchanged`] only: the file no longer holds the bytes the caller read.
    Conflict,
    /// [`apply_op`] only: a program that does not use the lock (a text editor, for example)
    /// changed, emptied or deleted `heroes.cfg` while this call was writing. Nothing was written
    /// and the file is left as that program left it; the call is not tried again.
    ChangedDuringWrite,
    /// A file-system step failed.
    Io(HeroFileIoError),
}

/// What happened to `heroes.cfg.bak` during a write.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HeroBackup {
    /// Nothing was at risk: no write happened, the file is new, or rewriting it drops nothing.
    NotNeeded,
    /// The previous bytes were saved as `heroes.cfg.bak` before the rewrite. (When the rewrite
    /// then fails, that backup is removed again, so a retry backs up what it really replaces.)
    Created,
    /// The previous bytes are backed up, but not by this call: `heroes.cfg.bak` already held
    /// exactly the bytes being replaced (a run that stopped after its backup and before its
    /// rename leaves that). The backup was not rewritten, and it stays when the rewrite fails.
    AlreadyBackedUp,
    /// Rewriting dropped content (comments), but `heroes.cfg.bak` already existed with other
    /// content and was kept as it is. The caller should tell the user that the previous file was
    /// not backed up.
    KeptExisting,
}

/// Result of a successful [`apply_op`] / [`replace_if_unchanged`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HeroFileOutcome {
    /// The configuration `heroes.cfg` now holds, exactly as a reader will parse it.
    pub config: HeroConfig,
    /// `true` when `heroes.cfg` was written.
    pub changed: bool,
    /// `true` when `heroes.cfg` did not exist and was created.
    pub created: bool,
    pub backup: HeroBackup,
}

/// The exact content of `heroes.cfg` at one moment (or the fact that it was missing), used by
/// [`replace_if_unchanged`] to detect a write by somebody else. The file is a few kilobytes, so
/// this keeps the bytes themselves instead of a hash.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HeroFileFingerprint(Option<Vec<u8>>);

/// What [`read_snapshot`] found.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum HeroFileState {
    Missing,
    Valid(HeroConfig),
    Invalid(HeroFileInvalid),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HeroFileSnapshot {
    pub state: HeroFileState,
    pub fingerprint: HeroFileFingerprint,
}

/// `true` for a UID the write path refuses to add.
pub fn is_reserved_hero_uid(uid: u32) -> bool {
    HERO_FILE_RESERVED_UIDS.contains(&uid)
}

/// Applies `op` to `cfg` in memory. Returns `Ok(true)` when the canonical text of `cfg` changed
/// and `Ok(false)` for a no-op. On `Err` (and on a no-op) `cfg` is left exactly as it was.
///
/// Errors: [`HeroFileError::ReservedUid`], [`HeroFileError::Full`], and
/// [`HeroFileError::Rejected`] when the result fails [`HeroConfig::validate_lang`].
pub fn apply_to_config(
    cfg: &mut HeroConfig,
    op: &HeroFileOp,
    lang: Lang,
) -> Result<bool, HeroFileError> {
    let mut next = cfg.clone();
    match op {
        HeroFileOp::SetPreset { uid, preset, note } => {
            if is_reserved_hero_uid(*uid) {
                return Err(HeroFileError::ReservedUid(*uid));
            }
            // `None` = keep the note, `Some(None)` = clear it, `Some(Some(_))` = replace it.
            let note = note.as_deref().map(normalize_note);
            match next.players.iter_mut().find(|p| p.uid == *uid) {
                Some(player) => {
                    player.preset = *preset;
                    if let Some(note) = note {
                        player.note = note;
                    }
                }
                None => {
                    if next.players.len() >= MAX_HERO_PLAYERS {
                        return Err(HeroFileError::Full);
                    }
                    let mut player = HeroPlayerEntry::new(*uid, *preset);
                    player.note = note.flatten();
                    next.players.push(player);
                }
            }
        }
        HeroFileOp::Remove { uid } => next.players.retain(|p| p.uid != *uid),
        HeroFileOp::SetMode(mode) => next.mode = *mode,
    }

    if same_canonical_text(&next, cfg) {
        return Ok(false);
    }
    let report = next.validate_lang(lang);
    if report.has_errors() {
        return Err(HeroFileError::Rejected(report.errors));
    }
    *cfg = next;
    Ok(true)
}

/// The one definition of "no change" in this module: both configurations serialize to the same
/// canonical text. [`apply_op`] (through [`apply_to_config`]) and [`replace_if_unchanged`] both
/// decide with it, comparing against the configuration the existing file parses to.
fn same_canonical_text(a: &HeroConfig, b: &HeroConfig) -> bool {
    a.serialize() == b.serialize()
}

/// The outcome of a call that had nothing to write.
fn unchanged(config: HeroConfig) -> HeroFileOutcome {
    HeroFileOutcome {
        config,
        changed: false,
        created: false,
        backup: HeroBackup::NotNeeded,
    }
}

/// The note as it will be stored: control characters collapsed to single spaces, trimmed, cut to
/// [`MAX_HERO_NOTE_CHARS`]; `None` when nothing is left.
fn normalize_note(note: &str) -> Option<String> {
    let clean = sanitize_note(note);
    let capped: String = clean.chars().take(MAX_HERO_NOTE_CHARS).collect();
    let capped = capped.trim_end();
    (!capped.is_empty()).then(|| capped.to_string())
}

/// Applies `op` to the `heroes.cfg` at `path` (see the module docs).
///
/// A missing file counts as the default configuration (`hero_mode off`, no players): an
/// operation that changes nothing there ([`HeroFileOp::Remove`], `SetMode(Off)`) creates neither
/// `heroes.cfg` nor the lock file. A file created by [`HeroFileOp::SetPreset`] gets
/// `hero_mode = create_mode`; one created by [`HeroFileOp::SetMode`] gets the requested mode.
/// An existing file keeps its own mode.
///
/// When a program that ignores the lock changes `heroes.cfg` during the write, nothing is
/// written and [`HeroFileError::ChangedDuringWrite`] is returned at once (see the module docs).
///
/// `timeout` bounds the waiting (see the module docs); `Duration::ZERO` tries exactly once.
pub fn apply_op(
    path: &Path,
    op: &HeroFileOp,
    create_mode: HeroMode,
    lang: Lang,
    timeout: Duration,
) -> Result<HeroFileOutcome, HeroFileError> {
    apply_op_observed(path, op, create_mode, lang, timeout, &|| {})
}

/// [`apply_op`]. `before_replace` runs right before the "did somebody else write meanwhile"
/// check (see [`commit`]); tests use it to play a program that ignores the lock.
fn apply_op_observed(
    path: &Path,
    op: &HeroFileOp,
    create_mode: HeroMode,
    lang: Lang,
    timeout: Duration,
    before_replace: &dyn Fn(),
) -> Result<HeroFileOutcome, HeroFileError> {
    let deadline = Deadline::after(timeout);
    if let HeroFileOp::SetPreset { uid, .. } = op
        && is_reserved_hero_uid(*uid)
    {
        return Err(HeroFileError::ReservedUid(*uid));
    }

    // A no-op on a missing file must not create the lock file, so this one case is decided
    // before locking. It is still correct under a race: the answer is the one this call would
    // give if it ran just before whoever creates the file.
    if read_existing(path)?.is_none() {
        let mut probe = HeroConfig::default();
        if !apply_to_config(&mut probe, op, lang)? {
            return Ok(unchanged(probe));
        }
    }

    let _lock = HeroFileLock::acquire(path, &deadline)?;
    // Everything below works on what the file holds NOW, read inside the lock.
    let bytes = read_existing(path)?;
    let before = match &bytes {
        Some(bytes) => decode(bytes, lang).map_err(HeroFileError::ExistingInvalid)?,
        None => HeroConfig::default(),
    };
    let mut after = before.clone();
    if bytes.is_none() && matches!(op, HeroFileOp::SetPreset { .. }) {
        after.mode = create_mode;
    }
    if !apply_to_config(&mut after, op, lang)? {
        return Ok(unchanged(before));
    }
    let existing = bytes.as_deref().map(|bytes| Existing {
        bytes,
        cfg: &before,
    });
    // No second attempt when a program that ignores the lock changed the file meanwhile: what
    // it left (an empty file it is about to fill, or no file before it renames its own in) is
    // not a state this call may build on.
    commit(
        path,
        existing,
        &after,
        lang,
        &deadline,
        HeroFileError::ChangedDuringWrite,
        before_replace,
    )
}

/// Reads `heroes.cfg` without taking the lock and without creating any file.
pub fn read_snapshot(path: &Path, lang: Lang) -> Result<HeroFileSnapshot, HeroFileError> {
    let bytes = read_existing(path)?;
    let state = match &bytes {
        None => HeroFileState::Missing,
        Some(bytes) => match decode(bytes, lang) {
            Ok(cfg) => HeroFileState::Valid(cfg),
            Err(invalid) => HeroFileState::Invalid(invalid),
        },
    };
    Ok(HeroFileSnapshot {
        state,
        fingerprint: HeroFileFingerprint(bytes),
    })
}

/// Writes `new_cfg` as the whole file, but only when `heroes.cfg` still holds exactly what
/// `expected` recorded (same bytes, or still missing); otherwise [`HeroFileError::Conflict`].
/// The file is read for that comparison inside the lock.
///
/// An existing file that cannot be read as a configuration is refused with
/// [`HeroFileError::ExistingInvalid`], like in [`apply_op`]. When `new_cfg` has the canonical
/// text of the configuration the existing file parses to, nothing is written (`changed` is
/// `false`), as for a no-op in [`apply_op`]. A missing file is always created. A reserved UID is
/// refused unless the existing file already lists it.
pub fn replace_if_unchanged(
    path: &Path,
    expected: &HeroFileFingerprint,
    new_cfg: &HeroConfig,
    lang: Lang,
    timeout: Duration,
) -> Result<HeroFileOutcome, HeroFileError> {
    let deadline = Deadline::after(timeout);
    let _lock = HeroFileLock::acquire(path, &deadline)?;
    let bytes = read_existing(path)?;
    if bytes != expected.0 {
        return Err(HeroFileError::Conflict);
    }
    let before = match &bytes {
        Some(bytes) => Some(decode(bytes, lang).map_err(HeroFileError::ExistingInvalid)?),
        None => None,
    };
    // Decided here, before validation, which is where `apply_to_config` decides it too.
    if let Some(before) = &before
        && same_canonical_text(before, new_cfg)
    {
        return Ok(unchanged(before.clone()));
    }

    let already_listed =
        |uid: u32| before.as_ref().is_some_and(|b| b.players.iter().any(|p| p.uid == uid));
    if let Some(p) = new_cfg
        .players
        .iter()
        .find(|p| is_reserved_hero_uid(p.uid) && !already_listed(p.uid))
    {
        return Err(HeroFileError::ReservedUid(p.uid));
    }
    if new_cfg.players.len() > MAX_HERO_PLAYERS {
        return Err(HeroFileError::Full);
    }
    let report = new_cfg.validate_lang(lang);
    if report.has_errors() {
        return Err(HeroFileError::Rejected(report.errors));
    }

    let existing = match (&bytes, &before) {
        (Some(bytes), Some(cfg)) => Some(Existing { bytes, cfg }),
        _ => None,
    };
    commit(path, existing, new_cfg, lang, &deadline, HeroFileError::Conflict, &|| {})
}

/// The time budget of one call: the moment waiting stops.
struct Deadline(Instant);

impl Deadline {
    fn after(timeout: Duration) -> Self {
        Self(Instant::now() + timeout.min(MAX_HERO_FILE_WAIT))
    }

    fn expired(&self) -> bool {
        Instant::now() >= self.0
    }

    /// Sleeps `step`, or less when the deadline comes first.
    fn nap(&self, step: Duration) {
        thread::sleep(step.min(self.0.saturating_duration_since(Instant::now())));
    }
}

/// The existing file as read inside the lock.
struct Existing<'a> {
    bytes: &'a [u8],
    cfg: &'a HeroConfig,
}

/// Writes `cfg` over `path` (inside the lock): read-back check, backup, temp file, "did somebody
/// else write meanwhile" check, rename. The caller has already established that `cfg` is a
/// change (see [`same_canonical_text`]); this function always writes.
///
/// `on_interference` is returned when `heroes.cfg` changed between the read inside the lock and
/// the rename (a program that does not use the lock, such as a text editor saving the file).
/// `before_replace` runs right before that check; production code passes a no-op.
fn commit(
    path: &Path,
    existing: Option<Existing<'_>>,
    cfg: &HeroConfig,
    lang: Lang,
    deadline: &Deadline,
    on_interference: HeroFileError,
    before_replace: &dyn Fn(),
) -> Result<HeroFileOutcome, HeroFileError> {
    // Never write text this module could not read back: parse it again before it goes to disk.
    let text = cfg.serialize();
    let written = HeroConfig::parse_strict_lang(&text, lang).map_err(|errors| {
        let mut messages = vec![msg_read_back_mismatch(lang)];
        messages.extend(errors.iter().map(|e| e.message.clone()));
        HeroFileError::Rejected(messages)
    })?;
    if written.serialize() != text {
        return Err(HeroFileError::Rejected(vec![msg_read_back_mismatch(lang)]));
    }

    let previous = existing.as_ref().map(|e| e.bytes);

    // A read-only target can never be replaced: say so now instead of retrying the rename
    // until the time budget is gone.
    if existing.is_some()
        && fs::metadata(path).is_ok_and(|m| m.permissions().readonly())
    {
        return Err(HeroFileError::Io(HeroFileIoError {
            step: HeroFileIoStep::TargetReadOnly,
            kind: io::ErrorKind::PermissionDenied,
            os_code: None,
        }));
    }

    let backup = match &existing {
        Some(existing) => back_up_before_lossy_rewrite(path, existing, deadline)?,
        None => HeroBackup::NotNeeded,
    };

    let replaced = write_temp_and_replace(
        path,
        previous,
        text.as_bytes(),
        deadline,
        on_interference,
        before_replace,
    );
    if let Err(e) = replaced {
        // heroes.cfg was not rewritten, so the backup this call just made backs up nothing.
        // Left in place it would stop the retry from backing up the file it really replaces.
        if backup == HeroBackup::Created {
            let _ = fs::remove_file(sibling(path, BAK_SUFFIX));
        }
        return Err(e);
    }
    Ok(HeroFileOutcome {
        config: written,
        changed: true,
        created: existing.is_none(),
        backup,
    })
}

/// Last part of [`commit`]: temp file, "did somebody else write meanwhile" check, rename. On
/// `Err` the temp file is gone and `heroes.cfg` is as it was.
fn write_temp_and_replace(
    path: &Path,
    previous: Option<&[u8]>,
    text: &[u8],
    deadline: &Deadline,
    on_interference: HeroFileError,
    before_replace: &dyn Fn(),
) -> Result<(), HeroFileError> {
    let tmp = sibling(path, TMP_SUFFIX);
    write_new_file(&tmp, text, HeroFileIoStep::WriteTemp)?;

    // The lock only binds programs that use this module. If anything else rewrote, created or
    // deleted heroes.cfg since the read inside the lock, give up instead of overwriting that
    // change.
    before_replace();
    match read_existing(path) {
        Ok(now) if now.as_deref() == previous => {}
        Ok(_) => {
            let _ = fs::remove_file(&tmp);
            return Err(on_interference);
        }
        Err(e) => {
            let _ = fs::remove_file(&tmp);
            return Err(e);
        }
    }

    rename_with_retry(&tmp, path, deadline, HeroFileIoStep::Replace)
}

/// Reads the whole file. `Ok(None)` when it does not exist.
fn read_existing(path: &Path) -> Result<Option<Vec<u8>>, HeroFileError> {
    match fs::read(path) {
        Ok(bytes) => Ok(Some(bytes)),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(io_error(HeroFileIoStep::Read, &e)),
    }
}

/// The configuration the file content stands for, or why this module refuses to edit it.
/// Every entry point reads the file through this one function.
fn decode(bytes: &[u8], lang: Lang) -> Result<HeroConfig, HeroFileInvalid> {
    let text = std::str::from_utf8(bytes).map_err(|_| HeroFileInvalid::NotUtf8)?;
    // Checked before parsing: with CR-only line endings the parser sees one line, and when that
    // line starts with `#` it accepts the file as "Hero Mode off, no players".
    if has_lone_carriage_return(text) {
        return Err(HeroFileInvalid::LoneCarriageReturn);
    }
    HeroConfig::parse_strict_lang(text, lang).map_err(HeroFileInvalid::Parse)
}

/// `true` when `text` holds a CR that is not immediately followed by LF.
fn has_lone_carriage_return(text: &str) -> bool {
    let bytes = text.as_bytes();
    bytes
        .iter()
        .enumerate()
        .any(|(i, &b)| b == b'\r' && bytes.get(i + 1) != Some(&b'\n'))
}

/// `true` when replacing `existing` with canonical text drops something a person wrote: the
/// file differs from its own canonical form by more than a BOM, CRLF line endings, blank space
/// at the end of lines or blank lines at the end of the file. (An empty or all-blank file loses
/// nothing either.)
fn rewrite_drops_content(existing: &Existing<'_>) -> bool {
    let Ok(text) = std::str::from_utf8(existing.bytes) else {
        return true;
    };
    let text = text.strip_prefix('\u{feff}').unwrap_or(text);
    !text.trim().is_empty() && content_lines(text) != content_lines(&existing.cfg.serialize())
}

/// The lines of `text` (LF or CRLF) without the blank space at their ends and without the blank
/// lines at the end of the text.
fn content_lines(text: &str) -> Vec<&str> {
    let mut lines: Vec<&str> = text.lines().map(str::trim_end).collect();
    while lines.last().is_some_and(|line| line.is_empty()) {
        lines.pop();
    }
    lines
}

/// Saves the bytes about to be replaced as `heroes.cfg.bak` when the rewrite would drop content
/// and no backup exists yet. The backup is written from memory through the temp file and a
/// rename, so `heroes.cfg.bak` is never a half-written copy. Any failure aborts the whole write.
/// An existing `heroes.cfg.bak` is never rewritten; it is only compared, to tell "these bytes
/// are already backed up" from "something else is in the backup".
fn back_up_before_lossy_rewrite(
    path: &Path,
    existing: &Existing<'_>,
    deadline: &Deadline,
) -> Result<HeroBackup, HeroFileError> {
    if !rewrite_drops_content(existing) {
        return Ok(HeroBackup::NotNeeded);
    }
    let bak = sibling(path, BAK_SUFFIX);
    match bak.try_exists() {
        Ok(true) if holds_exactly(&bak, existing.bytes) => return Ok(HeroBackup::AlreadyBackedUp),
        Ok(true) => return Ok(HeroBackup::KeptExisting),
        Ok(false) => {}
        Err(e) => return Err(io_error(HeroFileIoStep::Backup, &e)),
    }
    let tmp = sibling(path, TMP_SUFFIX);
    write_new_file(&tmp, existing.bytes, HeroFileIoStep::Backup)?;
    rename_with_retry(&tmp, &bak, deadline, HeroFileIoStep::Backup)?;
    Ok(HeroBackup::Created)
}

/// `true` when the file at `path` can be read and holds exactly `bytes`.
fn holds_exactly(path: &Path, bytes: &[u8]) -> bool {
    fs::metadata(path).is_ok_and(|m| m.len() == bytes.len() as u64)
        && fs::read(path).is_ok_and(|on_disk| on_disk == bytes)
}

/// Creates (or truncates a stale) `tmp`, writes `bytes` and flushes them to disk. On failure the
/// partial file is removed.
fn write_new_file(tmp: &Path, bytes: &[u8], step: HeroFileIoStep) -> Result<(), HeroFileError> {
    let write = || -> io::Result<()> {
        // create + truncate, not create_new: a temp file left by a crash must not block writes.
        let mut file = OpenOptions::new().write(true).create(true).truncate(true).open(tmp)?;
        file.write_all(bytes)?;
        file.sync_all()
        // The handle closes here, before the rename.
    };
    write().map_err(|e| {
        let _ = fs::remove_file(tmp);
        io_error(step, &e)
    })
}

/// Renames `tmp` over `dest`. A rename refused because another program has `dest` open is
/// retried until `deadline`; when it still fails `tmp` is removed and `dest` is as it was.
fn rename_with_retry(
    tmp: &Path,
    dest: &Path,
    deadline: &Deadline,
    step: HeroFileIoStep,
) -> Result<(), HeroFileError> {
    loop {
        match fs::rename(tmp, dest) {
            Ok(()) => return Ok(()),
            Err(e) if rename_may_succeed_later(&e) && !deadline.expired() => {
                deadline.nap(RENAME_RETRY_INTERVAL);
            }
            Err(e) => {
                let _ = fs::remove_file(tmp);
                return Err(io_error(step, &e));
            }
        }
    }
}

/// Windows reports a destination held open without `FILE_SHARE_DELETE` as "access denied"
/// (os error 5), not only as a sharing (32) or lock (33) violation.
fn rename_may_succeed_later(e: &io::Error) -> bool {
    matches!(e.kind(), io::ErrorKind::PermissionDenied | io::ErrorKind::ResourceBusy)
        || (cfg!(windows) && matches!(e.raw_os_error(), Some(32 | 33)))
}

/// Exclusive hold on `heroes.cfg.lock`; released when dropped. The lock file stays on disk.
struct HeroFileLock {
    file: File,
}

impl HeroFileLock {
    fn acquire(path: &Path, deadline: &Deadline) -> Result<Self, HeroFileError> {
        let lock_path = sibling(path, LOCK_SUFFIX);
        let mut options = OpenOptions::new();
        options.read(true).write(true).create(true).truncate(false);
        #[cfg(windows)]
        {
            use std::os::windows::fs::OpenOptionsExt;
            // FILE_SHARE_READ | FILE_SHARE_WRITE, deliberately without FILE_SHARE_DELETE: while
            // any writer has the lock file open it cannot be deleted or renamed, so a second
            // writer can never lock a fresh file of the same name.
            options.share_mode(0x1 | 0x2);
        }
        let file = options
            .open(&lock_path)
            .map_err(|e| io_error(HeroFileIoStep::Lock, &e))?;
        loop {
            match file.try_lock() {
                Ok(()) => return Ok(Self { file }),
                Err(TryLockError::WouldBlock) => {
                    if deadline.expired() {
                        return Err(HeroFileError::Busy);
                    }
                    deadline.nap(LOCK_POLL_INTERVAL);
                }
                Err(TryLockError::Error(e)) => return Err(io_error(HeroFileIoStep::Lock, &e)),
            }
        }
    }
}

impl Drop for HeroFileLock {
    fn drop(&mut self) {
        // Closing the handle releases the lock as well; unlocking first makes it immediate.
        let _ = self.file.unlock();
    }
}

fn sibling(path: &Path, suffix: &str) -> PathBuf {
    let mut name = path.as_os_str().to_os_string();
    name.push(suffix);
    PathBuf::from(name)
}

fn io_error(step: HeroFileIoStep, e: &io::Error) -> HeroFileError {
    HeroFileError::Io(HeroFileIoError {
        step,
        kind: e.kind(),
        os_code: e.raw_os_error(),
    })
}

impl HeroFileInvalid {
    /// One-line description in `lang`. Parse errors keep the language they were produced in.
    pub fn message(&self, lang: Lang) -> String {
        match self {
            Self::NotUtf8 => match lang {
                Lang::ZhTw => "現有的 heroes.cfg 不是 UTF-8 文字檔（可能被存成 UTF-16），檔案沒有被更動。請用 UTF-8 重新存檔後再試。".to_string(),
                Lang::ZhCn => "现有的 heroes.cfg 不是 UTF-8 文本文件（可能被保存成 UTF-16），文件没有被改动。请以 UTF-8 重新保存后再试。".to_string(),
                Lang::En => "The existing heroes.cfg is not UTF-8 text (it may have been saved as UTF-16); the file was left untouched. Save it as UTF-8 and try again.".to_string(),
                Lang::Ko => "기존 heroes.cfg가 UTF-8 텍스트가 아닙니다(UTF-16으로 저장되었을 수 있음). 파일은 변경하지 않았습니다. UTF-8로 다시 저장한 뒤 시도하세요.".to_string(),
                Lang::Ja => "既存の heroes.cfg は UTF-8 テキストではありません（UTF-16 で保存された可能性があります）。ファイルは変更していません。UTF-8 で保存し直してからやり直してください。".to_string(),
            },
            Self::LoneCarriageReturn => match lang {
                Lang::ZhTw => "現有的 heroes.cfg 含有後面沒有接 LF 的 CR 字元（可能以舊式 Mac 的 CR 換行格式存檔），無法正確分行，檔案沒有被更動。請改用 Windows (CRLF) 或 Unix (LF) 換行格式重新存檔後再試。".to_string(),
                Lang::ZhCn => "现有的 heroes.cfg 含有单独的 CR 换行符（后面未接 LF，可能使用了旧式 Mac 换行格式），无法正确分行，文件没有被改动。请改用 Windows (CRLF) 或 Unix (LF) 换行格式重新保存后再试。".to_string(),
                Lang::En => "The existing heroes.cfg uses standalone CR line endings (classic Mac format), so its lines cannot be read reliably; the file was left untouched. Save it with Windows (CRLF) or Unix (LF) line endings and try again.".to_string(),
                Lang::Ko => "기존 heroes.cfg에 LF가 뒤따르지 않는 CR 문자가 있어(구형 Mac의 CR 줄바꿈 형식으로 저장되었을 수 있음) 줄을 올바르게 구분할 수 없습니다. 파일은 변경하지 않았습니다. Windows(CRLF) 또는 Unix(LF) 줄바꿈 형식으로 다시 저장한 뒤 시도하세요.".to_string(),
                Lang::Ja => "既存の heroes.cfg には LF が続かない CR が含まれており（旧 Mac の CR のみの改行形式で保存された可能性があります）、行を正しく区切れません。ファイルは変更していません。Windows (CRLF) または Unix (LF) の改行形式で保存し直してからやり直してください。".to_string(),
            },
            Self::Parse(errors) => {
                let n = errors.len();
                let details = errors
                    .iter()
                    .map(|e| {
                        let (line, msg) = (e.line, &e.message);
                        match lang {
                            Lang::ZhTw | Lang::ZhCn => format!("第 {line} 行：{msg}"),
                            Lang::En => format!("line {line}: {msg}"),
                            Lang::Ko => format!("{line}번째 줄: {msg}"),
                            Lang::Ja => format!("{line}行目：{msg}"),
                        }
                    })
                    .collect::<Vec<_>>()
                    .join("; ");
                match lang {
                    Lang::ZhTw => format!("現有的 heroes.cfg 有 {n} 個錯誤，檔案沒有被更動。請先修正：{details}"),
                    Lang::ZhCn => format!("现有的 heroes.cfg 有 {n} 个错误，文件没有被改动。请先修正：{details}"),
                    Lang::En => format!("The existing heroes.cfg has {n} {}; the file was left untouched. Fix {} first: {details}", if n == 1 { "error" } else { "errors" }, if n == 1 { "it" } else { "them" }),
                    Lang::Ko => format!("기존 heroes.cfg에 오류가 {n}개 있어 파일을 변경하지 않았습니다. 먼저 수정하세요: {details}"),
                    Lang::Ja => format!("既存の heroes.cfg にエラーが {n} 件あるため、ファイルは変更していません。先に修正してください：{details}"),
                }
            }
        }
    }
}

impl HeroFileIoError {
    /// One-line description in `lang`: the failed step, then the error kind and raw OS code.
    pub fn message(&self, lang: Lang) -> String {
        let step = match (self.step, lang) {
            (HeroFileIoStep::Read, Lang::ZhTw) => "無法讀取 heroes.cfg",
            (HeroFileIoStep::Read, Lang::ZhCn) => "无法读取 heroes.cfg",
            (HeroFileIoStep::Read, Lang::En) => "Cannot read heroes.cfg",
            (HeroFileIoStep::Read, Lang::Ko) => "heroes.cfg를 읽을 수 없습니다",
            (HeroFileIoStep::Read, Lang::Ja) => "heroes.cfg を読み込めません",
            (HeroFileIoStep::Lock, Lang::ZhTw) => "無法建立或鎖定 heroes.cfg.lock",
            (HeroFileIoStep::Lock, Lang::ZhCn) => "无法创建或锁定 heroes.cfg.lock",
            (HeroFileIoStep::Lock, Lang::En) => "Cannot create or lock heroes.cfg.lock",
            (HeroFileIoStep::Lock, Lang::Ko) => "heroes.cfg.lock을 만들거나 잠글 수 없습니다",
            (HeroFileIoStep::Lock, Lang::Ja) => "heroes.cfg.lock を作成またはロックできません",
            (HeroFileIoStep::Backup, Lang::ZhTw) => "無法寫出備份檔 heroes.cfg.bak",
            (HeroFileIoStep::Backup, Lang::ZhCn) => "无法写入备份文件 heroes.cfg.bak",
            (HeroFileIoStep::Backup, Lang::En) => "Cannot write the backup file heroes.cfg.bak",
            (HeroFileIoStep::Backup, Lang::Ko) => "백업 파일 heroes.cfg.bak을 쓸 수 없습니다",
            (HeroFileIoStep::Backup, Lang::Ja) => "バックアップファイル heroes.cfg.bak を書き出せません",
            (HeroFileIoStep::WriteTemp, Lang::ZhTw) => "無法寫出暫存檔 heroes.cfg.tmp",
            (HeroFileIoStep::WriteTemp, Lang::ZhCn) => "无法写入临时文件 heroes.cfg.tmp",
            (HeroFileIoStep::WriteTemp, Lang::En) => "Cannot write the temporary file heroes.cfg.tmp",
            (HeroFileIoStep::WriteTemp, Lang::Ko) => "임시 파일 heroes.cfg.tmp를 쓸 수 없습니다",
            (HeroFileIoStep::WriteTemp, Lang::Ja) => "一時ファイル heroes.cfg.tmp を書き出せません",
            (HeroFileIoStep::Replace, Lang::ZhTw) => "無法以新內容取代 heroes.cfg（檔案可能被其他程式開啟中）",
            (HeroFileIoStep::Replace, Lang::ZhCn) => "无法用新内容替换 heroes.cfg（文件可能正被其他程序打开）",
            (HeroFileIoStep::Replace, Lang::En) => "Cannot replace heroes.cfg with the new content (another program may have the file open)",
            (HeroFileIoStep::Replace, Lang::Ko) => "heroes.cfg를 새 내용으로 교체할 수 없습니다(다른 프로그램이 파일을 열고 있을 수 있음)",
            (HeroFileIoStep::Replace, Lang::Ja) => "heroes.cfg を新しい内容に置き換えられません（別のプログラムがファイルを開いている可能性があります）",
            (HeroFileIoStep::TargetReadOnly, Lang::ZhTw) => "heroes.cfg 是唯讀檔，無法寫入，請先取消唯讀屬性",
            (HeroFileIoStep::TargetReadOnly, Lang::ZhCn) => "heroes.cfg 是只读文件，无法写入，请先取消只读属性",
            (HeroFileIoStep::TargetReadOnly, Lang::En) => "heroes.cfg is read-only and cannot be modified; clear its read-only attribute first",
            (HeroFileIoStep::TargetReadOnly, Lang::Ko) => "heroes.cfg가 읽기 전용이라 기록할 수 없습니다. 먼저 읽기 전용 속성을 해제하세요",
            (HeroFileIoStep::TargetReadOnly, Lang::Ja) => "heroes.cfg は読み取り専用のため書き込めません。先に読み取り専用属性を解除してください",
        };
        let cause = match self.os_code {
            Some(code) => format!("{:?}, os error {code}", self.kind),
            None => format!("{:?}", self.kind),
        };
        let untouched = match lang {
            Lang::ZhTw => "heroes.cfg 沒有被更動。",
            Lang::ZhCn => "heroes.cfg 没有被改动。",
            Lang::En => "heroes.cfg was left untouched.",
            Lang::Ko => "heroes.cfg는 변경하지 않았습니다.",
            Lang::Ja => "heroes.cfg は変更していません。",
        };
        if matches!(lang, Lang::ZhTw | Lang::ZhCn | Lang::Ja) { format!("{step}（{cause}）。{untouched}") } else { format!("{step} ({cause}). {untouched}") }
    }
}

impl HeroFileError {
    /// One-line description in `lang`, ready to show to the user.
    pub fn message(&self, lang: Lang) -> String {
        match self {
            Self::Busy => match lang {
                Lang::ZhTw => "heroes.cfg 正被另一個程式寫入，等待逾時，這次沒有寫入。請稍後再試。".to_string(),
                Lang::ZhCn => "heroes.cfg 正被另一个程序写入，等待超时，本次没有写入。请稍后重试。".to_string(),
                Lang::En => "Another program is writing to heroes.cfg and the wait timed out; nothing was written. Try again in a moment.".to_string(),
                Lang::Ko => "다른 프로그램이 heroes.cfg를 쓰는 중이라 대기 시간이 초과되었습니다. 이번에는 기록하지 않았습니다. 잠시 후 다시 시도하세요.".to_string(),
                Lang::Ja => "heroes.cfg は別のプログラムが書き込み中で、待機がタイムアウトしました。今回は書き込んでいません。しばらくしてからやり直してください。".to_string(),
            },
            Self::ExistingInvalid(invalid) => invalid.message(lang),
            Self::ReservedUid(uid) => {
                let pid = crate::vocab::player_id_label(lang);
                match lang {
                Lang::ZhTw => format!("{pid} {uid} 是保留值，不是真實球員的 ID，無法加入英雄名單。"),
                Lang::ZhCn => format!("{pid} {uid} 是保留值，不是真实球员的 ID，无法加入英雄名单。"),
                Lang::En => format!("{pid} {uid} is a reserved value, not a real player's ID; it cannot be added to the hero list."),
                Lang::Ko => format!("{pid} {uid} 값은 예약된 값이며 실제 선수의 ID가 아니므로 히어로 명단에 추가할 수 없습니다."),
                Lang::Ja => format!("{pid} {uid} は予約値であり、実在する選手のIDではないため、ヒーロー名簿に追加できません。"),
                }
            }
            Self::Rejected(errors) => {
                let details = errors.iter().map(|e| e.trim_end_matches('.')).collect::<Vec<_>>().join("; ");
                match lang {
                    Lang::ZhTw => format!("變更後的英雄設定未通過檢查，沒有寫入：{details}"),
                    Lang::ZhCn => format!("变更后的英雄设置未通过检查，没有写入：{details}"),
                    Lang::En => format!("The resulting hero configuration failed validation; nothing was written: {details}"),
                    Lang::Ko => format!("변경 후 히어로 설정이 검증을 통과하지 못해 기록하지 않았습니다: {details}"),
                    Lang::Ja => format!("変更後のヒーロー設定が検証に通らなかったため、書き込みませんでした：{details}"),
                }
            }
            Self::Full => match lang {
                Lang::ZhTw => format!("英雄名單已達上限 {MAX_HERO_PLAYERS} 人，無法再新增。"),
                Lang::ZhCn => format!("英雄名单已达上限 {MAX_HERO_PLAYERS} 人，无法再添加。"),
                Lang::En => format!("The hero list already holds the maximum of {MAX_HERO_PLAYERS} players; no more can be added."),
                Lang::Ko => format!("히어로 명단이 상한 {MAX_HERO_PLAYERS}명에 도달하여 더 추가할 수 없습니다."),
                Lang::Ja => format!("ヒーロー名簿は上限の {MAX_HERO_PLAYERS} 人に達しているため、これ以上追加できません。"),
            },
            Self::Conflict => match lang {
                Lang::ZhTw => "heroes.cfg 在讀取之後被其他程式改過，這次沒有寫入。請重新讀取後再儲存。".to_string(),
                Lang::ZhCn => "heroes.cfg 在读取后已被其他程序修改，本次没有写入。请重新读取后再保存。".to_string(),
                Lang::En => "heroes.cfg was changed by another program after it was read; nothing was written. Reload it and save again.".to_string(),
                Lang::Ko => "heroes.cfg를 읽은 뒤 다른 프로그램이 변경했습니다. 이번에는 기록하지 않았습니다. 다시 불러온 뒤 저장하세요.".to_string(),
                Lang::Ja => "heroes.cfg は読み込み後に別のプログラムによって変更されました。今回は書き込んでいません。再読み込みしてから保存してください。".to_string(),
            },
            Self::ChangedDuringWrite => match lang {
                Lang::ZhTw => "heroes.cfg 在寫入期間被其他程式（例如文字編輯器）修改，這次沒有寫入。請重新讀取後再操作一次。".to_string(),
                Lang::ZhCn => "heroes.cfg 在写入期间被其他程序（例如文本编辑器）修改，本次没有写入。请重新读取后再操作一次。".to_string(),
                Lang::En => "heroes.cfg was modified by another program (a text editor, for example) during the write; nothing was written. Reload the file before repeating the action.".to_string(),
                Lang::Ko => "기록하는 동안 다른 프로그램(예: 텍스트 편집기)이 heroes.cfg를 수정했습니다. 이번에는 기록하지 않았습니다. 파일을 다시 불러온 후 작업을 다시 하세요.".to_string(),
                Lang::Ja => "書き込み中に heroes.cfg が別のプログラム（テキストエディターなど）によって変更されました。今回は書き込んでいません。ファイルを再読み込みしてから、もう一度操作してください。".to_string(),
            },
            Self::Io(io) => io.message(lang),
        }
    }
}

/// The serialized text did not parse back to itself: an internal consistency failure.
fn msg_read_back_mismatch(lang: Lang) -> String {
    match lang {
        Lang::ZhTw => "序列化後的內容無法原樣讀回（內部檢查）".to_string(),
        Lang::ZhCn => "序列化后的内容无法原样读回（内部检查）".to_string(),
        Lang::En => "the serialized content does not read back identically (internal check)".to_string(),
        Lang::Ko => "직렬화한 내용을 그대로 다시 읽을 수 없습니다(내부 검사)".to_string(),
        Lang::Ja => "シリアライズ結果を同じ内容で読み戻せません（内部チェック）".to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::hero_mode::{HEROES_CFG_FILE_NAME, HeroArchetype};
    use crate::lang::test_support::{assert_localized, has_cjk};
    use std::cell::Cell;
    use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
    use std::sync::{Arc, Barrier};

    static TEST_DIR_SEQ: AtomicU64 = AtomicU64::new(0);
    const LONG: Duration = Duration::from_secs(20);

    /// Unique scratch directory under the system temp dir, removed when dropped.
    struct TestDir(PathBuf);

    impl TestDir {
        fn new(tag: &str) -> Self {
            let id = TEST_DIR_SEQ.fetch_add(1, Ordering::Relaxed);
            let dir = std::env::temp_dir()
                .join(format!("fm27_hero_file_{tag}_{}_{id}", std::process::id()));
            let _ = fs::remove_dir_all(&dir);
            fs::create_dir_all(&dir).expect("create temp dir");
            Self(dir)
        }

        fn cfg(&self) -> PathBuf {
            self.0.join(HEROES_CFG_FILE_NAME)
        }

        fn lock(&self) -> PathBuf {
            self.0.join("heroes.cfg.lock")
        }

        fn tmp(&self) -> PathBuf {
            self.0.join("heroes.cfg.tmp")
        }

        fn bak(&self) -> PathBuf {
            self.0.join("heroes.cfg.bak")
        }

        /// Sorted file names currently in the directory.
        fn names(&self) -> Vec<String> {
            let mut names: Vec<String> = fs::read_dir(&self.0)
                .expect("read temp dir")
                .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
                .collect();
            names.sort();
            names
        }
    }

    impl Drop for TestDir {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    fn set(uid: u32, preset: HeroPresetKind, note: Option<&str>) -> HeroFileOp {
        HeroFileOp::SetPreset {
            uid,
            preset,
            note: note.map(str::to_string),
        }
    }

    fn run(path: &Path, op: &HeroFileOp) -> Result<HeroFileOutcome, HeroFileError> {
        apply_op(path, op, HeroMode::On, Lang::En, LONG)
    }

    /// Bytes and modification time, to prove a file was not rewritten.
    fn stamp(path: &Path) -> (Vec<u8>, std::time::SystemTime) {
        (
            fs::read(path).expect("read file"),
            fs::metadata(path).expect("stat file").modified().expect("mtime"),
        )
    }

    /// Long enough for a rewrite to land on a later mtime tick than the previous write.
    fn let_mtime_tick() {
        thread::sleep(Duration::from_millis(60));
    }

    const HANDWRITTEN: &str = "# my heroes\nhero_mode on\n\n# the captain\nhero_player 77 steady raw_flair=90 flair=70..90 carry=1   # Old Note\n# hero_player 88 overload   # benched for now\n";

    // (1) -------------------------------------------------------------------------------------

    #[test]
    fn missing_file_set_preset_creates_it_with_create_mode() {
        for create_mode in [HeroMode::Observe, HeroMode::On, HeroMode::Off] {
            let dir = TestDir::new("create");
            let out = apply_op(
                &dir.cfg(),
                &set(1234, HeroPresetKind::Overload, Some("Wonderkid")),
                create_mode,
                Lang::En,
                LONG,
            )
            .expect("create");
            assert!(out.changed && out.created);
            assert_eq!(out.backup, HeroBackup::NotNeeded);
            assert_eq!(out.config.mode, create_mode);

            let text = fs::read_to_string(dir.cfg()).expect("heroes.cfg exists");
            let parsed = HeroConfig::parse_strict(&text).expect("parses");
            assert_eq!(parsed, out.config);
            assert_eq!(parsed.mode, create_mode);
            let mut expected = HeroPlayerEntry::new(1234, HeroPresetKind::Overload);
            expected.note = Some("Wonderkid".to_string());
            assert_eq!(parsed.players, vec![expected]);
            assert_eq!(text, parsed.serialize(), "a new file is canonical");
            assert_eq!(dir.names(), ["heroes.cfg", "heroes.cfg.lock"], "no .tmp / .bak left");
        }
    }

    #[test]
    fn missing_file_noop_ops_create_neither_the_file_nor_the_lock() {
        let dir = TestDir::new("noop_missing");
        for op in [HeroFileOp::Remove { uid: 5 }, HeroFileOp::SetMode(HeroMode::Off)] {
            let out = run(&dir.cfg(), &op).expect("no-op");
            assert!(!out.changed && !out.created, "{op:?}");
            assert_eq!(out.config, HeroConfig::default());
            assert_eq!(out.backup, HeroBackup::NotNeeded);
            assert!(dir.names().is_empty(), "{op:?} created {:?}", dir.names());
        }
        assert_eq!(
            read_snapshot(&dir.cfg(), Lang::En).expect("snapshot").state,
            HeroFileState::Missing
        );
        assert!(dir.names().is_empty(), "read_snapshot must not create files");
    }

    #[test]
    fn missing_file_set_mode_creates_it_with_the_requested_mode() {
        let dir = TestDir::new("mode_missing");
        // The requested mode wins over create_mode.
        let out = apply_op(
            &dir.cfg(),
            &HeroFileOp::SetMode(HeroMode::Observe),
            HeroMode::On,
            Lang::En,
            LONG,
        )
        .expect("create");
        assert!(out.changed && out.created);
        let parsed = HeroConfig::parse_strict(&fs::read_to_string(dir.cfg()).unwrap()).unwrap();
        assert_eq!(parsed.mode, HeroMode::Observe);
        assert!(parsed.players.is_empty());
    }

    #[test]
    fn missing_directory_is_an_io_error_and_creates_nothing() {
        let dir = TestDir::new("no_dir");
        let path = dir.0.join("absent").join(HEROES_CFG_FILE_NAME);
        let err = run(&path, &set(5, HeroPresetKind::Showman, None)).unwrap_err();
        assert!(
            matches!(err, HeroFileError::Io(HeroFileIoError { step: HeroFileIoStep::Lock, .. })),
            "{err:?}"
        );
        assert!(dir.names().is_empty());
        // A no-op on the same path still succeeds without touching the disk.
        assert!(!run(&path, &HeroFileOp::Remove { uid: 5 }).expect("no-op").changed);
    }

    // (2) -------------------------------------------------------------------------------------

    #[test]
    fn repeating_an_operation_writes_nothing_the_second_time() {
        let dir = TestDir::new("idempotent");
        let ops = [
            set(10, HeroPresetKind::Showman, Some("Ten")),
            HeroFileOp::SetMode(HeroMode::Observe),
            set(10, HeroPresetKind::Steady, None),
            set(11, HeroPresetKind::Overload, None),
            HeroFileOp::Remove { uid: 10 },
        ];
        for op in &ops {
            let first = run(&dir.cfg(), op).expect("first");
            assert!(first.changed, "{op:?} must change the file the first time");
            let before = stamp(&dir.cfg());
            let_mtime_tick();
            let second = run(&dir.cfg(), op).expect("second");
            assert!(!second.changed && !second.created, "{op:?} twice");
            assert_eq!(second.config, first.config);
            assert_eq!(stamp(&dir.cfg()), before, "{op:?} twice rewrote the file");
        }
        assert_eq!(dir.names(), ["heroes.cfg", "heroes.cfg.lock"]);
    }

    #[test]
    fn a_noop_on_a_handwritten_file_does_not_rewrite_it() {
        let dir = TestDir::new("noop_handwritten");
        fs::write(dir.cfg(), HANDWRITTEN).unwrap();
        let before = stamp(&dir.cfg());
        let_mtime_tick();
        let noops = [
            HeroFileOp::SetMode(HeroMode::On),
            HeroFileOp::Remove { uid: 999 },
            set(77, HeroPresetKind::Steady, None),
            set(77, HeroPresetKind::Steady, Some("Old Note")),
            // Differs from the stored note only by blanks and control characters.
            set(77, HeroPresetKind::Steady, Some("  Old\tNote \r\n")),
        ];
        for op in &noops {
            let out = run(&dir.cfg(), op).expect("no-op");
            assert!(!out.changed, "{op:?}");
            assert_eq!(out.backup, HeroBackup::NotNeeded);
            assert_eq!(out.config, HeroConfig::parse_strict(HANDWRITTEN).unwrap());
            assert_eq!(stamp(&dir.cfg()), before, "{op:?} rewrote a hand-written file");
        }
        assert!(!dir.bak().exists() && !dir.tmp().exists());
    }

    // (3) -------------------------------------------------------------------------------------

    #[test]
    fn an_unparseable_file_is_reported_and_left_untouched() {
        let dir = TestDir::new("invalid");
        let bad = "hero_mode on\nhero_player 12 showman\nhero_palyer 13 showman   # typo\n";
        fs::write(dir.cfg(), bad).unwrap();
        let before = stamp(&dir.cfg());
        let_mtime_tick();

        let expected_errors = HeroConfig::parse_strict(bad).unwrap_err();
        assert_eq!(expected_errors.len(), 1);
        for op in [
            set(99, HeroPresetKind::Showman, None),
            HeroFileOp::Remove { uid: 12 },
            HeroFileOp::SetMode(HeroMode::Off),
        ] {
            let err = run(&dir.cfg(), &op).unwrap_err();
            assert_eq!(
                err,
                HeroFileError::ExistingInvalid(HeroFileInvalid::Parse(expected_errors.clone())),
                "{op:?}"
            );
            assert_eq!(stamp(&dir.cfg()), before, "{op:?} touched an invalid file");
            assert!(!dir.tmp().exists() && !dir.bak().exists());
        }
        let snap = read_snapshot(&dir.cfg(), Lang::En).expect("snapshot");
        assert_eq!(snap.state, HeroFileState::Invalid(HeroFileInvalid::Parse(expected_errors)));
        // Parse errors follow the caller's language.
        let zh = run_lang(&dir.cfg(), &set(99, HeroPresetKind::Showman, None), Lang::ZhTw);
        let Err(HeroFileError::ExistingInvalid(HeroFileInvalid::Parse(zh_errors))) = zh else {
            panic!("expected ExistingInvalid, got {zh:?}");
        };
        assert!(has_cjk(&zh_errors[0].message));
    }

    fn run_lang(path: &Path, op: &HeroFileOp, lang: Lang) -> Result<HeroFileOutcome, HeroFileError> {
        apply_op(path, op, HeroMode::On, lang, LONG)
    }

    #[test]
    fn a_non_utf8_file_is_invalid_never_missing_and_never_overwritten() {
        let dir = TestDir::new("utf16");
        // "hero_mode on\r\n" as UTF-16LE with BOM, as Notepad "Unicode" or PowerShell 5 `>` write it.
        let mut utf16 = vec![0xFF, 0xFE];
        for unit in "hero_mode on\r\nhero_player 12 showman\r\n".encode_utf16() {
            utf16.extend_from_slice(&unit.to_le_bytes());
        }
        fs::write(dir.cfg(), &utf16).unwrap();
        let before = stamp(&dir.cfg());
        let_mtime_tick();

        let err = run(&dir.cfg(), &set(99, HeroPresetKind::Showman, None)).unwrap_err();
        assert_eq!(err, HeroFileError::ExistingInvalid(HeroFileInvalid::NotUtf8));
        let snap = read_snapshot(&dir.cfg(), Lang::En).expect("snapshot");
        assert_eq!(snap.state, HeroFileState::Invalid(HeroFileInvalid::NotUtf8));
        assert_eq!(stamp(&dir.cfg()), before);
        assert!(!dir.tmp().exists() && !dir.bak().exists());
    }

    // (4) -------------------------------------------------------------------------------------

    #[test]
    fn set_preset_on_a_listed_player_keeps_overrides_and_updates_preset_and_note() {
        let dir = TestDir::new("overrides");
        fs::write(dir.cfg(), HANDWRITTEN).unwrap();
        let original = HeroConfig::parse_strict(HANDWRITTEN).unwrap().players[0].clone();
        assert_eq!(original.raw_flair_override, Some(90));

        let out = run(&dir.cfg(), &set(77, HeroPresetKind::Overload, Some("New Name"))).expect("update");
        assert!(out.changed && !out.created);
        let on_disk = HeroConfig::parse_strict(&fs::read_to_string(dir.cfg()).unwrap()).unwrap();
        assert_eq!(on_disk, out.config);
        let mut expected = original.clone();
        expected.preset = HeroPresetKind::Overload;
        expected.note = Some("New Name".to_string());
        assert_eq!(on_disk.players, vec![expected.clone()]);
        assert_eq!(on_disk.players[0].raw_flair_override, Some(90));
        assert_eq!(on_disk.players[0].flair_band_override, Some((70, 90)));
        assert!(on_disk.players[0].carry);
        assert_eq!(on_disk.mode, HeroMode::On, "an existing file keeps its own mode");

        // note: None keeps the note; Some("") clears it.
        let out = run(&dir.cfg(), &set(77, HeroPresetKind::Showman, None)).expect("keep note");
        assert_eq!(out.config.players[0].note.as_deref(), Some("New Name"));
        assert_eq!(out.config.players[0].preset, HeroPresetKind::Showman);
        let out = run(&dir.cfg(), &set(77, HeroPresetKind::Showman, Some(" \t "))).expect("clear note");
        assert!(out.changed);
        assert_eq!(out.config.players[0].note, None);
        assert_eq!(out.config.players[0].raw_flair_override, Some(90));
    }

    #[test]
    fn apply_to_config_normalizes_and_caps_the_note() {
        let mut cfg = HeroConfig::default();
        let long = "é".repeat(MAX_HERO_NOTE_CHARS + 30);
        assert_eq!(
            apply_to_config(&mut cfg, &set(5, HeroPresetKind::Showman, Some(&long)), Lang::En),
            Ok(true)
        );
        assert_eq!(cfg.players[0].note.as_deref(), Some("é".repeat(MAX_HERO_NOTE_CHARS).as_str()));

        assert_eq!(
            apply_to_config(&mut cfg, &set(5, HeroPresetKind::Showman, Some("  a\r\nb\t\tc  ")), Lang::En),
            Ok(true)
        );
        assert_eq!(cfg.players[0].note.as_deref(), Some("a b c"));
        // What is stored is what a reader parses back.
        assert_eq!(HeroConfig::parse_strict(&cfg.serialize()).unwrap(), cfg);
    }

    // (5) -------------------------------------------------------------------------------------

    #[test]
    fn reserved_uids_are_refused_by_set_preset_and_nothing_is_created() {
        assert_eq!(HERO_FILE_RESERVED_UIDS, [0, u32::MAX, 0x4442_0001]);
        assert_eq!(0x4442_0001, 1_145_176_065);
        let dir = TestDir::new("reserved");
        for uid in HERO_FILE_RESERVED_UIDS {
            assert!(is_reserved_hero_uid(uid));
            let err = run(&dir.cfg(), &set(uid, HeroPresetKind::Showman, None)).unwrap_err();
            assert_eq!(err, HeroFileError::ReservedUid(uid));
            assert!(dir.names().is_empty(), "uid {uid} created {:?}", dir.names());

            let mut cfg = HeroConfig::default();
            assert_eq!(
                apply_to_config(&mut cfg, &set(uid, HeroPresetKind::Showman, None), Lang::En),
                Err(HeroFileError::ReservedUid(uid))
            );
            assert_eq!(cfg, HeroConfig::default());
        }
        assert!(!is_reserved_hero_uid(1) && !is_reserved_hero_uid(0x4442_0002));

        // An existing file is left alone as well.
        run(&dir.cfg(), &set(5, HeroPresetKind::Showman, None)).expect("create");
        let before = stamp(&dir.cfg());
        let_mtime_tick();
        let err = run(&dir.cfg(), &set(0x4442_0001, HeroPresetKind::Showman, None)).unwrap_err();
        assert_eq!(err, HeroFileError::ReservedUid(0x4442_0001));
        assert_eq!(stamp(&dir.cfg()), before);
    }

    #[test]
    fn a_handwritten_reserved_uid_still_loads_and_can_be_removed() {
        let dir = TestDir::new("reserved_remove");
        fs::write(dir.cfg(), "hero_mode on\nhero_player 1145176065 showman\nhero_player 5 steady\n").unwrap();
        // Other operations on that file keep working.
        let out = run(&dir.cfg(), &set(6, HeroPresetKind::Showman, None)).expect("add next to it");
        assert_eq!(out.config.players.len(), 3);
        let out = run(&dir.cfg(), &HeroFileOp::Remove { uid: 0x4442_0001 }).expect("remove");
        assert!(out.changed);
        let uids: Vec<u32> = out.config.players.iter().map(|p| p.uid).collect();
        assert_eq!(uids, [5, 6]);
    }

    #[test]
    fn adding_a_listed_uid_updates_it_and_the_roster_limit_is_full() {
        let dir = TestDir::new("full");
        run(&dir.cfg(), &set(1, HeroPresetKind::Showman, Some("first"))).expect("add");
        let out = run(&dir.cfg(), &set(1, HeroPresetKind::Overload, Some("again"))).expect("update");
        assert_eq!(out.config.players.len(), 1, "same UID twice must update, not duplicate");
        assert_eq!(out.config.players[0].preset, HeroPresetKind::Overload);
        assert_eq!(out.config.players[0].note.as_deref(), Some("again"));

        for uid in 2..=MAX_HERO_PLAYERS as u32 {
            run(&dir.cfg(), &set(uid, HeroPresetKind::Steady, None)).expect("fill");
        }
        let before = stamp(&dir.cfg());
        let_mtime_tick();
        let err = run(&dir.cfg(), &set(9999, HeroPresetKind::Steady, None)).unwrap_err();
        assert_eq!(err, HeroFileError::Full);
        assert_eq!(stamp(&dir.cfg()), before);
        assert!(!dir.tmp().exists());

        // A full roster can still be edited and shrunk.
        let out = run(&dir.cfg(), &set(64, HeroPresetKind::Overload, None)).expect("update at the limit");
        assert_eq!(out.config.players.len(), MAX_HERO_PLAYERS);
        let out = run(&dir.cfg(), &HeroFileOp::Remove { uid: 1 }).expect("remove");
        assert_eq!(out.config.players.len(), MAX_HERO_PLAYERS - 1);
        run(&dir.cfg(), &set(9999, HeroPresetKind::Steady, None)).expect("room again");
    }

    #[test]
    fn apply_to_config_rejects_an_invalid_result_and_leaves_the_config_alone() {
        // Hostile in-memory config (the parser would never produce it): Overload band above 105.
        let mut cfg = HeroConfig::default();
        cfg.overload.flair_rolled_max = 130;
        let before = cfg.clone();
        assert!(cfg.validate().has_errors());
        let res = apply_to_config(&mut cfg, &set(5, HeroPresetKind::Overload, None), Lang::En);
        let Err(HeroFileError::Rejected(errors)) = res else {
            panic!("expected Rejected, got {res:?}");
        };
        assert_eq!(errors, {
            let mut next = before.clone();
            next.players.push(HeroPlayerEntry::new(5, HeroPresetKind::Overload));
            next.validate().errors
        });
        assert!(!errors.is_empty());
        assert_eq!(cfg, before);
    }

    // (6) -------------------------------------------------------------------------------------

    #[test]
    fn two_threads_adding_different_players_both_survive() {
        const ROUNDS: u32 = 15;
        let dir = TestDir::new("two_writers");
        let path = dir.cfg();
        let start = Arc::new(Barrier::new(2));
        let handles: Vec<_> = [1000u32, 2000]
            .into_iter()
            .map(|base| {
                let (path, start) = (path.clone(), Arc::clone(&start));
                thread::spawn(move || {
                    start.wait();
                    for i in 0..ROUNDS {
                        let out = run(&path, &set(base + i, HeroPresetKind::Showman, Some("t")))
                            .expect("concurrent add");
                        assert!(out.changed);
                    }
                })
            })
            .collect();
        for h in handles {
            h.join().expect("writer thread");
        }

        let cfg = HeroConfig::parse_strict(&fs::read_to_string(&path).unwrap()).expect("parses");
        let mut uids: Vec<u32> = cfg.players.iter().map(|p| p.uid).collect();
        uids.sort_unstable();
        let expected: Vec<u32> = (1000..1000 + ROUNDS).chain(2000..2000 + ROUNDS).collect();
        assert_eq!(uids, expected);
        assert_eq!(cfg.mode, HeroMode::On);
        assert_eq!(dir.names(), ["heroes.cfg", "heroes.cfg.lock"]);
    }

    // (7) -------------------------------------------------------------------------------------

    #[test]
    fn a_held_lock_gives_busy_within_the_timeout_and_writes_nothing() {
        let dir = TestDir::new("busy");
        run(&dir.cfg(), &set(1, HeroPresetKind::Showman, None)).expect("create");
        let before = stamp(&dir.cfg());
        let_mtime_tick();

        let holder = OpenOptions::new()
            .read(true)
            .write(true)
            .create(true)
            .truncate(false)
            .open(dir.lock())
            .expect("open lock file");
        holder.lock().expect("hold the lock");

        let timeout = Duration::from_millis(150);
        let started = Instant::now();
        let err = apply_op(&dir.cfg(), &set(2, HeroPresetKind::Showman, None), HeroMode::On, Lang::En, timeout)
            .unwrap_err();
        let waited = started.elapsed();
        assert_eq!(err, HeroFileError::Busy);
        assert!(waited >= timeout, "gave up after {waited:?}, before the timeout");
        assert!(waited < Duration::from_secs(5), "waited {waited:?}");
        assert_eq!(stamp(&dir.cfg()), before);
        assert!(!dir.tmp().exists());

        // A zero budget tries once and returns at once.
        let started = Instant::now();
        let err = apply_op(&dir.cfg(), &set(2, HeroPresetKind::Showman, None), HeroMode::On, Lang::En, Duration::ZERO)
            .unwrap_err();
        assert_eq!(err, HeroFileError::Busy);
        assert!(started.elapsed() < Duration::from_secs(2));
        let fp = read_snapshot(&dir.cfg(), Lang::En).unwrap().fingerprint;
        assert_eq!(
            replace_if_unchanged(&dir.cfg(), &fp, &HeroConfig::default(), Lang::En, timeout),
            Err(HeroFileError::Busy)
        );
        assert_eq!(stamp(&dir.cfg()), before);

        holder.unlock().expect("release");
        drop(holder);
        let out = run(&dir.cfg(), &set(2, HeroPresetKind::Showman, None)).expect("lock is free again");
        assert!(out.changed);
        assert!(dir.lock().exists(), "the lock file is never deleted");
    }

    #[test]
    fn a_waiting_writer_proceeds_once_the_lock_is_released() {
        let dir = TestDir::new("lock_release");
        let holder = OpenOptions::new()
            .read(true)
            .write(true)
            .create(true)
            .truncate(false)
            .open(dir.lock())
            .expect("open lock file");
        holder.lock().expect("hold the lock");
        let releaser = thread::spawn(move || {
            thread::sleep(Duration::from_millis(150));
            holder.unlock().expect("release");
        });
        let out = run(&dir.cfg(), &set(2, HeroPresetKind::Showman, None)).expect("waited for the lock");
        assert!(out.changed && out.created);
        releaser.join().unwrap();
    }

    #[test]
    fn a_huge_timeout_is_capped_instead_of_overflowing_or_waiting_forever() {
        let dir = TestDir::new("huge_timeout");
        let out = apply_op(&dir.cfg(), &set(2, HeroPresetKind::Showman, None), HeroMode::On, Lang::En, Duration::MAX)
            .expect("free lock");
        assert!(out.changed);

        let now = Instant::now();
        let capped = Deadline::after(Duration::MAX);
        assert!(capped.0 >= now + MAX_HERO_FILE_WAIT);
        assert!(capped.0 <= Instant::now() + MAX_HERO_FILE_WAIT);
        assert!(!capped.expired());
        let short = Deadline::after(Duration::from_millis(1));
        assert!(short.0 <= Instant::now() + Duration::from_millis(1));
        assert!(Deadline::after(Duration::ZERO).expired());
    }

    // (8) -------------------------------------------------------------------------------------

    #[test]
    fn a_handwritten_file_is_backed_up_once_before_its_first_rewrite() {
        let dir = TestDir::new("bak");
        fs::write(dir.cfg(), HANDWRITTEN).unwrap();

        let out = run(&dir.cfg(), &set(5, HeroPresetKind::Showman, None)).expect("first rewrite");
        assert!(out.changed);
        assert_eq!(out.backup, HeroBackup::Created);
        assert_eq!(fs::read(dir.bak()).unwrap(), HANDWRITTEN.as_bytes());
        assert_eq!(dir.names(), ["heroes.cfg", "heroes.cfg.bak", "heroes.cfg.lock"]);
        let rewritten = fs::read_to_string(dir.cfg()).unwrap();
        assert!(!rewritten.contains("the captain"), "serialize drops free comments");
        let bak_before = stamp(&dir.bak());
        let_mtime_tick();

        // The file is canonical now: later writes need no backup and never touch .bak.
        let out = run(&dir.cfg(), &set(6, HeroPresetKind::Showman, None)).expect("second rewrite");
        assert!(out.changed);
        assert_eq!(out.backup, HeroBackup::NotNeeded);
        assert_eq!(stamp(&dir.bak()), bak_before);

        // Hand-edited again: the existing .bak is kept as it is and the caller is told so.
        let second_hand = format!("{}# second batch of comments\n", fs::read_to_string(dir.cfg()).unwrap());
        fs::write(dir.cfg(), &second_hand).unwrap();
        let out = run(&dir.cfg(), &set(7, HeroPresetKind::Showman, None)).expect("third rewrite");
        assert!(out.changed);
        assert_eq!(out.backup, HeroBackup::KeptExisting);
        assert_eq!(stamp(&dir.bak()), bak_before, ".bak must not be overwritten");
    }

    #[test]
    fn files_whose_rewrite_drops_nothing_get_no_backup() {
        let canonical = HeroConfig {
            mode: HeroMode::On,
            players: vec![HeroPlayerEntry::new(5, HeroPresetKind::Showman)],
            ..HeroConfig::default()
        }
        .serialize();
        let crlf = canonical.replace('\n', "\r\n");
        let bom = format!("\u{feff}{canonical}");
        for (label, text) in [
            ("canonical", canonical.as_str()),
            ("crlf", crlf.as_str()),
            ("bom", bom.as_str()),
            ("empty", ""),
            ("blank", " \r\n\r\n"),
        ] {
            let dir = TestDir::new("no_bak");
            fs::write(dir.cfg(), text).unwrap();
            let out = run(&dir.cfg(), &set(6, HeroPresetKind::Steady, None)).expect(label);
            assert!(out.changed && !out.created, "{label}");
            assert_eq!(out.backup, HeroBackup::NotNeeded, "{label}");
            assert!(!dir.bak().exists(), "{label} produced a .bak");
            assert_eq!(dir.names(), ["heroes.cfg", "heroes.cfg.lock"], "{label}");
        }
    }

    #[test]
    fn a_stale_tmp_file_from_a_crash_does_not_block_writes() {
        let dir = TestDir::new("stale_tmp");
        fs::write(dir.tmp(), "half-written garbage from a crashed run").unwrap();
        let out = run(&dir.cfg(), &set(5, HeroPresetKind::Showman, None)).expect("write over stale tmp");
        assert!(out.changed);
        assert_eq!(dir.names(), ["heroes.cfg", "heroes.cfg.lock"]);
        assert!(HeroConfig::parse_strict(&fs::read_to_string(dir.cfg()).unwrap()).is_ok());
    }

    // (9) -------------------------------------------------------------------------------------

    fn roster(mode: HeroMode, uids: &[u32]) -> HeroConfig {
        HeroConfig {
            mode,
            players: uids.iter().map(|&u| HeroPlayerEntry::new(u, HeroPresetKind::Showman)).collect(),
            ..HeroConfig::default()
        }
    }

    #[test]
    fn replace_if_unchanged_writes_only_when_the_file_is_what_the_caller_read() {
        let dir = TestDir::new("replace");
        // Missing file: the fingerprint of "missing" allows creating it.
        let snap = read_snapshot(&dir.cfg(), Lang::En).unwrap();
        assert_eq!(snap.state, HeroFileState::Missing);
        let first = roster(HeroMode::On, &[1, 2]);
        let out = replace_if_unchanged(&dir.cfg(), &snap.fingerprint, &first, Lang::En, LONG).expect("create");
        assert!(out.changed && out.created);
        assert_eq!(out.config, first);
        assert_eq!(fs::read_to_string(dir.cfg()).unwrap(), first.serialize());

        // The stale "missing" fingerprint is refused now.
        let before = stamp(&dir.cfg());
        let_mtime_tick();
        assert_eq!(
            replace_if_unchanged(&dir.cfg(), &snap.fingerprint, &roster(HeroMode::Off, &[9]), Lang::En, LONG),
            Err(HeroFileError::Conflict)
        );
        assert_eq!(stamp(&dir.cfg()), before);

        // Fresh fingerprint: written. Same content again: no write.
        let snap = read_snapshot(&dir.cfg(), Lang::En).unwrap();
        assert_eq!(snap.state, HeroFileState::Valid(first.clone()));
        let second = roster(HeroMode::Observe, &[2, 3, 4]);
        let out = replace_if_unchanged(&dir.cfg(), &snap.fingerprint, &second, Lang::En, LONG).expect("replace");
        assert!(out.changed && !out.created);
        assert_eq!(HeroConfig::parse_strict(&fs::read_to_string(dir.cfg()).unwrap()).unwrap(), second);
        let snap = read_snapshot(&dir.cfg(), Lang::En).unwrap();
        let before = stamp(&dir.cfg());
        let_mtime_tick();
        let out = replace_if_unchanged(&dir.cfg(), &snap.fingerprint, &second, Lang::En, LONG).expect("same content");
        assert!(!out.changed);
        assert_eq!(stamp(&dir.cfg()), before);

        // Somebody else (here: the panel) writes after the GUI read: the GUI's save is refused
        // and the other change survives.
        run(&dir.cfg(), &set(50, HeroPresetKind::Overload, None)).expect("panel write");
        let before = stamp(&dir.cfg());
        let_mtime_tick();
        assert_eq!(
            replace_if_unchanged(&dir.cfg(), &snap.fingerprint, &roster(HeroMode::Off, &[]), Lang::En, LONG),
            Err(HeroFileError::Conflict)
        );
        assert_eq!(stamp(&dir.cfg()), before);
        assert!(!dir.tmp().exists());

        // The file was deleted after the read: also a conflict, and it is not recreated.
        let snap = read_snapshot(&dir.cfg(), Lang::En).unwrap();
        fs::remove_file(dir.cfg()).unwrap();
        assert_eq!(
            replace_if_unchanged(&dir.cfg(), &snap.fingerprint, &second, Lang::En, LONG),
            Err(HeroFileError::Conflict)
        );
        assert!(!dir.cfg().exists());
    }

    #[test]
    fn replace_if_unchanged_validates_and_refuses_invalid_or_reserved_content() {
        let dir = TestDir::new("replace_reject");
        fs::write(dir.cfg(), "hero_mode on\nhero_player 1145176065 showman\n").unwrap();
        let snap = read_snapshot(&dir.cfg(), Lang::En).unwrap();
        let before = stamp(&dir.cfg());
        let_mtime_tick();

        // A reserved UID the file already lists may stay; a new one is refused.
        let mut cfg = roster(HeroMode::On, &[0x4442_0001, 7]);
        cfg.players.push(HeroPlayerEntry::new(u32::MAX, HeroPresetKind::Showman));
        assert_eq!(
            replace_if_unchanged(&dir.cfg(), &snap.fingerprint, &cfg, Lang::En, LONG),
            Err(HeroFileError::ReservedUid(u32::MAX))
        );
        // Validation errors (duplicate UID) and an oversized roster are refused.
        let dup = roster(HeroMode::On, &[7, 7]);
        assert_eq!(
            replace_if_unchanged(&dir.cfg(), &snap.fingerprint, &dup, Lang::En, LONG),
            Err(HeroFileError::Rejected(dup.validate().errors))
        );
        assert!(!dup.validate().errors.is_empty());
        let too_many: Vec<u32> = (1..=MAX_HERO_PLAYERS as u32 + 1).collect();
        assert_eq!(
            replace_if_unchanged(&dir.cfg(), &snap.fingerprint, &roster(HeroMode::On, &too_many), Lang::En, LONG),
            Err(HeroFileError::Full)
        );
        assert_eq!(stamp(&dir.cfg()), before);
        assert!(!dir.tmp().exists() && !dir.bak().exists());

        let keep = roster(HeroMode::On, &[0x4442_0001, 7]);
        let out = replace_if_unchanged(&dir.cfg(), &snap.fingerprint, &keep, Lang::En, LONG).expect("keeps listed uid");
        assert!(out.changed);
        assert_eq!(out.config, keep);

        // An unparseable file is refused even with a matching fingerprint.
        fs::write(dir.cfg(), "bogus directive\n").unwrap();
        let snap = read_snapshot(&dir.cfg(), Lang::En).unwrap();
        let before = stamp(&dir.cfg());
        let res = replace_if_unchanged(&dir.cfg(), &snap.fingerprint, &keep, Lang::En, LONG);
        assert!(
            matches!(res, Err(HeroFileError::ExistingInvalid(HeroFileInvalid::Parse(_)))),
            "{res:?}"
        );
        assert_eq!(stamp(&dir.cfg()), before);
    }

    #[test]
    fn replace_if_unchanged_backs_up_a_handwritten_file() {
        let dir = TestDir::new("replace_bak");
        fs::write(dir.cfg(), HANDWRITTEN).unwrap();
        let snap = read_snapshot(&dir.cfg(), Lang::En).unwrap();
        let out = replace_if_unchanged(&dir.cfg(), &snap.fingerprint, &roster(HeroMode::On, &[1]), Lang::En, LONG)
            .expect("replace");
        assert_eq!(out.backup, HeroBackup::Created);
        assert_eq!(fs::read(dir.bak()).unwrap(), HANDWRITTEN.as_bytes());
    }

    // (10) ------------------------------------------------------------------------------------

    #[test]
    fn a_reader_never_sees_a_half_written_file() {
        const PLAYERS: u32 = 20;
        const WRITES: u32 = 150;
        let dir = TestDir::new("reader");
        let path = dir.cfg();

        let stop = Arc::new(AtomicBool::new(false));
        let reader = {
            let (path, stop) = (path.clone(), Arc::clone(&stop));
            thread::spawn(move || {
                let (mut reads, mut valid, mut io_errors) = (0u64, 0u64, 0u64);
                let mut max_seen = 0usize;
                while !stop.load(Ordering::Acquire) {
                    reads += 1;
                    // A read error (the file is momentarily inaccessible during the rename) is
                    // "no content seen", which is how the hot-reloader treats it: it keeps its
                    // current config. Content, when seen, must always be a complete file.
                    match read_snapshot(&path, Lang::En) {
                        Err(HeroFileError::Io(_)) => io_errors += 1,
                        Err(other) => panic!("read_snapshot returned {other:?}"),
                        Ok(snap) => match snap.state {
                            HeroFileState::Missing => {
                                assert_eq!(max_seen, 0, "file vanished after it existed");
                            }
                            HeroFileState::Invalid(why) => panic!("reader saw a torn file: {why:?}"),
                            HeroFileState::Valid(cfg) => {
                                valid += 1;
                                // Every complete state has mode On and a roster that only grows
                                // to PLAYERS and then stays there; an empty or line-truncated
                                // file would show Off or fewer players than already seen.
                                assert_eq!(cfg.mode, HeroMode::On);
                                assert!(cfg.players.len() >= max_seen, "roster shrank");
                                assert!(cfg.players.len() <= PLAYERS as usize);
                                max_seen = cfg.players.len();
                                for (i, p) in cfg.players.iter().enumerate() {
                                    assert_eq!(p.uid, i as u32 + 1);
                                    assert!(p.note.as_deref().is_some_and(|n| n.starts_with("player ")));
                                }
                            }
                        },
                    }
                }
                (reads, valid, io_errors, max_seen)
            })
        };

        for uid in 1..=PLAYERS {
            run(&path, &set(uid, HeroPresetKind::Showman, Some(&format!("player {uid} v0")))).expect("fill");
        }
        // The roster is complete now: every later state has exactly PLAYERS players.
        for i in 0..WRITES {
            let uid = i % PLAYERS + 1;
            let preset = [HeroPresetKind::Steady, HeroPresetKind::Overload, HeroPresetKind::Showman][(i % 3) as usize];
            let out = run(&path, &set(uid, preset, Some(&format!("player {uid} v{}", i + 1)))).expect("rewrite");
            assert!(out.changed);
        }
        stop.store(true, Ordering::Release);
        let (reads, valid, io_errors, max_seen) = reader.join().expect("reader thread");
        assert!(valid > 0, "the reader never saw the file ({reads} reads, {io_errors} read errors)");
        assert!(max_seen <= PLAYERS as usize);
        assert!(io_errors < reads, "every read failed");
        let last = read_snapshot(&path, Lang::En).unwrap();
        let HeroFileState::Valid(cfg) = last.state else {
            panic!("final state must be valid");
        };
        assert_eq!(cfg.players.len(), PLAYERS as usize);
    }

    // (11) ------------------------------------------------------------------------------------

    #[test]
    fn every_error_message_exists_in_all_five_languages() {
        let io = |step| {
            HeroFileError::Io(HeroFileIoError {
                step,
                kind: io::ErrorKind::PermissionDenied,
                os_code: Some(5),
            })
        };
        let cases: Vec<(&str, Box<dyn Fn(Lang) -> HeroFileError>)> = vec![
            ("busy", Box::new(|_| HeroFileError::Busy)),
            ("not_utf8", Box::new(|_| HeroFileError::ExistingInvalid(HeroFileInvalid::NotUtf8))),
            (
                "parse",
                Box::new(|lang| {
                    HeroFileError::ExistingInvalid(HeroFileInvalid::Parse(
                        HeroConfig::parse_strict_lang("bogus\nhero_mode maybe\n", lang).unwrap_err(),
                    ))
                }),
            ),
            ("reserved", Box::new(|_| HeroFileError::ReservedUid(0x4442_0001))),
            (
                "rejected",
                Box::new(|lang| HeroFileError::Rejected(roster(HeroMode::On, &[7, 7]).validate_lang(lang).errors)),
            ),
            ("rejected_read_back", Box::new(|lang| HeroFileError::Rejected(vec![msg_read_back_mismatch(lang)]))),
            ("full", Box::new(|_| HeroFileError::Full)),
            ("conflict", Box::new(|_| HeroFileError::Conflict)),
            ("io_read", Box::new(move |_| io(HeroFileIoStep::Read))),
            ("io_lock", Box::new(move |_| io(HeroFileIoStep::Lock))),
            ("io_backup", Box::new(move |_| io(HeroFileIoStep::Backup))),
            ("io_write_temp", Box::new(move |_| io(HeroFileIoStep::WriteTemp))),
            ("io_replace", Box::new(move |_| io(HeroFileIoStep::Replace))),
            ("io_read_only", Box::new(move |_| io(HeroFileIoStep::TargetReadOnly))),
            (
                "io_no_code",
                Box::new(|_| {
                    HeroFileError::Io(HeroFileIoError {
                        step: HeroFileIoStep::Read,
                        kind: io::ErrorKind::InvalidData,
                        os_code: None,
                    })
                }),
            ),
        ];
        let mut english = std::collections::BTreeSet::new();
        for (label, build) in &cases {
            assert_localized(label, |lang| build(lang).message(lang));
            english.insert(build(Lang::En).message(Lang::En));
        }
        assert_eq!(english.len(), cases.len(), "two different errors share one English message");

        // Pinned English wording, with every piece of data the caller needs.
        assert_eq!(
            HeroFileError::ReservedUid(0x4442_0001).message(Lang::En),
            "Player ID 1145176065 is a reserved value, not a real player's ID; it cannot be added to the hero list."
        );
        assert_eq!(
            HeroFileError::Full.message(Lang::En),
            "The hero list already holds the maximum of 64 players; no more can be added."
        );
        assert_eq!(
            io(HeroFileIoStep::Replace).message(Lang::En),
            "Cannot replace heroes.cfg with the new content (another program may have the file open) (PermissionDenied, os error 5). heroes.cfg was left untouched."
        );
        let parse = HeroFileError::ExistingInvalid(HeroFileInvalid::Parse(
            HeroConfig::parse_strict("bogus\n").unwrap_err(),
        ))
        .message(Lang::En);
        assert_eq!(
            parse,
            "The existing heroes.cfg has 1 error; the file was left untouched. Fix it first: line 1: unknown directive \"bogus\" (expected hero_mode, hero_preset, or hero_player)"
        );
    }

    #[test]
    fn real_io_errors_carry_no_os_message_text() {
        // The OS message is in the system language (CJK on a Chinese Windows); only the kind and
        // the raw code may reach the English / Korean text.
        let dir = TestDir::new("io_text");
        let path = dir.0.join("absent").join(HEROES_CFG_FILE_NAME);
        let err = run(&path, &set(5, HeroPresetKind::Showman, None)).unwrap_err();
        let HeroFileError::Io(io) = &err else {
            panic!("expected Io, got {err:?}");
        };
        assert_eq!(io.kind, std::io::ErrorKind::NotFound);
        let cause = match io.os_code {
            Some(code) => format!("(NotFound, os error {code})"),
            None => "(NotFound)".to_string(),
        };
        assert_eq!(
            err.message(Lang::En),
            format!("Cannot create or lock heroes.cfg.lock {cause}. heroes.cfg was left untouched.")
        );
        for lang in [Lang::En, Lang::Ko] {
            assert!(!has_cjk(&err.message(lang)));
        }
    }

    // Write-path failure injection --------------------------------------------------------------

    #[test]
    fn a_write_by_a_program_that_ignores_the_lock_is_not_overwritten() {
        let dir = TestDir::new("third_writer");
        let path = dir.cfg();
        run(&path, &set(1, HeroPresetKind::Showman, None)).expect("create");
        let bytes = fs::read(&path).unwrap();
        let cfg = HeroConfig::parse_strict(std::str::from_utf8(&bytes).unwrap()).unwrap();
        let mut next = cfg.clone();
        next.players.push(HeroPlayerEntry::new(2, HeroPresetKind::Steady));

        // A text editor saves the file after we read it inside the lock, before our rename.
        let editor_text = "hero_mode observe\nhero_player 500 overload   # saved by an editor\n";
        for (label, on_interference) in
            [("apply_op", HeroFileError::ChangedDuringWrite), ("replace", HeroFileError::Conflict)]
        {
            fs::write(&path, &bytes).unwrap();
            let editor_saves = || fs::write(&path, editor_text).unwrap();
            let res = commit(
                &path,
                Some(Existing { bytes: &bytes, cfg: &cfg }),
                &next,
                Lang::En,
                &Deadline::after(LONG),
                on_interference.clone(),
                &editor_saves,
            );
            assert_eq!(res, Err(on_interference), "{label}");
            assert_eq!(fs::read_to_string(&path).unwrap(), editor_text, "{label}: the editor's save was lost");
            assert!(!dir.tmp().exists(), "{label}");
        }

        // Without interference the same commit goes through.
        fs::write(&path, &bytes).unwrap();
        let out = commit(
            &path,
            Some(Existing { bytes: &bytes, cfg: &cfg }),
            &next,
            Lang::En,
            &Deadline::after(LONG),
            HeroFileError::Busy,
            &|| {},
        )
        .expect("commit");
        assert!(out.changed && !out.created);
        assert_eq!(out.config, next);
    }

    #[test]
    fn a_write_that_fails_after_the_backup_does_not_use_up_the_backup() {
        let dir = TestDir::new("bak_rollback");
        let path = dir.cfg();
        fs::write(&path, HANDWRITTEN).unwrap();
        let cfg = HeroConfig::parse_strict(HANDWRITTEN).unwrap();
        let mut next = cfg.clone();
        next.players.push(HeroPlayerEntry::new(2, HeroPresetKind::Steady));

        // The backup of the hand-written file is made, then an editor saves over heroes.cfg
        // before our rename: the write is abandoned.
        let editor_text = "hero_mode observe\nhero_player 500 overload   # saved by an editor\n";
        let editor_saves = || fs::write(&path, editor_text).unwrap();
        let res = commit(
            &path,
            Some(Existing { bytes: HANDWRITTEN.as_bytes(), cfg: &cfg }),
            &next,
            Lang::En,
            &Deadline::after(LONG),
            HeroFileError::ChangedDuringWrite,
            &editor_saves,
        );
        assert_eq!(res, Err(HeroFileError::ChangedDuringWrite));
        assert_eq!(fs::read_to_string(&path).unwrap(), editor_text);
        // The abandoned write must not leave its backup behind: that backup would make the retry
        // rewrite the editor's file (comments and all) without backing it up.
        assert_eq!(dir.names(), ["heroes.cfg"], "an abandoned write left files behind");

        let out = run(&path, &set(2, HeroPresetKind::Steady, None)).expect("retry");
        assert!(out.changed);
        assert_eq!(out.backup, HeroBackup::Created);
        assert_eq!(fs::read_to_string(dir.bak()).unwrap(), editor_text, "the retry backs up what it replaces");
    }

    #[test]
    fn content_that_would_not_read_back_is_never_written() {
        let dir = TestDir::new("read_back");
        // UID 0 serializes to a line the strict parser rejects; validation is bypassed here to
        // reach the read-back check itself.
        let poisoned = roster(HeroMode::On, &[0]);
        let res = commit(
            &dir.cfg(),
            None,
            &poisoned,
            Lang::En,
            &Deadline::after(LONG),
            HeroFileError::Busy,
            &|| {},
        );
        assert!(matches!(res, Err(HeroFileError::Rejected(_))), "{res:?}");
        assert!(dir.names().is_empty());
    }

    #[test]
    fn serialize_then_parse_is_a_fixed_point_for_handwritten_samples() {
        let samples = [
            HANDWRITTEN,
            "",
            "# only a comment\n",
            "\u{feff}hero_mode on\r\nhero_player 5\r\n",
            "hero_mode enabled\nhero_mode observe\nhero_player 5 god zone=all ppm=0 flair=85..100   # a\tb  \n",
            "hero_preset steady 60 64 80 6 3 off 50 none none\nhero_player 1145176065 star gk=1 salt=on_ball_mod3 rare=70\n",
            "hero_player 9 archetype=samba carry=1 drib=20 ft=10   # #9 striker # twice\n",
        ];
        for text in samples {
            let cfg = HeroConfig::parse_strict(text).unwrap_or_else(|e| panic!("{text:?}: {e:?}"));
            let canon = cfg.serialize();
            let reparsed = HeroConfig::parse_strict(&canon).expect("canonical text parses");
            assert_eq!(reparsed.serialize(), canon, "{text:?}");
            // Only notes may differ (control characters collapse to one space).
            let strip = |c: &HeroConfig| {
                let mut c = c.clone();
                c.players.iter_mut().for_each(|p| p.note = None);
                c
            };
            assert_eq!(strip(&reparsed), strip(&cfg), "{text:?}");
        }
    }

    #[cfg(windows)]
    mod windows_only {
        use super::*;
        use std::os::windows::fs::OpenOptionsExt;

        /// Opens `path` the way a reader without `FILE_SHARE_DELETE` does (share = READ only),
        /// which makes every rename over it fail until the handle is closed.
        fn open_blocking_rename(path: &Path) -> File {
            OpenOptions::new().read(true).share_mode(0x1).open(path).expect("open blocker")
        }

        #[test]
        fn a_blocked_rename_is_retried_then_reported_and_leaves_no_trace() {
            let dir = TestDir::new("rename_blocked");
            run(&dir.cfg(), &set(1, HeroPresetKind::Showman, None)).expect("create");
            let before = stamp(&dir.cfg());
            let_mtime_tick();

            let blocker = open_blocking_rename(&dir.cfg());
            let timeout = Duration::from_millis(200);
            let started = Instant::now();
            let err = apply_op(&dir.cfg(), &set(2, HeroPresetKind::Showman, None), HeroMode::On, Lang::En, timeout)
                .unwrap_err();
            let waited = started.elapsed();
            let HeroFileError::Io(io) = &err else {
                panic!("expected Io, got {err:?}");
            };
            assert_eq!(io.step, HeroFileIoStep::Replace);
            assert!(
                io.kind == std::io::ErrorKind::PermissionDenied || io.os_code == Some(32),
                "{io:?}"
            );
            assert!(waited >= timeout, "gave up after {waited:?} without retrying to the deadline");
            assert!(waited < Duration::from_secs(5), "waited {waited:?}");
            assert_eq!(stamp(&dir.cfg()), before, "heroes.cfg must be untouched");
            assert_eq!(dir.names(), ["heroes.cfg", "heroes.cfg.lock"], "no .tmp may be left");
            drop(blocker);

            // The blocker goes away while we retry: the write goes through.
            let blocker = open_blocking_rename(&dir.cfg());
            let releaser = thread::spawn(move || {
                thread::sleep(Duration::from_millis(150));
                drop(blocker);
            });
            let out = run(&dir.cfg(), &set(2, HeroPresetKind::Showman, None)).expect("retry succeeds");
            assert!(out.changed);
            releaser.join().unwrap();
            assert_eq!(out.config.players.len(), 2);
            assert_eq!(dir.names(), ["heroes.cfg", "heroes.cfg.lock"]);
        }

        #[test]
        fn a_blocked_rename_of_a_handwritten_file_takes_its_backup_back() {
            let dir = TestDir::new("rename_blocked_bak");
            fs::write(dir.cfg(), HANDWRITTEN).unwrap();
            let before = stamp(&dir.cfg());
            let_mtime_tick();

            let blocker = open_blocking_rename(&dir.cfg());
            let err = apply_op(
                &dir.cfg(),
                &set(2, HeroPresetKind::Showman, None),
                HeroMode::On,
                Lang::En,
                Duration::from_millis(100),
            )
            .unwrap_err();
            assert!(
                matches!(err, HeroFileError::Io(HeroFileIoError { step: HeroFileIoStep::Replace, .. })),
                "{err:?}"
            );
            assert_eq!(stamp(&dir.cfg()), before);
            assert_eq!(dir.names(), ["heroes.cfg", "heroes.cfg.lock"], "no .tmp and no .bak may be left");
            drop(blocker);

            let out = run(&dir.cfg(), &set(2, HeroPresetKind::Showman, None)).expect("retry");
            assert_eq!(out.backup, HeroBackup::Created);
            assert_eq!(fs::read(dir.bak()).unwrap(), HANDWRITTEN.as_bytes());
        }

        #[test]
        fn a_failed_temp_write_leaves_heroes_cfg_untouched() {
            let dir = TestDir::new("tmp_blocked");
            run(&dir.cfg(), &set(1, HeroPresetKind::Showman, None)).expect("create a canonical file");
            let before = stamp(&dir.cfg());
            let_mtime_tick();
            // A directory squatting on the temp-file name makes the temp write fail (the file is
            // canonical, so no backup is attempted first).
            fs::create_dir(dir.tmp()).unwrap();
            let err = apply_op(
                &dir.cfg(),
                &set(5, HeroPresetKind::Showman, None),
                HeroMode::On,
                Lang::En,
                Duration::from_millis(100),
            )
            .unwrap_err();
            assert!(
                matches!(err, HeroFileError::Io(HeroFileIoError { step: HeroFileIoStep::WriteTemp, .. })),
                "{err:?}"
            );
            assert_eq!(stamp(&dir.cfg()), before);
            assert!(!dir.bak().exists());
        }

        #[test]
        fn a_failed_backup_aborts_before_heroes_cfg_is_touched() {
            let dir = TestDir::new("bak_blocked");
            fs::write(dir.cfg(), HANDWRITTEN).unwrap();
            let before = stamp(&dir.cfg());
            let_mtime_tick();
            // A directory squatting on the temp-file name makes the backup write fail.
            fs::create_dir(dir.tmp()).unwrap();
            let err = apply_op(
                &dir.cfg(),
                &set(5, HeroPresetKind::Showman, None),
                HeroMode::On,
                Lang::En,
                Duration::from_millis(100),
            )
            .unwrap_err();
            assert!(
                matches!(err, HeroFileError::Io(HeroFileIoError { step: HeroFileIoStep::Backup, .. })),
                "{err:?}"
            );
            assert_eq!(stamp(&dir.cfg()), before);
            assert!(!dir.bak().exists());
        }

        #[test]
        fn a_read_only_file_fails_fast_with_its_own_error() {
            let dir = TestDir::new("read_only");
            run(&dir.cfg(), &set(1, HeroPresetKind::Showman, None)).expect("create");
            let before = stamp(&dir.cfg());
            let writable = fs::metadata(dir.cfg()).unwrap().permissions();
            let mut read_only = writable.clone();
            read_only.set_readonly(true);
            fs::set_permissions(dir.cfg(), read_only).unwrap();

            let started = Instant::now();
            let err = run(&dir.cfg(), &set(2, HeroPresetKind::Showman, None)).unwrap_err();
            assert!(
                matches!(err, HeroFileError::Io(HeroFileIoError { step: HeroFileIoStep::TargetReadOnly, .. })),
                "{err:?}"
            );
            assert!(started.elapsed() < Duration::from_secs(5), "must not retry for the whole budget");
            assert_eq!(fs::read(dir.cfg()).unwrap(), before.0);
            assert_eq!(dir.names(), ["heroes.cfg", "heroes.cfg.lock"]);
            // A no-op needs no write, so it still succeeds on a read-only file.
            assert!(!run(&dir.cfg(), &set(1, HeroPresetKind::Showman, None)).expect("no-op").changed);

            fs::set_permissions(dir.cfg(), writable).unwrap();
            assert!(run(&dir.cfg(), &set(2, HeroPresetKind::Showman, None)).expect("writable again").changed);
        }

        #[test]
        fn the_lock_file_cannot_be_deleted_while_a_writer_holds_it() {
            let dir = TestDir::new("lock_delete");
            let lock = HeroFileLock::acquire(&dir.cfg(), &Deadline::after(LONG)).expect("lock");
            assert!(fs::remove_file(dir.lock()).is_err(), "a held lock file was deleted");
            assert!(fs::rename(dir.lock(), dir.0.join("moved.lock")).is_err(), "a held lock file was renamed");
            // A second writer still contends on the very same file.
            assert!(matches!(
                HeroFileLock::acquire(&dir.cfg(), &Deadline::after(Duration::ZERO)),
                Err(HeroFileError::Busy)
            ));
            drop(lock);
            assert!(dir.lock().exists());
            assert!(HeroFileLock::acquire(&dir.cfg(), &Deadline::after(Duration::ZERO)).is_ok());
        }
    }

    #[test]
    fn archetype_and_other_overrides_survive_a_mode_change() {
        let dir = TestDir::new("mode_keeps");
        fs::write(dir.cfg(), "hero_mode observe\nhero_player 9 overload archetype=samba gk=1 rare=70   # Nine\n").unwrap();
        let out = run(&dir.cfg(), &HeroFileOp::SetMode(HeroMode::On)).expect("mode");
        assert!(out.changed);
        assert_eq!(out.config.mode, HeroMode::On);
        let p = &out.config.players[0];
        assert_eq!(p.archetype, HeroArchetype::Samba);
        assert!(p.allow_gk);
        assert_eq!(p.rare_prob_override, Some(70));
        assert_eq!(p.note.as_deref(), Some("Nine"));
    }

    // Review round 2 (W-1 .. W-7) ---------------------------------------------------------------

    /// A roster saved with CR-only line endings whose first line is a comment: `str::lines`
    /// sees one long comment line.
    const CR_ONLY: &str = "# my heroes\rhero_mode on\rhero_player 5 showman\rhero_player 6 steady\r";
    const OLD_BACKUP: &str = "hero_mode on\nhero_player 1 steady   # an earlier backup\n";

    type Stamp = (Vec<u8>, std::time::SystemTime);

    /// Writes `heroes.cfg` (and `heroes.cfg.bak` when given) and returns their stamps.
    fn seed(dir: &TestDir, cfg: &str, bak: Option<&str>) -> (Stamp, Option<Stamp>) {
        fs::write(dir.cfg(), cfg).unwrap();
        if let Some(bak) = bak {
            fs::write(dir.bak(), bak).unwrap();
        }
        let stamps = (stamp(&dir.cfg()), bak.map(|_| stamp(&dir.bak())));
        let_mtime_tick();
        stamps
    }

    // W-1
    #[test]
    fn a_cr_only_file_is_invalid_at_every_entry_point_and_never_rewritten() {
        let invalid = HeroFileInvalid::LoneCarriageReturn;
        for bak in [None, Some(OLD_BACKUP)] {
            let dir = TestDir::new("cr_only");
            let (before, bak_before) = seed(&dir, CR_ONLY, bak);

            let snap = read_snapshot(&dir.cfg(), Lang::En).expect("snapshot");
            assert_eq!(snap.state, HeroFileState::Invalid(invalid.clone()), "read_snapshot, bak={bak:?}");
            for op in [
                set(77, HeroPresetKind::Showman, None),
                HeroFileOp::SetMode(HeroMode::On),
                HeroFileOp::SetMode(HeroMode::Off),
                HeroFileOp::Remove { uid: 5 },
            ] {
                assert_eq!(
                    run(&dir.cfg(), &op),
                    Err(HeroFileError::ExistingInvalid(invalid.clone())),
                    "apply_op {op:?}, bak={bak:?}"
                );
            }
            assert_eq!(
                replace_if_unchanged(&dir.cfg(), &snap.fingerprint, &roster(HeroMode::On, &[77]), Lang::En, LONG),
                Err(HeroFileError::ExistingInvalid(invalid.clone())),
                "replace_if_unchanged, bak={bak:?}"
            );

            assert_eq!(stamp(&dir.cfg()), before, "heroes.cfg was touched, bak={bak:?}");
            assert_eq!(bak.map(|_| stamp(&dir.bak())), bak_before, "heroes.cfg.bak was touched");
            let expected: &[&str] = match bak {
                Some(_) => &["heroes.cfg", "heroes.cfg.bak", "heroes.cfg.lock"],
                None => &["heroes.cfg", "heroes.cfg.lock"],
            };
            assert_eq!(dir.names(), expected, "no .tmp and no new .bak, bak={bak:?}");
        }
    }

    // W-1
    #[test]
    fn a_lone_carriage_return_anywhere_is_invalid_but_crlf_is_not() {
        for text in [
            // The CR hides player 6 inside the note of player 5.
            "hero_mode on\nhero_player 5 showman   # note\rhero_player 6 steady\n",
            "hero_mode on\r\nhero_player 5 showman\r",
            "hero_mode on\r\r\nhero_player 5 showman\r\r\n",
            "\r",
        ] {
            let dir = TestDir::new("lone_cr");
            let (before, _) = seed(&dir, text, None);
            let snap = read_snapshot(&dir.cfg(), Lang::En).expect("snapshot");
            assert_eq!(snap.state, HeroFileState::Invalid(HeroFileInvalid::LoneCarriageReturn), "{text:?}");
            assert_eq!(
                run(&dir.cfg(), &set(77, HeroPresetKind::Showman, None)),
                Err(HeroFileError::ExistingInvalid(HeroFileInvalid::LoneCarriageReturn)),
                "{text:?}"
            );
            assert_eq!(stamp(&dir.cfg()), before, "{text:?}");
            assert_eq!(dir.names(), ["heroes.cfg", "heroes.cfg.lock"], "{text:?}");
        }
        for text in [
            "hero_mode on\r\nhero_player 5 showman\r\n",
            "\u{feff}hero_mode on\r\nhero_player 5 showman",
            "\r\n",
        ] {
            let dir = TestDir::new("crlf_ok");
            fs::write(dir.cfg(), text).unwrap();
            let snap = read_snapshot(&dir.cfg(), Lang::En).expect("snapshot");
            assert!(matches!(snap.state, HeroFileState::Valid(_)), "{text:?}: {:?}", snap.state);
            let out = run(&dir.cfg(), &set(77, HeroPresetKind::Showman, None)).expect("CRLF file is editable");
            assert!(out.changed, "{text:?}");
        }
    }

    // W-1, W-6
    #[test]
    fn the_cr_only_and_changed_during_write_messages_exist_in_all_five_languages() {
        let lone_cr = || HeroFileError::ExistingInvalid(HeroFileInvalid::LoneCarriageReturn);
        assert_localized("lone_cr", |lang| lone_cr().message(lang));
        assert_localized("changed_during_write", |lang| HeroFileError::ChangedDuringWrite.message(lang));

        let en = |e: HeroFileError| e.message(Lang::En);
        let others = [
            en(HeroFileError::Busy),
            en(HeroFileError::Conflict),
            en(HeroFileError::ExistingInvalid(HeroFileInvalid::NotUtf8)),
        ];
        for new in [en(lone_cr()), en(HeroFileError::ChangedDuringWrite)] {
            assert!(!others.contains(&new), "shares its English text with another error: {new}");
            assert!(!new.contains("timed out"), "{new}");
        }
        assert_ne!(en(lone_cr()), en(HeroFileError::ChangedDuringWrite));
        assert!(en(lone_cr()).contains("left untouched"));
        assert!(en(HeroFileError::ChangedDuringWrite).contains("nothing was written"));
    }

    // W-2
    #[test]
    fn replace_if_unchanged_with_the_same_canonical_content_does_not_rewrite_a_handwritten_file() {
        for bak in [None, Some(OLD_BACKUP)] {
            let dir = TestDir::new("replace_noop");
            let (before, bak_before) = seed(&dir, HANDWRITTEN, bak);
            let snap = read_snapshot(&dir.cfg(), Lang::En).expect("snapshot");
            let HeroFileState::Valid(cfg) = snap.state.clone() else {
                panic!("expected Valid, got {:?}", snap.state);
            };

            // The user pressed Save without changing anything.
            let out = replace_if_unchanged(&dir.cfg(), &snap.fingerprint, &cfg, Lang::En, LONG).expect("no-op save");
            assert!(!out.changed && !out.created, "bak={bak:?}: {out:?}");
            assert_eq!(out.backup, HeroBackup::NotNeeded, "bak={bak:?}");
            assert_eq!(out.config, cfg);
            assert_eq!(stamp(&dir.cfg()), before, "a no-op save rewrote a hand-written file, bak={bak:?}");
            assert_eq!(bak.map(|_| stamp(&dir.bak())), bak_before);
            assert_eq!(dir.bak().exists(), bak.is_some(), "a no-op save created a .bak");
            assert!(!dir.tmp().exists());

            // The same answer apply_op gives for a no-op on the same file.
            let noop = run(&dir.cfg(), &HeroFileOp::SetMode(HeroMode::On)).expect("no-op");
            assert_eq!((noop.changed, noop.created, noop.backup), (out.changed, out.created, out.backup));
            assert_eq!(noop.config, out.config);

            // A real change still goes through, with the same fingerprint.
            let mut changed = cfg.clone();
            changed.mode = HeroMode::Observe;
            let out = replace_if_unchanged(&dir.cfg(), &snap.fingerprint, &changed, Lang::En, LONG).expect("save");
            assert!(out.changed);
            assert_eq!(out.config.mode, HeroMode::Observe);
        }
    }

    // W-3
    #[test]
    fn a_bak_that_already_holds_the_replaced_bytes_counts_as_backed_up() {
        // What a run leaves behind when it stops after its backup and before the rename.
        let dir = TestDir::new("bak_rerun");
        let (_, bak_before) = seed(&dir, HANDWRITTEN, Some(HANDWRITTEN));
        fs::write(dir.tmp(), "half-written by the interrupted run").unwrap();

        let out = run(&dir.cfg(), &set(5, HeroPresetKind::Showman, None)).expect("rerun");
        assert!(out.changed);
        assert_eq!(out.backup, HeroBackup::AlreadyBackedUp);
        assert_eq!(Some(stamp(&dir.bak())), bak_before, ".bak must not be rewritten");
        assert_eq!(dir.names(), ["heroes.cfg", "heroes.cfg.bak", "heroes.cfg.lock"]);

        // A .bak of the same length with other content is still "not backed up".
        let dir = TestDir::new("bak_other");
        let other = HANDWRITTEN.replace("the captain", "THE CAPTAIN");
        assert_eq!(other.len(), HANDWRITTEN.len());
        let (_, bak_before) = seed(&dir, HANDWRITTEN, Some(&other));
        let out = run(&dir.cfg(), &set(5, HeroPresetKind::Showman, None)).expect("rewrite");
        assert_eq!(out.backup, HeroBackup::KeptExisting);
        assert_eq!(Some(stamp(&dir.bak())), bak_before);
    }

    // W-3
    #[test]
    fn an_abandoned_write_keeps_a_bak_it_did_not_create() {
        let dir = TestDir::new("bak_not_ours");
        let path = dir.cfg();
        let (_, bak_before) = seed(&dir, HANDWRITTEN, Some(HANDWRITTEN));
        let cfg = HeroConfig::parse_strict(HANDWRITTEN).unwrap();
        let mut next = cfg.clone();
        next.players.push(HeroPlayerEntry::new(2, HeroPresetKind::Steady));

        let editor_text = "hero_mode observe\nhero_player 500 overload   # saved by an editor\n";
        let editor_saves = || fs::write(&path, editor_text).unwrap();
        let res = commit(
            &path,
            Some(Existing { bytes: HANDWRITTEN.as_bytes(), cfg: &cfg }),
            &next,
            Lang::En,
            &Deadline::after(LONG),
            HeroFileError::ChangedDuringWrite,
            &editor_saves,
        );
        assert_eq!(res, Err(HeroFileError::ChangedDuringWrite));
        assert_eq!(dir.names(), ["heroes.cfg", "heroes.cfg.bak"]);
        assert_eq!(Some(stamp(&dir.bak())), bak_before, "a backup this call did not make was removed");
    }

    // W-4
    #[test]
    fn a_canonical_file_that_differs_only_in_trailing_blank_space_gets_no_backup() {
        let canonical = HeroConfig {
            mode: HeroMode::On,
            players: vec![HeroPlayerEntry::new(5, HeroPresetKind::Showman)],
            ..HeroConfig::default()
        }
        .serialize();
        assert!(canonical.ends_with('\n') && !canonical.ends_with("\n\n"));
        let no_final_newline = canonical.trim_end_matches('\n').to_string();
        let extra_blank_line = format!("{canonical}\n");
        let blank_tail = format!("{canonical}\n  \n\t\n");
        let trailing_spaces = canonical.replace('\n', "  \t\n");
        let everything = format!("\u{feff}{}\r\n \r\n", trailing_spaces.trim_end().replace('\n', "\r\n"));
        for (label, text) in [
            ("no final newline", &no_final_newline),
            ("extra blank line", &extra_blank_line),
            ("blank tail", &blank_tail),
            ("trailing spaces", &trailing_spaces),
            ("bom + crlf + trailing spaces + blank tail", &everything),
        ] {
            let dir = TestDir::new("no_bak_tail");
            fs::write(dir.cfg(), text).unwrap();
            let out = run(&dir.cfg(), &set(6, HeroPresetKind::Steady, None)).expect(label);
            assert!(out.changed && !out.created, "{label}");
            assert_eq!(out.backup, HeroBackup::NotNeeded, "{label}");
            assert_eq!(dir.names(), ["heroes.cfg", "heroes.cfg.lock"], "{label}");
        }

        // One comment of the user's own is content: that file is backed up.
        let dir = TestDir::new("bak_tail_comment");
        let commented = format!("{canonical}\n# mine\n");
        fs::write(dir.cfg(), &commented).unwrap();
        let out = run(&dir.cfg(), &set(6, HeroPresetKind::Steady, None)).expect("commented");
        assert_eq!(out.backup, HeroBackup::Created);
        assert_eq!(fs::read_to_string(dir.bak()).unwrap(), commented);
    }

    // W-6, X-1
    #[test]
    fn apply_op_keeps_a_save_by_a_program_that_ignores_the_lock_and_does_not_retry() {
        let dir = TestDir::new("no_reapply");
        let path = dir.cfg();
        fs::write(&path, HANDWRITTEN).unwrap();

        // A text editor saves once: after our read inside the lock, before our rename.
        let editor_text = "hero_mode observe\n# edited by hand\nhero_player 500 overload   # saved by an editor\n";
        let checks = Cell::new(0u32);
        let editor_saves_once = || {
            if checks.get() == 0 {
                fs::write(&path, editor_text).unwrap();
            }
            checks.set(checks.get() + 1);
        };
        let started = Instant::now();
        let res = apply_op_observed(
            &path,
            &set(2, HeroPresetKind::Steady, None),
            HeroMode::On,
            Lang::En,
            LONG,
            &editor_saves_once,
        );
        let waited = started.elapsed();
        assert_eq!(res, Err(HeroFileError::ChangedDuringWrite));
        assert_eq!(checks.get(), 1, "the operation was tried again");
        assert!(waited < Duration::from_secs(5), "waited {waited:?} instead of giving up at once");
        assert_eq!(fs::read_to_string(&path).unwrap(), editor_text, "the editor's save was lost");
        assert_eq!(dir.names(), ["heroes.cfg", "heroes.cfg.lock"], "no .tmp and no .bak may be left");

        // The caller tries again: the operation goes on top of the editor's save, and the backup
        // is of the file that is really replaced.
        let out = run(&path, &set(2, HeroPresetKind::Steady, None)).expect("retry by the caller");
        assert!(out.changed && !out.created);
        assert_eq!(out.config.mode, HeroMode::Observe);
        let uids: Vec<u32> = out.config.players.iter().map(|p| p.uid).collect();
        assert_eq!(uids, [500, 2]);
        assert_eq!(out.backup, HeroBackup::Created);
        assert_eq!(fs::read_to_string(dir.bak()).unwrap(), editor_text);
    }

    /// A hand-written file: mode on, one player, comments (so rewriting it makes a backup).
    const ONE_HERO_WITH_COMMENTS: &str = "# my roster\nhero_mode on\nhero_player 77 steady   # captain\n";

    // X-1 (order A)
    #[test]
    fn apply_op_does_not_write_over_a_file_truncated_by_a_program_that_ignores_the_lock() {
        let dir = TestDir::new("truncated");
        let path = dir.cfg();
        fs::write(&path, ONE_HERO_WITH_COMMENTS).unwrap();

        // The other program truncates heroes.cfg before our rename and writes its content later.
        let checks = Cell::new(0u32);
        let truncates = || {
            checks.set(checks.get() + 1);
            fs::write(&path, b"").unwrap();
        };
        let res = apply_op_observed(
            &path,
            &set(2, HeroPresetKind::Showman, None),
            HeroMode::On,
            Lang::En,
            LONG,
            &truncates,
        );
        assert_eq!(res, Err(HeroFileError::ChangedDuringWrite));
        assert_eq!(checks.get(), 1, "the operation was tried again on the truncated file");
        assert_eq!(fs::read(&path).unwrap(), b"", "the tool wrote heroes.cfg");
        assert_eq!(dir.names(), ["heroes.cfg", "heroes.cfg.lock"], "no .tmp and no .bak may be left");

        // The other program finishes its save: its content is what the file holds.
        let late = "hero_mode observe\nhero_player 500 overload   # saved late\n";
        fs::write(&path, late).unwrap();
        assert_eq!(fs::read_to_string(&path).unwrap(), late);
    }

    // X-1 (order B)
    #[test]
    fn apply_op_does_not_create_a_file_deleted_by_a_program_that_ignores_the_lock() {
        let dir = TestDir::new("deleted");
        let path = dir.cfg();
        fs::write(&path, ONE_HERO_WITH_COMMENTS).unwrap();

        // The other program deletes heroes.cfg before our rename (it renames its own file in later).
        let checks = Cell::new(0u32);
        let deletes = || {
            checks.set(checks.get() + 1);
            if path.exists() {
                fs::remove_file(&path).unwrap();
            }
        };
        let res = apply_op_observed(
            &path,
            &set(2, HeroPresetKind::Showman, None),
            HeroMode::On,
            Lang::En,
            LONG,
            &deletes,
        );
        assert_eq!(res, Err(HeroFileError::ChangedDuringWrite));
        assert_eq!(checks.get(), 1, "the operation was tried again on the missing file");
        assert!(!path.exists(), "the tool created heroes.cfg");
        assert_eq!(dir.names(), ["heroes.cfg.lock"], "no .tmp and no .bak may be left");
    }

    // X-3
    #[test]
    fn leading_indentation_is_content_and_gets_a_backup() {
        let canonical = HeroConfig {
            mode: HeroMode::On,
            players: vec![HeroPlayerEntry::new(5, HeroPresetKind::Showman)],
            ..HeroConfig::default()
        }
        .serialize();
        let indented: String = canonical.lines().map(|line| format!("  {line}\n")).collect();
        assert_eq!(HeroConfig::parse_strict(&indented).unwrap().serialize(), canonical);

        let dir = TestDir::new("bak_indent");
        fs::write(dir.cfg(), &indented).unwrap();
        let out = run(&dir.cfg(), &set(6, HeroPresetKind::Steady, None)).expect("rewrite");
        assert!(out.changed && !out.created);
        assert_eq!(out.backup, HeroBackup::Created, "the indented file was not backed up");
        assert_eq!(fs::read_to_string(dir.bak()).unwrap(), indented);
    }

    // W-7
    #[test]
    fn replace_if_unchanged_reads_the_file_inside_the_lock() {
        const STALE_TMP: &str = "left by a crashed run";
        let dir = TestDir::new("replace_waits");
        let path = dir.cfg();
        fs::write(&path, HANDWRITTEN).unwrap();
        // Any temp write (for the backup or for the new content) would replace this file.
        fs::write(dir.tmp(), STALE_TMP).unwrap();
        let snap = read_snapshot(&path, Lang::En).expect("snapshot");

        let holder = HeroFileLock::acquire(&path, &Deadline::after(LONG)).expect("hold the lock");
        let waiter = {
            let (path, fingerprint) = (path.clone(), snap.fingerprint.clone());
            thread::spawn(move || {
                replace_if_unchanged(&path, &fingerprint, &roster(HeroMode::On, &[1]), Lang::En, LONG)
            })
        };
        thread::sleep(Duration::from_millis(250));
        assert!(!waiter.is_finished(), "the waiter did not wait for the lock");
        // The lock holder rewrites the file while the other call is waiting, then lets go.
        let holder_text = "hero_mode observe\nhero_player 500 overload   # written by the lock holder\n";
        fs::write(&path, holder_text).unwrap();
        drop(holder);

        assert_eq!(waiter.join().expect("waiter thread"), Err(HeroFileError::Conflict));
        assert_eq!(fs::read_to_string(&path).unwrap(), holder_text, "the lock holder's write was lost");
        assert_eq!(dir.names(), ["heroes.cfg", "heroes.cfg.lock", "heroes.cfg.tmp"], "no .bak");
        assert_eq!(fs::read_to_string(dir.tmp()).unwrap(), STALE_TMP, "a temp file was written");
    }

    #[test]
    fn error_messages_handle_english_singular_and_cross_language_terminology() {
        let one = HeroFileError::ExistingInvalid(HeroFileInvalid::Parse(vec![
            crate::HeroParseError {
                line: 2,
                message: "bad".into(),
            },
        ]));
        let one_en = one.message(Lang::En);
        assert!(one_en.contains("has 1 error;") && one_en.contains("Fix it first:"), "{one_en}");

        let two = HeroFileError::ExistingInvalid(HeroFileInvalid::Parse(vec![
            crate::HeroParseError { line: 2, message: "a".into() },
            crate::HeroParseError { line: 3, message: "b".into() },
        ]));
        let two_en = two.message(Lang::En);
        assert!(two_en.contains("has 2 errors;") && two_en.contains("Fix them first:"), "{two_en}");

        assert!(HeroFileError::Conflict.message(Lang::ZhTw).contains("重新讀取"));
        assert!(HeroFileError::Conflict.message(Lang::ZhCn).contains("重新读取"));

        let io_err = HeroFileError::Io(HeroFileIoError {
            step: HeroFileIoStep::Backup,
            kind: std::io::ErrorKind::PermissionDenied,
            os_code: Some(5),
        });
        assert!(io_err.message(Lang::ZhCn).contains("无法写入备份文件"));
        assert!(!io_err.message(Lang::Ja).contains("). "));
        assert!(io_err.message(Lang::Ja).contains("）。"));

        let mut dup = HeroConfig::default();
        dup.players.push(crate::HeroPlayerEntry::new(0, crate::HeroPresetKind::Showman));
        dup.players.push(crate::HeroPlayerEntry::new(0, crate::HeroPresetKind::Showman));
        let rej = HeroFileError::Rejected(dup.validate_lang(Lang::En).errors).message(Lang::En);
        assert!(!rej.contains(".;"), "{rej}");
        assert!(rej.contains("; "), "{rej}");
    }
}
