//! CloudShot core: platform-independent logic shared by every target.
//!
//! - [`geom`], [`model`]: geometry, annotations, selection, history, shortcuts.
//! - [`render`], [`font`]: annotation drawing and export (tiny-skia).
//! - [`settings`]: typed user settings and their TOML format.
//! - [`capture`]: capture types and the [`capture::Capturer`] trait; the
//!   per-OS implementations live in the binary (`src/platform`).
//!
//! Layering and rules: `docs/ARCHITECTURE.md`, `docs/CONVENTIONS.md`.

pub mod capture;
pub mod font;
pub mod geom;
pub mod model;
pub mod render;
pub mod settings;
