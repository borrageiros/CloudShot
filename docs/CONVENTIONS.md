# Coding conventions

These rules are mandatory. Wherever possible they are enforced by tooling
(`Cargo.toml` lints, `clippy.toml`, `rustfmt.toml`, `tests/architecture.rs`,
`scripts/check.sh`). Some can't be automated; reviewers apply those.

## Language

- **English** everywhere in the repository: identifiers, comments, docs,
  commit messages, log and error messages. `tests/architecture.rs` rejects
  Spanish characters outside string literals.
- **User-facing text** is never hard-coded. It goes through the localisation
  catalogue (see [i18n](#i18n)).

## Layout and modules

- Directory modules use `foo/mod.rs` (`clippy::self_named_module_files`).
- One concept per module. No `utils`, `helpers`, `common` or `misc` modules;
  name modules after what they do.
- Max **600 lines** per file, tests included (enforced). Split by
  responsibility before reaching it.
- Every file starts with `//!` docs explaining its responsibility (enforced).
- Respect the layers in [ARCHITECTURE.md](ARCHITECTURE.md). Adding a new
  module means updating that document in the same change.

## Visibility and API

- Library: `pub` only what the binary or tests need. Every `pub` item has a
  doc comment (`missing_docs`).
- Binary: use `pub(crate)` (`unreachable_pub`).
- Prefer small value types (`Copy` when cheap) and plain functions over
  objects with hidden state.
- Express invariants in types: enums over booleans or strings, newtypes over
  raw numbers when the unit matters.
- No global mutable state. A read-only `OnceLock` for embedded assets is fine.

## Errors and panics

- No `unwrap`, `expect`, `panic!`, `todo!`, `unimplemented!` or `dbg!` in
  production code (lints). Tests may unwrap.
- A truly impossible case may use `#[expect(clippy::expect_used, reason = "…")]`.
  The reason must explain why the case cannot happen.
- Library errors are typed enums implementing `std::error::Error` (`thiserror`
  may be added when useful). The binary's glue code may use `anyhow`.
- `Display` of an error is developer-facing English for logs. The UI maps the
  error variant to a localised message. Never show `Display` text to users.
- Recoverable failures (missing Tesseract, network, permissions) are values,
  not panics, and must reach the user as a clear message.

## Lints and attributes

- CI treats every warning as an error.
- Silence a lint locally with `#[expect(lint, reason = "…")]`. Use `expect`,
  not `allow`, so stale suppressions are reported. A reason is mandatory
  (`allow_attributes_without_reason`).
- Never weaken the lint configuration, `clippy.toml` or `tests/architecture.rs`
  to make a change pass.

## Comments

- Explain **why**, not what. Don't narrate the code.
- A rule that looks odd but is intended says why where it is implemented
  (for example: "half-to-even rounding, so 0.5 maps like the colour
  formatter"), and is described in [BEHAVIOUR.md](BEHAVIOUR.md).
- The repository describes one program: no references to earlier
  implementations, other languages it was written in, or how code was
  ported.
- No commented-out code, except a gated line with an explanation of when it
  gets enabled.

## Platform code and `unsafe`

- `cfg(target_os = …)`, `cfg(windows)` and `cfg(unix)` are only allowed in
  `src/platform/` and `build.rs`.
- `unsafe` is denied crate-wide. A platform module that needs FFI opts in at
  its top with `#![expect(unsafe_code, reason = "…")]`. Every block needs a
  `// SAFETY:` comment (`undocumented_unsafe_blocks`).
- Prefer safe wrapper crates over raw FFI.

## Concurrency

- The main thread owns the UI. Never do I/O, subprocess calls or network
  requests on it.
- Workers communicate with the UI through messages (event-loop proxy or
  channels), not shared locks.
- Every external call that can hang gets a timeout (SCP, update check,
  Tesseract).

## Dependencies

Before adding a crate:

1. It must build on **all** release targets: Windows x86/x64, Linux x86/x64,
   macOS x64/arm64. Prefer pure Rust; a C dependency needs a plan for
   i686 Linux in CI. C compiled by build scripts (today only `ring`) is not
   built by the cross-target lint: `scripts/check.sh` points the target's
   `CC`/`AR` at `scripts/lint-cc.sh`, which writes empty objects (clippy
   never links). All Rust is still linted for every target; the C itself is
   only checked by native builds.
2. Disable default features and enable only what is used.
3. The licence must be MIT, Apache-2.0, BSD, Zlib, ISC, MPL-2.0, BSL-1.0 (Boost)
   or Unicode-3.0. No GPL/AGPL.
   Bundled assets may be OFL. The bundled Tesseract and its libraries
   (`packaging/tesseract/`) may also use other permissive licences (IJG,
   libpng, libtiff, 0BSD); their texts ship in `tesseract/LICENSES/`.
4. Add a trailing comment in `Cargo.toml` stating what it is for.
5. Justify the dependency in your report to the user (and later in the
   commit message).

## Testing

- `model/` changes require unit tests in the same file (`#[cfg(test)] mod tests`).
- Every bug fix comes with a regression test when the code is testable.
- Rendering changes must keep `tests/render_golden.rs` and
  `tests/overlay_golden.rs` passing. Intentional visual changes regenerate
  the goldens with `UPDATE_GOLDEN=1 cargo test --test <name>`, and the new
  PNGs must be reviewed.
- `cargo test` must not touch the real screen, network, clipboard, keychain
  or user files. Tests that need them are `#[ignore]` with a comment on how
  to run them.
- Test names describe behaviour (`click_creates_min_selection`), not the
  function under test.

## i18n

- Catalogue files live in `locales/<lang>.toml`. `en` is the source of truth
  and `es` ships too. Adding a language means adding a file.
- Keys are `area.item` in `snake_case` (`tray.capture`,
  `notify.copy.title`). Messages take named arguments; strings are never
  concatenated.
- `i18n.rs` tests check that every key exists in every locale with the same
  placeholders. The binary holds one `Catalog`; never hard-code UI text.
- The language follows the OS unless `language` is set in the settings.
- CLI output in `main.rs` (`--help`, `--capture-to`) is developer-facing and
  stays English.

## Logging

- `tracing`, written to a daily-rotated log file (`app/logging.rs`). Debug
  builds also log to stderr. No `println!` or `eprintln!` (lints) except CLI
  output in `main.rs`.
- Every user action and its result is logged at `info` (tray entry, hotkey,
  overlay command, copy, pin opened / closed / level, upload started /
  finished), so a report can be traced from the log alone. Failures are
  `warn` or `error`, logged once where they happen.
- Never log secrets: passphrases, keys, clipboard contents. Log what was
  copied (`Copied::kind`), not the text.

## Formatting

- `cargo fmt` (config in `rustfmt.toml`) and `.editorconfig`. Never
  hand-format against the formatter.

## Commits

- **Conventional Commits**, English, imperative:
  `feat(overlay): add resize handles`, `fix(eraser): keep stroke order`.
  Types: `feat`, `fix`, `refactor`, `perf`, `test`, `docs`, `build`, `ci`,
  `chore`. The scope is the module.
- One logical change per commit. The body explains why, plus any dependency
  justification.
- `scripts/check.sh` must pass before committing.
