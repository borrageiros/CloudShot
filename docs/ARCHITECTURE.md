# Architecture

CloudShot is a tray-resident screenshot tool: capture → select a region →
annotate → copy / save / OCR / upload / pin. It is written in Rust and
targets Windows, Linux (X11 + Wayland) and macOS, 32 and 64 bit. What it
does is specified in [BEHAVIOUR.md](BEHAVIOUR.md).

## Crate layout

One Cargo package, two targets:

- **Library** (`src/lib.rs`): the platform-independent core. It compiles for
  every target with no OS-specific code. All logic that can be tested lives here.
- **Binary** (`src/main.rs`): the application. It owns the OS integration and
  the UI and talks to the core through plain function calls.

```
src/
  lib.rs            core root (re-exports nothing; modules are public)
  geom.rs           Point / Rect in image space
  font.rs           bundled font: measuring + glyph outlines
  model/            pure logic, no I/O
    annotation.rs     tools, elements, reference metrics
    eraser.rs         eraser hit-testing / stroke splitting
    history.rs        annotation list + bounded undo
    log.rs            log file names and days, expiry, line parsing, viewer filter
    selection.rs      drag / 8 handles / move geometry
    color.rs          colour + colour-picker formats
    shortcuts.rs      shortcuts, defaults, conflicts
    dotnet_keys.rs    .NET `Keys` names / XmlSerializer flag lists → Shortcut
    toolbar.rs        toolbar items, groups, placement around the selection
    translate.rs      translation languages, routes via English, source guess,
                      OCR line reflow, model manifest
    update.rs         update check: release tag → version, comparison, URLs
    output.rs         capture file names (local time injected), PNG / JPEG choice
    ocr.rs            OCR languages, Tesseract arguments, upscale, text cleanup, preview
    pin.rs            pinned-capture window layout and press handling
    ssh_config.rs     ssh_config subset: Host / Match / Include, first value wins
    quax.rs           qu.ax upload form, expiry and answer
    scp.rs            SCP destination resolution, remote command,
                      wire format, clipboard link, authentication hints
    overlay/          capture overlay state machine (mod.rs state + queries,
                      input.rs mouse/keyboard, text.rs editor, palette.rs,
                      picker.rs HSV colour picker)
  render/           tiny-skia drawing of annotations + export crop
    overlay.rs        one overlay frame for one monitor (layer order, base cache:
                      plain + dimmed)
    blit.rs           row copies between pixmaps (no blending)
    toolbar.rs        toolbar, tooltip
    palette.rs        colour palette and its picker
    icons.rs          toolbar icons drawn in code (SVG path data on a 24 grid)
    path_data.rs      SVG path data (`d`) → tiny-skia path
    cursor.rs         inverted software cursor
    lens.rs           eyedropper lens, info box, hint
    pin.rs            pinned-capture window frame
  capture/          capture contract: Image, Monitor, Desktop, CaptureError, Capturer
    layout.rs         places per-monitor shots / splits one image into image space
  settings/         typed settings, defaults, validation (no I/O)
    file.rs           TOML representation and conversion
    log.rs            log level, kept days, folder (`[log]` table)
    translation.rs    translation target language (`[translation]` table)
    xml_import.rs     one-time import of the settings.xml of earlier versions
                      (own flat XML reader, upgrades of versions 2–11)
  main.rs           binary entry point: CLI dispatch
  cli.rs            command-line parsing
  i18n.rs           localisation catalogue (embeds locales/*.toml)
  app/              tray app (binary)
    mod.rs            winit event loop, AppEvent, capture orchestration, settings reload
    commands.rs       overlay commands → copy / save / pin / OCR / translate, worker results,
                      notifications, errors
    upload.rs         upload (qu.ax or SCP): start, link + notification, localised failure message
    update.rs         startup update check → notification + tray entry
    instance.rs       single instance + request forwarding (local socket),
                      also the settings window's "reload"
    store.rs          file locations, settings load / save / watch, settings.xml import trigger
    logging.rs        tracing to a daily file; worker applies level / folder
                      changes live and removes expired days
    autostart.rs      start at login
    child.rs          settings and translation windows started as child processes
                      (text on the child's standard input)
  overlay/          capture overlay windows (binary): mod.rs session (input → model,
                    commands), window.rs (winit window + softbuffer per monitor),
                    monitors.rs (capture ↔ winit monitor pairing), keys.rs
                    (winit key → Shortcut), tooltip.rs (300 ms / 4 s timer), scene.rs
                    (which windows a change repaints), stats.rs (frame
                    timings, logged when the overlay closes)
  pin.rs            pinned-capture window (winit + softbuffer)
  present.rs        copies a tiny-skia frame into a window's softbuffer surface
                    (only the changed area where the platform keeps the last frame)
  settings_ui/      settings window (eframe/egui, `--settings`): mod.rs (state,
                    save / reset, passphrase via the keychain), one file per tab
                    (general, shortcuts, scp = Upload tab, notifications, logs, about),
                    log_viewer.rs (log viewer of the Logs tab), translation.rs
                    (translation section of General: target language,
                    downloaded models), keys.rs (egui key → Shortcut)
  translate_ui/     translation window (eframe/egui, `--translate`): mod.rs (languages,
                    texts, buttons, status), worker.rs (downloads and translates off
                    the UI thread, newest request only)
  actions/          worker-thread side effects (binary): clipboard.rs (arboard, one
                    long-lived owner thread), save.rs (rfd dialog + PNG/JPEG encoding),
                    notify.rs (notification worker), dialog.rs (message boxes),
                    ocr.rs (Tesseract discovery + subprocess with timeout),
                    logs.rs (log files: expiry, delete, incremental reader),
                    translate.rs (translation models: download, check, unpack;
                    engine load and translation),
                    scp.rs (russh client: ssh config, agent + keys, known_hosts,
                    SCP transfer, timeouts), quax.rs (qu.ax upload),
                    https.rs (shared HTTPS client), update.rs (GitHub latest
                    release over HTTPS, download page)
  platform/         per-OS implementations (binary only)
    windows.rs, macos.rs   tray via tray_icon_backend.rs; capture via windows_capture.rs
                      (one GDI copy of the virtual desktop) and xcap_backend.rs (macOS)
    windows_notify.rs, macos_notify.rs  notifications (WinRT toasts, NSUserNotification)
    windows_ffi.rs    DWM cloak (overlay shown once drawn), global cursor position,
                      Credential Manager read / write / delete
    macos_permission.rs  Screen Recording check wrapped around the macOS capturer
                      (every OS module also offers `ssh_agent`, `read_secret`, `write_secret`,
                      `delete_secret`, `xml_settings_file`, `resource_dir` (where
                      bundled files live: the executable's folder, `Contents/Resources`
                      in a macOS bundle) and `notification_clicks`)
    global_hotkey_backend.rs  hotkey on Windows / macOS / X11
    linux/            mod.rs (session detection), x11.rs, wayland.rs (capture portal),
                      tray.rs (StatusNotifierItem over D-Bus), shortcuts.rs (hotkey portal),
                      notify.rs (org.freedesktop.Notifications), secret.rs (Secret Service)
locales/            en.toml (source of truth), es.toml
build.rs            Windows manifest; build/resources.rs writes the icon + version
                    info `.res` (linked on MSVC)
packaging/          translation/ (models.txt: translation model assets; MPL-2.0.txt),
                    windows/installer.nsi (NSIS template: earlier-version uninstall,
                    shortcut, cleanup), macos/Info.plist, linux/appimage-tools.txt (pinned
                    AppImage tools), tesseract/ (vcpkg manifest, triplets, models)
scripts/            check.sh, dist.sh / dist.ps1 (packages), tesseract.sh / .ps1
                    (bundled Tesseract build), translation-models.py (model
                    list from Mozilla's registry; release assets)
site/               download page (index.html, script.js, styles.css), published
                    to the gh-pages branch by .github/workflows/pages.yml when it
                    changes on main
docs/               ARCHITECTURE, CONVENTIONS, BEHAVIOUR (what users see),
                    DEVELOPMENT (build / package), RELEASE (checklist,
                    known limitations)
tests/
  architecture.rs   enforces the rules in this document
  render_golden.rs  golden images in tests/golden/ (annotations)
  overlay_golden.rs golden images in tests/golden/ (overlay frames, icons, pin window)
```

## Layers

Dependencies point **downwards only**. `tests/architecture.rs` enforces this
for the core.

```
 binary:  main ─► app ─► overlay / pin / settings_ui / actions ─► platform
                    │              │
 ───────────────────┼──────────────┼───────────────────────────────────────
 core:              ▼              ▼
                 render ─► model ─► geom
                    │        │
                    └─► font ◄┘        capture ─► geom
```

| Core module | May import from `crate::` |
|---|---|
| `geom` | nothing |
| `font` | nothing |
| `model` | `geom`, `font` |
| `render` | `geom`, `model`, `font` |
| `capture` | `geom` |

The core must **never** use OS access, I/O, threads, environment variables,
`cfg(target_os)`, `unsafe`, console output or UI/OS crates (winit, egui, xcap,
arboard…). If logic needs any of those, split it: keep the pure part in the
core and put the side effects in the binary.

## Coordinate spaces

| Space | Origin | Units | Used by |
|---|---|---|---|
| **Image** | top-left of the virtual desktop (union of all monitors) | physical pixels | `geom`, `model`, `render`, stored annotations, selection |
| **Monitor** | top-left of one monitor | physical pixels | capture backends, per-monitor overlay windows |
| **Window/logical** | top-left of a window | logical pixels (÷ scale factor) | toolkit events (winit), egui |

Rules:

- Everything persisted or shared (annotations, selection) is in **image space**.
- Converting toolkit coordinates happens at the window edge, once, through one
  explicit mapper per overlay window (`MonitorWindow::to_image`: image =
  monitor origin + physical position, scaled if the compositor gave the
  window another size). Never sprinkle offsets through the code.
- Sizes of visual elements are defined at scale 1.0 (`model::annotation::metrics`)
  and multiplied by the monitor scale factor (`Element::scale`).

## Runtime model

- The **main thread** runs the winit event loop and owns every window.
- Tray, global hotkey and IPC send events into the loop through an
  `EventLoopProxy`.
- Slow work (OCR, uploads, update check, file I/O) runs on worker threads and
  reports back through the proxy. **Never block the main thread on I/O.**
- One process instance. A second launch (`cloudshot`, `cloudshot --capture`)
  forwards its request to the running instance and exits.
- The settings window is a separate process (`cloudshot --settings`, egui
  via eframe + glow; if it cannot open, `settings.toml` opens in a text
  editor). It is not a single instance. After saving it sends a reload
  request to the running instance, which applies the changes live
  (language, capture hotkey, autostart); the main process also polls the
  file every 2 s for hand edits.
- Third-party crates with process-global event handlers (`global-hotkey`,
  `tray-icon`) accept the handler only once per process; their backends are
  written so the first handler stays valid.

## Rendering

- Overlay, pin window and export all draw with `tiny-skia` into a pixmap.
  Windows present it with `softbuffer`.
- `render::draw_element` is the single source of truth for how an annotation
  looks. The overlay never reimplements drawing.
- Text uses the bundled font (`assets/fonts/NotoSans-Bold.ttf`), so output
  is identical on every OS.
- Visual changes are guarded by golden images (`tests/golden/`).
- An overlay frame never blends the whole monitor: the base layer is cached
  plain and dimmed per window (rebuilt in place when the committed
  annotations change), a frame copies rows from it and draws only what
  moves on top. Each overlay logs its frame timings when it closes.
- On Windows the overlay windows outlive the overlay: closing parks them
  hidden (frame buffers freed, window and surface kept) and the next
  capture shows them again if the monitors did not change
  (`overlay::SpareWindows`, `platform::KEEP_OVERLAY_WINDOWS`).

## Platform code

- All `cfg(target_os = …)` code lives in `src/platform/` (and, if
  unavoidable, behind a function in `app/`). See `src/platform/CLAUDE.md`.
- Each OS module exposes the same functions. `platform/mod.rs` selects one at
  compile time, and callers never use `cfg` themselves.
- The core talks to platform features only through traits defined in the core
  (e.g. `capture::Capturer`).

## External tools and data

| What | Where |
|---|---|
| Settings | `settings.toml` in the OS config dir (`directories`): `%APPDATA%\CloudShot\config`, `~/.config/cloudshot`, `~/Library/Application Support/CloudShot` |
| Logs | `[log] folder`, else OS local data dir + `logs/`; daily files (`tracing-appender`), days kept and level from `[log]`; `CLOUDSHOT_LOG` overrides the level |
| Translation | Mozilla Firefox Translations models (MPL-2.0), run by `fxtranslate` (portable mode); downloaded on first use from the release assets of the running version (`packaging/translation/models.txt`: asset, size, SHA-256), kept in the data dir under `translation/` |
| OCR | Tesseract executable: bundled in `tesseract/` under `platform::resource_dir` (Windows/macOS packages; models in `tessdata/` = fast and `tessdata_best/`, chosen by `[ocr] model`), else `PATH`, else the installer locations (`platform::tesseract_locations`); Linux packages depend on the system `tesseract-ocr` |
| Update check | `GET https://api.github.com/repos/borrageiros/CloudShot/releases/latest` (`ureq`, rustls on ring, certificates from the OS trust store, 10 s), once at startup and from Settings → About; links open the download page with `webbrowser` |
| SSH | embedded (`russh`), reads `~/.ssh/config` (+ `Include`), keys, the SSH agent, and `~/.ssh/known_hosts` (new hosts appended: accept-new) |
| qu.ax upload | `POST https://qu.ax/upload` (`multipart/form-data`: `files[]`, `expiry` in days or -1; anonymous; JSON answer; same HTTPS client as the update check, 120 s) |
| SCP key passphrase | OS keychain, service `CloudShot`, account `scp-key-passphrase` (Windows generic credential `CloudShot:scp-key-passphrase`) |
