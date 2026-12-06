# CloudShot — instructions for AI agents

CloudShot is a cross-platform screenshot tool in Rust: capture → select →
annotate → copy / save / OCR / SCP upload / pin. It runs in the tray on
Windows, Linux and macOS.

Read these before changing code. They are part of these instructions:

@docs/ARCHITECTURE.md
@docs/CONVENTIONS.md

Read on demand:

- `docs/BEHAVIOUR.md`: how CloudShot behaves (sizes, colours, texts,
  defaults, rules). Read it **before changing any user-visible behaviour**.
- `docs/RELEASE.md`: the pre-release checklist and the known limitations
  (what is verified on which OS). Read it before platform work.
- `docs/DEVELOPMENT.md`: build, packaging, Tesseract, CI. `README.md` is for
  users (the download page shows it); keep developer material out of it.

## Commands

```sh
scripts/check.sh            # definition of done: fmt, clippy, tests, docs, cross-target lint
scripts/check.sh --quick    # same without cross-target lint
cargo test --test architecture                       # layering / language / size rules
UPDATE_GOLDEN=1 cargo test --test render_golden      # only after an intended visual change
UPDATE_GOLDEN=1 cargo test --test overlay_golden     # same, for overlay frames and icons
cargo run                                  # tray app (debug: logs to stderr, no autostart; Windows: console window)
cargo run -- --capture-to /tmp/x.png       # capture backend diagnostics
CLOUDSHOT_LOG=debug cargo run              # log level (EnvFilter syntax)
scripts/dist.sh <target> [portable|installer|all]   # Linux/macOS packages
cargo build --release --features no-autostart   # release build that never touches login items (testing next to an installed copy)
```

## Non-negotiable rules

1. **Done means `scripts/check.sh` passes.** Run it before saying a task is
   finished, and report failures verbatim. Never claim something works without
   running it.
2. **Never weaken a guard rail to get green.** That covers lints in
   `Cargo.toml`, `clippy.toml`, `tests/architecture.rs`, golden images and
   tolerances. If a rule blocks you, stop and explain why to the user.
3. **Respect the layers.** The core (`geom`, `model`, `render`, `font`,
   `capture`) has no OS, I/O, threads, `cfg(target_os)` or UI crates.
   OS-specific code lives only in `src/platform/`.
4. **English in the repository**: code, comments, docs, commits, logs.
   User-facing text goes through `locales/`, never hard-coded.
5. **Behaviour follows `docs/BEHAVIOUR.md`.** Changing what users see or do
   is the user's decision; once agreed, update BEHAVIOUR.md in the same
   change. The repository describes one program: no references to earlier
   implementations.
6. **No new dependency without the checklist** in CONVENTIONS § Dependencies:
   it must build on all 6 targets and have a permissive licence. Name the
   crate and why it is needed in your reply.
7. **Tests with the change.** Model logic gets unit tests and bug fixes get
   regression tests. Rendering changes keep the goldens green or regenerate
   them **and you look at the PNGs**.
8. **Keep docs in sync in the same change.** A new module updates
   ARCHITECTURE.md. A behaviour change updates BEHAVIOUR.md. A new
   limitation or a newly verified platform updates RELEASE.md. A new
   convention updates CONVENTIONS.md.

## Workflow

1. **Orient.** Read the relevant section of `docs/BEHAVIOUR.md` (and of
   `docs/RELEASE.md` for platform work). Find the module that should own the
   change (see "Where does it go?").
2. **Plan small.** Work in one module at a time. Put pure logic in the core,
   with tests first when practical, then wire the side effects in the binary.
3. **Implement** following CONVENTIONS: no `unwrap` in production code,
   `#[expect(…, reason = "…")]` instead of `allow`, docs on every public item,
   files under 600 lines.
4. **Verify** with `scripts/check.sh`. For UI or platform work, also say
   which OS and manual scenario you could **not** test.
5. **Report** to the user what changed, what was verified and what was not,
   and any change in behaviour.

## Where does it go?

| You are writing… | Put it in |
|---|---|
| Geometry, hit-testing, state machines, formatting, parsing | `src/model/` (pure, unit-tested) |
| How something is drawn | `src/render/` (golden-tested) |
| A new capability the OS provides | a trait in the core + an implementation in `src/platform/<os>.rs` |
| Windows, event loop, tray, hotkeys | `src/app/`, `src/overlay/` (binary) |
| Clipboard, files, OCR, SCP, notifications, network | `src/actions/` (binary, worker threads) |
| Settings schema and the `settings.xml` import | `src/settings/` (core); UI in `src/settings_ui/` |
| User-visible strings | `locales/en.toml` + `locales/es.toml` |

## Repository and release policy

- `scripts/check.sh` is the quality gate: it must pass after every change.
- Never commit, push, tag or publish unless the user explicitly asks.
- Releases come from a `vX.Y.Z` tag that matches `Cargo.toml` (the release
  workflow checks it); see `docs/RELEASE.md` first.

## Communicating with the user

- The user writes in Spanish. **Reply in Spanish.** Everything written to the
  repository is in English.
- Ask before decisions that are the user's to make: UX changes, new
  dependencies with trade-offs, behaviour changes, anything irreversible.
  Otherwise follow these rules and proceed.
