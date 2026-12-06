//! Notifications for macOS through `NSUserNotificationCenter`.
//!
//! The newer UserNotifications framework needs a signed bundle and a
//! permission prompt, and aborts in an unbundled binary. The deprecated
//! `NSUserNotification` API still delivers notifications from the `.app`
//! bundle and fails softly without one.

#![expect(
    deprecated,
    reason = "NSUserNotification is deprecated but needs no permission prompt"
)]

use objc2_foundation::{NSBundle, NSString, NSUserNotification, NSUserNotificationCenter};

use crate::platform::{NotifierSpec, OnClick};

/// Delivers notifications through the default notification centre.
pub(crate) struct Notifier;

impl Notifier {
    /// Fails outside an app bundle: macOS has no notification centre for
    /// a bare executable (e.g. `cargo run`).
    pub(crate) fn new(_spec: &NotifierSpec) -> Result<Self, String> {
        if NSBundle::mainBundle().bundleIdentifier().is_none() {
            return Err("not running from an app bundle; notifications are disabled".into());
        }
        Ok(Self)
    }

    /// Delivers one notification. Clicks are not reported: they need a
    /// notification-centre delegate, and the tray menu offers the same
    /// action (`on_click` is dropped).
    pub(crate) fn show(
        &self,
        title: &str,
        body: &str,
        _on_click: Option<OnClick>,
    ) -> Result<(), String> {
        let note = NSUserNotification::new();
        note.setTitle(Some(&NSString::from_str(title)));
        note.setInformativeText(Some(&NSString::from_str(body)));
        NSUserNotificationCenter::defaultUserNotificationCenter().deliverNotification(&note);
        Ok(())
    }
}
