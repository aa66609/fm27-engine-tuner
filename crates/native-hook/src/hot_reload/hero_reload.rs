use std::cell::RefCell;
use std::fs;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, RwLock};
use std::time::{Duration, Instant, SystemTime};

use fm27_tuner_core::{HeroConfig, HeroFileState, HeroMode, Lang, hero_file};

use crate::hot_reload::slot::with_tls_slot;
use crate::logger::{self, Logger};

thread_local! {
    static TLS_HERO_SLOT: RefCell<Option<(usize, u64, Arc<HeroConfig>)>> = const { RefCell::new(None) };
}

const DEFAULT_HERO_RELOAD_INTERVAL: Duration = Duration::from_millis(1000);

/// Summary returned when loading sibling `heroes.cfg` at startup.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct HeroLoadSummary {
    pub file_present: bool,
    pub mode: HeroMode,
    pub player_count: usize,
    pub had_parse_error: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HotHeroStatus {
    pub hero_path: PathBuf,
    pub mode: HeroMode,
    pub player_count: usize,
    pub stale_invalid: bool,
}

struct HotHeroState {
    hero_path: PathBuf,
    last_mtime: Option<SystemTime>,
    last_len: Option<u64>,
    last_check: Instant,
    active: Arc<HeroConfig>,
    stale_invalid: bool,
}

/// Independent thread-safe `mtime` hot-reload holder for sibling `heroes.cfg`.
pub struct HotHeroConfig {
    state: RwLock<HotHeroState>,
    reload_lock: Mutex<()>,
    check_interval: Duration,
    generation: AtomicU64,
    background_polled: AtomicBool,
}

impl HotHeroConfig {
    /// Derives sibling `heroes.cfg` in the exact same directory as `levers.cfg`.
    pub fn sibling_path_for(levers_cfg_path: &Path) -> PathBuf {
        levers_cfg_path.with_file_name("heroes.cfg")
    }

    pub fn load_for_levers_path(levers_cfg_path: &Path) -> (Self, HeroLoadSummary) {
        Self::load_initial_with_interval(
            Self::sibling_path_for(levers_cfg_path),
            DEFAULT_HERO_RELOAD_INTERVAL,
            None,
        )
    }

    pub fn load_initial_with_interval(
        hero_path: PathBuf,
        check_interval: Duration,
        custom_logger: Option<&Logger>,
    ) -> (Self, HeroLoadSummary) {
        let pre = stat_entry(&hero_path);
        let mut had_parse_error = false;
        let (file_present, last_mtime, last_len, cfg) = match hero_file::read_snapshot(&hero_path, Lang::En) {
            Ok(snap) => {
                let (m, l) = stable_stat(pre, stat_entry(&hero_path));
                match snap.state {
                    HeroFileState::Missing => (false, None, None, HeroConfig::default()),
                    HeroFileState::Valid(parsed) => (true, m, l, parsed),
                    HeroFileState::Invalid(inv) => {
                        had_parse_error = true;
                        emit_warn(custom_logger, &format!(
                            "Ignored invalid heroes.cfg at {} (Hero Mode disabled; levers.cfg unaffected): {}",
                            hero_path.display(), inv.message(Lang::En)
                        ));
                        (true, m, l, HeroConfig::default())
                    }
                }
            }
            Err(e) => {
                had_parse_error = true;
                emit_warn(custom_logger, &format!(
                    "Could not read heroes.cfg at {} (Hero Mode disabled): {}",
                    hero_path.display(), e.message(Lang::En)
                ));
                (pre.is_present(), None, None, HeroConfig::default())
            }
        };

        let summary = HeroLoadSummary {
            file_present,
            mode: cfg.mode,
            player_count: cfg.players.len(),
            had_parse_error,
        };

        let hot = Self {
            state: RwLock::new(HotHeroState {
                hero_path,
                last_mtime,
                last_len,
                last_check: Instant::now(),
                active: Arc::new(cfg),
                stale_invalid: had_parse_error,
            }),
            reload_lock: Mutex::new(()),
            check_interval,
            generation: AtomicU64::new(1),
            background_polled: AtomicBool::new(false),
        };
        (hot, summary)
    }

    #[inline]
    pub fn generation(&self) -> u64 {
        self.generation.load(Ordering::Acquire)
    }

    pub fn set_background_polled(&self, enabled: bool) {
        self.background_polled.store(enabled, Ordering::Release);
    }

    #[inline]
    pub fn is_background_polled(&self) -> bool {
        self.background_polled.load(Ordering::Acquire)
    }

    pub fn poll_background(&self) {
        let _ = self.poll_now(None);
    }

    fn read_active_arc(&self) -> Arc<HeroConfig> {
        let guard = self.state.read().unwrap_or_else(|e| e.into_inner());
        Arc::clone(&guard.active)
    }

    fn read_active_with_gen(&self) -> (u64, Arc<HeroConfig>) {
        let guard = self.state.read().unwrap_or_else(|e| e.into_inner());
        (self.generation.load(Ordering::Acquire), Arc::clone(&guard.active))
    }

    pub fn with_active_fast<R>(&self, f: impl FnOnce(u64, &Arc<HeroConfig>) -> R) -> R {
        if !self.is_background_polled() {
            let _ = self.get_active();
            let (ver, active) = self.read_active_with_gen();
            return f(ver, &active);
        }
        let owner = self as *const Self as usize;
        let ver = self.generation();
        with_tls_slot(&TLS_HERO_SLOT, owner, ver, || self.read_active_arc(), f)
    }

    pub fn get_active(&self) -> Arc<HeroConfig> {
        self.get_active_inner(None)
    }

    pub fn get_active_with_logger(&self, custom_logger: &Logger) -> Arc<HeroConfig> {
        self.get_active_inner(Some(custom_logger))
    }

    fn get_active_inner(&self, custom_logger: Option<&Logger>) -> Arc<HeroConfig> {
        if self.is_background_polled() && custom_logger.is_none() {
            return self.read_active_arc();
        }
        {
            let guard = self.state.read().unwrap_or_else(|e| e.into_inner());
            if guard.last_check.elapsed() < self.check_interval {
                return Arc::clone(&guard.active);
            }
        }
        self.poll_now(custom_logger)
    }

    fn poll_now(&self, custom_logger: Option<&Logger>) -> Arc<HeroConfig> {
        let _reload_guard = self.reload_lock.lock().unwrap_or_else(|e| e.into_inner());
        let (hero_path, prev_mtime, prev_len) = {
            let guard = self.state.read().unwrap_or_else(|e| e.into_inner());
            if !self.is_background_polled() && guard.last_check.elapsed() < self.check_interval {
                return Arc::clone(&guard.active);
            }
            (guard.hero_path.clone(), guard.last_mtime, guard.last_len)
        };

        let pre = stat_entry(&hero_path);
        match pre {
            StatEntry::Missing => {
                let mut guard = self.state.write().unwrap_or_else(|e| e.into_inner());
                guard.last_check = Instant::now();
                let had_file = guard.last_mtime.is_some()
                    || guard.last_len.is_some()
                    || guard.active.mode.is_active()
                    || !guard.active.players.is_empty()
                    || guard.stale_invalid;
                if had_file {
                    guard.last_mtime = None;
                    guard.last_len = None;
                    guard.active = Arc::new(HeroConfig::default());
                    guard.stale_invalid = false;
                    self.generation.fetch_add(1, Ordering::Release);
                    let active = Arc::clone(&guard.active);
                    drop(guard);
                    emit_info(custom_logger, &format!(
                        "Hot-reload detected deleted {} — Hero Mode switched to off (restoring active heroes)",
                        hero_path.display()
                    ));
                    return active;
                }
                return Arc::clone(&guard.active);
            }
            StatEntry::Err(ref msg) => {
                let mut guard = self.state.write().unwrap_or_else(|e| e.into_inner());
                guard.last_check = Instant::now();
                guard.last_mtime = None;
                guard.last_len = None;
                guard.stale_invalid = true;
                let active = Arc::clone(&guard.active);
                drop(guard);
                emit_warn(custom_logger, &format!(
                    "Hot-reload could not stat {} (keeping previous Hero config): {msg}",
                    hero_path.display()
                ));
                return active;
            }
            StatEntry::Present(mtime, len) => {
                if prev_mtime.is_some() && mtime == prev_mtime && Some(len) == prev_len {
                    let mut guard = self.state.write().unwrap_or_else(|e| e.into_inner());
                    guard.last_check = Instant::now();
                    return Arc::clone(&guard.active);
                }
            }
        }

        let snap = hero_file::read_snapshot(&hero_path, Lang::En);
        let post = stat_entry(&hero_path);
        let (stable_mtime, stable_len) = stable_stat(pre, post);
        self.apply_snapshot(&hero_path, snap, stable_mtime, stable_len, custom_logger, false)
    }

    pub fn hero_path(&self) -> PathBuf {
        let guard = self.state.read().unwrap_or_else(|e| e.into_inner());
        guard.hero_path.clone()
    }

    pub fn status(&self) -> HotHeroStatus {
        let guard = self.state.read().unwrap_or_else(|e| e.into_inner());
        HotHeroStatus {
            hero_path: guard.hero_path.clone(),
            mode: guard.active.mode,
            player_count: guard.active.players.len(),
            stale_invalid: guard.stale_invalid,
        }
    }

    pub fn force_reload_now(&self) -> Result<(), String> {
        let _reload_guard = self.reload_lock.lock().unwrap_or_else(|e| e.into_inner());
        let hero_path = self.hero_path();
        let pre = stat_entry(&hero_path);
        let snap = hero_file::read_snapshot(&hero_path, Lang::En);
        let post = stat_entry(&hero_path);
        let (stable_mtime, stable_len) = stable_stat(pre, post);
        let res = match &snap {
            Ok(s) => match &s.state {
                HeroFileState::Missing | HeroFileState::Valid(_) => Ok(()),
                HeroFileState::Invalid(inv) => Err(inv.message(Lang::En)),
            },
            Err(e) => Err(e.message(Lang::En)),
        };
        let _ = self.apply_snapshot(&hero_path, snap, stable_mtime, stable_len, None, true);
        res
    }

    fn apply_snapshot(
        &self,
        hero_path: &Path,
        snap: Result<fm27_tuner_core::HeroFileSnapshot, fm27_tuner_core::HeroFileError>,
        mtime: Option<SystemTime>,
        len: Option<u64>,
        custom_logger: Option<&Logger>,
        is_panel: bool,
    ) -> Arc<HeroConfig> {
        let mut guard = self.state.write().unwrap_or_else(|e| e.into_inner());
        guard.last_check = Instant::now();
        match snap {
            Ok(s) => match s.state {
                HeroFileState::Missing => {
                    guard.last_mtime = None;
                    guard.last_len = None;
                    guard.active = Arc::new(HeroConfig::default());
                    guard.stale_invalid = false;
                    self.generation.fetch_add(1, Ordering::Release);
                    Arc::clone(&guard.active)
                }
                HeroFileState::Valid(cfg) => {
                    guard.last_mtime = mtime;
                    guard.last_len = len;
                    let mode_str = cfg.mode.as_str();
                    let count = cfg.players.len();
                    guard.active = Arc::new(cfg);
                    guard.stale_invalid = false;
                    self.generation.fetch_add(1, Ordering::Release);
                    let active = Arc::clone(&guard.active);
                    drop(guard);
                    let prefix = if is_panel { "Panel reloaded" } else { "Hot-reloaded" };
                    emit_info(custom_logger, &format!("{prefix} heroes.cfg (mode={mode_str}, players={count})"));
                    active
                }
                HeroFileState::Invalid(inv) => {
                    guard.last_mtime = mtime;
                    guard.last_len = len;
                    guard.stale_invalid = true;
                    let active = Arc::clone(&guard.active);
                    drop(guard);
                    let msg = inv.message(Lang::En);
                    let prefix = if is_panel { "Panel reload" } else { "Hot-reload" };
                    emit_warn(custom_logger, &format!("{prefix} ignored invalid heroes.cfg (keeping previous Hero config): {msg}"));
                    active
                }
            },
            Err(e) => {
                guard.last_mtime = None;
                guard.last_len = None;
                guard.stale_invalid = true;
                let active = Arc::clone(&guard.active);
                drop(guard);
                let msg = e.message(Lang::En);
                emit_warn(custom_logger, &format!("Hot-reload could not read {} (keeping previous Hero config): {msg}", hero_path.display()));
                active
            }
        }
    }
}

pub fn parse_hero_strict(text: &str) -> Result<HeroConfig, String> {
    HeroConfig::parse_strict(text).map_err(|errs| {
        if errs.len() == 1 {
            format!("parse error: {}", errs[0])
        } else {
            format!("{} parse errors (first: {})", errs.len(), errs[0])
        }
    })
}

enum StatEntry {
    Missing,
    Present(Option<SystemTime>, u64),
    Err(String),
}

impl StatEntry {
    fn is_present(&self) -> bool {
        matches!(self, Self::Present(_, _))
    }
}

fn stat_entry(path: &Path) -> StatEntry {
    match fs::metadata(path) {
        Ok(meta) => StatEntry::Present(meta.modified().ok(), meta.len()),
        Err(e) if e.kind() == ErrorKind::NotFound => StatEntry::Missing,
        Err(e) => StatEntry::Err(e.to_string()),
    }
}

fn stable_stat(pre: StatEntry, post: StatEntry) -> (Option<SystemTime>, Option<u64>) {
    match (pre, post) {
        (StatEntry::Present(m1, l1), StatEntry::Present(m2, l2)) if m1 == m2 && l1 == l2 => {
            (m1, Some(l1))
        }
        _ => (None, None),
    }
}

fn emit_info(custom_logger: Option<&Logger>, msg: &str) {
    if let Some(l) = custom_logger { l.info(msg); } else { logger::info(msg); }
}

fn emit_warn(custom_logger: Option<&Logger>, msg: &str) {
    if let Some(l) = custom_logger { l.warn(msg); } else { logger::warn(msg); }
}
