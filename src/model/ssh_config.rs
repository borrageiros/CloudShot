//! The subset of OpenSSH's `ssh_config` that an upload needs: `Host` /
//! `Match` blocks, `Include`, `HostName`, `User`, `Port`, `IdentityFile`
//! and `IdentitiesOnly`.
//!
//! Reading files is the caller's job: [`SshConfig::parse`] receives the
//! text and a loader for `Include`.

/// How deep `Include` may nest (OpenSSH uses 16 too).
const MAX_INCLUDE_DEPTH: usize = 16;

/// A parsed `ssh_config`.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SshConfig {
    blocks: Vec<Block>,
}

/// The options that apply to one host, first value wins (as in OpenSSH).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct HostOptions {
    /// Real host name; `%h` already replaced.
    pub host_name: Option<String>,
    /// Remote user.
    pub user: Option<String>,
    /// Port.
    pub port: Option<u16>,
    /// Private keys, in order, unexpanded (`~`, `%d`…).
    pub identity_files: Vec<String>,
    /// Only the listed identities may be used (no agent-only keys).
    pub identities_only: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct Block {
    condition: Condition,
    /// Lower-case keyword and its arguments.
    options: Vec<(String, Vec<String>)>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum Condition {
    Always,
    /// `Host` patterns, or `Match host` / `Match originalhost`.
    Host(Vec<String>),
    /// A `Match` criterion that cannot be evaluated here.
    Never,
}

impl SshConfig {
    /// Parses `text`. `include` receives each `Include` argument (with `~`
    /// still in it) and returns the text of every file it names.
    pub fn parse(text: &str, include: &mut dyn FnMut(&str) -> Vec<String>) -> Self {
        let mut config = Self {
            blocks: vec![Block {
                condition: Condition::Always,
                options: Vec::new(),
            }],
        };
        config.read(text, include, 0);
        config
    }

    fn read(&mut self, text: &str, include: &mut dyn FnMut(&str) -> Vec<String>, depth: usize) {
        for line in text.lines() {
            let Some((keyword, args)) = split_line(line) else {
                continue;
            };
            match keyword.as_str() {
                "host" => self.start(Condition::Host(args)),
                "match" => self.start(match_condition(&args)),
                "include" if depth < MAX_INCLUDE_DEPTH => {
                    let outer = self.condition();
                    for arg in &args {
                        for file in include(arg) {
                            self.read(&file, include, depth + 1);
                        }
                    }
                    // Host lines inside the included file end at its end.
                    if self.condition() != outer {
                        self.start(outer);
                    }
                }
                _ => {
                    if let Some(block) = self.blocks.last_mut() {
                        block.options.push((keyword, args));
                    }
                }
            }
        }
    }

    fn start(&mut self, condition: Condition) {
        self.blocks.push(Block {
            condition,
            options: Vec::new(),
        });
    }

    /// Condition of the block being read.
    fn condition(&self) -> Condition {
        self.blocks
            .last()
            .map_or(Condition::Always, |b| b.condition.clone())
    }

    /// The options for `host` as typed by the user (an alias or a name).
    pub fn query(&self, host: &str) -> HostOptions {
        let mut out = HostOptions::default();
        let applying = self.blocks.iter().filter(|b| b.condition.matches(host));
        for (keyword, args) in applying.flat_map(|b| &b.options) {
            let Some(first) = args.first() else { continue };
            match keyword.as_str() {
                "hostname" if out.host_name.is_none() => {
                    out.host_name = Some(expand_host_tokens(first, host));
                }
                "user" if out.user.is_none() => out.user = Some(first.clone()),
                "port" if out.port.is_none() => out.port = first.parse().ok(),
                "identityfile" => out.identity_files.push(first.clone()),
                "identitiesonly" => out.identities_only |= first.eq_ignore_ascii_case("yes"),
                _ => {}
            }
        }
        out
    }

    /// Whether a `Host` line names `host` literally (no wildcards).
    pub fn has_alias(&self, host: &str) -> bool {
        self.blocks.iter().any(|b| match &b.condition {
            Condition::Host(patterns) => patterns.iter().any(|p| p.eq_ignore_ascii_case(host)),
            _ => false,
        })
    }

    /// Rule 3 of `model::scp::resolve`: the first literal alias of
    /// the first `Host` block whose `HostName` is `host_name`.
    pub fn alias_for_host_name(&self, host_name: &str) -> Option<&str> {
        self.blocks.iter().find_map(|b| {
            let Condition::Host(patterns) = &b.condition else {
                return None;
            };
            let names_it = b.options.iter().any(|(k, a)| {
                k == "hostname" && a.first().is_some_and(|v| v.eq_ignore_ascii_case(host_name))
            });
            if !names_it {
                return None;
            }
            patterns
                .iter()
                .find(|p| !p.starts_with('!') && !p.contains(['*', '?']))
                .map(String::as_str)
        })
    }
}

impl Condition {
    fn matches(&self, host: &str) -> bool {
        match self {
            Self::Always => true,
            Self::Never => false,
            Self::Host(patterns) => {
                let mut positive = false;
                for p in patterns {
                    if let Some(negated) = p.strip_prefix('!') {
                        if matches_pattern(negated, host) {
                            return false;
                        }
                    } else if matches_pattern(p, host) {
                        positive = true;
                    }
                }
                positive
            }
        }
    }
}

/// `Match all`, `Match host a,b` and `Match originalhost a,b` are
/// understood; any other criterion never matches.
fn match_condition(args: &[String]) -> Condition {
    match args {
        [all] if all.eq_ignore_ascii_case("all") => Condition::Always,
        [kind, list]
            if kind.eq_ignore_ascii_case("host") || kind.eq_ignore_ascii_case("originalhost") =>
        {
            Condition::Host(list.split(',').map(String::from).collect())
        }
        _ => Condition::Never,
    }
}

/// `%h` is the host as typed; `%%` is a percent sign.
fn expand_host_tokens(value: &str, host: &str) -> String {
    value
        .replace("%%", "\u{0}")
        .replace("%h", host)
        .replace('\u{0}', "%")
}

/// Keyword (lower case) and arguments. `Key value`, `Key=value` and
/// double-quoted arguments are accepted, as in OpenSSH.
fn split_line(line: &str) -> Option<(String, Vec<String>)> {
    let line = line.trim();
    if line.is_empty() || line.starts_with('#') {
        return None;
    }
    let end = line
        .find(|c: char| c.is_whitespace() || c == '=')
        .unwrap_or(line.len());
    let keyword = line[..end].to_ascii_lowercase();
    let rest = line[end..].trim_start();
    let rest = rest.strip_prefix('=').unwrap_or(rest);
    Some((keyword, split_args(rest)))
}

fn split_args(text: &str) -> Vec<String> {
    let mut args = Vec::new();
    let mut current = String::new();
    let mut quoted = false;
    let mut started = false;
    for c in text.chars() {
        match c {
            '"' => {
                quoted = !quoted;
                started = true;
            }
            c if c.is_whitespace() && !quoted => {
                if started {
                    args.push(std::mem::take(&mut current));
                    started = false;
                }
            }
            c => {
                current.push(c);
                started = true;
            }
        }
    }
    if started {
        args.push(current);
    }
    args
}

/// OpenSSH pattern (hosts, `Include` file names): `*` any run, `?` one
/// character, case-insensitive.
pub fn matches_pattern(pattern: &str, text: &str) -> bool {
    let p: Vec<char> = pattern.to_lowercase().chars().collect();
    let t: Vec<char> = text.to_lowercase().chars().collect();
    let (mut pi, mut ti) = (0, 0);
    let mut star: Option<(usize, usize)> = None;
    while ti < t.len() {
        match p.get(pi) {
            Some('*') => {
                star = Some((pi, ti));
                pi += 1;
            }
            Some(&c) if c == '?' || c == t[ti] => {
                pi += 1;
                ti += 1;
            }
            _ => match star {
                Some((sp, st)) => {
                    pi = sp + 1;
                    ti = st + 1;
                    star = Some((sp, st + 1));
                }
                None => return false,
            },
        }
    }
    p[pi..].iter().all(|&c| c == '*')
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse(text: &str) -> SshConfig {
        SshConfig::parse(text, &mut |_| Vec::new())
    }

    const SAMPLE: &str = "\
# comment
Host web prod-web
    HostName 203.0.113.7
    User deploy
    Port 2222
    IdentityFile ~/.ssh/web_ed25519

Host *.lan !printer.lan
  User pi

Host=quoted
  IdentityFile \"~/My Keys/id\"

Host *
    User fallback
    IdentityFile ~/.ssh/id_default
";

    #[test]
    fn alias_options_come_first_and_star_adds_more() {
        let o = parse(SAMPLE).query("web");
        assert_eq!(o.host_name.as_deref(), Some("203.0.113.7"));
        assert_eq!(o.user.as_deref(), Some("deploy"));
        assert_eq!(o.port, Some(2222));
        assert_eq!(
            o.identity_files,
            vec!["~/.ssh/web_ed25519".to_string(), "~/.ssh/id_default".into()]
        );
    }

    #[test]
    fn wildcards_and_negation_are_honoured() {
        let c = parse(SAMPLE);
        assert_eq!(c.query("NAS.lan").user.as_deref(), Some("pi"));
        assert_eq!(c.query("printer.lan").user.as_deref(), Some("fallback"));
        assert_eq!(c.query("example.org").host_name, None);
    }

    #[test]
    fn equals_sign_and_quotes_are_accepted() {
        let o = parse(SAMPLE).query("quoted");
        assert_eq!(o.identity_files[0], "~/My Keys/id");
    }

    #[test]
    fn host_name_token_is_expanded() {
        let c = parse("Host *.int\n HostName %h.example.com\n");
        assert_eq!(
            c.query("db.int").host_name.as_deref(),
            Some("db.int.example.com")
        );
    }

    #[test]
    fn reverse_lookup_finds_the_alias_of_a_host_name() {
        let c = parse(SAMPLE);
        assert!(c.has_alias("PROD-WEB"));
        assert!(!c.has_alias("203.0.113.7"));
        assert_eq!(c.alias_for_host_name("203.0.113.7"), Some("web"));
        assert_eq!(c.alias_for_host_name("198.51.100.1"), None);
    }

    #[test]
    fn match_blocks_apply_only_when_understood() {
        let c =
            parse("Match host a,b\n User m\nMatch exec \"true\"\n Port 1\nMatch all\n Port 2\n");
        assert_eq!(c.query("b").user.as_deref(), Some("m"));
        assert_eq!(c.query("c").user, None);
        assert_eq!(c.query("c").port, Some(2));
    }

    #[test]
    fn includes_are_read_in_place_and_scoped() {
        let mut asked = Vec::new();
        let c = SshConfig::parse("Include conf.d/*\nHost after\n User late\n", &mut |arg| {
            asked.push(arg.to_string());
            vec!["Host inc\n User included\n".into()]
        });
        assert_eq!(asked, ["conf.d/*"]);
        assert_eq!(c.query("inc").user.as_deref(), Some("included"));
        assert_eq!(c.query("after").user.as_deref(), Some("late"));
    }

    #[test]
    fn include_inside_a_host_block_stays_conditional() {
        let c = SshConfig::parse("Host a\n Include x\n Port 7\n", &mut |_| {
            vec!["User from_include\nHost other\n User other\n".into()]
        });
        let a = c.query("a");
        assert_eq!(a.user.as_deref(), Some("from_include"));
        assert_eq!(a.port, Some(7));
        assert_eq!(c.query("zzz").port, None);
    }

    #[test]
    fn recursive_includes_stop() {
        let c = SshConfig::parse("Include self\n", &mut |_| vec!["Include self\n".into()]);
        assert_eq!(c.query("x"), HostOptions::default());
    }

    #[test]
    fn identities_only_is_read() {
        assert!(parse("IdentitiesOnly yes\n").query("x").identities_only);
        assert!(!parse("IdentitiesOnly no\n").query("x").identities_only);
    }

    #[test]
    fn glob_matches_like_openssh() {
        assert!(matches_pattern("*", "anything"));
        assert!(matches_pattern("10.0.?.*", "10.0.1.25"));
        assert!(!matches_pattern("10.0.?.*", "10.0.12.5"));
        assert!(matches_pattern("a*b*c", "aXXbYYc"));
        assert!(!matches_pattern("a*b", "ab c"));
    }
}
