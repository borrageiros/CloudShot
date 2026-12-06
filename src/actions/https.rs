//! The HTTPS client shared by the update check and the qu.ax upload:
//! rustls on ring, certificates from the OS trust store.

use std::sync::Arc;
use std::time::Duration;

use ureq::tls::{RootCerts, TlsConfig, TlsProvider};

/// A client whose requests give up after `timeout` in all and report
/// error statuses as responses, so their text can be read.
#[expect(
    deprecated,
    reason = "rustls deprecates its ring provider for lacking post-quantum key exchange; \
              aws-lc-rs would need CMake / NASM on all 6 targets, and ring already ships for russh"
)]
pub(crate) fn agent(timeout: Duration, user_agent: &str) -> ureq::Agent {
    let tls = TlsConfig::builder()
        .provider(TlsProvider::Rustls)
        .root_certs(RootCerts::PlatformVerifier)
        .unversioned_rustls_crypto_provider(Arc::new(rustls::crypto::ring::default_provider()))
        .build();
    ureq::Agent::config_builder()
        .tls_config(tls)
        .timeout_global(Some(timeout))
        .user_agent(user_agent)
        .http_status_as_error(false)
        .build()
        .new_agent()
}
