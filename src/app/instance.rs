//! Single instance and request forwarding.
//!
//! The first process listens on a per-user local socket (a named pipe on
//! Windows, the abstract namespace on Linux, `/tmp` on macOS). A later
//! launch connects, sends one request line and exits. The settings window
//! uses the same channel to say it saved the settings.

use std::io::{self, BufRead, BufReader, Write};

use interprocess::local_socket::prelude::*;
use interprocess::local_socket::{GenericNamespaced, Listener, ListenerOptions, Stream};

/// What a second launch asks the running instance to do.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Request {
    /// `cloudshot --capture`.
    Capture,
    /// Plain `cloudshot`: nothing to do, the app is already running.
    Activate,
    /// The settings window saved `settings.toml`: apply it now.
    Reload,
}

impl Request {
    fn line(self) -> &'static str {
        match self {
            Request::Capture => "capture",
            Request::Activate => "activate",
            Request::Reload => "reload",
        }
    }

    fn parse(line: &str) -> Option<Self> {
        match line.trim() {
            "capture" => Some(Request::Capture),
            "activate" => Some(Request::Activate),
            "reload" => Some(Request::Reload),
            _ => None,
        }
    }
}

/// Result of [`acquire`].
pub(crate) enum Acquired {
    /// This process is the instance; serve the listener.
    Primary(Listener),
    /// Another instance got the request; exit.
    Forwarded,
}

/// Becomes the single instance, or forwards `request` to the running one.
pub(crate) fn acquire(request: Request) -> io::Result<Acquired> {
    if send(request).is_ok() {
        return Ok(Acquired::Forwarded);
    }
    let socket = socket_name();
    let name = || socket.as_str().to_ns_name::<GenericNamespaced>();
    // Nobody answered, so a leftover socket file (macOS, after a crash) is
    // stale and may be replaced.
    let listener = ListenerOptions::new()
        .name(name()?)
        .try_overwrite(true)
        .create_sync()?;
    Ok(Acquired::Primary(listener))
}

/// Sends `request` to the running instance. Fails when none is running.
pub(crate) fn send(request: Request) -> io::Result<()> {
    let socket = socket_name();
    let mut stream = Stream::connect(socket.as_str().to_ns_name::<GenericNamespaced>()?)?;
    stream.write_all(format!("{}\n", request.line()).as_bytes())?;
    stream.flush()
}

/// Serves forwarded requests on a background thread.
pub(crate) fn serve(
    listener: Listener,
    on_request: impl Fn(Request) + Send + Sync + 'static,
) -> io::Result<()> {
    let on_request = std::sync::Arc::new(on_request);
    std::thread::Builder::new()
        .name("instance".into())
        .spawn(move || {
            for conn in listener.incoming() {
                let Ok(conn) = conn else { continue };
                let on_request = on_request.clone();
                // One short-lived thread per client, so a client that never
                // writes cannot block the others.
                let _ = std::thread::Builder::new()
                    .name("instance-client".into())
                    .spawn(move || {
                        let mut line = String::new();
                        if BufReader::new(conn).read_line(&mut line).is_ok() {
                            match Request::parse(&line) {
                                Some(r) => {
                                    tracing::info!(request = ?r, "instance request received");
                                    on_request(r);
                                }
                                None => tracing::warn!(line, "unknown instance request"),
                            }
                        }
                    });
            }
        })
        .map(drop)
}

/// Per-user name, so two users on one machine get one instance each.
fn socket_name() -> String {
    let user: String = std::env::var("USER")
        .or_else(|_| std::env::var("USERNAME"))
        .unwrap_or_default()
        .chars()
        .filter(char::is_ascii_alphanumeric)
        .collect();
    format!("cloudshot-{user}.sock")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn requests_roundtrip() {
        for r in [Request::Capture, Request::Activate, Request::Reload] {
            assert_eq!(Request::parse(&format!("{}\n", r.line())), Some(r));
        }
        assert_eq!(Request::parse("rm -rf"), None);
    }

    #[test]
    fn socket_name_is_safe() {
        let n = socket_name();
        assert!(n.starts_with("cloudshot-") && n.ends_with(".sock"));
        assert!(!n.contains('/') && !n.contains('\\'));
    }
}
