//! Log files: their names, how long they are kept, and reading and
//! filtering their lines for the log viewer.
//!
//! Behaviour: docs/BEHAVIOUR.md § Logs. A line is the `tracing` text
//! format without colours:
//! `2026-12-07T08:10:09.015857Z  INFO cloudshot::app: CloudShot started`.
//! Times and file days are UTC; the binary converts them for display.

/// Start of every log file name.
pub const FILE_PREFIX: &str = "cloudshot";
/// End of every log file name.
pub const FILE_SUFFIX: &str = "log";

/// How serious a line is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Level {
    /// Something failed.
    Error,
    /// Something went wrong but the app carried on.
    Warn,
    /// What the app did.
    Info,
    /// Details for developers.
    Debug,
    /// Even more details.
    Trace,
}

impl Level {
    /// Every level, most serious first.
    pub const ALL: [Self; 5] = [
        Self::Error,
        Self::Warn,
        Self::Info,
        Self::Debug,
        Self::Trace,
    ];

    /// The tag in the file (`ERROR`, ` WARN`… without padding).
    pub const fn tag(self) -> &'static str {
        match self {
            Self::Error => "ERROR",
            Self::Warn => "WARN",
            Self::Info => "INFO",
            Self::Debug => "DEBUG",
            Self::Trace => "TRACE",
        }
    }

    /// Parses [`Self::tag`].
    pub fn from_tag(tag: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|l| l.tag() == tag)
    }
}

/// A calendar day.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Day {
    /// Year, e.g. 2026.
    pub year: i32,
    /// Month, 1–12.
    pub month: u32,
    /// Day of the month, 1–31.
    pub day: u32,
}

impl Day {
    /// Parses `YYYY-MM-DD`.
    pub fn parse(text: &str) -> Option<Self> {
        let mut parts = text.split('-');
        let year = number(parts.next()?, 4)?;
        let month = number(parts.next()?, 2)?;
        let day = number(parts.next()?, 2)?;
        if parts.next().is_some() || !(1..=12).contains(&month) || !(1..=31).contains(&day) {
            return None;
        }
        Some(Self {
            year: i32::try_from(year).ok()?,
            month,
            day,
        })
    }

    /// Days since 1970-01-01 (proleptic Gregorian calendar).
    pub fn number(self) -> i64 {
        // Howard Hinnant's days_from_civil: years start in March, so the
        // leap day is the last day of the year.
        let year = i64::from(self.year) - i64::from(self.month <= 2);
        let era = year.div_euclid(400);
        let year_of_era = year - era * 400;
        let month = i64::from(self.month);
        let day_of_year =
            (153 * (month + if month > 2 { -3 } else { 9 }) + 2) / 5 + i64::from(self.day) - 1;
        let day_of_era = year_of_era * 365 + year_of_era / 4 - year_of_era / 100 + day_of_year;
        era * 146_097 + day_of_era - 719_468
    }
}

impl std::fmt::Display for Day {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{:04}-{:02}-{:02}", self.year, self.month, self.day)
    }
}

/// When a line was written, in UTC.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct Timestamp {
    /// The day.
    pub day: Day,
    /// Hour, 0–23.
    pub hour: u32,
    /// Minute, 0–59.
    pub minute: u32,
    /// Second, 0–60.
    pub second: u32,
    /// Microseconds, 0–999 999.
    pub micros: u32,
}

impl Timestamp {
    /// Parses `YYYY-MM-DDTHH:MM:SS[.ffffff]Z`.
    pub fn parse(text: &str) -> Option<Self> {
        let text = text.strip_suffix('Z')?;
        let (day, time) = text.split_once('T')?;
        let (time, fraction) = time.split_once('.').unwrap_or((time, ""));
        let mut parts = time.split(':');
        let hour = number(parts.next()?, 2)?;
        let minute = number(parts.next()?, 2)?;
        let second = number(parts.next()?, 2)?;
        if parts.next().is_some() || hour > 23 || minute > 59 || second > 60 {
            return None;
        }
        let micros = if fraction.is_empty() {
            0
        } else {
            // Nanoseconds or milliseconds become microseconds.
            let digits: String = fraction.chars().chain("000000".chars()).take(6).collect();
            number(&digits, 6)?
        };
        Some(Self {
            day: Day::parse(day)?,
            hour,
            minute,
            second,
            micros,
        })
    }
}

/// Parses exactly `width` ASCII digits.
fn number(text: &str, width: usize) -> Option<u32> {
    if text.len() != width || !text.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    text.parse().ok()
}

/// One log entry: a line, plus the lines that follow it without a
/// timestamp (a message with line breaks).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Entry {
    /// When it was written.
    pub time: Timestamp,
    /// How serious it is.
    pub level: Level,
    /// Everything after the level: `target: message fields`.
    pub text: String,
}

/// Parses one line; `None` when it does not start a new entry.
pub fn parse_line(line: &str) -> Option<Entry> {
    let (stamp, rest) = line.split_once(' ')?;
    let time = Timestamp::parse(stamp)?;
    let rest = rest.trim_start();
    let (tag, text) = rest.split_once(' ').unwrap_or((rest, ""));
    Some(Entry {
        time,
        level: Level::from_tag(tag)?,
        text: text.to_string(),
    })
}

/// Adds the lines of `text` to `entries`. A line that starts no entry
/// belongs to the previous one; before any entry it is dropped.
pub fn push_lines(entries: &mut Vec<Entry>, text: &str) {
    for line in text.lines() {
        let line = line.strip_suffix('\r').unwrap_or(line);
        match parse_line(line) {
            Some(entry) => entries.push(entry),
            None => {
                if let Some(last) = entries.last_mut() {
                    last.text.push('\n');
                    last.text.push_str(line);
                }
            }
        }
    }
}

/// The name of the file for `day`: `cloudshot.2026-12-07.log`.
pub fn file_name(day: Day) -> String {
    format!("{FILE_PREFIX}.{day}.{FILE_SUFFIX}")
}

/// The day of a log file name; `None` for any other file.
pub fn file_day(name: &str) -> Option<Day> {
    let day = name
        .strip_prefix(FILE_PREFIX)?
        .strip_prefix('.')?
        .strip_suffix(FILE_SUFFIX)?
        .strip_suffix('.')?;
    Day::parse(day)
}

/// Whether the file of `day` is older than `keep_days` days counting
/// `today` as the first one: with 7, today and the 6 days before stay.
pub fn is_expired(day: Day, today: Day, keep_days: u16) -> bool {
    today.number() - day.number() >= i64::from(keep_days.max(1))
}

/// Which levels the viewer shows. Debug also covers trace lines.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LevelFilter {
    /// Show errors.
    pub error: bool,
    /// Show warnings.
    pub warn: bool,
    /// Show information lines.
    pub info: bool,
    /// Show debug and trace lines.
    pub debug: bool,
}

impl Default for LevelFilter {
    fn default() -> Self {
        Self {
            error: true,
            warn: true,
            info: true,
            debug: true,
        }
    }
}

impl LevelFilter {
    /// Whether lines of `level` are shown.
    pub fn shows(&self, level: Level) -> bool {
        match level {
            Level::Error => self.error,
            Level::Warn => self.warn,
            Level::Info => self.info,
            Level::Debug | Level::Trace => self.debug,
        }
    }
}

/// What the log viewer shows.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Filter {
    levels: LevelFilter,
    /// Lower-case search text, trimmed.
    query: String,
    day: Option<Day>,
}

impl Filter {
    /// Shows `levels` on `day` (any day when `None`) whose text contains
    /// `query`, ignoring case.
    pub fn new(levels: LevelFilter, query: &str, day: Option<Day>) -> Self {
        Self {
            levels,
            query: query.trim().to_lowercase(),
            day,
        }
    }

    /// Whether a line matches. `day` is the day it is shown in and
    /// `lowercase_text` the whole line as shown, in lower case.
    pub fn matches(&self, level: Level, day: Day, lowercase_text: &str) -> bool {
        self.levels.shows(level)
            && self.day.is_none_or(|d| d == day)
            && lowercase_text.contains(&self.query)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn day(year: i32, month: u32, day: u32) -> Day {
        Day { year, month, day }
    }

    #[test]
    fn a_log_line_is_parsed_into_time_level_and_text() {
        let e = parse_line(
            "2026-12-07T08:10:09.015857Z  INFO cloudshot::app: CloudShot started lang=\"es\"",
        )
        .unwrap();
        assert_eq!(e.level, Level::Info);
        assert_eq!(e.text, "cloudshot::app: CloudShot started lang=\"es\"");
        assert_eq!(e.time.day, day(2026, 12, 7));
        assert_eq!(
            (e.time.hour, e.time.minute, e.time.second, e.time.micros),
            (8, 10, 9, 15_857)
        );
        let e = parse_line("2026-12-07T08:10:09Z ERROR x: boom").unwrap();
        assert_eq!((e.level, e.time.micros), (Level::Error, 0));
        let e = parse_line("2026-12-07T08:10:09.123456789Z DEBUG x: y").unwrap();
        assert_eq!(e.time.micros, 123_456);
    }

    #[test]
    fn lines_that_are_not_log_lines_start_no_entry() {
        for line in [
            "",
            "hello world",
            "2026-12-07 INFO x",
            "2026-13-07T08:10:09Z  INFO x: y",
            "2026-12-07T25:10:09Z  INFO x: y",
            "2026-12-07T08:10:09Z  LOUD x: y",
        ] {
            assert_eq!(parse_line(line), None, "{line}");
        }
    }

    #[test]
    fn continuation_lines_join_the_previous_entry() {
        let mut entries = Vec::new();
        push_lines(
            &mut entries,
            "orphan\n2026-12-07T08:10:09Z  WARN a: one\r\nsecond line\n",
        );
        push_lines(
            &mut entries,
            "third line\n2026-12-07T08:10:10Z  INFO b: two\n",
        );
        assert_eq!(entries.len(), 2);
        assert_eq!(entries[0].text, "a: one\nsecond line\nthird line");
        assert_eq!(entries[1].text, "b: two");
    }

    #[test]
    fn file_names_carry_the_day() {
        assert_eq!(file_name(day(2026, 1, 5)), "cloudshot.2026-01-05.log");
        assert_eq!(file_day("cloudshot.2026-12-07.log"), Some(day(2026, 12, 7)));
        for other in [
            "cloudshot.log",
            "cloudshot.2026-12-07.txt",
            "other.2026-12-07.log",
            "cloudshot.2026-12-7.log",
        ] {
            assert_eq!(file_day(other), None, "{other}");
        }
    }

    #[test]
    fn day_numbers_count_days_across_months_and_leap_years() {
        assert_eq!(day(1970, 1, 1).number(), 0);
        assert_eq!(day(2000, 3, 1).number() - day(2000, 2, 28).number(), 2);
        assert_eq!(day(2100, 3, 1).number() - day(2100, 2, 28).number(), 1);
        assert_eq!(day(2027, 1, 1).number() - day(2026, 12, 31).number(), 1);
        assert_eq!(day(2026, 12, 7).number(), 20_794);
    }

    #[test]
    fn files_older_than_the_kept_days_expire() {
        let today = day(2026, 12, 7);
        assert!(!is_expired(today, today, 7));
        assert!(!is_expired(day(2026, 12, 1), today, 7));
        assert!(is_expired(day(2026, 11, 30), today, 7));
        assert!(is_expired(day(2026, 12, 6), today, 1));
        // Zero is treated as one: today's file is never removed.
        assert!(!is_expired(today, today, 0));
        // A file from the future (clock change) is kept.
        assert!(!is_expired(day(2026, 12, 9), today, 1));
    }

    #[test]
    fn the_filter_checks_level_day_and_text() {
        let today = day(2026, 12, 7);
        let all = Filter::new(LevelFilter::default(), "", None);
        assert!(all.matches(Level::Trace, today, "anything"));

        let levels = LevelFilter {
            debug: false,
            ..LevelFilter::default()
        };
        let f = Filter::new(levels, "  Pin ", Some(today));
        assert!(f.matches(Level::Info, today, "cloudshot::pin: pin opened"));
        assert!(!f.matches(Level::Info, today, "cloudshot::app: captured"));
        assert!(!f.matches(Level::Debug, today, "pin level"));
        assert!(!f.matches(Level::Trace, today, "pin level"));
        assert!(!f.matches(Level::Info, day(2026, 12, 6), "pin opened"));
    }

    #[test]
    fn level_tags_roundtrip() {
        for level in Level::ALL {
            assert_eq!(Level::from_tag(level.tag()), Some(level));
        }
        assert_eq!(Level::from_tag("info"), None);
    }
}
