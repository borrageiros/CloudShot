//! Save a capture through the native file dialog.
//!
//! Default name
//! `CloudShot_yyyyMMdd_HHmmss.png`, filters PNG / JPEG / All, JPEG for
//! `.jpg` / `.jpeg` and PNG otherwise.

use std::fs;
use std::path::{Path, PathBuf};

use cloudshot::model::output::{self, ImageFormat, JPEG_QUALITY};
use image::{ExtendedColorType, ImageEncoder};
use rfd::FileDialog;
use tiny_skia::Pixmap;
use winit::window::Window;

use super::{Outcome, OutcomeSink};

/// Localised texts of the dialog.
pub(crate) struct DialogTexts {
    /// "PNG Image (*.png)".
    pub(crate) png: String,
    /// "JPEG Image (*.jpg)".
    pub(crate) jpeg: String,
    /// "All files (*.*)".
    pub(crate) all: String,
}

/// Shows the save dialog above `parent` (built here, on the thread that
/// owns the window) and writes the file from a worker. Reports
/// [`Outcome::Saved`], [`Outcome::SaveCancelled`] or
/// [`Outcome::SaveFailed`].
pub(crate) fn run(
    image: Pixmap,
    texts: &DialogTexts,
    folder: Option<&Path>,
    parent: Option<&Window>,
    sink: OutcomeSink,
) {
    // No title: the OS default ("Save As"), in the OS language.
    let mut dialog = FileDialog::new()
        .set_file_name(output::save_file_name(super::now()))
        .add_filter(&texts.png, &["png"])
        .add_filter(&texts.jpeg, &["jpg", "jpeg"])
        .add_filter(&texts.all, &["*"]);
    if let Some(folder) = folder {
        dialog = dialog.set_directory(folder);
    }
    if let Some(parent) = parent {
        dialog = dialog.set_parent(parent);
    }
    super::spawn("save", move || {
        let Some(path) = dialog.save_file() else {
            sink(Outcome::SaveCancelled);
            return;
        };
        let path = with_default_extension(path);
        let format = ImageFormat::for_extension(path.extension().and_then(|e| e.to_str()));
        match encode(&image, format).and_then(|bytes| {
            fs::write(&path, bytes).map_err(|e| format!("cannot write the file: {e}"))
        }) {
            Ok(()) => {
                tracing::info!(?format, "capture saved");
                sink(Outcome::Saved(path));
            }
            Err(e) => {
                tracing::warn!(error = %e, "cannot save the capture");
                sink(Outcome::SaveFailed(path));
            }
        }
    });
}

/// A name typed without extension gets `.png`.
fn with_default_extension(path: PathBuf) -> PathBuf {
    if path.extension().is_some() {
        path
    } else {
        path.with_extension("png")
    }
}

/// Encodes the image. JPEG drops the alpha channel.
pub(super) fn encode(image: &Pixmap, format: ImageFormat) -> Result<Vec<u8>, String> {
    let rgba = cloudshot::render::pixmap_to_rgba(image);
    let (w, h) = (image.width(), image.height());
    let mut out = Vec::new();
    let result =
        match format {
            ImageFormat::Png => image::codecs::png::PngEncoder::new(&mut out).write_image(
                &rgba,
                w,
                h,
                ExtendedColorType::Rgba8,
            ),
            ImageFormat::Jpeg => {
                let rgb: Vec<u8> = rgba
                    .as_chunks::<4>()
                    .0
                    .iter()
                    .flat_map(|p| [p[0], p[1], p[2]])
                    .collect();
                image::codecs::jpeg::JpegEncoder::new_with_quality(&mut out, JPEG_QUALITY)
                    .write_image(&rgb, w, h, ExtendedColorType::Rgb8)
            }
        };
    result
        .map(|()| out)
        .map_err(|e| format!("cannot encode the image: {e}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample() -> Pixmap {
        let mut pm = Pixmap::new(4, 3).unwrap();
        pm.fill(tiny_skia::Color::from_rgba8(200, 30, 40, 255));
        pm
    }

    #[test]
    fn png_round_trips() {
        let bytes = encode(&sample(), ImageFormat::Png).unwrap();
        let back = Pixmap::decode_png(&bytes).unwrap();
        assert_eq!((back.width(), back.height()), (4, 3));
        assert_eq!(back.pixel(1, 1), sample().pixel(1, 1));
    }

    #[test]
    fn jpeg_has_the_jpeg_signature() {
        let bytes = encode(&sample(), ImageFormat::Jpeg).unwrap();
        assert_eq!(&bytes[..3], &[0xFF, 0xD8, 0xFF]);
    }

    #[test]
    fn names_without_extension_get_png() {
        assert_eq!(
            with_default_extension(PathBuf::from("/tmp/shot")),
            PathBuf::from("/tmp/shot.png")
        );
        assert_eq!(
            with_default_extension(PathBuf::from("/tmp/shot.jpg")),
            PathBuf::from("/tmp/shot.jpg")
        );
    }
}
