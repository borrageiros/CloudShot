//! Tray icon for Linux: a StatusNotifierItem with a `com.canonical.dbusmenu`
//! menu, served over D-Bus with zbus.
//!
//! Written here instead of using `tray-icon` (needs GTK) or `ksni` (licence
//! outside docs/CONVENTIONS.md § Dependencies). KDE, XFCE, Cinnamon, LXQt
//! and others show it natively; GNOME needs the AppIndicator extension.
//!
//! Specs: freedesktop StatusNotifierItem and libdbusmenu's
//! `com.canonical.dbusmenu` (version 3).

use std::collections::HashMap;

use zbus::object_server::SignalEmitter;
use zbus::{Connection, OwnedObjectPath, OwnedVariant, Type, Variant, interface};

use crate::platform::{Handle, TrayAction, TraySink, TraySpec};

const ITEM_PATH: &str = "/StatusNotifierItem";
const MENU_PATH: &str = "/MenuBar";

/// Menu entries by dbusmenu id. Id 0 is the root.
const ENTRIES: [(i32, Entry); 5] = [
    (1, Entry::Action(TrayAction::Capture)),
    (2, Entry::Action(TrayAction::Settings)),
    (7, Entry::Action(TrayAction::CheckUpdate)),
    (3, Entry::Separator),
    (4, Entry::Action(TrayAction::Exit)),
];

/// Shown before [`ENTRIES`] when a newer version exists.
const UPDATE_ENTRIES: [(i32, Entry); 2] = [
    (5, Entry::Action(TrayAction::Update)),
    (6, Entry::Separator),
];

/// SNI icon list: `a(iiay)` (width, height, ARGB32 big-endian).
type Pixmaps = Vec<(i32, i32, Vec<u8>)>;

/// SNI tooltip: `(sa(iiay)ss)` (icon name, icon, title, body).
type ToolTip = (String, Pixmaps, String, String);

#[derive(Clone, Copy)]
enum Entry {
    Action(TrayAction),
    Separator,
}

/// Publishes the tray icon. The returned handle keeps it alive.
pub(crate) fn create(spec: TraySpec, sink: TraySink) -> Result<Handle, String> {
    let item = Item {
        tooltip: spec.tooltip.clone(),
        pixmap: vec![argb_pixmap(&spec)],
        sink: sink.clone(),
    };
    let menu = Menu { spec, sink };
    // Registered under the connection's unique name rather than a
    // well-known one, so a new tray (e.g. after a language change) never
    // collides with the one being torn down.
    let conn = zbus::block_on(async {
        let conn = zbus::connection::Builder::session()
            .serve_at(ITEM_PATH, item)
            .serve_at(MENU_PATH, menu)
            .build()
            .await?;
        let service = conn
            .unique_name()
            .map(ToString::to_string)
            .unwrap_or_default();
        conn.call_method(
            Some("org.kde.StatusNotifierWatcher"),
            "/StatusNotifierWatcher",
            Some("org.kde.StatusNotifierWatcher"),
            "RegisterStatusNotifierItem",
            &(service.as_str(),),
        )
        .await?;
        Ok::<Connection, zbus::Error>(conn)
    })
    .map_err(|e| {
        format!(
            "cannot publish the tray icon (no StatusNotifierWatcher? GNOME needs the AppIndicator extension): {e}"
        )
    })?;
    // Dropping the connection removes the icon. A watcher that restarts
    // (e.g. plasmashell) forgets it until CloudShot restarts.
    Ok(Box::new(conn))
}

/// SNI wants ARGB32 in network byte order.
fn argb_pixmap(spec: &TraySpec) -> (i32, i32, Vec<u8>) {
    let icon = &spec.icon;
    let mut data = Vec::with_capacity(icon.rgba.len());
    for [r, g, b, a] in icon.rgba.as_chunks::<4>().0.iter().copied() {
        data.extend_from_slice(&[a, r, g, b]);
    }
    let side = |v: u32| i32::try_from(v).unwrap_or(0);
    (side(icon.width), side(icon.height), data)
}

struct Item {
    tooltip: String,
    pixmap: Pixmaps,
    sink: TraySink,
}

#[interface(name = "org.kde.StatusNotifierItem")]
impl Item {
    #[zbus(property)]
    fn category(&self) -> &str {
        "ApplicationStatus"
    }

    #[zbus(property)]
    fn id(&self) -> &str {
        "cloudshot"
    }

    #[zbus(property)]
    fn title(&self) -> String {
        self.tooltip.clone()
    }

    #[zbus(property)]
    fn status(&self) -> &str {
        "Active"
    }

    #[zbus(property)]
    fn window_id(&self) -> i32 {
        0
    }

    #[zbus(property)]
    fn icon_name(&self) -> &str {
        ""
    }

    #[zbus(property)]
    fn icon_pixmap(&self) -> Pixmaps {
        self.pixmap.clone()
    }

    #[zbus(property)]
    fn tool_tip(&self) -> ToolTip {
        (
            String::new(),
            Vec::new(),
            self.tooltip.clone(),
            String::new(),
        )
    }

    #[zbus(property)]
    fn item_is_menu(&self) -> bool {
        false
    }

    #[zbus(property)]
    fn menu(&self) -> OwnedObjectPath {
        OwnedObjectPath::try_from(MENU_PATH).unwrap_or_default()
    }

    /// Primary click: activating the tray icon captures, as a double-click
    /// does on Windows.
    fn activate(&self, _x: i32, _y: i32) {
        (self.sink)(TrayAction::Capture);
    }

    fn secondary_activate(&self, _x: i32, _y: i32) {}

    fn context_menu(&self, _x: i32, _y: i32) {}

    fn scroll(&self, _delta: i32, _orientation: &str) {}

    #[zbus(signal)]
    async fn new_icon(emitter: &SignalEmitter<'_>) -> zbus::Result<()>;
}

/// One node of the dbusmenu layout: `(ia{sv}av)`.
#[derive(Debug, serde::Serialize, serde::Deserialize, Type, zbus::Variant)]
struct Layout {
    id: i32,
    props: HashMap<String, OwnedVariant>,
    children: Vec<OwnedVariant>,
}

struct Menu {
    spec: TraySpec,
    sink: TraySink,
}

impl Menu {
    /// The entries in menu order.
    fn entries(&self) -> Vec<(i32, Entry)> {
        let update: &[(i32, Entry)] = if self.spec.update.is_some() {
            &UPDATE_ENTRIES
        } else {
            &[]
        };
        update.iter().chain(&ENTRIES).copied().collect()
    }

    fn entry(&self, id: i32) -> Option<Entry> {
        self.entries()
            .into_iter()
            .find(|(i, _)| *i == id)
            .map(|(_, e)| e)
    }

    fn props(&self, id: i32) -> HashMap<String, OwnedVariant> {
        let mut props = HashMap::new();
        let mut put = |k: &str, v: Variant<'_>| {
            if let Ok(v) = v.try_to_owned() {
                props.insert(k.to_string(), v);
            }
        };
        match id {
            0 => put("children-display", Variant::from("submenu")),
            _ => match self.entry(id) {
                Some(Entry::Separator) => put("type", Variant::from("separator")),
                Some(Entry::Action(a)) => put("label", Variant::from(self.label(a))),
                None => {}
            },
        }
        props
    }

    fn label(&self, action: TrayAction) -> &str {
        match action {
            TrayAction::Capture => &self.spec.capture,
            TrayAction::Settings => &self.spec.settings,
            TrayAction::CheckUpdate => &self.spec.check_update,
            TrayAction::Exit => &self.spec.exit,
            TrayAction::Update => self.spec.update.as_deref().unwrap_or_default(),
        }
    }

    fn layout(&self, id: i32) -> Layout {
        let children = if id == 0 {
            self.entries()
                .iter()
                .filter_map(|(i, _)| {
                    let child = Layout {
                        id: *i,
                        props: self.props(*i),
                        children: Vec::new(),
                    };
                    Variant::from(child).try_to_owned().ok()
                })
                .collect()
        } else {
            Vec::new()
        };
        Layout {
            id,
            props: self.props(id),
            children,
        }
    }

    fn clicked(&self, id: i32, event: &str) {
        if event != "clicked" {
            return;
        }
        if let Some(Entry::Action(a)) = self.entry(id) {
            (self.sink)(a);
        }
    }
}

#[interface(name = "com.canonical.dbusmenu")]
impl Menu {
    #[zbus(property)]
    fn version(&self) -> u32 {
        3
    }

    #[zbus(property)]
    fn text_direction(&self) -> &str {
        "ltr"
    }

    #[zbus(property)]
    fn status(&self) -> &str {
        "normal"
    }

    #[zbus(property)]
    fn icon_theme_path(&self) -> Vec<String> {
        Vec::new()
    }

    #[zbus(out_args("revision", "layout"))]
    fn get_layout(&self, parent_id: i32, _depth: i32, _names: Vec<String>) -> (u32, Layout) {
        (1, self.layout(parent_id))
    }

    fn get_group_properties(
        &self,
        ids: Vec<i32>,
        _names: Vec<String>,
    ) -> Vec<(i32, HashMap<String, OwnedVariant>)> {
        let ids = if ids.is_empty() {
            std::iter::once(0)
                .chain(self.entries().iter().map(|(i, _)| *i))
                .collect()
        } else {
            ids
        };
        ids.into_iter().map(|id| (id, self.props(id))).collect()
    }

    fn get_property(&self, id: i32, name: &str) -> zbus::fdo::Result<OwnedVariant> {
        self.props(id)
            .remove(name)
            .ok_or_else(|| zbus::fdo::Error::InvalidArgs(format!("no property {name}")))
    }

    fn event(&self, id: i32, event_id: &str, _data: OwnedVariant, _timestamp: u32) {
        self.clicked(id, event_id);
    }

    fn event_group(&self, events: Vec<(i32, String, OwnedVariant, u32)>) -> Vec<i32> {
        for (id, event_id, _, _) in &events {
            self.clicked(*id, event_id);
        }
        Vec::new()
    }

    fn about_to_show(&self, _id: i32) -> bool {
        false
    }

    #[zbus(out_args("updates_needed", "id_errors"))]
    fn about_to_show_group(&self, _ids: Vec<i32>) -> (Vec<i32>, Vec<i32>) {
        (Vec::new(), Vec::new())
    }

    #[zbus(signal)]
    async fn layout_updated(
        emitter: &SignalEmitter<'_>,
        revision: u32,
        parent: i32,
    ) -> zbus::Result<()>;
}

#[cfg(test)]
mod tests {
    use std::sync::{Arc, Mutex};

    use super::*;

    fn menu(update: Option<&str>, sink: TraySink) -> Menu {
        let spec = TraySpec {
            tooltip: "CloudShot".into(),
            capture: "Capture Screen".into(),
            settings: "Settings".into(),
            check_update: "Check for Updates".into(),
            exit: "Exit".into(),
            update: update.map(Into::into),
            icon: cloudshot::capture::Image {
                width: 0,
                height: 0,
                rgba: Vec::new(),
            },
        };
        Menu { spec, sink }
    }

    fn labels(menu: &Menu) -> Vec<&str> {
        menu.entries()
            .into_iter()
            .map(|(_, e)| match e {
                Entry::Action(a) => menu.label(a),
                Entry::Separator => "---",
            })
            .collect()
    }

    #[test]
    fn menu_offers_check_for_updates_after_settings() {
        let m = menu(None, Arc::new(|_| {}));
        assert_eq!(
            labels(&m),
            [
                "Capture Screen",
                "Settings",
                "Check for Updates",
                "---",
                "Exit"
            ]
        );
        let m = menu(Some("Download CloudShot 9.0"), Arc::new(|_| {}));
        assert_eq!(
            labels(&m)[..3],
            ["Download CloudShot 9.0", "---", "Capture Screen"]
        );
    }

    #[test]
    fn clicking_check_for_updates_sends_its_action() {
        let got = Arc::new(Mutex::new(Vec::new()));
        let sink_got = got.clone();
        let m = menu(None, Arc::new(move |a| sink_got.lock().unwrap().push(a)));
        let (id, _) = m
            .entries()
            .into_iter()
            .find(|(_, e)| matches!(e, Entry::Action(TrayAction::CheckUpdate)))
            .unwrap();
        m.clicked(id, "hovered");
        m.clicked(id, "clicked");
        assert_eq!(*got.lock().unwrap(), [TrayAction::CheckUpdate]);
    }
}
