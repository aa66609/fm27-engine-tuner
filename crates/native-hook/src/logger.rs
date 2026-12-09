//! Thread-safe UTF-8 file logger with UTC timestamps and immediate flush.

use std::fs::{File, OpenOptions};
use std::io::Write;
use std::path::Path;
use std::sync::Mutex;
use std::time::{SystemTime, UNIX_EPOCH};

/// Reusable synchronized file logger supporting arbitrary Unicode paths.
pub struct Logger {
    file: Mutex<Option<File>>,
}

impl Logger {
    pub const fn new() -> Self {
        Self {
            file: Mutex::new(None),
        }
    }

    /// Opens (or creates) `log_path` in UTF-8 append mode and stores the file handle.
    pub fn init(&self, log_path: &Path) -> Result<(), String> {
        if let Some(parent) = log_path.parent() {
            if !parent.as_os_str().is_empty() {
                std::fs::create_dir_all(parent).map_err(|e| {
                    format!(
                        "failed to create log parent directory {}: {e}",
                        parent.display()
                    )
                })?;
            }
        }

        let f = OpenOptions::new()
            .create(true)
            .append(true)
            .open(log_path)
            .map_err(|e| format!("failed to open log file {}: {e}", log_path.display()))?;

        let mut guard = self.file.lock().unwrap_or_else(|e| e.into_inner());
        *guard = Some(f);
        Ok(())
    }

    pub fn log(&self, level: &str, msg: &str) {
        let mut guard = self.file.lock().unwrap_or_else(|e| e.into_inner());
        let Some(ref mut f) = *guard else {
            return;
        };
        let ts = format_utc_timestamp(SystemTime::now());
        let _ = writeln!(f, "[{ts}] [{level}] {msg}");
        let _ = f.flush();
    }

    pub fn info(&self, msg: &str) {
        self.log("INFO", msg);
    }

    pub fn warn(&self, msg: &str) {
        self.log("WARN", msg);
    }

    pub fn error(&self, msg: &str) {
        self.log("ERROR", msg);
    }
}

static GLOBAL_LOGGER: Logger = Logger::new();

pub fn init(log_path: &Path) -> Result<(), String> {
    GLOBAL_LOGGER.init(log_path)
}

pub fn info(msg: &str) {
    GLOBAL_LOGGER.info(msg);
}

pub fn warn(msg: &str) {
    GLOBAL_LOGGER.warn(msg);
}

pub fn error(msg: &str) {
    GLOBAL_LOGGER.error(msg);
}

/// Formats `SystemTime` as `YYYY-MM-DD HH:MM:SS.mmm UTC` using pure integer calendar math.
pub fn format_utc_timestamp(now: SystemTime) -> String {
    let dur = now.duration_since(UNIX_EPOCH).unwrap_or_default();
    let total_secs = dur.as_secs();
    let millis = dur.subsec_millis();

    let days = (total_secs / 86_400) as i64;
    let rem = total_secs % 86_400;
    let hour = rem / 3_600;
    let minute = (rem % 3_600) / 60;
    let second = rem % 60;

    // Howard Hinnant's civil-from-days algorithm (days since 1970-01-01).
    let z = days + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = (z - era * 146_097) as u64;
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365;
    let y = (yoe as i64) + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = y + i64::from(month <= 2);

    format!("{year:04}-{month:02}-{day:02} {hour:02}:{minute:02}:{second:02}.{millis:03}")
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    #[test]
    fn utc_timestamp_epoch_and_known_date() {
        assert_eq!(format_utc_timestamp(UNIX_EPOCH), "1970-01-01 00:00:00.000");
        // 2026-03-01 12:34:56.789 UTC = 1_772_368_496.789s
        let t = UNIX_EPOCH + Duration::new(1_772_368_496, 789_000_000);
        assert_eq!(format_utc_timestamp(t), "2026-03-01 12:34:56.789");
    }
}
