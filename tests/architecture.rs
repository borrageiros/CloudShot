//! Architecture guard rails, enforced as tests.
//!
//! These checks encode the layering rules of `docs/ARCHITECTURE.md` so they
//! cannot silently erode. If one fails, fix the code, not the test. Change a
//! rule only together with the architecture document, in the same commit.

use std::fs;
use std::path::{Path, PathBuf};

/// Platform-independent core: compiled for every target, testable anywhere.
const CORE: &[&str] = &[
    "src/lib.rs",
    "src/geom.rs",
    "src/font.rs",
    "src/model",
    "src/render",
    "src/capture",
    "src/settings",
];

/// Things the core must never touch: OS access, I/O, UI toolkits and
/// per-OS conditional compilation.
const CORE_FORBIDDEN: &[&str] = &[
    "std::fs",
    "std::process",
    "std::net",
    "std::env",
    "std::thread",
    "cfg(windows",
    "cfg(unix",
    "cfg(target_os",
    "unsafe ",
    "println!",
    "eprintln!",
    "crate::platform",
    "winit",
    "egui",
    "eframe",
    "softbuffer",
    "xcap",
    "arboard",
    "rfd",
    "tray_icon",
    "global_hotkey",
];

/// Allowed `crate::` imports per core module (dependency direction).
const LAYERS: &[(&str, &[&str])] = &[
    ("src/geom.rs", &[]),
    ("src/font.rs", &[]),
    ("src/model", &["geom", "model", "font"]),
    ("src/render", &["geom", "model", "font", "render"]),
    ("src/capture", &["geom", "capture"]),
    ("src/settings", &["model", "settings"]),
];

/// Characters that only appear in Spanish prose (accented vowels, n with tilde, inverted marks).
const SPANISH_ONLY_CHARS: [char; 8] = [
    '\u{e1}', '\u{e9}', '\u{ed}', '\u{f3}', '\u{fa}', '\u{f1}', '\u{bf}', '\u{a1}',
];

/// Hard cap per source file. Split modules before they reach it.
const MAX_LINES: usize = 600;

fn root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
}

fn rust_files(rel: &str) -> Vec<PathBuf> {
    let path = root().join(rel);
    let mut out = Vec::new();
    collect(&path, &mut out);
    out
}

fn collect(path: &Path, out: &mut Vec<PathBuf>) {
    if path.is_file() {
        if path.extension().is_some_and(|e| e == "rs") {
            out.push(path.to_path_buf());
        }
        return;
    }
    let Ok(entries) = fs::read_dir(path) else {
        return;
    };
    for entry in entries.flatten() {
        collect(&entry.path(), out);
    }
}

/// Source without `//` comments and without the items annotated with
/// `#[cfg(test)]` (test modules may use anything). Code *after* a test module
/// is still checked.
fn production_code(path: &Path) -> String {
    let src = fs::read_to_string(path).unwrap();
    let code: String = src
        .lines()
        .filter(|l| !l.trim_start().starts_with("//"))
        .collect::<Vec<_>>()
        .join("\n");
    strip_cfg_test_items(&code)
}

/// Removes every `#[cfg(test)]` item: the attribute plus the following item
/// up to its matching closing brace (or `;` for brace-less items).
fn strip_cfg_test_items(code: &str) -> String {
    const ATTR: &str = "#[cfg(test)]";
    let mut out = String::with_capacity(code.len());
    let mut rest = code;
    while let Some(start) = rest.find(ATTR) {
        out.push_str(&rest[..start]);
        let after = &rest[start + ATTR.len()..];
        let mut depth = 0usize;
        let mut end = after.len();
        for (i, c) in after.char_indices() {
            match c {
                '{' => depth += 1,
                '}' => {
                    depth = depth.saturating_sub(1);
                    if depth == 0 {
                        end = i + 1;
                        break;
                    }
                }
                ';' if depth == 0 => {
                    end = i + 1;
                    break;
                }
                _ => {}
            }
        }
        rest = &after[end..];
    }
    out.push_str(rest);
    out
}

#[test]
fn guard_strips_only_test_items() {
    let code =
        "use a;\n#[cfg(test)]\nmod tests { fn f() { std::fs::x(); } }\nfn g() { std::fs::y(); }";
    let stripped = strip_cfg_test_items(code);
    assert!(stripped.contains("use a;"));
    assert!(!stripped.contains("std::fs::x"));
    assert!(
        stripped.contains("std::fs::y"),
        "code after tests must be kept"
    );
}

fn rel(path: &Path) -> String {
    path.strip_prefix(root())
        .unwrap()
        .to_string_lossy()
        .replace('\\', "/")
}

#[test]
fn core_has_no_os_io_or_ui_dependencies() {
    let mut violations = Vec::new();
    for area in CORE {
        for file in rust_files(area) {
            let code = production_code(&file);
            for needle in CORE_FORBIDDEN {
                if code.contains(needle) {
                    violations.push(format!("{}: uses `{needle}`", rel(&file)));
                }
            }
        }
    }
    assert!(
        violations.is_empty(),
        "core modules must stay platform-independent \
         (move this code to src/platform or the app layer):\n{}",
        violations.join("\n")
    );
}

#[test]
fn core_respects_layer_dependencies() {
    let mut violations = Vec::new();
    for (area, allowed) in LAYERS {
        for file in rust_files(area) {
            let code = production_code(&file);
            for (i, _) in code.match_indices("crate::") {
                let module: String = code[i + "crate::".len()..]
                    .chars()
                    .take_while(|c| c.is_ascii_alphanumeric() || *c == '_')
                    .collect();
                if !module.is_empty() && !allowed.contains(&module.as_str()) {
                    violations.push(format!("{}: depends on `crate::{module}`", rel(&file)));
                }
            }
        }
    }
    violations.sort();
    violations.dedup();
    assert!(
        violations.is_empty(),
        "layer violation (see docs/ARCHITECTURE.md § Layers):\n{}",
        violations.join("\n")
    );
}

#[test]
fn os_specific_code_lives_in_platform() {
    let mut violations = Vec::new();
    for file in rust_files("src") {
        let path = rel(&file);
        if path.starts_with("src/platform/") {
            continue;
        }
        let code = production_code(&file);
        for needle in [
            "cfg(target_os",
            "cfg(windows",
            "cfg(unix",
            "cfg(not(target_os",
        ] {
            if code.contains(needle) {
                violations.push(format!("{path}: uses `{needle}`"));
            }
        }
    }
    assert!(
        violations.is_empty(),
        "OS-specific code belongs in src/platform (see src/platform/CLAUDE.md):\n{}",
        violations.join("\n")
    );
}

#[test]
fn every_source_file_has_module_docs_and_stays_small() {
    let mut violations = Vec::new();
    for file in rust_files("src")
        .into_iter()
        .chain(rust_files("tests"))
        .chain(rust_files("build.rs"))
    {
        let src = fs::read_to_string(&file).unwrap();
        if !src.trim_start().starts_with("//!") {
            violations.push(format!("{}: missing `//!` module docs", rel(&file)));
        }
        let lines = src.lines().count();
        if lines > MAX_LINES {
            violations.push(format!(
                "{}: {lines} lines (max {MAX_LINES}); split the module",
                rel(&file)
            ));
        }
    }
    assert!(violations.is_empty(), "{}", violations.join("\n"));
}

#[test]
fn code_is_written_in_english() {
    // Spanish-specific characters outside string literals usually mean a
    // comment or identifier was not written in English. User-facing text
    // belongs in the locale files, never in code.
    let mut violations = Vec::new();
    for file in rust_files("src").into_iter().chain(rust_files("tests")) {
        let src = fs::read_to_string(&file).unwrap();
        for (n, line) in src.lines().enumerate() {
            let outside_strings: String = line.split('"').step_by(2).collect();
            if outside_strings.contains(SPANISH_ONLY_CHARS) {
                violations.push(format!("{}:{}: {}", rel(&file), n + 1, line.trim()));
            }
        }
    }
    assert!(
        violations.is_empty(),
        "comments and identifiers must be in English:\n{}",
        violations.join("\n")
    );
}
