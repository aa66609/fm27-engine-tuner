//! Throttled `mtime`-based hot-reload configuration store for `levers.cfg`.

use std::fs;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use std::sync::{Arc, RwLock};
use std::time::{Duration, Instant, SystemTime};

use fm27_tuner_core::{BuiltinPreset, HeroConfig, HeroMode, LeverConfig, MatchScope};

use crate::logger::{self, Logger};

/// Default minimum interval between filesystem `mtime` checks (1000 ms).
pub const DEFAULT_RELOAD_INTERVAL: Duration = Duration::from_millis(1000);

/// Summary returned when an initial `levers.cfg` loads cleanly.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LoadSummary {
    pub active_channels: usize,
    pub active_rules: usize,
    pub scope: MatchScope,
}

struct HotState {
    cfg_path: PathBuf,
    last_mtime: Option<SystemTime>,
    last_len: Option<u64>,
    last_check: Instant,
    active: Arc<LeverConfig>,
}

/// Thread-safe holder for the active `LeverConfig` with throttled `mtime` hot-reload.
pub struct HotConfig {
    state: RwLock<HotState>,
    check_interval: Duration,
}

impl HotConfig {
    /// Loads and strictly parses the initial `levers.cfg` from `cfg_path`.
    ///
    /// - Missing (`NotFound`) or syntactically valid 0-rule (`VanillaOff` / empty / comments-only)
    ///   files start cleanly in **Mod Off (vanilla passthrough)** mode (for `levers.cfg`; Hero
    ///   Mode follows the sibling `heroes.cfg`) so `vtable[20]` still
    ///   installs and hot-reloads seamlessly when rules are deployed later in the same session.
    /// - Fails (`Err`) on syntax/validation errors or non-`NotFound` I/O errors.
    pub fn load_initial(cfg_path: PathBuf) -> Result<(Self, LoadSummary), String> {
        Self::load_initial_with_interval(cfg_path, DEFAULT_RELOAD_INTERVAL)
    }

    pub fn load_initial_with_interval(
        cfg_path: PathBuf,
        check_interval: Duration,
    ) -> Result<(Self, LoadSummary), String> {
        let (last_mtime, last_len, cfg) = match fs::metadata(&cfg_path) {
            Ok(meta) => {
                let mtime = meta.modified().ok();
                let len = Some(meta.len());
                let text = fs::read_to_string(&cfg_path)
                    .map_err(|e| format!("cannot read levers.cfg at {}: {e}", cfg_path.display()))?;
                let parsed = parse_strict_allow_empty(&text)?;
                (mtime, len, parsed)
            }
            Err(e) if e.kind() == ErrorKind::NotFound => (
                None,
                None,
                LeverConfig::from_preset(BuiltinPreset::VanillaOff),
            ),
            Err(e) => {
                return Err(format!(
                    "cannot access levers.cfg at {}: {e}",
                    cfg_path.display()
                ));
            }
        };

        let summary = LoadSummary {
            active_channels: cfg.active_channel_count(),
            active_rules: cfg.active_rule_count(),
            scope: cfg.scope,
        };

        let hot = Self {
            state: RwLock::new(HotState {
                cfg_path,
                last_mtime,
                last_len,
                last_check: Instant::now(),
                active: Arc::new(cfg),
            }),
            check_interval,
        };
        Ok((hot, summary))
    }

    /// Returns the currently active `LeverConfig`, performing a throttled `mtime` hot-reload check
    /// at most once per `check_interval` (default `1000ms`).
    pub fn get_active(&self) -> Arc<LeverConfig> {
        self.get_active_inner(None)
    }

    /// Same as `get_active`, routing reload log lines to `custom_logger` (used by unit tests).
    pub fn get_active_with_logger(&self, custom_logger: &Logger) -> Arc<LeverConfig> {
        self.get_active_inner(Some(custom_logger))
    }

    fn get_active_inner(&self, custom_logger: Option<&Logger>) -> Arc<LeverConfig> {
        // Fast path: shared read lock with zero filesystem I/O while within throttle window.
        {
            let guard = self.state.read().unwrap_or_else(|e| e.into_inner());
            if guard.last_check.elapsed() < self.check_interval {
                return Arc::clone(&guard.active);
            }
        }

        // Slow path: acquire write lock, re-check elapsed time, then inspect mtime/len.
        let mut guard = self.state.write().unwrap_or_else(|e| e.into_inner());
        if guard.last_check.elapsed() < self.check_interval {
            return Arc::clone(&guard.active);
        }
        guard.last_check = Instant::now();

        let meta = match fs::metadata(&guard.cfg_path) {
            Ok(m) => m,
            Err(e) if e.kind() == ErrorKind::NotFound => {
                // Deleting levers.cfg explicitly turns the mod off (vanilla passthrough).
                let had_file = guard.last_mtime.is_some()
                    || guard.last_len.is_some()
                    || !guard.active.is_empty()
                    || guard.active.scope != MatchScope::All;
                if had_file {
                    guard.last_mtime = None;
                    guard.last_len = None;
                    guard.active = Arc::new(LeverConfig::from_preset(BuiltinPreset::VanillaOff));
                    emit_info(
                        custom_logger,
                        &format!(
                            "Hot-reload detected deleted {} — switched to Mod Off (vanilla passthrough) (levers.cfg only: Hero Mode follows heroes.cfg)",
                            guard.cfg_path.display()
                        ),
                    );
                }
                return Arc::clone(&guard.active);
            }
            Err(e) => {
                // Transient non-NotFound I/O error: keep previous valid config intact.
                emit_warn(
                    custom_logger,
                    &format!(
                        "Hot-reload could not stat {} (keeping previous config): {e}",
                        guard.cfg_path.display()
                    ),
                );
                return Arc::clone(&guard.active);
            }
        };

        let new_mtime = meta.modified().ok();
        let new_len = Some(meta.len());
        if new_mtime == guard.last_mtime && new_len == guard.last_len {
            return Arc::clone(&guard.active);
        }

        let text = match fs::read_to_string(&guard.cfg_path) {
            Ok(t) => t,
            Err(e) => {
                // Keep old mtime/len so transient write locks retry on the next check interval.
                emit_warn(
                    custom_logger,
                    &format!(
                        "Hot-reload could not read {} (keeping previous config): {e}",
                        guard.cfg_path.display()
                    ),
                );
                return Arc::clone(&guard.active);
            }
        };

        // Record observed file version so broken files don't spam warnings every second until edited.
        guard.last_mtime = new_mtime;
        guard.last_len = new_len;

        match parse_strict_allow_empty(&text) {
            Ok(new_cfg) => {
                let channels = new_cfg.active_channel_count();
                let rules = new_cfg.active_rule_count();
                let sf_suffix = if new_cfg.star_flair.is_enabled() {
                    format!(" | star_flair={}", new_cfg.star_flair.mode.as_str())
                } else {
                    String::new()
                };
                let scope = new_cfg.scope;
                guard.active = Arc::new(new_cfg);
                if rules == 0 {
                    emit_info(
                        custom_logger,
                        &format!(
                            "Hot-reloaded levers.cfg — Mod Off (0 active rules, vanilla passthrough) [scope={}] (levers.cfg only: Hero Mode follows heroes.cfg)",
                            scope.as_str()
                        ),
                    );
                } else {
                    emit_info(
                        custom_logger,
                        &format!(
                            "Hot-reloaded levers.cfg ({channels} channels, {rules} rules){sf_suffix} [scope={}]",
                            scope.as_str()
                        ),
                    );
                }
            }
            Err(reason) => {
                emit_warn(
                    custom_logger,
                    &format!(
                        "Hot-reload ignored invalid levers.cfg (keeping previous config): {reason}"
                    ),
                );
            }
        }

        Arc::clone(&guard.active)
    }

    pub fn cfg_path(&self) -> PathBuf {
        let guard = self.state.read().unwrap_or_else(|e| e.into_inner());
        guard.cfg_path.clone()
    }
}

pub fn parse_strict_allow_empty(text: &str) -> Result<LeverConfig, String> {
    LeverConfig::parse_strict(text).map_err(|errs| {
        if errs.len() == 1 {
            format!("parse error: {}", errs[0])
        } else {
            format!("{} parse errors (first: {})", errs.len(), errs[0])
        }
    })
}

/// Summary returned when loading sibling `heroes.cfg` at startup.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct HeroLoadSummary {
    pub file_present: bool,
    pub mode: HeroMode,
    pub player_count: usize,
    pub had_parse_error: bool,
}

struct HotHeroState {
    hero_path: PathBuf,
    last_mtime: Option<SystemTime>,
    last_len: Option<u64>,
    last_check: Instant,
    active: Arc<HeroConfig>,
}

/// Independent thread-safe `mtime` hot-reload holder for sibling `heroes.cfg`.
///
/// Never blocks or invalidates `levers.cfg`:
/// - Missing `heroes.cfg` cleanly resolves to [`HeroMode::Off`].
/// - Syntax errors log a warning and fall back to [`HeroMode::Off`] (initial load)
///   or preserve the previous valid [`HeroConfig`] (hot-reload).
pub struct HotHeroConfig {
    state: RwLock<HotHeroState>,
    check_interval: Duration,
}

impl HotHeroConfig {
    /// Derives sibling `heroes.cfg` in the exact same directory as `levers.cfg`.
    pub fn sibling_path_for(levers_cfg_path: &Path) -> PathBuf {
        levers_cfg_path.with_file_name("heroes.cfg")
    }

    pub fn load_for_levers_path(levers_cfg_path: &Path) -> (Self, HeroLoadSummary) {
        Self::load_initial_with_interval(
            Self::sibling_path_for(levers_cfg_path),
            DEFAULT_RELOAD_INTERVAL,
            None,
        )
    }

    pub fn load_initial_with_interval(
        hero_path: PathBuf,
        check_interval: Duration,
        custom_logger: Option<&Logger>,
    ) -> (Self, HeroLoadSummary) {
        let mut had_parse_error = false;
        let (file_present, last_mtime, last_len, cfg) = match fs::metadata(&hero_path) {
            Ok(meta) => {
                let mtime = meta.modified().ok();
                let len = Some(meta.len());
                match fs::read_to_string(&hero_path) {
                    Ok(text) => match parse_hero_strict(&text) {
                        Ok(parsed) => (true, mtime, len, parsed),
                        Err(reason) => {
                            had_parse_error = true;
                            emit_warn(
                                custom_logger,
                                &format!(
                                    "Ignored invalid heroes.cfg at {} (Hero Mode disabled; levers.cfg unaffected): {reason}",
                                    hero_path.display()
                                ),
                            );
                            (true, mtime, len, HeroConfig::default())
                        }
                    },
                    Err(e) => {
                        had_parse_error = true;
                        emit_warn(
                            custom_logger,
                            &format!(
                                "Could not read heroes.cfg at {} (Hero Mode disabled): {e}",
                                hero_path.display()
                            ),
                        );
                        (true, None, None, HeroConfig::default())
                    }
                }
            }
            Err(e) if e.kind() == ErrorKind::NotFound => (false, None, None, HeroConfig::default()),
            Err(e) => {
                had_parse_error = true;
                emit_warn(
                    custom_logger,
                    &format!(
                        "Could not stat heroes.cfg at {} (Hero Mode disabled): {e}",
                        hero_path.display()
                    ),
                );
                (false, None, None, HeroConfig::default())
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
            }),
            check_interval,
        };
        (hot, summary)
    }

    pub fn get_active(&self) -> Arc<HeroConfig> {
        self.get_active_inner(None)
    }

    pub fn get_active_with_logger(&self, custom_logger: &Logger) -> Arc<HeroConfig> {
        self.get_active_inner(Some(custom_logger))
    }

    fn get_active_inner(&self, custom_logger: Option<&Logger>) -> Arc<HeroConfig> {
        {
            let guard = self.state.read().unwrap_or_else(|e| e.into_inner());
            if guard.last_check.elapsed() < self.check_interval {
                return Arc::clone(&guard.active);
            }
        }

        let mut guard = self.state.write().unwrap_or_else(|e| e.into_inner());
        if guard.last_check.elapsed() < self.check_interval {
            return Arc::clone(&guard.active);
        }
        guard.last_check = Instant::now();

        let meta = match fs::metadata(&guard.hero_path) {
            Ok(m) => m,
            Err(e) if e.kind() == ErrorKind::NotFound => {
                let had_file = guard.last_mtime.is_some()
                    || guard.last_len.is_some()
                    || guard.active.mode.is_active();
                if had_file {
                    guard.last_mtime = None;
                    guard.last_len = None;
                    guard.active = Arc::new(HeroConfig::default());
                    emit_info(
                        custom_logger,
                        &format!(
                            "Hot-reload detected deleted {} — Hero Mode switched to off (restoring active heroes)",
                            guard.hero_path.display()
                        ),
                    );
                }
                return Arc::clone(&guard.active);
            }
            Err(e) => {
                emit_warn(
                    custom_logger,
                    &format!(
                        "Hot-reload could not stat {} (keeping previous Hero config): {e}",
                        guard.hero_path.display()
                    ),
                );
                return Arc::clone(&guard.active);
            }
        };

        let new_mtime = meta.modified().ok();
        let new_len = Some(meta.len());
        if new_mtime == guard.last_mtime && new_len == guard.last_len {
            return Arc::clone(&guard.active);
        }

        let text = match fs::read_to_string(&guard.hero_path) {
            Ok(t) => t,
            Err(e) => {
                emit_warn(
                    custom_logger,
                    &format!(
                        "Hot-reload could not read {} (keeping previous Hero config): {e}",
                        guard.hero_path.display()
                    ),
                );
                return Arc::clone(&guard.active);
            }
        };

        guard.last_mtime = new_mtime;
        guard.last_len = new_len;

        match parse_hero_strict(&text) {
            Ok(new_cfg) => {
                let mode_str = new_cfg.mode.as_str();
                let count = new_cfg.players.len();
                guard.active = Arc::new(new_cfg);
                emit_info(
                    custom_logger,
                    &format!("Hot-reloaded heroes.cfg (mode={mode_str}, players={count})"),
                );
            }
            Err(reason) => {
                emit_warn(
                    custom_logger,
                    &format!(
                        "Hot-reload ignored invalid heroes.cfg (keeping previous Hero config): {reason}"
                    ),
                );
            }
        }

        Arc::clone(&guard.active)
    }

    pub fn hero_path(&self) -> PathBuf {
        let guard = self.state.read().unwrap_or_else(|e| e.into_inner());
        guard.hero_path.clone()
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

fn emit_info(custom_logger: Option<&Logger>, msg: &str) {
    if let Some(l) = custom_logger {
        l.info(msg);
    } else {
        logger::info(msg);
    }
}

fn emit_warn(custom_logger: Option<&Logger>, msg: &str) {
    if let Some(l) = custom_logger {
        l.warn(msg);
    } else {
        logger::warn(msg);
    }
}

#[cfg(test)]
pub(crate) fn write_file_and_bump_mtime(path: &std::path::Path, content: &str) {
    // Sleep slightly past Windows coarse 15.6ms filetime granularity so mtime reliably advances.
    std::thread::sleep(Duration::from_millis(35));
    fs::write(path, content).expect("failed to write test levers.cfg");
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicU64, Ordering};

    static TEST_COUNTER: AtomicU64 = AtomicU64::new(0);

    fn unique_temp_dir(label: &str) -> PathBuf {
        let id = TEST_COUNTER.fetch_add(1, Ordering::Relaxed);
        let dir = std::env::temp_dir().join(format!(
            "fm27_hook_hotreload_{}_{}_{}",
            std::process::id(),
            id,
            label
        ));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).expect("create temp dir");
        dir
    }

    #[test]
    fn hot_reload_updates_on_mtime_change_and_preserves_on_invalid_or_empty() {
        let dir = unique_temp_dir("mtime_cycle");
        let cfg_path = dir.join("levers.cfg");
        let log_path = dir.join("FM27EngineTuner.log");

        let test_log = Logger::new();
        test_log.init(&log_path).expect("init test logger");

        // 1. Initial valid config: Passing (#22) -> 2.0x - 60.0 [-30, 127]
        fs::write(&cfg_path, "remap 22 2.0 -60.0 -30 127\n").expect("write v1");
        let (hot, summary) =
            HotConfig::load_initial_with_interval(cfg_path.clone(), Duration::from_millis(10))
                .expect("initial load should succeed");
        assert_eq!(summary.active_channels, 1);
        assert_eq!(summary.active_rules, 1);

        let c1 = hot.get_active_with_logger(&test_log);
        assert_eq!(c1.channel(22).remap.unwrap().a, 2.0);

        // 2. Write valid updated config: Passing (#22) -> 2.5x - 90.0 [-55, 127], plus Finishing (#17)
        write_file_and_bump_mtime(
            &cfg_path,
            "remap 22 2.5 -90.0 -55 127\nremap 17 2.25 -75.0 -55 127\n",
        );
        std::thread::sleep(Duration::from_millis(20));

        let c2 = hot.get_active_with_logger(&test_log);
        assert_eq!(c2.active_channel_count(), 2);
        assert_eq!(c2.active_rule_count(), 2);
        assert_eq!(c2.channel(22).remap.unwrap().a, 2.5);
        assert_eq!(c2.channel(17).remap.unwrap().a, 2.25);

        // 3. Write syntactically invalid config (locked position slot #0 + unknown directive) -> preserve c2!
        write_file_and_bump_mtime(&cfg_path, "remap 0 2.0 -60.0 1 100\nbad_directive 123\n");
        std::thread::sleep(Duration::from_millis(20));

        let c3 = hot.get_active_with_logger(&test_log);
        assert_eq!(c3.active_channel_count(), 2);
        assert_eq!(c3.channel(22).remap.unwrap().a, 2.5);

        // 4. Write empty / comments-only VanillaOff config (0 active rules) -> switches cleanly to Mod Off!
        write_file_and_bump_mtime(
            &cfg_path,
            &LeverConfig::from_preset(BuiltinPreset::VanillaOff).serialize(),
        );
        std::thread::sleep(Duration::from_millis(20));

        let c4 = hot.get_active_with_logger(&test_log);
        assert_eq!(c4.active_channel_count(), 0);
        assert_eq!(c4.active_rule_count(), 0);
        let mut probe = [60u8; 69];
        assert!(!c4.apply_in_place(&mut probe));

        // 5. Re-enable active config -> hot-reloads back to active!
        write_file_and_bump_mtime(&cfg_path, "remap 22 2.25 -75.0 -55 127\n");
        std::thread::sleep(Duration::from_millis(20));
        let c5 = hot.get_active_with_logger(&test_log);
        assert_eq!(c5.active_channel_count(), 1);
        assert_eq!(c5.channel(22).remap.unwrap().a, 2.25);

        // 6. Delete levers.cfg -> switches cleanly to Mod Off (vanilla passthrough)!
        fs::remove_file(&cfg_path).expect("delete cfg");
        std::thread::sleep(Duration::from_millis(20));
        let c6 = hot.get_active_with_logger(&test_log);
        assert_eq!(c6.active_channel_count(), 0);
        assert_eq!(c6.active_rule_count(), 0);

        // 7. Recreate levers.cfg -> activates again in the same session!
        write_file_and_bump_mtime(&cfg_path, "remap 53 0.85 9.0 1 100\n");
        std::thread::sleep(Duration::from_millis(20));
        let c7 = hot.get_active_with_logger(&test_log);
        assert_eq!(c7.active_channel_count(), 1);
        assert_eq!(c7.channel(53).remap.unwrap().a, 0.85);

        // Verify log file recorded hot-reload INFO, Mod Off INFO, deleted INFO, and invalid WARN
        let log_txt = fs::read_to_string(&log_path).expect("read test log");
        assert!(
            log_txt.contains("Hot-reloaded levers.cfg (2 channels, 2 rules)"),
            "expected hot-reload info in log, got:\n{log_txt}"
        );
        assert!(
            log_txt.contains("[WARN] Hot-reload ignored invalid levers.cfg"),
            "expected invalid reload warning in log, got:\n{log_txt}"
        );
        assert!(
            log_txt.contains("Mod Off (0 active rules, vanilla passthrough)"),
            "expected Mod Off info in log, got:\n{log_txt}"
        );
        assert!(
            log_txt.contains("switched to Mod Off (vanilla passthrough)"),
            "expected deleted Mod Off info in log, got:\n{log_txt}"
        );

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn unicode_cjk_path_loads_config_and_writes_utf8_log() {
        let dir = unique_temp_dir("足球經理測試_日本語_한국어");
        let cfg_path = dir.join("設定_levers.cfg");
        let log_path = dir.join("日誌_FM27EngineTuner.log");

        let test_log = Logger::new();
        test_log.init(&log_path).expect("init CJK log path");
        test_log.info("UTF-8 路徑初始化成功 / 日本語 / 한국어");

        fs::write(
            &cfg_path,
            "# 測試中文設定檔\nremap 22 2.25 -75.0 -55 127\n",
        )
        .expect("write CJK cfg");

        let (hot, summary) = HotConfig::load_initial(cfg_path.clone()).expect("load CJK cfg");
        assert_eq!(summary.active_channels, 1);
        assert_eq!(summary.active_rules, 1);
        assert_eq!(hot.cfg_path(), cfg_path);
        assert_eq!(hot.get_active_with_logger(&test_log).channel(22).remap.unwrap().a, 2.25);

        let log_txt = fs::read_to_string(&log_path).expect("read CJK log");
        assert!(log_txt.contains("UTF-8 路徑初始化成功 / 日本語 / 한국어"));

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn initial_load_allows_missing_or_vanilla_off_and_rejects_syntax_errors() {
        let dir = unique_temp_dir("startup_modes");
        let missing = dir.join("does_not_exist.cfg");
        let (hot_missing, sum_missing) =
            HotConfig::load_initial_with_interval(missing.clone(), Duration::from_millis(10))
                .expect("missing levers.cfg should start cleanly in Mod Off passthrough");
        assert_eq!(sum_missing.active_channels, 0);
        assert_eq!(sum_missing.active_rules, 0);

        // Creating levers.cfg later activates hot-reload seamlessly without restart!
        write_file_and_bump_mtime(&missing, "remap 22 2.25 -75.0 -55 127\n");
        std::thread::sleep(Duration::from_millis(20));
        let activated = hot_missing.get_active();
        assert_eq!(activated.active_channel_count(), 1);
        assert_eq!(activated.channel(22).remap.unwrap().a, 2.25);

        let empty = dir.join("empty.cfg");
        fs::write(&empty, "# comments only (VanillaOff)\n\n").expect("write empty");
        let (_, sum_empty) = HotConfig::load_initial(empty).expect("0-rule file should load as Mod Off");
        assert_eq!(sum_empty.active_rules, 0);

        let invalid = dir.join("invalid.cfg");
        fs::write(&invalid, "remap 0 2.0 -60.0 1 100\n").expect("write invalid");
        let err = HotConfig::load_initial(invalid)
            .err()
            .expect("syntax/range error must fail initial load");
        assert!(err.contains("parse error"), "unexpected error: {err}");

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn hot_hero_config_handles_missing_valid_invalid_and_delete_independently() {
        let dir = unique_temp_dir("hero_hotreload");
        let levers_path = dir.join("levers.cfg");
        let hero_path = HotHeroConfig::sibling_path_for(&levers_path);
        let log_path = dir.join("FM27EngineTuner.log");

        let test_log = Logger::new();
        test_log.init(&log_path).expect("init hero log");

        // 1. Missing heroes.cfg starts cleanly in Off mode
        let (hot, sum) = HotHeroConfig::load_initial_with_interval(
            hero_path.clone(),
            Duration::from_millis(10),
            Some(&test_log),
        );
        assert!(!sum.file_present);
        assert_eq!(sum.mode, HeroMode::Off);
        assert_eq!(sum.player_count, 0);
        assert!(!sum.had_parse_error);

        // 2. Creating valid heroes.cfg hot-reloads cleanly
        write_file_and_bump_mtime(
            &hero_path,
            "hero_mode on\nhero_player 2000123456 showman archetype=samba\n",
        );
        std::thread::sleep(Duration::from_millis(20));
        let c1 = hot.get_active_with_logger(&test_log);
        assert_eq!(c1.mode, HeroMode::On);
        assert_eq!(c1.players.len(), 1);
        assert_eq!(c1.players[0].uid, 2000123456);

        // 3. Invalid edit preserves previous valid HeroConfig and logs WARN
        write_file_and_bump_mtime(&hero_path, "hero_mode on\nhero_player 0 overload\n");
        std::thread::sleep(Duration::from_millis(20));
        let c2 = hot.get_active_with_logger(&test_log);
        assert_eq!(c2.mode, HeroMode::On);
        assert_eq!(c2.players.len(), 1);

        // 4. Deleting heroes.cfg reverts cleanly to HeroMode::Off
        fs::remove_file(&hero_path).expect("remove heroes.cfg");
        std::thread::sleep(Duration::from_millis(20));
        let c3 = hot.get_active_with_logger(&test_log);
        assert_eq!(c3.mode, HeroMode::Off);
        assert!(c3.players.is_empty());

        let log_txt = fs::read_to_string(&log_path).expect("read hero log");
        assert!(log_txt.contains("Hot-reloaded heroes.cfg (mode=on, players=1)"));
        assert!(log_txt.contains("Hot-reload ignored invalid heroes.cfg"));
        assert!(log_txt.contains("Hero Mode switched to off"));

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn hot_reload_switches_match_scope_and_rejects_invalid_scope() {
        let dir = unique_temp_dir("scope_cycle");
        let cfg_path = dir.join("levers.cfg");
        let log_path = dir.join("FM27EngineTuner.log");

        let test_log = Logger::new();
        test_log.init(&log_path).expect("init test logger");

        fs::write(&cfg_path, "scope watched_only\nremap 22 2.0 -60.0 -30 127\n")
            .expect("write initial watched_only cfg");
        let (hot, summary) =
            HotConfig::load_initial_with_interval(cfg_path.clone(), Duration::from_millis(10))
                .expect("initial load with watched_only should succeed");
        assert_eq!(summary.scope, MatchScope::WatchedOnly);
        assert_eq!(hot.get_active_with_logger(&test_log).scope, MatchScope::WatchedOnly);

        write_file_and_bump_mtime(&cfg_path, "scope all\nremap 22 2.0 -60.0 -30 127\n");
        std::thread::sleep(Duration::from_millis(20));
        assert_eq!(hot.get_active_with_logger(&test_log).scope, MatchScope::All);

        write_file_and_bump_mtime(&cfg_path, "scope bogus\nremap 22 2.0 -60.0 -30 127\n");
        std::thread::sleep(Duration::from_millis(20));
        assert_eq!(
            hot.get_active_with_logger(&test_log).scope,
            MatchScope::All,
            "invalid scope directive must preserve previous active config"
        );

        write_file_and_bump_mtime(&cfg_path, "scope watched_only\nremap 22 2.0 -60.0 -30 127\n");
        std::thread::sleep(Duration::from_millis(20));
        assert_eq!(
            hot.get_active_with_logger(&test_log).scope,
            MatchScope::WatchedOnly
        );

        let log_txt = fs::read_to_string(&log_path).expect("read scope log");
        assert!(log_txt.contains("[scope=all]"), "log:\n{log_txt}");
        assert!(log_txt.contains("[scope=watched_only]"), "log:\n{log_txt}");
        assert!(
            log_txt.contains("[WARN] Hot-reload ignored invalid levers.cfg"),
            "log:\n{log_txt}"
        );

        let _ = fs::remove_dir_all(&dir);
    }
}
