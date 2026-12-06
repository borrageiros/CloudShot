# src/platform — OS integration

Applies to every file in this directory, in addition to the root CLAUDE.md.

- This is the **only** place for `cfg(target_os = …)`, `cfg(windows)` and
  `cfg(unix)` (enforced by `tests/architecture.rs`).
- `mod.rs` selects one implementation at compile time and re-exports a single
  API. `windows.rs`, `linux.rs` and `macos.rs` expose **the same functions with
  the same signatures**. Callers never write `cfg`.
- Grow a module into a directory (`linux/mod.rs`, `linux/x11.rs`,
  `linux/wayland.rs`) when it needs more than one backend.
- Implement core traits (e.g. `cloudshot::capture::Capturer`). Do not leak
  OS types (HWND, CGImage, xcb ids) outside this directory.
- Prefer safe wrapper crates. If FFI is unavoidable:
  - opt in at the top of that file with
    `#![expect(unsafe_code, reason = "…")]`;
  - put a `// SAFETY:` comment on every block;
  - keep the unsafe surface tiny.
- Every function returns errors as values. Permission problems (macOS Screen
  Recording, Wayland portal denial) map to dedicated error variants so the UI
  can explain them.
- These paths cannot be unit-tested in CI. For every change, state which OS
  you actually ran and which ones remain untested. Gate tests that need a real
  display with `#[ignore]` and explain how to run them.
- Linux has two worlds: X11 and Wayland. Detect at runtime
  (`WAYLAND_DISPLAY` / `XDG_SESSION_TYPE`). Never assume X11.
