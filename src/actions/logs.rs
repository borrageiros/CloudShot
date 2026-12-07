//! Log files on disk: removing expired days, deleting them on request and
//! reading them for the log viewer.
//!
//! Behaviour: docs/BEHAVIOUR.md § Logs. Names, days and line parsing are
//! in `cloudshot::model::log`; this module only does the file I/O. Called
//! from worker threads only.

use std::collections::BTreeMap;
use std::fs::{self, File, OpenOptions};
use std::io::{self, Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};

use chrono::Datelike;
use cloudshot::model::log::{self, Day, Entry};

/// Today in UTC: the log files are named after the UTC day.
pub(crate) fn today_utc() -> Day {
    let now = chrono::Utc::now().date_naive();
    Day {
        year: now.year(),
        month: now.month(),
        day: now.day(),
    }
}

/// The log files in `dir`, oldest first. A missing folder has none.
pub(crate) fn files(dir: &Path) -> io::Result<Vec<(Day, PathBuf)>> {
    let read = match fs::read_dir(dir) {
        Ok(r) => r,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(e) => return Err(e),
    };
    let mut out: Vec<(Day, PathBuf)> = read
        .filter_map(Result::ok)
        .filter_map(|e| {
            let day = log::file_day(e.file_name().to_str()?)?;
            Some((day, e.path()))
        })
        .collect();
    out.sort();
    Ok(out)
}

/// Removes the files older than `keep_days`. Returns how many went.
pub(crate) fn prune(dir: &Path, keep_days: u16) -> usize {
    let today = today_utc();
    let Ok(files) = files(dir) else { return 0 };
    let mut removed = 0;
    for (day, path) in files {
        if !log::is_expired(day, today, keep_days) {
            continue;
        }
        match fs::remove_file(&path) {
            Ok(()) => removed += 1,
            Err(e) => {
                tracing::warn!(path = %path.display(), error = %e, "cannot remove an old log")
            }
        }
    }
    removed
}

/// Deletes every log file in `dir`. Today's file is emptied instead: the
/// running app keeps it open and goes on appending to it.
pub(crate) fn delete_all(dir: &Path) -> io::Result<usize> {
    let today = today_utc();
    let mut done = 0;
    for (day, path) in files(dir)? {
        if day >= today {
            OpenOptions::new().write(true).open(&path)?.set_len(0)?;
        } else {
            fs::remove_file(&path)?;
        }
        done += 1;
    }
    Ok(done)
}

/// One file as last read.
struct Cached {
    /// Bytes parsed so far (whole lines only).
    read: u64,
    entries: Vec<Entry>,
}

/// Reads the log files of a folder for the viewer, keeping what it read:
/// a refresh only parses what was appended since.
#[derive(Default)]
pub(crate) struct Reader {
    dir: PathBuf,
    files: BTreeMap<(Day, PathBuf), Cached>,
}

impl Reader {
    /// Brings the entries up to date with `dir`. Returns whether anything
    /// changed.
    pub(crate) fn refresh(&mut self, dir: &Path) -> io::Result<bool> {
        let mut changed = false;
        if self.dir != dir {
            self.dir = dir.to_path_buf();
            self.files.clear();
            changed = true;
        }
        let present = files(dir)?;
        let before = self.files.len();
        self.files.retain(|key, _| present.contains(key));
        changed |= self.files.len() != before;
        for key in present {
            let cached = self.files.entry(key.clone()).or_insert_with(|| Cached {
                read: 0,
                entries: Vec::new(),
            });
            changed |= read_more(&key.1, cached)?;
        }
        Ok(changed)
    }

    /// Every entry, oldest first.
    pub(crate) fn entries(&self) -> impl Iterator<Item = &Entry> {
        self.files.values().flat_map(|c| c.entries.iter())
    }

    /// How many entries there are.
    pub(crate) fn len(&self) -> usize {
        self.files.values().map(|c| c.entries.len()).sum()
    }
}

/// Parses the whole lines appended to `path` since the last read. A file
/// that shrank (emptied by "Delete logs") is read again from the start.
fn read_more(path: &Path, cached: &mut Cached) -> io::Result<bool> {
    let mut file = match File::open(path) {
        Ok(f) => f,
        // Removed between listing and reading: the next refresh drops it.
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(false),
        Err(e) => return Err(e),
    };
    let len = file.metadata()?.len();
    let mut changed = false;
    if len < cached.read {
        cached.read = 0;
        cached.entries.clear();
        changed = true;
    }
    if len == cached.read {
        return Ok(changed);
    }
    file.seek(SeekFrom::Start(cached.read))?;
    let mut bytes = Vec::new();
    file.take(len - cached.read).read_to_end(&mut bytes)?;
    // A line still being written is left for the next refresh.
    let Some(end) = bytes.iter().rposition(|&b| b == b'\n') else {
        return Ok(changed);
    };
    log::push_lines(
        &mut cached.entries,
        &String::from_utf8_lossy(&bytes[..=end]),
    );
    cached.read += end as u64 + 1;
    Ok(true)
}

#[cfg(test)]
mod tests {
    use std::io::Write;

    use super::*;

    fn temp_dir(name: &str) -> PathBuf {
        let dir =
            std::env::temp_dir().join(format!("cloudshot-test-logs-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn day_before(today: Day, days: i64) -> Day {
        let date = chrono::NaiveDate::from_ymd_opt(today.year, today.month, today.day).unwrap()
            - chrono::Duration::days(days);
        Day {
            year: date.year(),
            month: date.month(),
            day: date.day(),
        }
    }

    fn write_log(dir: &Path, day: Day, text: &str) -> PathBuf {
        let path = dir.join(log::file_name(day));
        fs::write(&path, text).unwrap();
        path
    }

    #[test]
    fn prune_removes_only_expired_log_files() {
        let dir = temp_dir("prune");
        let today = today_utc();
        let kept = write_log(&dir, day_before(today, 6), "");
        let old = write_log(&dir, day_before(today, 7), "");
        let other = dir.join("notes.txt");
        fs::write(&other, "").unwrap();
        assert_eq!(prune(&dir, 7), 1);
        assert!(kept.exists() && other.exists() && !old.exists());
        assert_eq!(prune(&dir.join("missing"), 7), 0);
        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn delete_all_removes_old_files_and_empties_today() {
        let dir = temp_dir("delete");
        let today = today_utc();
        let current = write_log(&dir, today, "2026-12-07T08:10:09Z  INFO a: b\n");
        let old = write_log(&dir, day_before(today, 1), "");
        assert_eq!(delete_all(&dir).unwrap(), 2);
        assert!(!old.exists());
        assert_eq!(fs::metadata(&current).unwrap().len(), 0);
        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn the_reader_parses_only_appended_whole_lines() {
        let dir = temp_dir("reader");
        let today = today_utc();
        write_log(
            &dir,
            day_before(today, 1),
            "2026-12-06T23:00:00Z  WARN a: old\n",
        );
        let path = write_log(&dir, today, "2026-12-07T08:00:00Z  INFO a: one\n");
        let mut reader = Reader::default();
        assert!(reader.refresh(&dir).unwrap());
        assert_eq!(reader.len(), 2);
        assert!(!reader.refresh(&dir).unwrap(), "nothing new");

        let mut file = OpenOptions::new().append(true).open(&path).unwrap();
        write!(file, "more of one\n2026-12-07T08:00:01Z  INFO a: tw").unwrap();
        assert!(reader.refresh(&dir).unwrap());
        assert_eq!(reader.len(), 2, "the half-written line waits");
        writeln!(file, "o").unwrap();
        assert!(reader.refresh(&dir).unwrap());
        let texts: Vec<&str> = reader.entries().map(|e| e.text.as_str()).collect();
        assert_eq!(texts, ["a: old", "a: one\nmore of one", "a: two"]);

        delete_all(&dir).unwrap();
        assert!(reader.refresh(&dir).unwrap());
        assert_eq!(reader.len(), 0);
        let _ = fs::remove_dir_all(dir);
    }
}
