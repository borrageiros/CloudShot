//! Names and formats of exported captures.
//!
//! See docs/BEHAVIOUR.md § Actions.

/// A local date and time, as read from the OS clock by the binary.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Timestamp {
    /// Year, e.g. 2026.
    pub year: i32,
    /// Month, 1–12.
    pub month: u32,
    /// Day of the month, 1–31.
    pub day: u32,
    /// Hour, 0–23.
    pub hour: u32,
    /// Minute, 0–59.
    pub minute: u32,
    /// Second, 0–59.
    pub second: u32,
}

impl Timestamp {
    /// `yyyyMMdd_HHmmss`, so names sort by time.
    fn compact(&self) -> String {
        format!(
            "{:04}{:02}{:02}_{:02}{:02}{:02}",
            self.year, self.month, self.day, self.hour, self.minute, self.second
        )
    }
}

/// Default name offered by the save dialog: `CloudShot_yyyyMMdd_HHmmss.png`.
pub fn save_file_name(at: Timestamp) -> String {
    format!("CloudShot_{}.png", at.compact())
}

/// Name of an uploaded capture: `cloudshot_yyyyMMdd_HHmmss.png`.
pub fn upload_file_name(at: Timestamp) -> String {
    format!("cloudshot_{}.png", at.compact())
}

/// Encoding of a saved capture.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ImageFormat {
    /// Lossless PNG.
    Png,
    /// JPEG (no alpha).
    Jpeg,
}

impl ImageFormat {
    /// `.jpg` and `.jpeg` (any case) save JPEG; any other extension, or
    /// none, saves PNG, the lossless default.
    pub fn for_extension(extension: Option<&str>) -> Self {
        match extension.map(str::to_ascii_lowercase).as_deref() {
            Some("jpg" | "jpeg") => Self::Jpeg,
            _ => Self::Png,
        }
    }
}

/// JPEG quality: a common default that keeps screenshots small and legible.
pub const JPEG_QUALITY: u8 = 75;

#[cfg(test)]
mod tests {
    use super::*;

    const AT: Timestamp = Timestamp {
        year: 2026,
        month: 3,
        day: 7,
        hour: 9,
        minute: 5,
        second: 2,
    };

    #[test]
    fn file_names_use_zero_padded_local_time() {
        assert_eq!(save_file_name(AT), "CloudShot_20260307_090502.png");
        assert_eq!(upload_file_name(AT), "cloudshot_20260307_090502.png");
    }

    #[test]
    fn jpeg_only_for_jpeg_extensions() {
        assert_eq!(ImageFormat::for_extension(Some("jpg")), ImageFormat::Jpeg);
        assert_eq!(ImageFormat::for_extension(Some("JPEG")), ImageFormat::Jpeg);
        assert_eq!(ImageFormat::for_extension(Some("png")), ImageFormat::Png);
        assert_eq!(ImageFormat::for_extension(Some("bmp")), ImageFormat::Png);
        assert_eq!(ImageFormat::for_extension(None), ImageFormat::Png);
    }
}
