//! TOML representation of [`Settings`] and the conversions to and from it.
//!
//! The file uses plain strings and booleans so it stays readable and
//! hand-editable. Every section and key is optional; missing ones keep their
//! default.

use std::collections::BTreeMap;
use std::fmt;

use serde::{Deserialize, Serialize};

use super::ToolbarPosition;
use super::log::LogFile;
use super::translation::TranslationFile;
use super::{
    Expiry, MAX_HISTORY_RANGE, Notifications, SCHEMA_VERSION, Scp, Settings, ToolbarItem,
    UploadProvider,
};
use crate::model::annotation::Tool;
use crate::model::color::{Color, ColorFormat};
use crate::model::ocr::{OcrModel, is_valid_language};
use crate::model::shortcuts::{Action, KeyStyle, Shortcut};

/// Why a settings file could not be read or written.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SettingsError {
    /// The text is not valid TOML or has the wrong shape.
    Syntax(String),
    /// A value is not acceptable for its key.
    Invalid {
        /// Dotted key, e.g. `shortcuts.Undo`.
        key: String,
        /// The offending value.
        value: String,
    },
    /// Serialisation failed.
    Write(String),
}

impl fmt::Display for SettingsError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Syntax(msg) => write!(f, "settings file is not valid: {msg}"),
            Self::Invalid { key, value } => write!(f, "invalid value {value:?} for {key}"),
            Self::Write(msg) => write!(f, "cannot serialise settings: {msg}"),
        }
    }
}

impl std::error::Error for SettingsError {}

#[derive(Debug, Serialize, Deserialize)]
#[serde(default)]
struct File {
    version: u32,
    /// Empty: follow the OS language.
    language: String,
    start_with_os: bool,
    overlay: Overlay,
    /// Visible toolbar buttons by name.
    toolbar: BTreeMap<String, bool>,
    /// Shortcut per action name; empty string means unbound. Missing
    /// entries keep the platform's defaults, so a missing table is empty
    /// rather than the (Windows) defaults of `File::default`.
    #[serde(default)]
    shortcuts: BTreeMap<String, String>,
    notifications: NotificationsFile,
    /// A missing table is not the default provider: it means a file
    /// written before providers existed (see `UploadProvider::for_existing`).
    #[serde(default)]
    upload: UploadFile,
    scp: ScpFile,
    ocr: OcrFile,
    log: LogFile,
    translation: TranslationFile,
}

#[derive(Debug, Default, Serialize, Deserialize)]
struct UploadFile {
    /// `quax` or `scp`.
    provider: Option<String>,
    /// qu.ax expiry: `1d`, `7d`, `30d`, `1y` or `permanent`.
    expiry: Option<String>,
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(default)]
struct OcrFile {
    /// Tesseract language codes, in order of preference.
    languages: Vec<String>,
    /// Bundled models: `fast` or `best`.
    model: String,
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(default)]
struct Overlay {
    color_format: String,
    default_color: String,
    palette: Vec<String>,
    default_tool: String,
    toolbar_position: String,
    reselect_on_outside_click: bool,
    max_history: i64,
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(default)]
struct NotificationsFile {
    enabled: bool,
    copy: bool,
    save: bool,
    update: bool,
    ocr: bool,
    scp: bool,
    pin: bool,
    color_picker: bool,
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(default)]
struct ScpFile {
    host: String,
    port: u16,
    remote_path: String,
    key_path: String,
    clipboard_text: String,
}

impl Default for File {
    fn default() -> Self {
        File::from(&Settings::default())
    }
}

impl Default for Overlay {
    fn default() -> Self {
        File::default().overlay
    }
}

impl Default for NotificationsFile {
    fn default() -> Self {
        Notifications::default().into()
    }
}

impl Default for OcrFile {
    fn default() -> Self {
        Self {
            languages: Settings::default().ocr_languages,
            model: OcrModel::default().name().to_string(),
        }
    }
}

impl Default for ScpFile {
    fn default() -> Self {
        Scp::default().into()
    }
}

impl From<&Settings> for File {
    fn from(s: &Settings) -> Self {
        File {
            version: SCHEMA_VERSION,
            language: s.language.clone().unwrap_or_default(),
            start_with_os: s.start_with_os,
            overlay: Overlay {
                color_format: s.color_format.as_str().to_string(),
                default_color: s.default_color.to_hex(),
                palette: s.palette.iter().map(|c| c.to_hex()).collect(),
                default_tool: s.default_tool.name().to_string(),
                toolbar_position: s.toolbar_position.name().to_string(),
                reselect_on_outside_click: s.reselect_on_outside_click,
                max_history: i64::try_from(s.max_history).unwrap_or(i64::MAX),
            },
            toolbar: ToolbarItem::all()
                .map(|i| (i.name().to_string(), s.toolbar_item_visible(i)))
                .collect(),
            shortcuts: s
                .shortcuts
                .iter()
                .map(|(a, sc)| {
                    let value = sc.map(Shortcut::to_string).unwrap_or_default();
                    (a.name().to_string(), value)
                })
                .collect(),
            notifications: s.notifications.into(),
            upload: UploadFile {
                provider: Some(s.upload_provider.name().to_string()),
                expiry: Some(s.quax_expiry.name().to_string()),
            },
            scp: s.scp.clone().into(),
            ocr: OcrFile {
                languages: s.ocr_languages.clone(),
                model: s.ocr_model.name().to_string(),
            },
            log: (&s.log).into(),
            translation: s.translate_to.into(),
        }
    }
}

impl From<Notifications> for NotificationsFile {
    fn from(n: Notifications) -> Self {
        Self {
            enabled: n.enabled,
            copy: n.copy,
            save: n.save,
            update: n.update,
            ocr: n.ocr,
            scp: n.scp,
            pin: n.pin,
            color_picker: n.color_picker,
        }
    }
}

impl From<NotificationsFile> for Notifications {
    fn from(n: NotificationsFile) -> Self {
        Self {
            enabled: n.enabled,
            copy: n.copy,
            save: n.save,
            update: n.update,
            ocr: n.ocr,
            scp: n.scp,
            pin: n.pin,
            color_picker: n.color_picker,
        }
    }
}

impl From<Scp> for ScpFile {
    fn from(s: Scp) -> Self {
        Self {
            host: s.host,
            port: s.port,
            remote_path: s.remote_path,
            key_path: s.key_path,
            clipboard_text: s.clipboard_text,
        }
    }
}

impl From<ScpFile> for Scp {
    fn from(s: ScpFile) -> Self {
        Self {
            host: s.host,
            port: s.port,
            remote_path: s.remote_path,
            key_path: s.key_path,
            clipboard_text: s.clipboard_text,
        }
    }
}

fn invalid(key: &str, value: &str) -> SettingsError {
    SettingsError::Invalid {
        key: key.to_string(),
        value: value.to_string(),
    }
}

pub(super) fn parse(text: &str, style: KeyStyle) -> Result<Settings, SettingsError> {
    let f: File = toml::from_str(text).map_err(|e| SettingsError::Syntax(e.to_string()))?;
    let scp: Scp = f.scp.into();
    // Unknown providers and expiries fall back like a missing value: an
    // upload choice must not cost the user every other setting.
    let upload_provider = f
        .upload
        .provider
        .as_deref()
        .and_then(UploadProvider::from_name)
        .unwrap_or_else(|| UploadProvider::for_existing(&scp));
    let quax_expiry = f
        .upload
        .expiry
        .as_deref()
        .and_then(Expiry::from_name)
        .unwrap_or_default();
    let mut s = Settings {
        language: Some(f.language.trim().to_string()).filter(|l| !l.is_empty()),
        start_with_os: f.start_with_os,
        // An unknown colour format silently becomes RGB: a cosmetic value
        // must not cost the user every other setting.
        color_format: ColorFormat::parse_lenient(&f.overlay.color_format),
        default_color: f
            .overlay
            .default_color
            .parse::<Color>()
            .map_err(|_| invalid("overlay.default_color", &f.overlay.default_color))?,
        palette: palette(&f.overlay.palette)?,
        default_tool: Tool::from_name(&f.overlay.default_tool)
            .ok_or_else(|| invalid("overlay.default_tool", &f.overlay.default_tool))?,
        toolbar_position: ToolbarPosition::from_name(&f.overlay.toolbar_position)
            .ok_or_else(|| invalid("overlay.toolbar_position", &f.overlay.toolbar_position))?,
        reselect_on_outside_click: f.overlay.reselect_on_outside_click,
        // Out-of-range history is clamped, not rejected, for the same reason.
        max_history: usize::try_from(f.overlay.max_history.max(0))
            .unwrap_or(usize::MAX)
            .clamp(*MAX_HISTORY_RANGE.start(), *MAX_HISTORY_RANGE.end()),
        notifications: f.notifications.into(),
        upload_provider,
        quax_expiry,
        scp,
        ocr_model: OcrModel::from_name(&f.ocr.model)
            .ok_or_else(|| invalid("ocr.model", &f.ocr.model))?,
        ocr_languages: ocr_languages(f.ocr.languages)?,
        log: f.log.into(),
        translate_to: f.translation.target(),
        ..Settings::defaults(style)
    };

    for (name, visible) in &f.toolbar {
        let item = ToolbarItem::from_name(name)
            .ok_or_else(|| invalid(&format!("toolbar.{name}"), &visible.to_string()))?;
        if !visible {
            s.hidden_toolbar_items.push(item);
        }
    }

    for (name, value) in &f.shortcuts {
        let key = format!("shortcuts.{name}");
        let action = Action::from_name(name).ok_or_else(|| invalid(&key, value))?;
        let shortcut = if value.trim().is_empty() {
            None
        } else {
            Some(
                value
                    .parse::<Shortcut>()
                    .map_err(|_| invalid(&key, value))?,
            )
        };
        s.shortcuts.set(action, shortcut);
    }
    Ok(s)
}

/// Parses the palette colours; an invalid one fails the file, duplicates
/// and colours past the maximum are dropped. An empty list stays empty.
fn palette(list: &[String]) -> Result<Vec<Color>, SettingsError> {
    let colors = list
        .iter()
        .map(|v| {
            v.parse::<Color>()
                .map_err(|_| invalid("overlay.palette", v))
        })
        .collect::<Result<Vec<_>, _>>()?;
    Ok(Settings::clean_palette(colors))
}

/// Trims the codes; an empty list means the defaults, an invalid code
/// fails the file.
fn ocr_languages(list: Vec<String>) -> Result<Vec<String>, SettingsError> {
    let list: Vec<String> = list
        .into_iter()
        .map(|l| l.trim().to_string())
        .filter(|l| !l.is_empty())
        .collect();
    if let Some(bad) = list.iter().find(|l| !is_valid_language(l)) {
        return Err(invalid("ocr.languages", bad));
    }
    Ok(if list.is_empty() {
        Settings::default().ocr_languages
    } else {
        list
    })
}

pub(super) fn write(s: &Settings) -> Result<String, SettingsError> {
    toml::to_string(&File::from(s)).map_err(|e| SettingsError::Write(e.to_string()))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Windows / Linux parsing, which most tests check.
    fn parse(text: &str) -> Result<Settings, SettingsError> {
        super::parse(text, KeyStyle::Ctrl)
    }

    #[test]
    fn missing_shortcuts_keep_the_platform_defaults() {
        let mac = Settings::defaults(KeyStyle::Command);
        assert_eq!(super::parse("", KeyStyle::Command).unwrap(), mac);
        let s = super::parse("[shortcuts]\nUndo = \"Meta+Y\"", KeyStyle::Command).unwrap();
        assert_eq!(s.shortcuts.get(Action::Undo).unwrap().to_string(), "Meta+Y");
        assert_eq!(
            s.shortcuts.get(Action::Copy),
            mac.shortcuts.get(Action::Copy)
        );
        // A file written on one platform keeps its shortcuts on another.
        let windows = write(&Settings::default()).unwrap();
        assert_eq!(
            super::parse(&windows, KeyStyle::Command).unwrap(),
            Settings::default()
        );
    }

    #[test]
    fn empty_file_gives_defaults() {
        assert_eq!(parse("").unwrap(), Settings::default());
    }

    #[test]
    fn roundtrip_keeps_every_value() {
        let mut s = Settings {
            language: Some("es".into()),
            start_with_os: false,
            color_format: ColorFormat::Hsl,
            default_color: Color::rgb(1, 2, 3),
            palette: vec![Color::rgb(9, 8, 7), Color::WHITE],
            default_tool: Tool::Arrow,
            toolbar_position: ToolbarPosition::Left,
            reselect_on_outside_click: false,
            max_history: 7,
            hidden_toolbar_items: vec![ToolbarItem::Tool(Tool::Text), ToolbarItem::Scp],
            ..Settings::default()
        };
        s.notifications.ocr = false;
        s.scp.host = "me@example.org".into();
        s.scp.port = 2222;
        s.ocr_languages = vec!["deu".into(), "chi_sim".into()];
        s.ocr_model = OcrModel::Best;
        s.log = crate::settings::LogSettings {
            level: crate::settings::LogLevel::Warn,
            keep_days: 30,
            folder: "D:\\logs".into(),
        };
        s.translate_to = crate::model::translate::Language::German;
        s.shortcuts
            .set(Action::Capture, "Ctrl+Shift+S".parse().ok());
        s.shortcuts.set(Action::Pin, None);

        let back = parse(&write(&s).unwrap()).unwrap();
        // Hidden items come back in file (alphabetical) order.
        let mut hidden = back.hidden_toolbar_items.clone();
        hidden.sort_by_key(|i| i.name());
        let mut expected = s.hidden_toolbar_items.clone();
        expected.sort_by_key(|i| i.name());
        assert_eq!(hidden, expected);
        assert_eq!(
            Settings {
                hidden_toolbar_items: vec![],
                ..back
            },
            Settings {
                hidden_toolbar_items: vec![],
                ..s
            }
        );
    }

    #[test]
    fn missing_values_keep_defaults() {
        let s =
            parse("[overlay]\ndefault_tool = \"Text\"\n[shortcuts]\nUndo = \"Ctrl+Y\"\n").unwrap();
        assert_eq!(s.default_tool, Tool::Text);
        assert_eq!(
            s.shortcuts.get(Action::Undo).map(ToString::to_string),
            Some("Ctrl+Y".into())
        );
        assert_eq!(
            s.shortcuts.get(Action::Capture).map(ToString::to_string),
            Some("PrintScreen".into())
        );
        assert!(s.start_with_os);
    }

    #[test]
    fn invalid_values_fail_the_file() {
        for text in [
            "start_with_os = 3",
            "[overlay]\ndefault_tool = \"Brush\"",
            "[overlay]\ndefault_color = \"red\"",
            "[overlay]\npalette = [\"#FF0000\", \"blue\"]",
            "[shortcuts]\nUndo = \"Ctrl+Nope\"",
            "[shortcuts]\nFly = \"F\"",
            "[toolbar]\nLaser = true",
            "[ocr]\nlanguages = [\"eng spa\"]",
            "not toml",
        ] {
            assert!(parse(text).is_err(), "{text}");
        }
    }

    #[test]
    fn lenient_values_fall_back() {
        let s = parse("[overlay]\ncolor_format = \"cmyk\"\nmax_history = 0").unwrap();
        assert_eq!(s.color_format, ColorFormat::Rgb);
        assert_eq!(s.max_history, 1);
        let s = parse("[overlay]\nmax_history = 99999").unwrap();
        assert_eq!(s.max_history, 1000);
    }

    #[test]
    fn palette_is_read_cleaned_and_may_be_empty() {
        assert_eq!(parse("").unwrap().palette.len(), 12);
        assert!(parse("[overlay]\npalette = []").unwrap().palette.is_empty());
        let s = parse("[overlay]\npalette = [\"#00FF00\", \"#00ff00\", \"#0000FF\"]").unwrap();
        assert_eq!(s.palette, [Color::rgb(0, 255, 0), Color::rgb(0, 0, 255)]);
        let many: Vec<String> = (0..40).map(|i| format!("\"#0000{i:02X}\"")).collect();
        let s = parse(&format!("[overlay]\npalette = [{}]", many.join(", "))).unwrap();
        assert_eq!(s.palette.len(), 28);
    }

    #[test]
    fn upload_provider_is_read_or_kept_for_a_configured_scp() {
        assert_eq!(parse("").unwrap().upload_provider, UploadProvider::Quax);
        // A file from before providers existed, with SCP set up: still SCP.
        let s = parse("[scp]\nhost = \"me@example.org\"").unwrap();
        assert_eq!(s.upload_provider, UploadProvider::Scp);
        let s =
            parse("[upload]\nprovider = \"quax\"\nexpiry = \"1y\"\n[scp]\nhost = \"h\"").unwrap();
        assert_eq!(
            (s.upload_provider, s.quax_expiry),
            (UploadProvider::Quax, Expiry::Year)
        );
        let back = parse(&write(&s).unwrap()).unwrap();
        assert_eq!(
            (back.upload_provider, back.quax_expiry),
            (UploadProvider::Quax, Expiry::Year)
        );
        // Unknown values fall back instead of failing the file.
        let s = parse("[upload]\nprovider = \"imgur\"\nexpiry = \"2w\"").unwrap();
        assert_eq!(
            (s.upload_provider, s.quax_expiry),
            (UploadProvider::Quax, Expiry::Week)
        );
        let s = parse("[upload]\nprovider = \"imgur\"\n[scp]\nhost = \"h\"").unwrap();
        assert_eq!(s.upload_provider, UploadProvider::Scp);
    }

    #[test]
    fn empty_ocr_languages_mean_the_defaults() {
        let s = parse("[ocr]\nlanguages = []").unwrap();
        assert_eq!(s.ocr_languages, ["spa", "eng"]);
        let s = parse("[ocr]\nlanguages = [\" fra \"]").unwrap();
        assert_eq!(s.ocr_languages, ["fra"]);
    }

    #[test]
    fn ocr_model_is_read_and_checked() {
        assert_eq!(parse("").unwrap().ocr_model, OcrModel::Fast);
        assert_eq!(
            parse("[ocr]\nmodel = \"best\"").unwrap().ocr_model,
            OcrModel::Best
        );
        assert!(parse("[ocr]\nmodel = \"huge\"").is_err());
    }

    #[test]
    fn empty_shortcut_unbinds() {
        let s = parse("[shortcuts]\nCapture = \"\"").unwrap();
        assert_eq!(s.shortcuts.get(Action::Capture), None);
    }
}
