//! Update check rules: release tag parsing and version comparison.
//!
//! The HTTP request lives in the binary (`actions/update.rs`); this module
//! decides what the answer means.

use std::cmp::Ordering;
use std::fmt;

/// GitHub API endpoint for the latest (non pre-release) release.
pub const LATEST_RELEASE_URL: &str =
    "https://api.github.com/repos/borrageiros/CloudShot/releases/latest";

/// The update link always opens the download page, never the release
/// itself: the page picks the right file for the visitor's system.
pub const DOWNLOAD_PAGE_URL: &str = "https://borrageiros.github.io/CloudShot/";

/// User-Agent of the update check (GitHub requires one).
pub const USER_AGENT: &str = "CloudShot-UpdateChecker";

/// A dotted numeric version such as `2.10` or `3.0.0`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Version(Vec<u64>);

impl Version {
    /// The first `\d+(\.\d+)*` run of `raw` (`v3.0.0` → `3.0.0`,
    /// `release-2.10` → `2.10`). `None` when
    /// there are no digits or a number does not fit.
    pub fn parse(raw: &str) -> Option<Self> {
        let start = raw.find(|c: char| c.is_ascii_digit())?;
        let mut parts = Vec::new();
        let mut rest = &raw[start..];
        loop {
            let end = rest
                .find(|c: char| !c.is_ascii_digit())
                .unwrap_or(rest.len());
            parts.push(rest[..end].parse().ok()?);
            rest = &rest[end..];
            // A dot only continues the version when a digit follows it.
            match rest.strip_prefix('.') {
                Some(next) if next.starts_with(|c: char| c.is_ascii_digit()) => rest = next,
                _ => break,
            }
        }
        Some(Self(parts))
    }
}

impl Ord for Version {
    /// Numeric, component by component (2.10 > 2.9).
    ///
    /// Missing components count as 0, so `3.0` equals `3.0.0`.
    fn cmp(&self, other: &Self) -> Ordering {
        let len = self.0.len().max(other.0.len());
        (0..len)
            .map(|i| {
                let a = self.0.get(i).copied().unwrap_or(0);
                let b = other.0.get(i).copied().unwrap_or(0);
                a.cmp(&b)
            })
            .find(|o| o.is_ne())
            .unwrap_or(Ordering::Equal)
    }
}

impl PartialOrd for Version {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

impl fmt::Display for Version {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        for (i, part) in self.0.iter().enumerate() {
            if i > 0 {
                f.write_str(".")?;
            }
            write!(f, "{part}")?;
        }
        Ok(())
    }
}

/// What a successful check found.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Status {
    /// A newer release exists.
    Available {
        /// The release version, normalised (`v3.1.0` → `3.1.0`).
        latest: String,
    },
    /// The running version is the latest one (or newer).
    UpToDate,
}

/// The release tag has no version number in it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InvalidTag(pub String);

impl fmt::Display for InvalidTag {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "release tag {:?} has no version number", self.0)
    }
}

impl std::error::Error for InvalidTag {}

/// Compares the latest release tag with the running version.
///
/// A tag without a version is an error rather than "up to date", so the
/// user hears the check did not work.
pub fn evaluate(tag: &str, current: &str) -> Result<Status, InvalidTag> {
    let latest = Version::parse(tag).ok_or_else(|| InvalidTag(tag.to_string()))?;
    // The running version comes from Cargo.toml and always parses; if it
    // somehow did not, any release counts as newer.
    let newer = Version::parse(current).is_none_or(|current| latest > current);
    Ok(if newer {
        Status::Available {
            latest: latest.to_string(),
        }
    } else {
        Status::UpToDate
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn v(raw: &str) -> Version {
        Version::parse(raw).unwrap()
    }

    #[test]
    fn tags_are_reduced_to_their_first_number_run() {
        assert_eq!(v("v3.0.0").to_string(), "3.0.0");
        assert_eq!(v("release-2.10").to_string(), "2.10");
        assert_eq!(v("3.1.0-beta.2").to_string(), "3.1.0");
        assert_eq!(v("v4.").to_string(), "4");
        assert_eq!(v("7").to_string(), "7");
        assert_eq!(Version::parse("latest"), None);
        assert_eq!(Version::parse(""), None);
        assert_eq!(Version::parse("v99999999999999999999999"), None);
    }

    #[test]
    fn versions_compare_numerically() {
        assert!(v("2.10") > v("2.9"));
        assert!(v("3.0.0") > v("2.10"));
        assert!(v("3.0.1") > v("3.0"));
        assert_eq!(v("3.0").cmp(&v("3.0.0")), Ordering::Equal);
    }

    #[test]
    fn newer_release_is_available() {
        assert_eq!(
            evaluate("v3.1.0", "3.0.0"),
            Ok(Status::Available {
                latest: "3.1.0".into()
            })
        );
        assert_eq!(evaluate("v3.0.0", "3.0.0"), Ok(Status::UpToDate));
        // An older "latest" release is not an update.
        assert_eq!(evaluate("v2.10", "3.0.0"), Ok(Status::UpToDate));
    }

    #[test]
    fn tag_without_version_is_an_error() {
        assert_eq!(
            evaluate("nightly", "3.0.0"),
            Err(InvalidTag("nightly".into()))
        );
    }
}
