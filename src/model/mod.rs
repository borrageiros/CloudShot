//! Pure application logic. No OS, I/O or UI dependencies: everything here
//! must be unit-testable on any target. See `src/model/CLAUDE.md`.

pub mod annotation;
pub mod color;
pub mod dotnet_keys;
pub mod eraser;
pub mod history;
pub mod log;
pub mod ocr;
pub mod output;
pub mod overlay;
pub mod pin;
pub mod quax;
pub mod scp;
pub mod selection;
pub mod shortcuts;
pub mod ssh_config;
pub mod toolbar;
pub mod translate;
pub mod update;
