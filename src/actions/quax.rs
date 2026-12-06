//! Upload to qu.ax on a worker thread.
//!
//! The request body and the reading of the answer are in
//! `cloudshot::model::quax`; this file sends it over HTTPS.

use std::fmt;
use std::time::{Duration, Instant};

use cloudshot::model::output::ImageFormat;
use cloudshot::model::quax::{self, Expiry, Refusal};
use tiny_skia::Pixmap;

use super::{Outcome, OutcomeSink, UploadError};

/// Longest the whole upload may take.
const TIMEOUT: Duration = Duration::from_secs(120);
/// Sent with every request.
const USER_AGENT: &str = concat!("CloudShot/", env!("CARGO_PKG_VERSION"));

/// One upload: the capture, its file name and how long it is kept.
pub(crate) struct Request {
    /// The selection with annotations.
    pub(crate) image: Pixmap,
    /// `cloudshot_yyyyMMdd_HHmmss.png`.
    pub(crate) file_name: String,
    /// From the settings.
    pub(crate) expiry: Expiry,
}

/// Why an upload failed. Each variant has its own localised message.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum QuaxError {
    /// No connection, DNS, TLS or timeout.
    Network(String),
    /// qu.ax answered without a link.
    Refused(Refusal),
    /// The image could not be encoded.
    Encode(String),
}

impl fmt::Display for QuaxError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Network(e) => write!(f, "network error: {e}"),
            Self::Refused(Refusal::Status(code, text)) => {
                write!(f, "qu.ax answered HTTP {code}: {text}")
            }
            Self::Refused(Refusal::NoLink(text)) => write!(f, "no link in the answer: {text}"),
            Self::Encode(e) => write!(f, "cannot encode the image: {e}"),
        }
    }
}

/// Uploads on a worker and reports [`Outcome::Uploaded`] with the link, or
/// [`Outcome::UploadFailed`].
pub(crate) fn run(request: Request, sink: OutcomeSink) {
    super::spawn("quax", move || {
        let started = Instant::now();
        let outcome = match upload(&request) {
            Ok(link) => Outcome::Uploaded {
                file_name: request.file_name,
                link: Some(link),
            },
            Err(e) => {
                tracing::warn!(error = %e, "qu.ax upload failed");
                Outcome::UploadFailed(UploadError::Quax(e))
            }
        };
        tracing::info!(
            elapsed_ms = started.elapsed().as_millis(),
            "qu.ax upload finished"
        );
        sink(outcome);
    });
}

fn upload(request: &Request) -> Result<String, QuaxError> {
    let png = super::save::encode(&request.image, ImageFormat::Png).map_err(QuaxError::Encode)?;
    tracing::info!(
        bytes = png.len(),
        expiry = request.expiry.name(),
        "qu.ax upload starting"
    );
    let body = quax::form(&request.file_name, &png, request.expiry);
    let mut response = super::https::agent(TIMEOUT, USER_AGENT)
        .post(quax::API_URL)
        .header("Content-Type", &quax::content_type())
        .send(&body[..])
        .map_err(|e| QuaxError::Network(e.to_string()))?;
    let status = response.status().as_u16();
    let text = response
        .body_mut()
        .read_to_string()
        .map_err(|e| QuaxError::Network(e.to_string()))?;
    quax::read_answer(status, &text).map_err(QuaxError::Refused)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Uploads a 1×1 image to qu.ax for real (public for a day). Run with
    /// `cargo test --bin cloudshot -- --ignored uploads_to_quax`.
    #[test]
    #[ignore = "needs network access and publishes a file on qu.ax"]
    fn uploads_to_quax() {
        let request = Request {
            image: Pixmap::new(1, 1).unwrap(),
            file_name: "cloudshot_test.png".into(),
            expiry: Expiry::Day,
        };
        let link = upload(&request).unwrap();
        assert!(link.starts_with("https://qu.ax/"), "{link}");
    }
}
