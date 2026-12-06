//! One-time import of the `settings.xml` written by earlier versions of
//! CloudShot on Windows, with its schema version upgrades
//! (docs/BEHAVIOUR.md § Import from earlier versions).
//!
//! The file is what .NET `XmlSerializer` writes for
//! `AppSettings`: a flat list of `<Name>value</Name>` elements. The
//! reader here handles exactly that shape (declaration, comments, empty
//! elements, entities), so no XML crate is needed.

use std::fmt;

use super::{MAX_HISTORY_RANGE, Settings, ToolbarItem, ToolbarPosition, UploadProvider};
use crate::model::annotation::Tool;
use crate::model::color::{Color, ColorFormat};
use crate::model::dotnet_keys::parse_dotnet_keys;
use crate::model::shortcuts::{Action, Shortcut};

/// Last `SettingsVersion` of the XML format (also assumed when the element
/// is missing, as those files were always written with a version).
const LAST_XML_VERSION: i64 = 11;

/// The imported settings and the SCP passphrase, which belongs in the OS
/// keychain rather than in `settings.toml`.
#[derive(Debug, Clone, PartialEq)]
pub struct XmlImport {
    /// Settings converted to the new schema.
    pub settings: Settings,
    /// `ScpKeyPassphrase`, when it was set.
    pub scp_passphrase: Option<String>,
}

/// Why the file was not imported (the defaults are used instead).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum XmlImportError {
    /// Not a well-formed `<AppSettings>` document.
    Syntax(String),
    /// An element holds a value its type does not accept.
    Invalid {
        /// Element name.
        name: String,
        /// The offending value.
        value: String,
    },
}

impl fmt::Display for XmlImportError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Syntax(m) => write!(f, "settings.xml is not valid XML: {m}"),
            Self::Invalid { name, value } => {
                write!(f, "invalid settings.xml value {value:?} for {name}")
            }
        }
    }
}

impl std::error::Error for XmlImportError {}

/// Converts the text of a `settings.xml`.
pub fn import(xml: &str) -> Result<XmlImport, XmlImportError> {
    let mut file = XmlSettings::default();
    for (name, value) in elements(xml)? {
        file.set(&name, &value)?;
    }
    file.upgrade();
    Ok(file.into_import())
}

/// The XML fields that matter, with the defaults the format assumed.
struct XmlSettings {
    shortcuts: Vec<(Action, Option<Shortcut>)>,
    start_with_os: bool,
    scp: super::Scp,
    scp_passphrase: String,
    color_format: ColorFormat,
    default_color: Color,
    default_tool: Tool,
    toolbar_position: ToolbarPosition,
    version: i64,
    tools_enabled: Vec<(ToolbarItem, bool)>,
    reselect_on_outside_click: bool,
    max_history: i64,
    notifications: super::Notifications,
}

impl Default for XmlSettings {
    fn default() -> Self {
        let d = Settings::default();
        Self {
            shortcuts: xml_actions()
                .map(|a| (a, Some(a.default_shortcut())))
                .collect(),
            start_with_os: d.start_with_os,
            scp: d.scp,
            scp_passphrase: String::new(),
            color_format: d.color_format,
            default_color: d.default_color,
            default_tool: d.default_tool,
            toolbar_position: d.toolbar_position,
            version: LAST_XML_VERSION,
            tools_enabled: ToolbarItem::all().map(|i| (i, true)).collect(),
            reselect_on_outside_click: d.reselect_on_outside_click,
            max_history: 100,
            notifications: d.notifications,
        }
    }
}

/// Actions the XML file has a shortcut for (all but the capture hotkey,
/// which that format did not store).
fn xml_actions() -> impl Iterator<Item = Action> {
    Action::overlay_actions()
}

/// Element name of an action's shortcut.
fn shortcut_element(action: Action) -> String {
    match action {
        Action::MoveSelection => "MoveToolShortcut".into(),
        Action::Tool(t) => format!("{}ToolShortcut", t.name()),
        other => format!("{}Shortcut", other.name()),
    }
}

impl XmlSettings {
    fn set(&mut self, name: &str, value: &str) -> Result<(), XmlImportError> {
        let invalid = || XmlImportError::Invalid {
            name: name.to_string(),
            value: value.to_string(),
        };
        let boolean = || match value.trim() {
            "true" => Ok(true),
            "false" => Ok(false),
            _ => Err(invalid()),
        };
        let int = || value.trim().parse::<i64>().map_err(|_| invalid());

        if let Some(entry) = self
            .shortcuts
            .iter_mut()
            .find(|(a, _)| shortcut_element(*a) == name)
        {
            entry.1 = parse_dotnet_keys(value).map_err(|_| invalid())?;
            return Ok(());
        }
        if let Some(item) = name
            .strip_prefix("Tool")
            .and_then(|n| n.strip_suffix("Enabled"))
            .and_then(ToolbarItem::from_name)
        {
            let enabled = boolean()?;
            if let Some(entry) = self.tools_enabled.iter_mut().find(|(i, _)| *i == item) {
                entry.1 = enabled;
            }
            return Ok(());
        }
        let n = &mut self.notifications;
        match name {
            "StartWithWindows" => self.start_with_os = boolean()?,
            "ScpHost" => self.scp.host = value.to_string(),
            "ScpPort" => {
                // A port of 0 or less means 22.
                self.scp.port = u16::try_from(int()?).unwrap_or(0);
            }
            "ScpRemotePath" => self.scp.remote_path = value.to_string(),
            "ScpKeyPath" => self.scp.key_path = value.to_string(),
            "ScpKeyPassphrase" => self.scp_passphrase = value.to_string(),
            "ScpClipboardText" => self.scp.clipboard_text = value.to_string(),
            "ColorFormat" => self.color_format = ColorFormat::parse_lenient(value),
            // An unreadable colour falls back to red, the default.
            "DefaultDrawingColor" => self.default_color = value.parse().unwrap_or(Color::RED),
            "DefaultTool" => self.default_tool = Tool::from_name(value).ok_or_else(invalid)?,
            "ToolbarDefaultPosition" => {
                self.toolbar_position = ToolbarPosition::from_name(value).ok_or_else(invalid)?;
            }
            "SettingsVersion" => self.version = int()?,
            "ReSelectAreaOnOutsideClick" => self.reselect_on_outside_click = boolean()?,
            "MaxHistory" => self.max_history = int()?,
            "NotificationsEnabled" => n.enabled = boolean()?,
            "NotifyOnCopy" => n.copy = boolean()?,
            "NotifyOnSave" => n.save = boolean()?,
            "NotifyOnUpdate" => n.update = boolean()?,
            "NotifyOnOcr" => n.ocr = boolean()?,
            "NotifyOnScp" => n.scp = boolean()?,
            "NotifyOnPin" => n.pin = boolean()?,
            "NotifyOnColorPicker" => n.color_picker = boolean()?,
            // Unknown elements were ignored by XmlSerializer too.
            _ => {}
        }
        Ok(())
    }

    fn shortcut(&mut self, action: Action) -> &mut Option<Shortcut> {
        let index = self.shortcuts.iter().position(|(a, _)| *a == action);
        match index {
            Some(i) => &mut self.shortcuts[i].1,
            None => {
                self.shortcuts.push((action, None));
                let last = self.shortcuts.len() - 1;
                &mut self.shortcuts[last].1
            }
        }
    }

    fn enable(&mut self, item: ToolbarItem) {
        if let Some(entry) = self.tools_enabled.iter_mut().find(|(i, _)| *i == item) {
            entry.1 = true;
        }
    }

    /// Applies the `SettingsVersion` upgrades in order (docs/BEHAVIOUR.md).
    fn upgrade(&mut self) {
        if self.version < 2 {
            for entry in &mut self.tools_enabled {
                entry.1 = true;
            }
        }
        if self.version < 3 {
            self.enable(ToolbarItem::Tool(Tool::Text));
        }
        if self.version < 4 && self.shortcut(Action::Tool(Tool::Pen)).is_none() {
            for tool in Tool::ALL {
                *self.shortcut(Action::Tool(tool)) = Some(Action::Tool(tool).default_shortcut());
            }
            *self.shortcut(Action::MoveSelection) = Some(Action::MoveSelection.default_shortcut());
        }
        if self.version < 5 {
            self.enable(ToolbarItem::Tool(Tool::Eraser));
            let eraser = self.shortcut(Action::Tool(Tool::Eraser));
            if eraser.is_none() {
                *eraser = Shortcut::new("E");
            }
        }
        if self.version < 6 {
            self.reselect_on_outside_click = true;
        }
        if self.version < 7 && self.max_history <= 0 {
            self.max_history = 100;
        }
        if self.version < 8 {
            self.default_tool = Tool::Pen;
        }
        if self.version < 9 {
            self.toolbar_position = ToolbarPosition::Top;
        }
        if self.version < 10 {
            let n = &mut self.notifications;
            n.enabled = true;
            n.copy = true;
            n.save = true;
            n.update = true;
            n.ocr = true;
            n.scp = true;
            n.color_picker = true;
        }
        if self.version < 11 {
            self.enable(ToolbarItem::Pin);
            let pin = self.shortcut(Action::Pin);
            if pin.is_none() {
                *pin = Some(Action::Pin.default_shortcut());
            }
            self.notifications.pin = true;
        }
    }

    fn into_import(self) -> XmlImport {
        let mut settings = Settings {
            start_with_os: self.start_with_os,
            color_format: self.color_format,
            default_color: self.default_color,
            default_tool: self.default_tool,
            toolbar_position: self.toolbar_position,
            reselect_on_outside_click: self.reselect_on_outside_click,
            max_history: clamp_history(self.max_history),
            hidden_toolbar_items: self
                .tools_enabled
                .iter()
                .filter(|(_, enabled)| !enabled)
                .map(|(i, _)| *i)
                .collect(),
            notifications: self.notifications,
            upload_provider: UploadProvider::for_existing(&self.scp),
            scp: self.scp,
            ..Settings::default()
        };
        for (action, shortcut) in self.shortcuts {
            settings.shortcuts.set(action, shortcut);
        }
        XmlImport {
            settings,
            scp_passphrase: Some(self.scp_passphrase).filter(|p| !p.is_empty()),
        }
    }
}

fn clamp_history(value: i64) -> usize {
    let (lo, hi) = (*MAX_HISTORY_RANGE.start(), *MAX_HISTORY_RANGE.end());
    usize::try_from(value).map_or(lo, |v| v.clamp(lo, hi))
}

/// The `(name, text)` children of the `<AppSettings>` root.
fn elements(xml: &str) -> Result<Vec<(String, String)>, XmlImportError> {
    let syntax = |m: &str| XmlImportError::Syntax(m.to_string());
    let mut rest = xml.trim_start_matches('\u{feff}');
    let mut root_seen = false;
    let mut out = Vec::new();
    loop {
        rest = rest.trim_start();
        if rest.is_empty() {
            return Err(syntax("missing </AppSettings>"));
        }
        if let Some(r) = rest.strip_prefix("<?") {
            rest = r.split_once("?>").ok_or_else(|| syntax("unclosed <?"))?.1;
            continue;
        }
        if let Some(r) = rest.strip_prefix("<!--") {
            rest = r
                .split_once("-->")
                .ok_or_else(|| syntax("unclosed comment"))?
                .1;
            continue;
        }
        if let Some(r) = rest.strip_prefix("</") {
            let (name, after) = r.split_once('>').ok_or_else(|| syntax("unclosed tag"))?;
            if !root_seen || name.trim() != "AppSettings" {
                return Err(syntax("unexpected closing tag"));
            }
            if !after.trim().is_empty() {
                return Err(syntax("content after </AppSettings>"));
            }
            return Ok(out);
        }
        let r = rest
            .strip_prefix('<')
            .ok_or_else(|| syntax("text outside an element"))?;
        let (tag, after) = r.split_once('>').ok_or_else(|| syntax("unclosed tag"))?;
        let empty = tag.ends_with('/');
        let name = tag
            .trim_end_matches('/')
            .split_whitespace()
            .next()
            .ok_or_else(|| syntax("empty tag"))?;
        if !root_seen {
            if name != "AppSettings" {
                return Err(syntax("the root is not <AppSettings>"));
            }
            if empty {
                return Ok(out);
            }
            root_seen = true;
            rest = after;
            continue;
        }
        if empty {
            out.push((name.to_string(), String::new()));
            rest = after;
            continue;
        }
        let close = format!("</{name}>");
        let (text, after) = after
            .split_once(close.as_str())
            .ok_or_else(|| syntax("unclosed element"))?;
        if text.contains('<') {
            return Err(syntax("nested element"));
        }
        out.push((
            name.to_string(),
            unescape(text).ok_or_else(|| syntax("bad entity"))?,
        ));
        rest = after;
    }
}

/// Replaces the XML entities (`&amp;`, `&#233;`, `&#xE9;`…).
fn unescape(text: &str) -> Option<String> {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(i) = rest.find('&') {
        out.push_str(&rest[..i]);
        let (entity, after) = rest[i + 1..].split_once(';')?;
        out.push(match entity {
            "amp" => '&',
            "lt" => '<',
            "gt" => '>',
            "quot" => '"',
            "apos" => '\'',
            _ => {
                let code = match entity
                    .strip_prefix("#x")
                    .or_else(|| entity.strip_prefix("#X"))
                {
                    Some(hex) => u32::from_str_radix(hex, 16).ok()?,
                    None => entity.strip_prefix('#')?.parse().ok()?,
                };
                char::from_u32(code)?
            }
        });
        rest = after;
    }
    out.push_str(rest);
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn doc(body: &str) -> String {
        format!(
            "\u{feff}<?xml version=\"1.0\"?>\r\n<AppSettings xmlns:xsi=\"http://www.w3.org/2001/XMLSchema-instance\" xmlns:xsd=\"http://www.w3.org/2001/XMLSchema\">\r\n{body}\r\n</AppSettings>"
        )
    }

    /// A v11 file as written by earlier versions, with a few changes.
    const V11: &str = "\
  <UndoShortcut>Z Control</UndoShortcut>
  <SaveShortcut>S Shift Control</SaveShortcut>
  <CancelShortcut>Escape</CancelShortcut>
  <PenToolShortcut>D1</PenToolShortcut>
  <MoveToolShortcut>None</MoveToolShortcut>
  <StartWithWindows>false</StartWithWindows>
  <ScpHost>root@example.org</ScpHost>
  <ScpPort>2222</ScpPort>
  <ScpRemotePath>/var/www/s/</ScpRemotePath>
  <ScpKeyPath>C:\\Users\\me\\.ssh\\id_ed25519</ScpKeyPath>
  <ScpKeyPassphrase>p&amp;ss &lt;\u{e9}&gt;</ScpKeyPassphrase>
  <ScpClipboardText>https://x.org/s/&lt;image&gt;</ScpClipboardText>
  <ColorFormat>HSL</ColorFormat>
  <DefaultDrawingColor>#00FF00</DefaultDrawingColor>
  <DefaultTool>Arrow</DefaultTool>
  <ToolbarDefaultPosition>Left</ToolbarDefaultPosition>
  <SettingsVersion>11</SettingsVersion>
  <ToolTextEnabled>false</ToolTextEnabled>
  <ToolColorPickerEnabled>false</ToolColorPickerEnabled>
  <ToolScpEnabled>true</ToolScpEnabled>
  <ReSelectAreaOnOutsideClick>false</ReSelectAreaOnOutsideClick>
  <MaxHistory>5000</MaxHistory>
  <NotifyOnOcr>false</NotifyOnOcr>
  <!-- unknown elements are ignored -->
  <SomethingNew>1</SomethingNew>";

    #[test]
    fn a_current_file_is_converted() {
        let i = import(&doc(V11)).unwrap();
        let s = &i.settings;
        let shortcut = |a| s.shortcuts.get(a).map(ToString::to_string);
        assert_eq!(shortcut(Action::Undo).as_deref(), Some("Ctrl+Z"));
        assert_eq!(shortcut(Action::Save).as_deref(), Some("Ctrl+Shift+S"));
        assert_eq!(shortcut(Action::Tool(Tool::Pen)).as_deref(), Some("1"));
        assert_eq!(shortcut(Action::MoveSelection), None);
        assert_eq!(shortcut(Action::Capture).as_deref(), Some("PrintScreen"));
        assert!(!s.start_with_os);
        assert_eq!(s.scp.host, "root@example.org");
        assert_eq!(s.upload_provider, UploadProvider::Scp);
        assert_eq!(s.scp.port, 2222);
        assert_eq!(s.scp.key_path, "C:\\Users\\me\\.ssh\\id_ed25519");
        assert_eq!(s.scp.clipboard_text, "https://x.org/s/<image>");
        assert_eq!(i.scp_passphrase.as_deref(), Some("p&ss <\u{e9}>"));
        assert_eq!(s.color_format, ColorFormat::Hsl);
        assert_eq!(s.default_color, Color::rgb(0, 255, 0));
        assert_eq!(s.default_tool, Tool::Arrow);
        assert_eq!(s.toolbar_position, ToolbarPosition::Left);
        assert_eq!(
            s.hidden_toolbar_items,
            [ToolbarItem::Tool(Tool::Text), ToolbarItem::Color]
        );
        assert!(!s.reselect_on_outside_click);
        assert_eq!(s.max_history, 1000);
        assert!(!s.notifications.ocr && s.notifications.copy);
        assert_eq!(s.language, None);
    }

    #[test]
    fn a_missing_version_means_current_so_nothing_is_upgraded() {
        let i = import(&doc(
            "<DefaultTool>Line</DefaultTool><ToolPinEnabled>false</ToolPinEnabled>",
        ))
        .unwrap();
        assert_eq!(i.settings.default_tool, Tool::Line);
        assert_eq!(i.settings.hidden_toolbar_items, [ToolbarItem::Pin]);
        assert_eq!(i.scp_passphrase, None);
    }

    #[test]
    fn old_versions_are_upgraded() {
        let body = "\
<SettingsVersion>1</SettingsVersion>
<PenToolShortcut>None</PenToolShortcut>
<EraserToolShortcut>None</EraserToolShortcut>
<PinShortcut>None</PinShortcut>
<ToolCopyEnabled>false</ToolCopyEnabled>
<ReSelectAreaOnOutsideClick>false</ReSelectAreaOnOutsideClick>
<MaxHistory>0</MaxHistory>
<DefaultTool>Arrow</DefaultTool>
<ToolbarDefaultPosition>Right</ToolbarDefaultPosition>
<NotificationsEnabled>false</NotificationsEnabled>
<NotifyOnPin>false</NotifyOnPin>";
        let s = import(&doc(body)).unwrap().settings;
        // v2 re-enabled every tool.
        assert!(s.hidden_toolbar_items.is_empty());
        // v4 reset tool shortcuts because Pen had none.
        assert_eq!(
            s.shortcuts.get(Action::Tool(Tool::Pen)),
            Shortcut::new("P").as_ref()
        );
        assert_eq!(
            s.shortcuts.get(Action::Tool(Tool::Eraser)),
            Shortcut::new("E").as_ref()
        );
        assert!(s.reselect_on_outside_click);
        assert_eq!(s.max_history, 100);
        assert_eq!(s.default_tool, Tool::Pen);
        assert_eq!(s.toolbar_position, ToolbarPosition::Top);
        assert!(s.notifications.enabled && s.notifications.pin);
        assert_eq!(
            s.shortcuts
                .get(Action::Pin)
                .map(ToString::to_string)
                .as_deref(),
            Some("Ctrl+K")
        );
    }

    #[test]
    fn version_10_only_gets_the_pin_upgrade() {
        let body = "<SettingsVersion>10</SettingsVersion><DefaultTool>Text</DefaultTool><ToolPinEnabled>false</ToolPinEnabled><NotificationsEnabled>false</NotificationsEnabled>";
        let s = import(&doc(body)).unwrap().settings;
        assert_eq!(s.default_tool, Tool::Text);
        assert!(!s.notifications.enabled);
        assert!(s.hidden_toolbar_items.is_empty());
    }

    #[test]
    fn lenient_values_fall_back() {
        let body = "<ColorFormat>CMYK</ColorFormat><DefaultDrawingColor>Red-ish</DefaultDrawingColor><ScpPort>-5</ScpPort><ScpHost />";
        let s = import(&doc(body)).unwrap().settings;
        assert_eq!(s.color_format, ColorFormat::Rgb);
        assert_eq!(s.default_color, Color::RED);
        assert_eq!(s.scp.port, 0);
        assert_eq!(s.scp.host, "");
        assert_eq!(s.upload_provider, UploadProvider::Quax);
    }

    #[test]
    fn invalid_files_are_rejected() {
        for bad in [
            "",
            "<Other/>",
            "<AppSettings><A>1</A>",
            "<AppSettings><A><B/></A></AppSettings>",
            "<AppSettings><A>&bogus;</A></AppSettings>",
        ] {
            assert!(
                matches!(import(bad), Err(XmlImportError::Syntax(_))),
                "{bad}"
            );
        }
        for (name, value) in [
            ("StartWithWindows", "yes"),
            ("DefaultTool", "Spray"),
            ("UndoShortcut", "Control"),
            ("MaxHistory", "many"),
        ] {
            let err = import(&doc(&format!("<{name}>{value}</{name}>"))).unwrap_err();
            assert_eq!(
                err,
                XmlImportError::Invalid {
                    name: name.into(),
                    value: value.into()
                }
            );
        }
    }

    /// Imports a real file without changing it. Run with
    /// `CLOUDSHOT_SETTINGS_XML=/path/settings.xml cargo test --lib -- --ignored imports_a_real_file --nocapture`.
    #[test]
    #[ignore = "needs a real settings.xml"]
    fn imports_a_real_file() {
        let path = std::env::var("CLOUDSHOT_SETTINGS_XML").unwrap();
        let i = import(&std::fs::read_to_string(path).unwrap()).unwrap();
        println!("{}", i.settings.to_toml().unwrap());
        println!("passphrase stored: {}", i.scp_passphrase.is_some());
    }

    #[test]
    fn numeric_entities_are_decoded() {
        assert_eq!(
            unescape("a&#233;&#xE9;&quot;").as_deref(),
            Some("a\u{e9}\u{e9}\"")
        );
        assert_eq!(unescape("&#xZZ;"), None);
    }
}
