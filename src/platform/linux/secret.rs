//! Secrets in the desktop keyring over D-Bus (`org.freedesktop.secrets`:
//! GNOME Keyring, KWallet, KeePassXC). Items carry the attributes
//! `service=CloudShot` and `account=<name>`, so
//! `secret-tool lookup service CloudShot account <name>` finds them.
//!
//! New items go to the default collection (the login keyring).
//!
//! The secret travels with the "plain" algorithm: the session bus is
//! private to the user, which is what libsecret assumes as well.

use std::collections::HashMap;

use futures_util::StreamExt;
use zbus::{Connection, OwnedObjectPath, OwnedVariant, Proxy, Variant};

const BUS_NAME: &str = "org.freedesktop.secrets";
const SERVICE_PATH: &str = "/org/freedesktop/secrets";
const SERVICE: &str = "org.freedesktop.Secret.Service";
/// Value of the `service` attribute.
const APP: &str = "CloudShot";

/// The secret stored under `name`; `None` when there is none, or when the
/// user refuses to unlock the keyring.
pub(crate) fn read_secret(name: &str) -> Result<Option<String>, String> {
    zbus::block_on(read(name)).map_err(|e| format!("secret service: {e}"))
}

async fn read(name: &str) -> zbus::Result<Option<String>> {
    let conn = Connection::session().await?;
    let service = Proxy::new(&conn, BUS_NAME, SERVICE_PATH, SERVICE).await?;
    let attributes: HashMap<&str, &str> = HashMap::from([("service", APP), ("account", name)]);
    let (unlocked, locked): (Vec<OwnedObjectPath>, Vec<OwnedObjectPath>) =
        service.call("SearchItems", &(attributes,)).await?;
    let item = match (unlocked.into_iter().next(), locked.into_iter().next()) {
        (Some(item), _) => item,
        (None, Some(item)) if unlock(&conn, &service, &item).await? => item,
        _ => return Ok(None),
    };
    let (_, session): (OwnedVariant, OwnedObjectPath) = service
        .call("OpenSession", &("plain", Variant::from("")))
        .await?;
    let item_proxy = Proxy::new(
        &conn,
        BUS_NAME,
        item.as_ref(),
        "org.freedesktop.Secret.Item",
    )
    .await?;
    let secret: zbus::Result<(OwnedObjectPath, Vec<u8>, Vec<u8>, String)> =
        item_proxy.call("GetSecret", &(&session,)).await;
    close_session(&conn, &session).await;
    let (_, _, value, _) = secret?;
    String::from_utf8(value)
        .map(Some)
        .map_err(|_| zbus::Error::Failure("the secret is not UTF-8".into()))
}

/// Stores `value` under `name`, replacing any previous one.
pub(crate) fn write_secret(name: &str, label: &str, value: &str) -> Result<(), String> {
    zbus::block_on(write(name, label, value)).map_err(|e| format!("secret service: {e}"))
}

/// Removes the secret stored under `name`, if any.
pub(crate) fn delete_secret(name: &str) -> Result<(), String> {
    zbus::block_on(delete(name)).map_err(|e| format!("secret service: {e}"))
}

async fn write(name: &str, label: &str, value: &str) -> zbus::Result<()> {
    let conn = Connection::session().await?;
    let service = Proxy::new(&conn, BUS_NAME, SERVICE_PATH, SERVICE).await?;
    let collection: OwnedObjectPath = service.call("ReadAlias", &("default",)).await?;
    if collection.as_str() == "/" {
        return Err(zbus::Error::Failure("no default keyring".into()));
    }
    if !unlock(&conn, &service, &collection).await? {
        return Err(zbus::Error::Failure("the keyring stayed locked".into()));
    }
    let (_, session): (OwnedVariant, OwnedObjectPath) = service
        .call("OpenSession", &("plain", Variant::from("")))
        .await?;
    let attributes: HashMap<&str, &str> = HashMap::from([("service", APP), ("account", name)]);
    let properties: HashMap<&str, Variant<'_>> = HashMap::from([
        ("org.freedesktop.Secret.Item.Label", Variant::from(label)),
        (
            "org.freedesktop.Secret.Item.Attributes",
            Variant::from(attributes),
        ),
    ]);
    let secret = (&session, Vec::<u8>::new(), value.as_bytes(), "text/plain");
    let collection_proxy = Proxy::new(
        &conn,
        BUS_NAME,
        collection.as_ref(),
        "org.freedesktop.Secret.Collection",
    )
    .await?;
    let created: zbus::Result<(OwnedObjectPath, OwnedObjectPath)> = collection_proxy
        .call("CreateItem", &(properties, secret, true))
        .await;
    close_session(&conn, &session).await;
    let (_, prompt) = created?;
    if prompt.as_str() != "/" && !run_prompt(&conn, &prompt).await? {
        return Err(zbus::Error::Failure(
            "the keyring prompt was dismissed".into(),
        ));
    }
    Ok(())
}

async fn delete(name: &str) -> zbus::Result<()> {
    let conn = Connection::session().await?;
    let service = Proxy::new(&conn, BUS_NAME, SERVICE_PATH, SERVICE).await?;
    let attributes: HashMap<&str, &str> = HashMap::from([("service", APP), ("account", name)]);
    let (unlocked, locked): (Vec<OwnedObjectPath>, Vec<OwnedObjectPath>) =
        service.call("SearchItems", &(attributes,)).await?;
    for item in unlocked.iter().chain(&locked) {
        let proxy = Proxy::new(
            &conn,
            BUS_NAME,
            item.as_ref(),
            "org.freedesktop.Secret.Item",
        )
        .await?;
        let prompt: OwnedObjectPath = proxy.call("Delete", &()).await?;
        if prompt.as_str() != "/" {
            run_prompt(&conn, &prompt).await?;
        }
    }
    Ok(())
}

async fn close_session(conn: &Connection, session: &OwnedObjectPath) {
    if let Ok(proxy) = Proxy::new(
        conn,
        BUS_NAME,
        session.as_ref(),
        "org.freedesktop.Secret.Session",
    )
    .await
    {
        let _: zbus::Result<()> = proxy.call("Close", &()).await;
    }
}

/// Unlocks `item`, letting the keyring ask the user if it needs to.
async fn unlock(
    conn: &Connection,
    service: &Proxy<'_>,
    item: &OwnedObjectPath,
) -> zbus::Result<bool> {
    let (unlocked, prompt): (Vec<OwnedObjectPath>, OwnedObjectPath) =
        service.call("Unlock", &(vec![item],)).await?;
    if !unlocked.is_empty() {
        return Ok(true);
    }
    if prompt.as_str() == "/" {
        return Ok(false);
    }
    run_prompt(conn, &prompt).await
}

/// Shows a keyring prompt; `false` when the user dismisses it.
async fn run_prompt(conn: &Connection, prompt: &OwnedObjectPath) -> zbus::Result<bool> {
    let prompt = Proxy::new(
        conn,
        BUS_NAME,
        prompt.as_ref(),
        "org.freedesktop.Secret.Prompt",
    )
    .await?;
    let mut completed = prompt.receive_signal("Completed").await?;
    let _: () = prompt.call("Prompt", &("",)).await?;
    let Some(message) = completed.next().await else {
        return Ok(false);
    };
    let (dismissed, _): (bool, OwnedVariant) = message.body().deserialize()?;
    Ok(!dismissed)
}

#[cfg(test)]
mod tests {
    /// Writes, reads and deletes a secret. Needs a Secret Service with an
    /// unlocked default keyring. Run with
    /// `cargo test --bin cloudshot -- --ignored writes_reads_and_deletes`.
    #[test]
    #[ignore = "needs a Secret Service on the session bus"]
    fn writes_reads_and_deletes() {
        let name = "cloudshot-roundtrip";
        super::write_secret(name, "CloudShot test", "first").unwrap();
        super::write_secret(name, "CloudShot test", "sécond").unwrap();
        assert_eq!(super::read_secret(name).unwrap().as_deref(), Some("sécond"));
        super::delete_secret(name).unwrap();
        assert_eq!(super::read_secret(name).unwrap(), None);
    }

    /// Needs a Secret Service with an item stored by
    /// `secret-tool store --label=test service CloudShot account cloudshot-test`
    /// holding the value of `CLOUDSHOT_SECRET_EXPECT`. Run with
    /// `cargo test --bin cloudshot -- --ignored reads_a_stored_secret`.
    #[test]
    #[ignore = "needs a Secret Service on the session bus"]
    fn reads_a_stored_secret() {
        let expected = std::env::var("CLOUDSHOT_SECRET_EXPECT").unwrap();
        assert_eq!(
            super::read_secret("cloudshot-test").unwrap(),
            Some(expected)
        );
        assert_eq!(super::read_secret("cloudshot-missing").unwrap(), None);
    }
}
