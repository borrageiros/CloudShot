//! Build script.
//!
//! On Windows targets it embeds the application manifest. Declaring
//! *per-monitor DPI awareness v2* is essential for a screenshot tool: without
//! it Windows virtualises coordinates and captures come out blurry or offset
//! on monitors scaled above 100 %.
//!
//! Release builds for Windows also link as a GUI application, so no console
//! window opens next to the tray app. (The `windows_subsystem` attribute
//! would need `cfg(windows)` in `main.rs`, which the architecture rules
//! reserve for `src/platform/` and this file.)
//!
//! MSVC builds also get the icon and version information (`build/resources.rs`).

#[path = "build/resources.rs"]
mod resources;

#[expect(
    clippy::expect_used,
    reason = "a build script should fail loudly if the manifest cannot be embedded"
)]
fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed=build/resources.rs");
    println!("cargo:rerun-if-changed=assets/icons/icon.ico");

    // CARGO_CFG_WINDOWS describes the *target*, not the host, so this also
    // works when cross-compiling.
    if std::env::var_os("CARGO_CFG_WINDOWS").is_some() {
        use embed_manifest::{embed_manifest, manifest::DpiAwareness, new_manifest};

        // PerMonitorV2, falling back to PerMonitor (8.1) and System (7).
        let manifest = new_manifest("CloudShot").dpi_awareness(DpiAwareness::PerMonitorV2);

        embed_manifest(manifest).expect("failed to embed the Windows manifest");

        // link.exe takes a .res file as an input. GNU ld does not (it needs
        // windres): MinGW builds, used only for local testing, have no icon.
        if std::env::var("CARGO_CFG_TARGET_ENV").is_ok_and(|e| e == "msvc") {
            let res = windows_resources().expect("failed to build the Windows resources");
            let out =
                std::path::PathBuf::from(std::env::var_os("OUT_DIR").expect("OUT_DIR is set"))
                    .join("cloudshot.res");
            std::fs::write(&out, res).expect("failed to write the Windows resources");
            println!("cargo:rustc-link-arg-bins={}", out.display());
        }

        if std::env::var("PROFILE").is_ok_and(|p| p == "release") {
            if std::env::var("CARGO_CFG_TARGET_ENV").is_ok_and(|e| e == "msvc") {
                println!("cargo:rustc-link-arg-bins=/SUBSYSTEM:WINDOWS");
                println!("cargo:rustc-link-arg-bins=/ENTRY:mainCRTStartup");
            } else {
                println!("cargo:rustc-link-arg-bins=-mwindows");
            }
        }
    }
}

/// Icon and version information from the bundled icon and Cargo metadata.
fn windows_resources() -> Result<Vec<u8>, String> {
    let ico = std::fs::read("assets/icons/icon.ico").map_err(|e| e.to_string())?;
    let part = |name: &str| -> Result<u16, String> {
        std::env::var(name)
            .map_err(|e| e.to_string())?
            .parse()
            .map_err(|e: std::num::ParseIntError| e.to_string())
    };
    let version = [
        part("CARGO_PKG_VERSION_MAJOR")?,
        part("CARGO_PKG_VERSION_MINOR")?,
        part("CARGO_PKG_VERSION_PATCH")?,
        0,
    ];
    resources::build(
        &ico,
        &resources::VersionInfo {
            version,
            product: "CloudShot",
            description: "CloudShot",
            company: "borrageiros",
            copyright: "Copyright (c) 2025-2026 borrageiros",
            file_name: "cloudshot.exe",
        },
    )
}
