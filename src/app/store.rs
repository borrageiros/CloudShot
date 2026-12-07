//! Where files live, and loading / saving / watching the settings file.
//!
//! The parsing is in the core (`cloudshot::settings`); this module only does
//! the file I/O around it.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

use cloudshot::settings::{LogSettings, Settings, xml_import};
use directories::ProjectDirs;

use crate::actions::scp::{PASSPHRASE_LABEL, PASSPHRASE_SECRET};
use crate::platform;

/// How often the settings file is checked for changes.
const WATCH_INTERVAL: Duration = Duration::from_secs(2);

/// Folders and files of the app.
#[derive(Debug, Clone)]
pub(crate) struct Paths {
    /// `settings.toml`.
    pub(crate) settings: PathBuf,
    /// Default log folder (the settings may name another one).
    pub(crate) logs: PathBuf,
    /// Per-user data folder (logs, notification icon).
    pub(crate) data: PathBuf,
    /// Downloaded translation models, one folder per pair.
    pub(crate) translation: PathBuf,
}

impl Paths {
    /// OS conventions: `%APPDATA%\CloudShot\config`, `~/.config/cloudshot`,
    /// `~/Library/Application Support/CloudShot`. Falls back to the temp
    /// folder when the OS gives no home.
    pub(crate) fn detect() -> Self {
        let (config, data) = ProjectDirs::from("", "", "CloudShot").map_or_else(
            || {
                let base = std::env::temp_dir().join("CloudShot");
                (base.clone(), base)
            },
            |d| {
                (
                    d.config_dir().to_path_buf(),
                    d.data_local_dir().to_path_buf(),
                )
            },
        );
        Self {
            settings: config.join("settings.toml"),
            logs: data.join("logs"),
            translation: data.join("translation"),
            data,
        }
    }
}

/// Reads the settings. A missing file is created, from the `settings.xml`
/// of an earlier version when there is one, else with the defaults. An
/// unreadable or invalid file gives the defaults and is left untouched, so
/// the user's edits are not lost.
pub(crate) fn load(path: &Path) -> Settings {
    match fs::read_to_string(path) {
        Ok(text) => match Settings::from_toml(&text, platform::KEY_STYLE) {
            Ok(s) => s,
            Err(e) => {
                tracing::warn!(path = %path.display(), error = %e, "invalid settings, using defaults");
                Settings::defaults(platform::KEY_STYLE)
            }
        },
        Err(e) if e.kind() == io::ErrorKind::NotFound => {
            let s =
                import_xml_settings().unwrap_or_else(|| Settings::defaults(platform::KEY_STYLE));
            if let Err(e) = save(path, &s) {
                tracing::warn!(path = %path.display(), error = %e, "cannot write default settings");
            }
            s
        }
        Err(e) => {
            tracing::warn!(path = %path.display(), error = %e, "cannot read settings, using defaults");
            Settings::defaults(platform::KEY_STYLE)
        }
    }
}

/// The log settings from the file, read before logging starts (so
/// without logging): defaults when the file is missing or invalid.
/// [`load`] reads the file again afterwards and reports its problems.
pub(crate) fn log_settings(path: &Path) -> LogSettings {
    fs::read_to_string(path)
        .ok()
        .and_then(|text| Settings::from_toml(&text, platform::KEY_STYLE).ok())
        .map(|s| s.log)
        .unwrap_or_default()
}

/// The `settings.xml` of an earlier version, converted, with the SCP
/// passphrase moved into the OS keychain. The XML file is only read, never
/// changed.
fn import_xml_settings() -> Option<Settings> {
    let path = platform::xml_settings_file()?;
    let text = fs::read_to_string(&path).ok()?;
    match xml_import::import(&text) {
        Ok(imported) => {
            tracing::info!(path = %path.display(), "imported settings.xml");
            if let Some(passphrase) = imported.scp_passphrase
                && let Err(e) =
                    platform::write_secret(PASSPHRASE_SECRET, PASSPHRASE_LABEL, &passphrase)
            {
                tracing::warn!(error = %e, "cannot move the SCP passphrase to the keychain");
            }
            Some(imported.settings)
        }
        Err(e) => {
            // An unreadable file means the defaults.
            tracing::warn!(path = %path.display(), error = %e, "settings.xml not imported");
            None
        }
    }
}

/// Writes the settings atomically (temp file + rename).
pub(crate) fn save(path: &Path, settings: &Settings) -> io::Result<()> {
    let text = settings.to_toml().map_err(io::Error::other)?;
    if let Some(dir) = path.parent() {
        fs::create_dir_all(dir)?;
    }
    let tmp = path.with_extension("toml.tmp");
    fs::write(&tmp, text)?;
    fs::rename(&tmp, path)
}

/// Reads the settings file as it is now. `None` (logged) when it cannot be
/// read or is invalid: the running app keeps its settings.
pub(crate) fn read(path: &Path) -> Option<Settings> {
    let text = match fs::read_to_string(path) {
        Ok(t) => t,
        Err(e) => {
            tracing::warn!(error = %e, "cannot read the settings");
            return None;
        }
    };
    match Settings::from_toml(&text, platform::KEY_STYLE) {
        Ok(s) => Some(s),
        Err(e) => {
            tracing::warn!(error = %e, "ignoring invalid settings edit");
            None
        }
    }
}

/// Polls the file on a background thread and calls `on_change` with every
/// new valid version. Invalid edits are logged and skipped. The settings
/// window also asks for a reload when it saves (`instance::Request::Reload`);
/// polling catches edits made by hand.
pub(crate) fn watch(
    path: PathBuf,
    on_change: impl Fn(Settings) + Send + 'static,
) -> io::Result<()> {
    let modified = |p: &Path| fs::metadata(p).and_then(|m| m.modified()).ok();
    let mut last: Option<SystemTime> = modified(&path);
    std::thread::Builder::new()
        .name("settings-watch".into())
        .spawn(move || {
            loop {
                std::thread::sleep(WATCH_INTERVAL);
                let now = modified(&path);
                if now == last {
                    continue;
                }
                last = now;
                if let Some(s) = read(&path) {
                    on_change(s);
                }
            }
        })
        .map(drop)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_dir(name: &str) -> PathBuf {
        let dir =
            std::env::temp_dir().join(format!("cloudshot-test-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        dir
    }

    #[test]
    fn missing_file_is_created_with_defaults() {
        let dir = temp_dir("missing");
        let path = dir.join("settings.toml");
        assert_eq!(load(&path), Settings::defaults(platform::KEY_STYLE));
        assert!(path.exists());
        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn invalid_file_gives_defaults_and_is_kept() {
        let dir = temp_dir("invalid");
        fs::create_dir_all(&dir).unwrap();
        let path = dir.join("settings.toml");
        fs::write(&path, "start_with_os = 3").unwrap();
        assert_eq!(load(&path), Settings::defaults(platform::KEY_STYLE));
        assert_eq!(fs::read_to_string(&path).unwrap(), "start_with_os = 3");
        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn read_gives_valid_settings_only() {
        let dir = temp_dir("read");
        let path = dir.join("settings.toml");
        assert_eq!(read(&path), None);
        let s = Settings {
            start_with_os: false,
            ..Settings::default()
        };
        save(&path, &s).unwrap();
        assert_eq!(read(&path), Some(s));
        fs::write(&path, "start_with_os = 3").unwrap();
        assert_eq!(read(&path), None);
        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn save_then_load_roundtrips() {
        let dir = temp_dir("roundtrip");
        let path = dir.join("settings.toml");
        let s = Settings {
            start_with_os: false,
            ..Settings::default()
        };
        save(&path, &s).unwrap();
        assert_eq!(load(&path), s);
        let _ = fs::remove_dir_all(dir);
    }
}
