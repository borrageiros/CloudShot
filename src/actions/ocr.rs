//! Text recognition by running the Tesseract executable on a worker thread.
//!
//! Tesseract is looked up in CloudShot's own files first (bundled
//! builds: `tesseract/` in `platform::resource_dir`, with `tessdata/` for
//! the fast models and `tessdata_best/`), then in `PATH`, then where
//! installers put it. The image goes in on stdin and the
//! text comes back on stdout, so no temporary file is written.

use std::ffi::OsString;
use std::fmt;
use std::io::{Read, Write};
use std::path::PathBuf;
use std::process::{Command, ExitStatus, Stdio};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use cloudshot::model::ocr::{self, OcrModel};
use image::imageops::FilterType;
use image::{DynamicImage, ImageFormat, RgbaImage};
use tiny_skia::Pixmap;

use super::{Outcome, OutcomeSink};
use crate::platform;

/// Longest a recognition may take.
const RECOGNIZE_TIMEOUT: Duration = Duration::from_secs(30);
/// Longest `--list-langs` may take.
const LIST_TIMEOUT: Duration = Duration::from_secs(10);

/// What the recognised text is for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Purpose {
    /// The clipboard (OCR button).
    Copy,
    /// The translation window (Translate button).
    Translate,
}

/// Why OCR produced no text.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum OcrError {
    /// No Tesseract executable was found.
    NotFound,
    /// None of these configured languages is installed.
    MissingLanguages(Vec<String>),
    /// Tesseract did not finish in time and was stopped.
    Timeout,
    /// Anything else (developer-facing detail).
    Failed(String),
}

impl fmt::Display for OcrError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NotFound => write!(f, "tesseract not found"),
            Self::MissingLanguages(l) => write!(f, "no tesseract data for {}", l.join("+")),
            Self::Timeout => write!(f, "tesseract timed out"),
            Self::Failed(msg) => write!(f, "tesseract failed: {msg}"),
        }
    }
}

/// Recognises the text of `image` on a worker and reports
/// [`Outcome::OcrText`], [`Outcome::OcrEmpty`] or [`Outcome::OcrFailed`].
pub(crate) fn run(
    image: Pixmap,
    languages: Vec<String>,
    model: OcrModel,
    purpose: Purpose,
    sink: OutcomeSink,
) {
    super::spawn("ocr", move || {
        let started = Instant::now();
        let outcome = match recognize(&image, &languages, model) {
            Ok(text) if text.trim().is_empty() => Outcome::OcrEmpty,
            Ok(text) => Outcome::OcrText { text, purpose },
            Err(e) => {
                tracing::warn!(error = %e, "OCR failed");
                Outcome::OcrFailed(e)
            }
        };
        tracing::info!(elapsed_ms = started.elapsed().as_millis(), "OCR finished");
        sink(outcome);
    });
}

/// The text in `image`, tidied by [`ocr::clean_text`].
pub(crate) fn recognize(
    image: &Pixmap,
    configured: &[String],
    model: OcrModel,
) -> Result<String, OcrError> {
    let tesseract = Tesseract::find(model).ok_or(OcrError::NotFound)?;
    let installed = tesseract.installed_languages()?;
    let languages =
        ocr::languages_to_use(configured, &installed).map_err(OcrError::MissingLanguages)?;
    let png = prepare(image)?;
    let output = tesseract.execute(&ocr::tesseract_args(&languages), png, RECOGNIZE_TIMEOUT)?;
    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        if ocr::reports_missing_language(&stderr) {
            return Err(OcrError::MissingLanguages(languages));
        }
        return Err(OcrError::Failed(format!(
            "{}: {}",
            output.status,
            stderr.trim()
        )));
    }
    Ok(ocr::clean_text(&String::from_utf8_lossy(&output.stdout)))
}

/// Grayscale and, for small selections, enlarged: Tesseract reads screen
/// text much better at a larger size. Encoded as PNG.
fn prepare(image: &Pixmap) -> Result<Vec<u8>, OcrError> {
    let (w, h) = (image.width(), image.height());
    let rgba = RgbaImage::from_raw(w, h, cloudshot::render::pixmap_to_rgba(image))
        .ok_or_else(|| OcrError::Failed("image buffer size mismatch".into()))?;
    let mut gray = DynamicImage::ImageRgba8(rgba).into_luma8();
    let k = ocr::upscale_factor(w, h);
    if k > 1 {
        gray = image::imageops::resize(&gray, w * k, h * k, FilterType::CatmullRom);
    }
    let mut png = std::io::Cursor::new(Vec::new());
    gray.write_to(&mut png, ImageFormat::Png)
        .map_err(|e| OcrError::Failed(format!("cannot encode the image: {e}")))?;
    Ok(png.into_inner())
}

/// A located Tesseract executable.
struct Tesseract {
    exe: PathBuf,
    /// The bundled models folder, passed as `TESSDATA_PREFIX`.
    tessdata: Option<PathBuf>,
}

struct Output {
    status: ExitStatus,
    stdout: Vec<u8>,
    stderr: Vec<u8>,
}

impl Tesseract {
    fn find(model: OcrModel) -> Option<Self> {
        let name = format!("tesseract{}", std::env::consts::EXE_SUFFIX);
        let bundled = platform::resource_dir().map(|d| d.join("tesseract"));
        if let Some(dir) = bundled
            && dir.join(&name).is_file()
        {
            let tessdata = [model, model.fallback()]
                .into_iter()
                .map(|m| dir.join(m.tessdata_dir()))
                .find(|d| d.is_dir());
            tracing::debug!(?tessdata, "bundled tesseract");
            return Some(Self {
                exe: dir.join(&name),
                tessdata,
            });
        }
        let in_path: Vec<PathBuf> = std::env::var_os("PATH")
            .map(|p| std::env::split_paths(&p).map(|d| d.join(&name)).collect())
            .unwrap_or_default();
        in_path
            .into_iter()
            .chain(platform::tesseract_locations())
            .find(|p| p.is_file())
            .map(|exe| Self {
                exe,
                tessdata: None,
            })
    }

    fn installed_languages(&self) -> Result<Vec<String>, OcrError> {
        let out = self.execute(&["--list-langs".into()], Vec::new(), LIST_TIMEOUT)?;
        // Older versions print the list on stderr.
        let mut text = String::from_utf8_lossy(&out.stdout).into_owned();
        text.push('\n');
        text.push_str(&String::from_utf8_lossy(&out.stderr));
        Ok(ocr::parse_installed_languages(&text))
    }

    /// Runs Tesseract with `input` on stdin; kills it after `timeout`.
    fn execute(
        &self,
        args: &[String],
        input: Vec<u8>,
        timeout: Duration,
    ) -> Result<Output, OcrError> {
        let mut command = Command::new(&self.exe);
        command
            .args(args)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        if let Some(dir) = &self.tessdata {
            command.env("TESSDATA_PREFIX", OsString::from(dir.as_os_str()));
        }
        platform::hide_console(&mut command);
        let mut child = command.spawn().map_err(|e| match e.kind() {
            std::io::ErrorKind::NotFound => OcrError::NotFound,
            _ => OcrError::Failed(format!("cannot start {}: {e}", self.exe.display())),
        })?;

        // Pipes are drained on their own threads so a full pipe never
        // blocks the child.
        let stdin = child.stdin.take();
        let writer = io_thread("ocr-stdin", move || {
            if let Some(mut s) = stdin {
                let _ = s.write_all(&input);
            }
            Vec::new()
        });
        let mut stdout = child.stdout.take();
        let out = io_thread("ocr-stdout", move || read_all(stdout.as_mut()));
        let mut stderr = child.stderr.take();
        let err = io_thread("ocr-stderr", move || read_all(stderr.as_mut()));

        let deadline = Instant::now() + timeout;
        let status = loop {
            match child.try_wait() {
                Ok(Some(status)) => break status,
                Ok(None) if Instant::now() >= deadline => {
                    let _ = child.kill();
                    let _ = child.wait();
                    return Err(OcrError::Timeout);
                }
                Ok(None) => thread::sleep(Duration::from_millis(20)),
                Err(e) => return Err(OcrError::Failed(format!("cannot wait for tesseract: {e}"))),
            }
        };
        join(writer);
        Ok(Output {
            status,
            stdout: join(out),
            stderr: join(err),
        })
    }
}

fn read_all(pipe: Option<&mut impl Read>) -> Vec<u8> {
    let mut buf = Vec::new();
    if let Some(p) = pipe {
        let _ = p.read_to_end(&mut buf);
    }
    buf
}

fn io_thread(
    name: &str,
    work: impl FnOnce() -> Vec<u8> + Send + 'static,
) -> Option<JoinHandle<Vec<u8>>> {
    thread::Builder::new().name(name.into()).spawn(work).ok()
}

fn join(handle: Option<JoinHandle<Vec<u8>>>) -> Vec<u8> {
    handle.and_then(|h| h.join().ok()).unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn small_images_are_enlarged_and_grayscale() {
        let mut pm = Pixmap::new(10, 4).unwrap();
        pm.fill(tiny_skia::Color::from_rgba8(255, 0, 0, 255));
        let png = prepare(&pm).unwrap();
        let back = image::load_from_memory(&png).unwrap();
        assert_eq!((back.width(), back.height()), (30, 12));
        assert_eq!(back.color(), image::ColorType::L8);
    }

    /// Needs Tesseract with English data, for both models (a bundled
    /// `tesseract/` next to the test binary, or one in `PATH`). Run with
    /// `cargo test --bin cloudshot -- --ignored recognises_rendered_text`.
    #[test]
    #[ignore = "needs a Tesseract install"]
    fn recognises_rendered_text() {
        let mut pm = Pixmap::new(420, 60).unwrap();
        pm.fill(tiny_skia::Color::WHITE);
        let path = cloudshot::font::text_path("CloudShot OCR test", 28.0, 10.0, 10.0).unwrap();
        let mut paint = tiny_skia::Paint::default();
        paint.set_color_rgba8(0, 0, 0, 255);
        paint.anti_alias = true;
        pm.fill_path(
            &path,
            &paint,
            tiny_skia::FillRule::Winding,
            tiny_skia::Transform::identity(),
            None,
        );
        for model in OcrModel::ALL {
            let text = recognize(&pm, &["spa".into(), "eng".into()], model).unwrap();
            assert_eq!(text, "CloudShot OCR test", "{model:?}");
        }
    }
}
