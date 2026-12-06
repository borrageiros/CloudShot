//! SCP upload over an embedded SSH client (russh) on a worker thread.
//!
//! No OpenSSH executable is needed and no passphrase leaves the process.
//! Decisions (user, keys, remote command, wire
//! format) are in `cloudshot::model::scp`; this file does the I/O:
//! `~/.ssh/config`, key files, the agent, `~/.ssh/known_hosts` and the
//! connection itself.
//! Failures are reported by kind, so the message can say what to fix.

use std::fmt;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

use cloudshot::model::output::ImageFormat;
use cloudshot::model::scp::{self, Ack, AuthHint, Endpoint};
use cloudshot::model::ssh_config::{self, SshConfig};
use cloudshot::settings::Scp;
use russh::client::{self, Handle};
use russh::keys::agent::AgentIdentity;
use russh::keys::{self, HashAlg, PrivateKey, PrivateKeyWithHashAlg, PublicKeyOrCertificate};
use russh::{ChannelMsg, Disconnect};
use tiny_skia::Pixmap;

use super::{Outcome, OutcomeSink, UploadError};
use crate::platform;

/// Longest the TCP connection and key exchange may take.
const CONNECT_TIMEOUT: Duration = Duration::from_secs(15);
/// Longest the whole upload may take.
const UPLOAD_TIMEOUT: Duration = Duration::from_secs(120);
/// Silence from the server after which the connection is dropped.
const INACTIVITY_TIMEOUT: Duration = Duration::from_secs(30);
/// Keychain entry holding the key passphrase (written by the settings).
pub(crate) const PASSPHRASE_SECRET: &str = "scp-key-passphrase";
/// Label of that entry, for keyrings that show one.
pub(crate) const PASSPHRASE_LABEL: &str = "CloudShot SCP key passphrase";

/// One upload: the capture, its remote name and the SCP settings.
pub(crate) struct Request {
    /// The selection with annotations.
    pub(crate) image: Pixmap,
    /// `cloudshot_yyyyMMdd_HHmmss.png`.
    pub(crate) file_name: String,
    /// Host, port, folder, key and clipboard template.
    pub(crate) settings: Scp,
}

/// Why an upload failed. Each variant has its own localised message.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum ScpError {
    /// The host setting is not `user@host` or an alias.
    Destination,
    /// The remote folder setting is unusable.
    RemotePath,
    /// The key file from the settings does not exist.
    KeyMissing(PathBuf),
    /// The key file from the settings is not a supported private key.
    KeyUnreadable(PathBuf),
    /// The stored passphrase does not open the key from the settings.
    KeyPassphrase(PathBuf),
    /// No connection to the server (name, network, refused, timeout).
    Connect {
        /// Host name connected to.
        host: String,
        /// Port connected to.
        port: u16,
    },
    /// The server's key differs from the one in `known_hosts`.
    HostKeyChanged {
        /// Host name connected to.
        host: String,
    },
    /// No key was accepted.
    Auth {
        /// Remote user.
        user: String,
        /// Host name connected to.
        host: String,
        /// Advice for the message.
        hints: Vec<AuthHint>,
    },
    /// The server's `scp` refused the file; its message.
    Remote(String),
    /// The upload took longer than [`UPLOAD_TIMEOUT`].
    Timeout,
    /// Anything else (developer-facing detail).
    Failed(String),
}

impl fmt::Display for ScpError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Destination => write!(f, "invalid destination host"),
            Self::RemotePath => write!(f, "invalid remote path"),
            Self::KeyMissing(p) => write!(f, "key file not found: {}", p.display()),
            Self::KeyUnreadable(p) => write!(f, "cannot read key: {}", p.display()),
            Self::KeyPassphrase(p) => write!(f, "wrong passphrase for {}", p.display()),
            Self::Connect { host, port } => write!(f, "cannot connect to {host}:{port}"),
            Self::HostKeyChanged { host } => write!(f, "host key of {host} changed"),
            Self::Auth { user, host, .. } => write!(f, "authentication failed for {user}@{host}"),
            Self::Remote(m) => write!(f, "remote scp: {m}"),
            Self::Timeout => write!(f, "upload timed out"),
            Self::Failed(m) => write!(f, "upload failed: {m}"),
        }
    }
}

/// Uploads on a worker and reports [`Outcome::Uploaded`] or
/// [`Outcome::UploadFailed`].
pub(crate) fn run(request: Request, sink: OutcomeSink) {
    super::spawn("scp", move || {
        let started = Instant::now();
        let outcome = match upload(&request) {
            Ok(()) => Outcome::Uploaded {
                link: scp::clipboard_text(&request.settings.clipboard_text, &request.file_name),
                file_name: request.file_name,
            },
            Err(e) => {
                tracing::warn!(error = %e, "SCP upload failed");
                Outcome::UploadFailed(UploadError::Scp(e))
            }
        };
        tracing::info!(
            elapsed_ms = started.elapsed().as_millis(),
            "SCP upload finished"
        );
        sink(outcome);
    });
}

/// A key file to try; `explicit` when it comes from the settings, whose
/// problems are reported instead of skipped.
struct KeyFile {
    path: PathBuf,
    explicit: bool,
}

fn upload(request: &Request) -> Result<(), ScpError> {
    let home = directories::BaseDirs::new()
        .map(|d| d.home_dir().to_path_buf())
        .ok_or_else(|| ScpError::Failed("no home folder".into()))?;
    upload_from(
        request,
        &home,
        &|| match platform::read_secret(PASSPHRASE_SECRET) {
            Ok(p) => p,
            Err(e) => {
                tracing::warn!(error = %e, "cannot read the key passphrase from the keychain");
                None
            }
        },
    )
}

/// Reads the passphrase, only when an encrypted key needs it (the keychain
/// may ask the user to unlock it).
type PassphraseSource<'a> = &'a (dyn Fn() -> Option<String> + Sync);

/// Uploads with `home` as the home folder (ssh config, keys, known_hosts).
fn upload_from(
    request: &Request,
    home: &Path,
    passphrase: PassphraseSource<'_>,
) -> Result<(), ScpError> {
    let s = &request.settings;
    let config = read_ssh_config(home);
    let endpoint = scp::resolve(&s.host, s.port, &s.key_path, &config, &local_user())
        .map_err(|_| ScpError::Destination)?;
    let command = scp::sink_command(&s.remote_path).map_err(|_| ScpError::RemotePath)?;
    let home_text = home.to_string_lossy();
    let explicit = !s.key_path.trim().is_empty();
    let keys: Vec<KeyFile> = endpoint
        .identity_files
        .iter()
        .enumerate()
        .map(|(i, raw)| KeyFile {
            path: PathBuf::from(scp::expand_path(raw, &home_text, &endpoint)),
            explicit: explicit && i == 0,
        })
        .collect();
    // A missing key file is reported before connecting.
    if let Some(key) = keys.first().filter(|k| k.explicit && !k.path.is_file()) {
        return Err(ScpError::KeyMissing(key.path.clone()));
    }
    let png = super::save::encode(&request.image, ImageFormat::Png).map_err(ScpError::Failed)?;
    tracing::info!(
        host = %endpoint.host_name,
        port = endpoint.port,
        user = %endpoint.user,
        alias = %endpoint.alias,
        agent = endpoint.use_agent,
        remote_path = %s.remote_path,
        "SCP upload starting"
    );

    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .map_err(|e| ScpError::Failed(format!("cannot start the async runtime: {e}")))?;
    let session = Session {
        endpoint: &endpoint,
        keys: &keys,
        passphrase,
        known_hosts: home.join(".ssh").join("known_hosts"),
    };
    runtime.block_on(async {
        tokio::time::timeout(
            UPLOAD_TIMEOUT,
            session.upload(&command, &request.file_name, &png),
        )
        .await
        .unwrap_or(Err(ScpError::Timeout))
    })
}

/// `~/.ssh/config`, with `Include` files; empty when there is none.
fn read_ssh_config(home: &Path) -> SshConfig {
    let ssh_dir = home.join(".ssh");
    let text = fs::read_to_string(ssh_dir.join("config")).unwrap_or_default();
    SshConfig::parse(&text, &mut |arg| include_files(arg, home, &ssh_dir))
}

/// Texts of the files an `Include` argument names: `~` is the home folder,
/// relative paths are in `~/.ssh`, and the file name may hold wildcards.
fn include_files(arg: &str, home: &Path, ssh_dir: &Path) -> Vec<String> {
    let path = match arg.strip_prefix("~/") {
        Some(rest) => home.join(rest),
        None => ssh_dir.join(arg),
    };
    let name = path.file_name().map(|n| n.to_string_lossy().into_owned());
    let Some(name) = name.filter(|n| n.contains(['*', '?'])) else {
        return fs::read_to_string(&path).into_iter().collect();
    };
    let Some(dir) = path.parent() else {
        return Vec::new();
    };
    let mut files: Vec<PathBuf> = fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .map(|e| e.path())
        .filter(|p| {
            p.file_name()
                .is_some_and(|f| ssh_config::matches_pattern(&name, &f.to_string_lossy()))
        })
        .collect();
    files.sort();
    files
        .iter()
        .filter_map(|p| fs::read_to_string(p).ok())
        .collect()
}

/// The local account name, the remote user when nothing else says one.
fn local_user() -> String {
    std::env::var("USER")
        .or_else(|_| std::env::var("USERNAME"))
        .unwrap_or_default()
}

/// One connection's inputs.
struct Session<'a> {
    endpoint: &'a Endpoint,
    keys: &'a [KeyFile],
    passphrase: PassphraseSource<'a>,
    known_hosts: PathBuf,
}

impl Session<'_> {
    async fn upload(&self, command: &str, file_name: &str, png: &[u8]) -> Result<(), ScpError> {
        let e = self.endpoint;
        let config = Arc::new(client::Config {
            inactivity_timeout: Some(INACTIVITY_TIMEOUT),
            ..Default::default()
        });
        let checker = HostKeyCheck {
            host: e.host_name.clone(),
            port: e.port,
            known_hosts: self.known_hosts.clone(),
        };
        let connecting = client::connect(config, (e.host_name.as_str(), e.port), checker);
        let connect_error = || ScpError::Connect {
            host: e.host_name.clone(),
            port: e.port,
        };
        let mut handle = match tokio::time::timeout(CONNECT_TIMEOUT, connecting).await {
            Ok(Ok(handle)) => handle,
            Ok(Err(HandlerError::HostKeyChanged)) => {
                return Err(ScpError::HostKeyChanged {
                    host: e.host_name.clone(),
                });
            }
            Ok(Err(HandlerError::Ssh(error))) => {
                tracing::warn!(%error, "SSH connection failed");
                return Err(connect_error());
            }
            Err(_) => return Err(connect_error()),
        };
        self.authenticate(&mut handle).await?;
        let result = transfer(&handle, command, file_name, png).await;
        let _ = handle.disconnect(Disconnect::ByApplication, "", "en").await;
        result
    }

    /// Agent keys first, then key files, as `ssh` does.
    async fn authenticate(&self, handle: &mut Handle<HostKeyCheck>) -> Result<(), ScpError> {
        let user = self.endpoint.user.as_str();
        let rsa_hash: Option<HashAlg> = handle
            .best_supported_rsa_hash()
            .await
            .ok()
            .flatten()
            .flatten();
        if self.endpoint.use_agent
            && let Some(mut agent) = platform::ssh_agent().await
        {
            let identities = agent.request_identities().await.unwrap_or_else(|error| {
                tracing::debug!(%error, "cannot list agent keys");
                Vec::new()
            });
            for identity in identities {
                let AgentIdentity::PublicKey { key, .. } = identity else {
                    continue;
                };
                let hash = key.algorithm().is_rsa().then_some(rsa_hash).flatten();
                match handle
                    .authenticate_publickey_with(user, key, hash, &mut agent)
                    .await
                {
                    Ok(r) if r.success() => return Ok(()),
                    Ok(_) => {}
                    Err(error) => tracing::debug!(%error, "agent key refused"),
                }
            }
        }
        let mut locked = false;
        let mut passphrase: Option<Option<String>> = None;
        for key in self.keys {
            let mut read = || passphrase.get_or_insert_with(self.passphrase).clone();
            let secret = match load_key(key, &mut read)? {
                Loaded::Key(k) => k,
                Loaded::Locked => {
                    locked = true;
                    continue;
                }
                Loaded::Skip => continue,
            };
            let key = PrivateKeyWithHashAlg::new(Arc::new(*secret), rsa_hash);
            match handle.authenticate_publickey(user, key).await {
                Ok(r) if r.success() => return Ok(()),
                Ok(_) => {}
                Err(error) => return Err(ScpError::Failed(error.to_string())),
            }
        }
        Err(ScpError::Auth {
            user: user.to_string(),
            host: self.endpoint.host_name.clone(),
            hints: scp::auth_hints(self.endpoint, locked),
        })
    }
}

enum Loaded {
    Key(Box<PrivateKey>),
    /// Encrypted, and no (working) passphrase.
    Locked,
    /// Missing or unusable; not from the settings.
    Skip,
}

fn load_key(
    key: &KeyFile,
    passphrase: &mut dyn FnMut() -> Option<String>,
) -> Result<Loaded, ScpError> {
    if !key.path.is_file() {
        return Ok(Loaded::Skip);
    }
    let unreadable = |error: keys::Error| {
        tracing::debug!(path = %key.path.display(), %error, "key not usable");
        if key.explicit {
            Err(ScpError::KeyUnreadable(key.path.clone()))
        } else {
            Ok(Loaded::Skip)
        }
    };
    match keys::load_secret_key(&key.path, None) {
        Ok(k) => Ok(Loaded::Key(Box::new(k))),
        Err(keys::Error::KeyIsEncrypted) => match passphrase() {
            None => Ok(Loaded::Locked),
            Some(p) => match keys::load_secret_key(&key.path, Some(&p)) {
                Ok(k) => Ok(Loaded::Key(Box::new(k))),
                Err(_) if key.explicit => Err(ScpError::KeyPassphrase(key.path.clone())),
                Err(_) => Ok(Loaded::Locked),
            },
        },
        Err(error) => unreadable(error),
    }
}

/// Sends one file with the SCP protocol to the remote `scp -t`.
async fn transfer(
    handle: &Handle<HostKeyCheck>,
    command: &str,
    file_name: &str,
    png: &[u8],
) -> Result<(), ScpError> {
    let failed = |e: russh::Error| ScpError::Failed(e.to_string());
    let channel = handle.channel_open_session().await.map_err(failed)?;
    channel.exec(true, command).await.map_err(failed)?;
    let mut remote = Remote {
        channel,
        stdout: Vec::new(),
        stderr: Vec::new(),
    };
    remote.ack().await?;
    let header = scp::file_header(png.len(), file_name);
    remote
        .channel
        .data(header.as_bytes())
        .await
        .map_err(failed)?;
    remote.ack().await?;
    remote.channel.data(png).await.map_err(failed)?;
    remote.channel.data(&[0u8][..]).await.map_err(failed)?;
    remote.ack().await?;
    remote.channel.eof().await.map_err(failed)?;
    Ok(())
}

/// The remote `scp` process: its answers on stdout, messages on stderr.
struct Remote {
    channel: russh::Channel<client::Msg>,
    stdout: Vec<u8>,
    stderr: Vec<u8>,
}

impl Remote {
    async fn ack(&mut self) -> Result<(), ScpError> {
        loop {
            if let Some((ack, used)) = scp::parse_ack(&self.stdout) {
                self.stdout.drain(..used);
                return match ack {
                    Ack::Ok => Ok(()),
                    Ack::Error(message) => Err(ScpError::Remote(message)),
                };
            }
            match self.channel.wait().await {
                Some(ChannelMsg::Data { data }) => self.stdout.extend_from_slice(&data),
                Some(ChannelMsg::ExtendedData { data, .. }) => {
                    self.stderr.extend_from_slice(&data);
                }
                Some(ChannelMsg::Failure) => {
                    return Err(ScpError::Remote("the server refused to run scp".into()));
                }
                Some(ChannelMsg::Close) | None => {
                    let message = String::from_utf8_lossy(&self.stderr).trim().to_string();
                    return Err(if message.is_empty() {
                        ScpError::Failed("the server closed the channel".into())
                    } else {
                        ScpError::Remote(message)
                    });
                }
                Some(_) => {}
            }
        }
    }
}

/// Checks the server key against `~/.ssh/known_hosts`.
struct HostKeyCheck {
    host: String,
    port: u16,
    known_hosts: PathBuf,
}

#[derive(Debug)]
enum HandlerError {
    HostKeyChanged,
    Ssh(russh::Error),
}

impl From<russh::Error> for HandlerError {
    fn from(e: russh::Error) -> Self {
        Self::Ssh(e)
    }
}

impl client::Handler for HostKeyCheck {
    type Error = HandlerError;

    async fn check_server_key(
        &mut self,
        key: &PublicKeyOrCertificate,
    ) -> Result<bool, Self::Error> {
        let PublicKeyOrCertificate::PublicKey { key, .. } = key else {
            tracing::warn!("host certificates are not supported");
            return Ok(false);
        };
        match keys::check_known_hosts_path(&self.host, self.port, key, &self.known_hosts) {
            Ok(true) => Ok(true),
            Ok(false) => {
                // Like StrictHostKeyChecking=accept-new: new hosts are learned,
                // changed keys are refused.
                match keys::known_hosts::learn_known_hosts_path(
                    &self.host,
                    self.port,
                    key,
                    &self.known_hosts,
                ) {
                    Ok(()) => tracing::info!(host = %self.host, "new host key recorded"),
                    Err(error) => tracing::warn!(%error, "cannot record the host key"),
                }
                Ok(true)
            }
            Err(keys::Error::KeyChanged { line }) => {
                tracing::warn!(host = %self.host, line, "host key changed");
                Err(HandlerError::HostKeyChanged)
            }
            Err(error) => Err(HandlerError::Ssh(error.into())),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Uploads a small image to a real server. Set:
    /// - `CLOUDSHOT_SCP_HOST`, `CLOUDSHOT_SCP_PORT`, `CLOUDSHOT_SCP_PATH`,
    ///   `CLOUDSHOT_SCP_KEY` (may be empty): the SCP settings;
    /// - `CLOUDSHOT_SCP_HOME`: the home folder (`.ssh/config`,
    ///   `known_hosts`);
    /// - `CLOUDSHOT_SCP_PASSPHRASE` (optional): the stored passphrase;
    /// - `CLOUDSHOT_SCP_EXPECT` (optional): the start of the expected
    ///   `Debug` of the result; `Ok` by default.
    ///
    /// Then run `cargo test --bin cloudshot -- --ignored uploads_to_a_server`.
    #[test]
    #[ignore = "needs an SSH server"]
    fn uploads_to_a_server() {
        let var = |name: &str| std::env::var(name).unwrap_or_default();
        let mut image = Pixmap::new(40, 20).unwrap();
        image.fill(tiny_skia::Color::from_rgba8(200, 30, 30, 255));
        let request = Request {
            image,
            file_name: "cloudshot_test.png".into(),
            settings: Scp {
                host: var("CLOUDSHOT_SCP_HOST"),
                port: var("CLOUDSHOT_SCP_PORT").parse().unwrap_or(22),
                remote_path: var("CLOUDSHOT_SCP_PATH"),
                key_path: var("CLOUDSHOT_SCP_KEY"),
                clipboard_text: String::new(),
            },
        };
        let passphrase = std::env::var("CLOUDSHOT_SCP_PASSPHRASE").ok();
        let home = PathBuf::from(var("CLOUDSHOT_SCP_HOME"));
        let result = upload_from(&request, &home, &|| passphrase.clone());
        let expect = std::env::var("CLOUDSHOT_SCP_EXPECT").unwrap_or_else(|_| "Ok".into());
        let got = format!("{result:?}");
        println!("result: {got}");
        assert!(got.starts_with(&expect), "expected {expect}, got {got}");
    }
}
