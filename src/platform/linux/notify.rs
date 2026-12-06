//! Desktop notifications over D-Bus (`org.freedesktop.Notifications`),
//! shown by every Linux desktop (GNOME, KDE, XFCE, notification daemons
//! such as dunst or mako). A clickable notification carries the
//! `default` action; the server reports the click with `ActionInvoked`.

use std::collections::HashMap;

use futures_util::StreamExt;
use zbus::{Connection, Proxy, Variant};

use crate::platform::{NotifierSpec, OnClick};

const DESTINATION: &str = "org.freedesktop.Notifications";
const PATH: &str = "/org/freedesktop/Notifications";

/// A session bus connection used to post notifications.
pub(crate) struct Notifier {
    conn: Connection,
    app_name: String,
}

impl Notifier {
    /// Connects to the session bus.
    pub(crate) fn new(spec: &NotifierSpec) -> Result<Self, String> {
        let conn = zbus::block_on(Connection::session())
            .map_err(|e| format!("cannot connect to the session bus: {e}"))?;
        Ok(Self {
            conn,
            app_name: spec.app_name.clone(),
        })
    }

    /// Posts one notification; `on_click` runs if the user clicks it.
    pub(crate) fn show(
        &self,
        title: &str,
        body: &str,
        on_click: Option<OnClick>,
    ) -> Result<(), String> {
        let hints: HashMap<&str, Variant<'_>> = HashMap::new();
        // The `default` action is the click on the notification itself;
        // its label is not shown by most servers.
        let actions: Vec<&str> = if on_click.is_some() {
            vec!["default", title]
        } else {
            Vec::new()
        };
        zbus::block_on(async {
            let proxy = Proxy::new(&self.conn, DESTINATION, PATH, DESTINATION).await?;
            // Subscribed before posting, so a quick click is not missed.
            let clicks = match on_click {
                Some(f) => Some((proxy.receive_signal("ActionInvoked").await?, f)),
                None => None,
            };
            // app_name, replaces_id, app_icon, summary, body, actions,
            // hints, expire_timeout (-1: server default).
            let id: u32 = proxy
                .call(
                    "Notify",
                    &(
                        self.app_name.as_str(),
                        0u32,
                        "cloudshot",
                        title,
                        body,
                        actions,
                        hints,
                        -1i32,
                    ),
                )
                .await?;
            if let Some((stream, f)) = clicks {
                wait_for_click(stream, id, f);
            }
            Ok::<(), zbus::Error>(())
        })
        .map_err(|e| format!("cannot post the notification: {e}"))
    }
}

/// Waits on its own thread for the click on notification `id`. The thread
/// lives as long as the process (one per clickable notification, which is
/// only the update one).
fn wait_for_click(mut stream: zbus::proxy::SignalStream<'static>, id: u32, f: OnClick) {
    let spawned = std::thread::Builder::new()
        .name("notification-click".into())
        .spawn(move || {
            zbus::block_on(async {
                while let Some(message) = stream.next().await {
                    let body = message.body();
                    if let Ok((clicked, _action)) = body.deserialize::<(u32, String)>()
                        && clicked == id
                    {
                        f();
                        return;
                    }
                }
            });
        });
    if let Err(e) = spawned {
        tracing::warn!(error = %e, "cannot wait for notification clicks");
    }
}
