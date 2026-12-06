//! Upload to qu.ax: the request body, the expiry choice and the reading of
//! its answer.
//!
//! The API takes a `multipart/form-data` POST with the file in `files[]`
//! and an `expiry` in days (`-1`: permanent) and answers JSON with the
//! file's URL. Uploads are anonymous: files are public to anyone with the
//! link. The HTTPS request itself is in the binary (`actions::quax`).

use serde::Deserialize;

/// The upload endpoint.
pub const API_URL: &str = "https://qu.ax/upload";

/// Separates the parts of the form. Fixed: a PNG never contains it as a
/// line of its own (it is not a valid PNG chunk sequence).
const BOUNDARY: &str = "----CloudShotQuaxBoundary7d1f9a3c";

/// How long qu.ax keeps an upload.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Expiry {
    /// One day.
    Day,
    /// Seven days.
    #[default]
    Week,
    /// 30 days.
    Month,
    /// 365 days.
    Year,
    /// No set end; qu.ax may still remove files nobody opens for long.
    Permanent,
}

impl Expiry {
    /// Every choice, in menu order.
    pub const ALL: [Self; 5] = [
        Self::Day,
        Self::Week,
        Self::Month,
        Self::Year,
        Self::Permanent,
    ];

    /// Name in the settings file.
    pub const fn name(self) -> &'static str {
        match self {
            Self::Day => "1d",
            Self::Week => "7d",
            Self::Month => "30d",
            Self::Year => "1y",
            Self::Permanent => "permanent",
        }
    }

    /// Parses [`Self::name`], ignoring case.
    pub fn from_name(name: &str) -> Option<Self> {
        Self::ALL
            .into_iter()
            .find(|e| e.name().eq_ignore_ascii_case(name.trim()))
    }

    /// The API's `expiry` value: days, `-1` for permanent.
    const fn days(self) -> i32 {
        match self {
            Self::Day => 1,
            Self::Week => 7,
            Self::Month => 30,
            Self::Year => 365,
            Self::Permanent => -1,
        }
    }
}

/// The `Content-Type` header of [`form`].
pub fn content_type() -> String {
    format!("multipart/form-data; boundary={BOUNDARY}")
}

/// The request body: `png` named `file_name`, kept for `expiry`.
pub fn form(file_name: &str, png: &[u8], expiry: Expiry) -> Vec<u8> {
    // Quotes and line breaks would end the header early.
    let name: String = file_name
        .chars()
        .filter(|c| !matches!(c, '"' | '\r' | '\n'))
        .collect();
    let mut body = Vec::with_capacity(png.len() + 512);
    let mut text = |s: &str| body.extend_from_slice(s.as_bytes());
    text(&format!(
        "--{BOUNDARY}\r\nContent-Disposition: form-data; name=\"expiry\"\r\n\r\n{}\r\n",
        expiry.days()
    ));
    text(&format!(
        "--{BOUNDARY}\r\nContent-Disposition: form-data; name=\"files[]\"; \
         filename=\"{name}\"\r\nContent-Type: image/png\r\n\r\n"
    ));
    body.extend_from_slice(png);
    body.extend_from_slice(format!("\r\n--{BOUNDARY}--\r\n").as_bytes());
    body
}

/// Why qu.ax did not give a link.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Refusal {
    /// An error status; the server's text, if any.
    Status(u16, String),
    /// A success status without a link; the text received.
    NoLink(String),
}

#[derive(Deserialize)]
struct Answer {
    #[serde(default)]
    success: bool,
    #[serde(default)]
    files: Vec<File>,
}

#[derive(Deserialize)]
struct File {
    url: String,
}

/// The link to the uploaded file (`https://qu.ax/<id>`) from qu.ax's
/// answer (`status`, body `text`).
pub fn read_answer(status: u16, text: &str) -> Result<String, Refusal> {
    let text = text.trim();
    // Long server pages are cut for the message.
    let short = || text.chars().take(200).collect::<String>();
    if !(200..300).contains(&status) {
        return Err(Refusal::Status(status, short()));
    }
    serde_json::from_str::<Answer>(text)
        .ok()
        .filter(|a| a.success)
        .and_then(|a| a.files.into_iter().next())
        .map(|f| f.url)
        .filter(|url| url.starts_with("https://") && !url.contains(char::is_whitespace))
        .ok_or_else(|| Refusal::NoLink(short()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn form_has_the_expiry_and_the_file() {
        let body = form(
            "cloudshot_20261206_120000.png",
            b"\x89PNG data",
            Expiry::Week,
        );
        let text = String::from_utf8_lossy(&body);
        assert!(text.starts_with(&format!("--{BOUNDARY}\r\n")));
        assert!(text.contains("name=\"expiry\"\r\n\r\n7\r\n"));
        assert!(text.contains(
            "name=\"files[]\"; filename=\"cloudshot_20261206_120000.png\"\r\n\
             Content-Type: image/png\r\n\r\n\u{fffd}PNG data\r\n"
        ));
        assert!(text.ends_with(&format!("\r\n--{BOUNDARY}--\r\n")));
        assert!(content_type().ends_with(BOUNDARY));
        let permanent = form("a.png", b"", Expiry::Permanent);
        assert!(String::from_utf8_lossy(&permanent).contains("\r\n\r\n-1\r\n"));
    }

    #[test]
    fn file_names_cannot_break_the_header() {
        let body = form("a\"b\r\nc.png", b"", Expiry::Day);
        assert!(String::from_utf8_lossy(&body).contains("filename=\"abc.png\""));
    }

    #[test]
    fn expiry_names_round_trip_and_default_to_a_week() {
        for e in Expiry::ALL {
            assert_eq!(Expiry::from_name(e.name()), Some(e));
        }
        assert_eq!(Expiry::from_name(" PERMANENT "), Some(Expiry::Permanent));
        assert_eq!(Expiry::from_name("2w"), None);
        assert_eq!(Expiry::default(), Expiry::Week);
    }

    #[test]
    fn the_answer_is_the_link_or_a_refusal() {
        let ok = r#"{"files":[{"expires":1798793935,"url":"https://qu.ax/qwbp4"}],"success":true}"#;
        assert_eq!(read_answer(200, ok), Ok("https://qu.ax/qwbp4".to_string()));
        let failed = r#"{"success":false,"description":"File too large"}"#;
        assert_eq!(
            read_answer(200, failed),
            Err(Refusal::NoLink(failed.into()))
        );
        assert_eq!(
            read_answer(200, "<html>"),
            Err(Refusal::NoLink("<html>".into()))
        );
        assert_eq!(
            read_answer(413, " Too large "),
            Err(Refusal::Status(413, "Too large".into()))
        );
        let long = "x".repeat(500);
        let Err(Refusal::Status(_, cut)) = read_answer(500, &long) else {
            panic!("expected a status refusal");
        };
        assert_eq!(cut.len(), 200);
    }
}
