//! Log settings: how much is written, how many days are kept and where.
//!
//! Behaviour: docs/BEHAVIOUR.md § Logs. Stored in the `[log]` table of
//! `settings.toml`.

use serde::{Deserialize, Serialize};

/// Inclusive range for [`LogSettings::keep_days`].
pub const KEEP_DAYS_RANGE: std::ops::RangeInclusive<u16> = 1..=365;

/// How much the app writes to its log.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum LogLevel {
    /// Errors only.
    Error,
    /// Errors and warnings.
    Warn,
    /// What the app does, plus warnings and errors.
    #[default]
    Info,
    /// Also CloudShot's debug details (other libraries stay at info).
    Debug,
}

impl LogLevel {
    /// Every level, least verbose first.
    pub const ALL: [Self; 4] = [Self::Error, Self::Warn, Self::Info, Self::Debug];

    /// Name in the settings file.
    pub const fn name(self) -> &'static str {
        match self {
            Self::Error => "error",
            Self::Warn => "warn",
            Self::Info => "info",
            Self::Debug => "debug",
        }
    }

    /// Parses [`Self::name`], ignoring case.
    pub fn from_name(name: &str) -> Option<Self> {
        Self::ALL
            .into_iter()
            .find(|l| l.name().eq_ignore_ascii_case(name.trim()))
    }

    /// The `tracing` filter directive. Debug is limited to CloudShot's
    /// own code: the toolkit libraries log every frame at debug level.
    pub const fn directive(self) -> &'static str {
        match self {
            Self::Error => "error",
            Self::Warn => "warn",
            Self::Info => "info",
            Self::Debug => "info,cloudshot=debug",
        }
    }
}

/// Log settings.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LogSettings {
    /// How much is written.
    pub level: LogLevel,
    /// Days of log files kept, today included, within [`KEEP_DAYS_RANGE`].
    pub keep_days: u16,
    /// Log folder; empty means the default folder of the OS.
    pub folder: String,
}

impl Default for LogSettings {
    fn default() -> Self {
        Self {
            level: LogLevel::Info,
            keep_days: 7,
            folder: String::new(),
        }
    }
}

/// The `[log]` table.
#[derive(Debug, Serialize, Deserialize)]
#[serde(default)]
pub(super) struct LogFile {
    /// `error`, `warn`, `info` or `debug`.
    level: String,
    keep_days: i64,
    folder: String,
}

impl Default for LogFile {
    fn default() -> Self {
        (&LogSettings::default()).into()
    }
}

impl From<&LogSettings> for LogFile {
    fn from(s: &LogSettings) -> Self {
        Self {
            level: s.level.name().to_string(),
            keep_days: i64::from(s.keep_days),
            folder: s.folder.clone(),
        }
    }
}

impl From<LogFile> for LogSettings {
    /// Lenient like the other cosmetic values: an unknown level means the
    /// default and the days are clamped, so a typo here does not cost the
    /// user every other setting.
    fn from(f: LogFile) -> Self {
        let (min, max) = (*KEEP_DAYS_RANGE.start(), *KEEP_DAYS_RANGE.end());
        Self {
            level: LogLevel::from_name(&f.level).unwrap_or_default(),
            keep_days: u16::try_from(f.keep_days.clamp(i64::from(min), i64::from(max)))
                .unwrap_or(max),
            folder: f.folder.trim().to_string(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn defaults_are_info_for_seven_days_in_the_os_folder() {
        let s = LogSettings::default();
        assert_eq!(s.level, LogLevel::Info);
        assert_eq!(s.keep_days, 7);
        assert!(s.folder.is_empty());
    }

    #[test]
    fn file_values_are_read_leniently() {
        let f = LogFile {
            level: " DEBUG ".into(),
            keep_days: 0,
            folder: " /tmp/logs ".into(),
        };
        let s = LogSettings::from(f);
        assert_eq!(
            s,
            LogSettings {
                level: LogLevel::Debug,
                keep_days: 1,
                folder: "/tmp/logs".into()
            }
        );
        let f = LogFile {
            level: "loud".into(),
            keep_days: 99_999,
            folder: String::new(),
        };
        let s = LogSettings::from(f);
        assert_eq!((s.level, s.keep_days), (LogLevel::Info, 365));
    }

    #[test]
    fn debug_stays_on_cloudshot_code() {
        assert_eq!(LogLevel::Info.directive(), "info");
        assert_eq!(LogLevel::Debug.directive(), "info,cloudshot=debug");
        for level in LogLevel::ALL {
            assert_eq!(LogLevel::from_name(level.name()), Some(level));
        }
    }
}
