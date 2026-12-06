//! SCP upload: where to connect, what to run remotely, the SCP wire format,
//! the clipboard link and the hints for an authentication failure.
//!
//! The binary speaks SSH itself (no `scp` executable), so the decisions an
//! `scp` client would make (user, key files, remote command) are made here.
//! See docs/BEHAVIOUR.md § SCP details.

use super::ssh_config::SshConfig;

/// Port used when the settings give 0.
pub const DEFAULT_PORT: u16 = 22;

/// Keys tried when neither the settings nor the ssh config name one
/// (OpenSSH's defaults, minus the obsolete DSA key).
pub const DEFAULT_IDENTITY_FILES: [&str; 3] =
    ["~/.ssh/id_ed25519", "~/.ssh/id_ecdsa", "~/.ssh/id_rsa"];

/// Where the remote user name came from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UserSource {
    /// `user@` in the configured host.
    Host,
    /// `User` in the ssh config.
    Config,
    /// Nothing said: the local user name, as `ssh` does.
    Local,
}

/// Everything needed to open the connection.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Endpoint {
    /// Name the ssh config was queried with (alias or host).
    pub alias: String,
    /// Host to connect to.
    pub host_name: String,
    /// Port to connect to.
    pub port: u16,
    /// Remote user.
    pub user: String,
    /// Where [`Self::user`] came from.
    pub user_source: UserSource,
    /// Whether the reverse lookup (rule 3 of [`resolve`]) replaced the
    /// configured host by an ssh config alias.
    pub via_alias: bool,
    /// Key files to try in order, unexpanded (see [`expand_path`]). The
    /// first is the one from the settings when there is one.
    pub identity_files: Vec<String>,
    /// Whether keys offered by the SSH agent may be used.
    pub use_agent: bool,
}

/// Why the configured destination cannot be used.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DestinationError {
    /// No host.
    Empty,
    /// Spaces, control characters, or an empty part around `@`.
    Invalid,
}

/// Resolves the configured host (`user@host`, `host` or an ssh config
/// alias) like `ssh` would, with these rules on top:
///
/// 1. `user@host` is used as typed (config still supplies key and name);
/// 2. a `Host` alias is used as typed;
/// 3. a name that is the `HostName` of an alias is replaced by that alias;
/// 4. anything else is used as typed.
///
/// The port always comes from the settings (like `scp -P`), 0 meaning
/// 22. `key_path` (from the settings, may be empty) is tried before
/// the config's keys.
pub fn resolve(
    host: &str,
    port: u16,
    key_path: &str,
    config: &SshConfig,
    local_user: &str,
) -> Result<Endpoint, DestinationError> {
    let host = host.trim();
    if host.is_empty() {
        return Err(DestinationError::Empty);
    }
    if host.chars().any(|c| c.is_whitespace() || c.is_control()) {
        return Err(DestinationError::Invalid);
    }
    let (user, name) = match host.rsplit_once('@') {
        Some((u, h)) if u.is_empty() || h.is_empty() => return Err(DestinationError::Invalid),
        Some((u, h)) => (Some(u), h),
        None => (None, host),
    };

    let mut alias = name.to_string();
    let mut via_alias = false;
    if user.is_none()
        && !config.has_alias(name)
        && let Some(a) = config.alias_for_host_name(name)
    {
        alias = a.to_string();
        via_alias = true;
    }

    let options = config.query(&alias);
    let (user, user_source) = match (user, options.user) {
        (Some(u), _) => (u.to_string(), UserSource::Host),
        (None, Some(u)) => (u, UserSource::Config),
        (None, None) => (local_user.to_string(), UserSource::Local),
    };
    let mut identity_files = Vec::new();
    let key_path = key_path.trim();
    if !key_path.is_empty() {
        identity_files.push(key_path.to_string());
    }
    identity_files.extend(options.identity_files);
    if identity_files.is_empty() {
        identity_files.extend(DEFAULT_IDENTITY_FILES.map(String::from));
    }
    Ok(Endpoint {
        host_name: options.host_name.unwrap_or_else(|| alias.clone()),
        alias,
        port: if port == 0 { DEFAULT_PORT } else { port },
        user,
        user_source,
        via_alias,
        identity_files,
        use_agent: !options.identities_only,
    })
}

/// Expands a key path: a leading `~` and `%d` are the home folder, `%h`
/// the host name, `%r` the remote user, `%%` a percent sign.
pub fn expand_path(path: &str, home: &str, endpoint: &Endpoint) -> String {
    let path = match path.strip_prefix('~') {
        Some(rest) if rest.is_empty() || rest.starts_with(['/', '\\']) => format!("{home}{rest}"),
        _ => path.to_string(),
    };
    path.replace("%%", "\u{0}")
        .replace("%d", home)
        .replace("%h", &endpoint.host_name)
        .replace("%r", &endpoint.user)
        .replace('\u{0}', "%")
}

/// The remote folder is unusable (line breaks or NUL would break the
/// remote command).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct InvalidRemotePath;

/// The remote command that receives one file into `remote_path`.
///
/// An empty path uploads to the remote home folder. `-d`
/// makes the server reject a folder that does not exist instead of
/// creating a file with the folder's name.
pub fn sink_command(remote_path: &str) -> Result<String, InvalidRemotePath> {
    let path = remote_path.trim();
    if path.chars().any(char::is_control) {
        return Err(InvalidRemotePath);
    }
    let target = if path.is_empty() || path == "~" {
        ".".to_string()
    } else if let Some(rest) = path.strip_prefix("~/") {
        // The remote shell expands `~` only outside quotes.
        format!("~/{}", shell_quote(rest))
    } else {
        shell_quote(path)
    };
    Ok(format!("scp -d -t -- {target}"))
}

/// POSIX single quoting.
fn shell_quote(s: &str) -> String {
    format!("'{}'", s.replace('\'', r"'\''"))
}

/// The SCP header announcing one file (mode 0644).
pub fn file_header(size: usize, name: &str) -> String {
    format!("C0644 {size} {name}\n")
}

/// The server's answer to each SCP step.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Ack {
    /// Go on.
    Ok,
    /// A problem; the transfer stops. The server's message.
    Error(String),
}

/// Reads one answer from the start of `buf`. `None` until it is complete;
/// otherwise the answer and how many bytes it used.
///
/// `0` is success; `1` (warning) and `2` (fatal) are followed by a message
/// line. Anything else is unexpected output (a login banner, a missing
/// `scp`), read up to the end of its line.
pub fn parse_ack(buf: &[u8]) -> Option<(Ack, usize)> {
    let &first = buf.first()?;
    if first == 0 {
        return Some((Ack::Ok, 1));
    }
    let start = usize::from(matches!(first, 1 | 2));
    let line = &buf[start..];
    let end = line.iter().position(|&b| b == b'\n')?;
    let text = String::from_utf8_lossy(&line[..end]).trim().to_string();
    Some((Ack::Error(text), start + end + 1))
}

/// Text for the clipboard after an upload: only when the template
/// contains `<image>`, which becomes the file name (a template without it
/// is not a link).
pub fn clipboard_text(template: &str, file_name: &str) -> Option<String> {
    template
        .contains("<image>")
        .then(|| template.replace("<image>", file_name))
}

/// Advice added to an authentication failure.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AuthHint {
    /// The host came from this ssh config alias.
    ResolvedFrom(String),
    /// No user was given anywhere: suggest `user@server` or an alias.
    UseUserAtHost,
    /// A key was skipped because it needs a passphrase.
    SetPassphrase,
}

/// Hints for a failed login to `endpoint`; `locked_key` says whether an
/// encrypted key had to be skipped.
pub fn auth_hints(endpoint: &Endpoint, locked_key: bool) -> Vec<AuthHint> {
    let mut hints = Vec::new();
    if endpoint.via_alias {
        hints.push(AuthHint::ResolvedFrom(endpoint.alias.clone()));
    } else if endpoint.user_source == UserSource::Local {
        hints.push(AuthHint::UseUserAtHost);
    }
    if locked_key {
        hints.push(AuthHint::SetPassphrase);
    }
    hints
}

#[cfg(test)]
mod tests {
    use super::*;

    const CONFIG: &str = "\
Host web
    HostName 203.0.113.7
    User deploy
    IdentityFile ~/.ssh/web
Host locked
    HostName locked.example
    IdentitiesOnly yes
";

    fn config() -> SshConfig {
        SshConfig::parse(CONFIG, &mut |_| Vec::new())
    }

    fn endpoint(host: &str) -> Endpoint {
        resolve(host, 22, "", &config(), "me").unwrap()
    }

    #[test]
    fn user_at_host_is_kept_and_config_still_applies() {
        let e = endpoint("root@web");
        assert_eq!((e.user.as_str(), e.user_source), ("root", UserSource::Host));
        assert_eq!(e.host_name, "203.0.113.7");
        assert_eq!(e.identity_files, ["~/.ssh/web"]);
    }

    #[test]
    fn an_alias_uses_its_config() {
        let e = endpoint("web");
        assert_eq!(e.user, "deploy");
        assert_eq!(e.user_source, UserSource::Config);
        assert!(!e.via_alias);
    }

    #[test]
    fn a_host_name_is_mapped_back_to_its_alias() {
        let e = endpoint("203.0.113.7");
        assert_eq!(e.alias, "web");
        assert!(e.via_alias);
        assert_eq!(e.user, "deploy");
        // With a user given, the name is used as typed.
        assert!(!endpoint("x@203.0.113.7").via_alias);
    }

    #[test]
    fn unknown_hosts_use_the_local_user_and_default_keys() {
        let e = endpoint("example.org");
        assert_eq!((e.user.as_str(), e.user_source), ("me", UserSource::Local));
        assert_eq!(e.host_name, "example.org");
        assert_eq!(e.identity_files, DEFAULT_IDENTITY_FILES.map(String::from));
        assert!(e.use_agent);
    }

    #[test]
    fn settings_key_comes_first_and_port_zero_means_22() {
        let e = resolve(" web ", 0, " ~/k ", &config(), "me").unwrap();
        assert_eq!(e.identity_files, ["~/k", "~/.ssh/web"]);
        assert_eq!(e.port, 22);
        assert_eq!(
            resolve("web", 2200, "", &config(), "me").unwrap().port,
            2200
        );
    }

    #[test]
    fn identities_only_disables_the_agent() {
        assert!(!endpoint("locked").use_agent);
    }

    #[test]
    fn bad_destinations_are_rejected() {
        let c = config();
        assert_eq!(
            resolve("  ", 22, "", &c, "me"),
            Err(DestinationError::Empty)
        );
        for bad in ["@host", "user@", "a b", "a\nb"] {
            assert_eq!(
                resolve(bad, 22, "", &c, "me"),
                Err(DestinationError::Invalid),
                "{bad}"
            );
        }
    }

    #[test]
    fn key_paths_are_expanded() {
        let e = endpoint("web");
        assert_eq!(expand_path("~/.ssh/id", "/home/me", &e), "/home/me/.ssh/id");
        assert_eq!(
            expand_path("%d/k_%r@%h", "/h", &e),
            "/h/k_deploy@203.0.113.7"
        );
        assert_eq!(expand_path("~other/k", "/h", &e), "~other/k");
        assert_eq!(expand_path("C:\\k%%", "/h", &e), "C:\\k%");
    }

    #[test]
    fn remote_folder_is_quoted_and_empty_means_home() {
        assert_eq!(sink_command("").unwrap(), "scp -d -t -- .");
        assert_eq!(sink_command(" ~ ").unwrap(), "scp -d -t -- .");
        assert_eq!(
            sink_command("/var/www/it's here/").unwrap(),
            r"scp -d -t -- '/var/www/it'\''s here/'"
        );
        assert_eq!(sink_command("~/shots").unwrap(), "scp -d -t -- ~/'shots'");
        assert_eq!(sink_command("a\nb"), Err(InvalidRemotePath));
    }

    #[test]
    fn header_announces_the_file() {
        assert_eq!(
            file_header(1234, "cloudshot_x.png"),
            "C0644 1234 cloudshot_x.png\n"
        );
    }

    #[test]
    fn acks_are_read_incrementally() {
        assert_eq!(parse_ack(b""), None);
        assert_eq!(parse_ack(b"\0rest"), Some((Ack::Ok, 1)));
        assert_eq!(parse_ack(b"\x01scp: /x: No such"), None);
        assert_eq!(
            parse_ack(b"\x01scp: /x: No such file\n"),
            Some((Ack::Error("scp: /x: No such file".into()), 23))
        );
        assert_eq!(
            parse_ack(b"Welcome!\n"),
            Some((Ack::Error("Welcome!".into()), 9))
        );
    }

    #[test]
    fn clipboard_gets_the_template_only_with_the_placeholder() {
        assert_eq!(
            clipboard_text("https://x.org/s/<image>", "a.png").as_deref(),
            Some("https://x.org/s/a.png")
        );
        assert_eq!(clipboard_text("https://x.org/", "a.png"), None);
        assert_eq!(clipboard_text("", "a.png"), None);
    }

    #[test]
    fn auth_hints_follow_the_specification() {
        assert_eq!(
            auth_hints(&endpoint("203.0.113.7"), false),
            [AuthHint::ResolvedFrom("web".into())]
        );
        assert_eq!(
            auth_hints(&endpoint("example.org"), true),
            [AuthHint::UseUserAtHost, AuthHint::SetPassphrase]
        );
        assert!(auth_hints(&endpoint("root@example.org"), false).is_empty());
    }
}
