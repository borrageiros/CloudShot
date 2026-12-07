//! User settings: typed values, defaults and validation.
//!
//! Field list and defaults: docs/BEHAVIOUR.md § Settings. Storage is TOML;
//! `file.rs` converts between the file and these types. This module does no I/O: the binary reads and
//! writes the file and passes strings in and out.
//!
//! `log.rs` holds the log settings (`[log]` table), `translation.rs` the
//! `[translation]` table. `xml_import.rs` converts the `settings.xml` of earlier versions once.

mod file;
mod log;
mod translation;
pub mod xml_import;

pub use file::SettingsError;
pub use log::{KEEP_DAYS_RANGE as LOG_KEEP_DAYS_RANGE, LogLevel, LogSettings};

use crate::model::annotation::Tool;
use crate::model::color::{Color, ColorFormat};
use crate::model::ocr::{DEFAULT_LANGUAGES, OcrModel};
use crate::model::overlay::palette::DEFAULT_COLORS;
pub use crate::model::overlay::palette::MAX_COLORS as MAX_PALETTE_COLORS;
pub use crate::model::quax::Expiry;
use crate::model::shortcuts::{Bindings, KeyStyle};
pub use crate::model::toolbar::{ToolbarItem, ToolbarPosition};
use crate::model::translate::Language;

/// Current schema version written to new files.
pub const SCHEMA_VERSION: u32 = 1;

/// Inclusive range for [`Settings::max_history`].
pub const MAX_HISTORY_RANGE: std::ops::RangeInclusive<usize> = 1..=1000;

/// All user settings.
#[derive(Debug, Clone, PartialEq)]
pub struct Settings {
    /// UI language code (`en`, `es`), or `None` to follow the OS.
    pub language: Option<String>,
    /// Launch at login.
    pub start_with_os: bool,
    /// Global capture hotkey plus every overlay shortcut.
    pub shortcuts: Bindings,
    /// Format the colour picker copies.
    pub color_format: ColorFormat,
    /// Initial drawing colour.
    pub default_color: Color,
    /// Colours of the overlay palette, in display order: opaque, no
    /// duplicates, at most [`MAX_PALETTE_COLORS`].
    pub palette: Vec<Color>,
    /// Tool selected when the overlay opens.
    pub default_tool: Tool,
    /// Preferred toolbar side.
    pub toolbar_position: ToolbarPosition,
    /// Clicking outside the selection starts a new one.
    pub reselect_on_outside_click: bool,
    /// Undo depth, within [`MAX_HISTORY_RANGE`].
    pub max_history: usize,
    /// Toolbar buttons the user turned off.
    pub hidden_toolbar_items: Vec<ToolbarItem>,
    /// Notification switches.
    pub notifications: Notifications,
    /// Where the Upload button sends captures.
    pub upload_provider: UploadProvider,
    /// How long qu.ax keeps uploads.
    pub quax_expiry: Expiry,
    /// SCP upload target. The passphrase lives in the OS keychain.
    pub scp: Scp,
    /// Tesseract languages for OCR, in order of preference (`spa`, `eng`).
    pub ocr_languages: Vec<String>,
    /// Bundled Tesseract models to use.
    pub ocr_model: OcrModel,
    /// Log level, kept days and folder.
    pub log: LogSettings,
    /// Language OCR text is translated into.
    pub translate_to: Language,
}

impl Default for Settings {
    /// The defaults with Windows / Linux shortcuts.
    fn default() -> Self {
        Self::defaults(KeyStyle::Ctrl)
    }
}

impl Settings {
    /// Defaults for a platform whose standard shortcuts use `style`.
    pub fn defaults(style: KeyStyle) -> Self {
        Self {
            language: None,
            start_with_os: true,
            shortcuts: Bindings::defaults(style),
            color_format: ColorFormat::Rgb,
            default_color: Color::RED,
            palette: DEFAULT_COLORS.to_vec(),
            default_tool: Tool::Pen,
            toolbar_position: ToolbarPosition::Top,
            reselect_on_outside_click: true,
            max_history: 100,
            hidden_toolbar_items: Vec::new(),
            notifications: Notifications::default(),
            upload_provider: UploadProvider::Quax,
            quax_expiry: Expiry::Week,
            scp: Scp::default(),
            ocr_languages: DEFAULT_LANGUAGES.iter().map(|l| l.to_string()).collect(),
            ocr_model: OcrModel::Fast,
            log: LogSettings::default(),
            translate_to: Language::English,
        }
    }

    /// Parses a settings file. Missing values keep their defaults for
    /// `style`; any invalid value fails the whole file (the caller then
    /// falls back to [`Settings::defaults`] and leaves the file alone).
    pub fn from_toml(text: &str, style: KeyStyle) -> Result<Self, SettingsError> {
        file::parse(text, style)
    }

    /// Serialises to TOML.
    pub fn to_toml(&self) -> Result<String, SettingsError> {
        file::write(self)
    }

    /// Makes `colors` a valid [`Settings::palette`]: opaque, first of each
    /// duplicate kept, cut to [`MAX_PALETTE_COLORS`].
    pub fn clean_palette(colors: impl IntoIterator<Item = Color>) -> Vec<Color> {
        let mut out: Vec<Color> = Vec::new();
        for c in colors.into_iter().map(|c| c.with_alpha(255)) {
            if !out.contains(&c) && out.len() < MAX_PALETTE_COLORS {
                out.push(c);
            }
        }
        out
    }

    /// Whether uploads can run: qu.ax always, SCP once a host is set.
    pub fn upload_ready(&self) -> bool {
        match self.upload_provider {
            UploadProvider::Quax => true,
            UploadProvider::Scp => !self.scp.host.trim().is_empty(),
        }
    }

    /// Whether a toolbar button is shown.
    pub fn toolbar_item_visible(&self, item: ToolbarItem) -> bool {
        !self.hidden_toolbar_items.contains(&item)
    }
}

/// Where captures are uploaded.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum UploadProvider {
    /// qu.ax: anonymous, public links, nothing to configure.
    #[default]
    Quax,
    /// The user's own server over SCP ([`Scp`]).
    Scp,
}

impl UploadProvider {
    /// Both providers, in menu order.
    pub const ALL: [Self; 2] = [Self::Quax, Self::Scp];

    /// Name in the settings file.
    pub const fn name(self) -> &'static str {
        match self {
            Self::Quax => "quax",
            Self::Scp => "scp",
        }
    }

    /// Parses [`Self::name`], ignoring case.
    pub fn from_name(name: &str) -> Option<Self> {
        Self::ALL
            .into_iter()
            .find(|p| p.name().eq_ignore_ascii_case(name.trim()))
    }

    /// The provider of a settings file without one: SCP when a host is
    /// already set up, so an update keeps uploading where it did.
    pub fn for_existing(scp: &Scp) -> Self {
        if scp.host.trim().is_empty() {
            Self::Quax
        } else {
            Self::Scp
        }
    }
}

/// Notification switches: a master flag plus one per category.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Notifications {
    /// Master switch.
    pub enabled: bool,
    /// After copying a capture.
    pub copy: bool,
    /// After saving a capture.
    pub save: bool,
    /// When an update is available.
    pub update: bool,
    /// After OCR.
    pub ocr: bool,
    /// After an SCP upload.
    pub scp: bool,
    /// After pinning a capture.
    pub pin: bool,
    /// After picking a colour.
    pub color_picker: bool,
}

/// What a notification is about.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum NotificationKind {
    /// A capture was copied.
    Copy,
    /// A capture was saved.
    Save,
    /// An update is available.
    Update,
    /// OCR text was copied.
    Ocr,
    /// An SCP upload finished.
    Scp,
    /// A capture was pinned.
    Pin,
    /// A colour was picked.
    ColorPicker,
}

impl Notifications {
    /// Whether a notification of `kind` is shown: the master switch and its
    /// category must both be on.
    pub fn allows(&self, kind: NotificationKind) -> bool {
        self.enabled
            && match kind {
                NotificationKind::Copy => self.copy,
                NotificationKind::Save => self.save,
                NotificationKind::Update => self.update,
                NotificationKind::Ocr => self.ocr,
                NotificationKind::Scp => self.scp,
                NotificationKind::Pin => self.pin,
                NotificationKind::ColorPicker => self.color_picker,
            }
    }
}

impl Default for Notifications {
    fn default() -> Self {
        Self {
            enabled: true,
            copy: true,
            save: true,
            update: true,
            ocr: true,
            scp: true,
            pin: true,
            color_picker: true,
        }
    }
}

/// SCP upload target.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Scp {
    /// `user@host` or an alias from `~/.ssh/config`.
    pub host: String,
    /// SSH port.
    pub port: u16,
    /// Remote directory.
    pub remote_path: String,
    /// Private key file (empty: agent / ssh config).
    pub key_path: String,
    /// Clipboard template; `<image>` is replaced by the file name.
    pub clipboard_text: String,
}

impl Default for Scp {
    fn default() -> Self {
        Self {
            host: String::new(),
            port: 22,
            remote_path: String::new(),
            key_path: String::new(),
            clipboard_text: String::new(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn defaults_match_the_specification() {
        let s = Settings::default();
        assert!(s.start_with_os);
        assert_eq!(s.default_color.to_hex(), "#FF0000");
        assert_eq!(s.default_tool, Tool::Pen);
        assert_eq!(s.max_history, 100);
        assert_eq!(s.scp.port, 22);
        assert_eq!(s.ocr_languages, ["spa", "eng"]);
        assert_eq!(s.toolbar_position, ToolbarPosition::Top);
        assert!(ToolbarItem::all().all(|i| s.toolbar_item_visible(i)));
    }

    #[test]
    fn notifications_need_the_master_switch_and_their_category() {
        let mut n = Notifications::default();
        assert!(n.allows(NotificationKind::Copy));
        n.copy = false;
        assert!(!n.allows(NotificationKind::Copy));
        assert!(n.allows(NotificationKind::Pin));
        n.enabled = false;
        assert!(!n.allows(NotificationKind::Pin));
    }

    #[test]
    fn palette_defaults_and_cleaning() {
        assert_eq!(Settings::default().palette, DEFAULT_COLORS);
        let cleaned =
            Settings::clean_palette([Color::rgba(1, 2, 3, 40), Color::rgb(1, 2, 3), Color::WHITE]);
        assert_eq!(cleaned, [Color::rgb(1, 2, 3), Color::WHITE]);
        let many = (0..=40u8).map(|i| Color::rgb(i, 0, 0));
        assert_eq!(Settings::clean_palette(many).len(), MAX_PALETTE_COLORS);
    }

    #[test]
    fn upload_defaults_to_quax_for_a_week_and_keeps_a_configured_scp() {
        let mut s = Settings::default();
        assert_eq!(s.upload_provider, UploadProvider::Quax);
        assert_eq!(s.quax_expiry, Expiry::Week);
        assert!(s.upload_ready());
        s.upload_provider = UploadProvider::Scp;
        assert!(!s.upload_ready(), "SCP needs a host");
        s.scp.host = "me@example.org".into();
        assert!(s.upload_ready());
        assert_eq!(UploadProvider::for_existing(&s.scp), UploadProvider::Scp);
        assert_eq!(
            UploadProvider::for_existing(&Scp::default()),
            UploadProvider::Quax
        );
        assert_eq!(
            UploadProvider::from_name(" SCP "),
            Some(UploadProvider::Scp)
        );
        assert_eq!(UploadProvider::from_name("imgur"), None);
        assert_eq!(
            UploadProvider::from_name("quax"),
            Some(UploadProvider::Quax)
        );
    }
}
