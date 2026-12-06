//! Update check: asks GitHub for the latest release.
//!
//! The comparison rules are in `model::update`; this only does the HTTPS
//! request, on the caller's worker thread, with a 10 s timeout.

use std::sync::Arc;
use std::time::Duration;

use cloudshot::model::update::{self, InvalidTag, Status};
use serde::Deserialize;
use ureq::tls::{RootCerts, TlsConfig, TlsProvider};

/// 10 s for the whole request.
const TIMEOUT: Duration = Duration::from_secs(10);

/// The part of the GitHub release JSON that is read.
#[derive(Deserialize)]
struct Release {
    tag_name: String,
}

/// Why a check gave no answer (never reported as "up to date").
#[derive(Debug)]
pub(crate) enum UpdateError {
    /// No connection, DNS, TLS or timeout.
    Network(String),
    /// GitHub answered with an error status (rate limit, no release).
    Status(u16),
    /// The answer is not a release.
    Response(String),
    /// The release tag has no version.
    Tag(InvalidTag),
}

impl std::fmt::Display for UpdateError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Network(e) => write!(f, "network error: {e}"),
            Self::Status(code) => write!(f, "GitHub answered HTTP {code}"),
            Self::Response(e) => write!(f, "unexpected response: {e}"),
            Self::Tag(e) => e.fmt(f),
        }
    }
}

impl std::error::Error for UpdateError {}

/// Asks GitHub whether a newer release than this build exists. Blocks for
/// up to [`TIMEOUT`]: call it from a worker thread.
pub(crate) fn check() -> Result<Status, UpdateError> {
    let tag = latest_tag()?;
    update::evaluate(&tag, env!("CARGO_PKG_VERSION")).map_err(UpdateError::Tag)
}

/// Opens the download page in the browser, on a worker thread (it may
/// start a process).
pub(crate) fn open_download_page() {
    super::spawn("open-download-page", || {
        if let Err(e) = webbrowser::open(update::DOWNLOAD_PAGE_URL) {
            tracing::warn!(error = %e, "cannot open the download page");
        }
    });
}

#[expect(
    deprecated,
    reason = "rustls deprecates its ring provider for lacking post-quantum key exchange; \
              aws-lc-rs would need CMake / NASM on all 6 targets, and ring already ships for russh"
)]
fn latest_tag() -> Result<String, UpdateError> {
    // Certificates come from the OS trust store.
    let tls = TlsConfig::builder()
        .provider(TlsProvider::Rustls)
        .root_certs(RootCerts::PlatformVerifier)
        .unversioned_rustls_crypto_provider(Arc::new(rustls::crypto::ring::default_provider()))
        .build();
    let agent = ureq::Agent::config_builder()
        .tls_config(tls)
        .timeout_global(Some(TIMEOUT))
        .user_agent(update::USER_AGENT)
        .accept("application/vnd.github+json")
        .http_status_as_error(false)
        .build()
        .new_agent();
    let mut response = agent
        .get(update::LATEST_RELEASE_URL)
        .call()
        .map_err(|e| UpdateError::Network(e.to_string()))?;
    let status = response.status().as_u16();
    if status != 200 {
        return Err(UpdateError::Status(status));
    }
    let release: Release = response
        .body_mut()
        .read_json()
        .map_err(|e| UpdateError::Response(e.to_string()))?;
    Ok(release.tag_name)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Talks to GitHub. Run with
    /// `cargo test --bin cloudshot -- --ignored asks_github`.
    #[test]
    #[ignore = "needs network access to api.github.com"]
    fn asks_github() {
        // The answer depends on the published releases: any answer will do.
        check().unwrap();
    }
}
