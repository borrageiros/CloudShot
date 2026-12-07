# Release checklist and known limitations

Automated checks (`scripts/check.sh`, CI) cover the logic. This list covers
what only a real machine shows, followed by the known limitations and what
has and has not been verified on each system. Tick every box on the
artefacts of one release workflow run, not on local builds.

## 1. Run the release workflow

1. Actions → **Release** → *Run workflow* (no tag: it builds and uploads the
   artefacts without creating a release). On a new repository or fork, run
   it there first.
2. Check that all 6 jobs pass and that every artefact listed in the README
   § Download exists. A cold vcpkg build of Tesseract takes several minutes
   per Windows / macOS job; later runs use the cache.
3. A tag that differs from the `Cargo.toml` version must fail the `version`
   job.
4. On a tag, the `release` job's "Translation models" step downloads every
   asset of `packaging/translation/models.txt` and checks it; the draft
   lists them with `translation-models-MPL-2.0.txt`.

## 2. Manual tests

Use the artefacts from step 1. Compare what you see with
[BEHAVIOUR.md](BEHAVIOUR.md) (tools, shortcuts, settings, notifications).

### Every system

- [ ] Install, start: tray / menu bar icon and menu (Capture Screen,
      Settings, Check for Updates, Exit); Check for Updates answers in a
      message box.
- [ ] Capture with the shortcut and from the menu; select, resize (8
      handles), move; every tool; undo; text with accents; colour palette;
      eyedropper in RGB / HEX / HSL.
- [ ] Copy, save (PNG and JPEG; cancel keeps the overlay), pin (always on
      top, drag, Esc), OCR with both models (Windows / macOS) in English and
      Spanish, translate (Ctrl+T: the window opens with the text, the
      model downloads once), upload to qu.ax (link on the clipboard, chosen expiry) and over SCP
      (key with and without passphrase, new host); an earlier settings file
      with an SCP host keeps SCP.
- [ ] Each notification once, and with notifications off.
- [ ] Settings: every tab in English and Spanish, Save / Cancel / Reset,
      change the capture shortcut and use it without restarting.
- [ ] A second launch does not start a second copy.
- [ ] Start at login on / off survives a log out.
- [ ] Settings → About → Check for updates (up to date).
- [ ] Uninstall.

### Windows (10 and 11; x64 and x86)

- [ ] Two monitors at 100 % and 150 %: captures are sharp and aligned.
- [ ] Install over an earlier version installed for all users: the prompt
      appears, **Yes** removes it (one UAC prompt), **No** keeps it. Its
      `settings.xml` is imported (shortcuts, SCP, passphrase in Credential
      Manager).
- [ ] An installed earlier version offers the update and its link opens the
      download page.
- [ ] Notifications show the CloudShot name and icon; clicking the update
      notification opens the download page.
- [ ] Uninstall leaves only `%APPDATA%\CloudShot\config\settings.toml`: no
      Start Menu entry, no Run value, no `%LOCALAPPDATA%\CloudShot`.
- [ ] Portable zip: runs from any folder, OCR works.
- [ ] SmartScreen wording matches the README.

### macOS (Apple Silicon and Intel; oldest available version)

- [ ] Opening the downloaded `.dmg` app: Gatekeeper steps match the README.
- [ ] First capture asks for Screen Recording; after allowing it, the next
      capture works. Without it, the error message explains what to do.
- [ ] No Dock icon; menu bar icon works.
- [ ] Default shortcuts: Cmd+Shift+2 captures; Cmd+C / S / Z / K / R / X / V
      in the overlay; Settings shows `Cmd` and `Option`.
- [ ] Notifications appear (no click action; the update text points to the
      menu bar).
- [ ] OCR works on Intel builds on the oldest macOS available (the bundled
      Tesseract is built for 10.15).

### Linux

- [ ] Ubuntu X11, Ubuntu GNOME Wayland (with AppIndicator), KDE Wayland.
- [ ] `.deb` installs Tesseract; AppImage and tarball run; OCR message when
      Tesseract is missing (AppImage without system Tesseract).
- [ ] Wayland: portal capture, the global shortcut portal or a desktop
      shortcut running `cloudshot --capture`.
- [ ] 32-bit: `.deb` and tarball on an i386 system (if available).

## 3. Before tagging

- [ ] `scripts/check.sh` passes.
- [ ] Translation models are current: `python3 scripts/translation-models.py
      update` (downloads only new or changed files) and review the
      `models.txt` diff (languages added or dropped are reported).
- [ ] After publishing: Translate in a language never used before
      downloads its model from the release.
- [ ] The README describes the release (the download page shows it).
- [ ] The download page lists the new release (it reads the latest release
      itself; `site/` is published by the Pages workflow when it changes).

## Known limitations and verification status

Verified locally means: on Linux (Docker, X11 under Xvfb with Mesa), plus
cross-target lint for Windows and macOS. Everything marked *untested* needs
the manual tests above.

**Overlay**
- Software rendering: the base layer (screenshot + committed annotations)
  is cached per window, plain and dimmed, and updated in place when
  `Overlay::revision` changes (~4 ms per 1080p monitor in release). A frame
  copies rows from it and draws what moves on top (under 1 ms per 1080p
  monitor in release, measured on Linux); a pointer-only move repaints just
  the monitors near the pointer (`overlay/scene.rs`). On Windows only the
  changed area is sent to the window. The log line `overlay frames` gives
  the real timings of each overlay.
- Windows keeps the overlay windows hidden between captures (about 8 MB
  of window buffer per 1080p monitor while idle) instead of creating one
  per monitor each time (~50 ms for three). A monitor or resolution change
  makes new ones. Untested: a monitor change between captures, sleep and
  resume, remote desktop sessions.
- Windows capture: one GDI `BitBlt` of the virtual desktop
  (`platform/windows_capture.rs`), monitors listed by xcap. Untested on a
  real Windows machine.
- Windows: borderless topmost windows the size of each monitor, created
  hidden and DWM-cloaked until the first frame is presented (winit's
  borderless fullscreen showed an empty, titled window for up to a second).
- Untested: Windows focus stealing from a tray app; macOS
  (`set_simple_fullscreen`, key focus of an Accessory app); Wayland
  (fullscreen per output, fractional scaling: frames are scaled to the
  window size if it differs from the monitor); mixed-DPI multi-monitor
  drags; real IMEs (a commit equal to the last key text is dropped to avoid
  double input).
- Dialogs over the overlay (save dialog, error boxes) get the overlay window
  as parent; verified on X11 without a window manager. On Wayland rfd cannot
  parent the portal dialog, so it may open behind the overlay. Windows and
  macOS untested.

**Capture**
- Wayland uses the screenshot portal, which may show its own dialog; GNOME
  may refuse non-interactive requests, then the capture retries
  interactively. Rootless XWayland cannot read the root window, so without
  the portal there is no capture (e.g. WSLg). Untested on a real GNOME / KDE
  Wayland session.
- macOS without Screen Recording returns only the wallpaper and no error, so
  `platform/macos_permission.rs` checks `CGPreflightScreenCaptureAccess`
  (macOS 10.15+, looked up at run time), asks for the permission and reports
  `PermissionDenied`. Mixed-DPI Retina layouts may show black gaps between
  monitors (`capture::layout`). Untested on a Mac.

**Global shortcut and tray**
- Wayland: `GlobalShortcuts` portal where available, else a desktop shortcut
  running `cloudshot --capture`.
- Linux tray (StatusNotifierItem): KDE, XFCE, Cinnamon, LXQt…; GNOME needs
  the AppIndicator extension. If the StatusNotifierWatcher restarts, the
  icon is gone until CloudShot restarts. The app stays usable without a tray.

**Translation**
- The Translate button (Ctrl+T) runs OCR and opens the window. The release must
  carry the assets of `packaging/translation/models.txt`, or downloads fail
  (404): the release job fetches them from Mozilla (144 files, about
  1.07 GB: 48 directions, 24 languages and English) with the MPL-2.0 text.
  They download only once the release is published (a draft's assets are
  not public); before that, test with `CLOUDSHOT_TRANSLATION_URL`.
- Verified on Linux (WSL): detection, download with progress from a local
  server, size and SHA-256 check (a tampered asset is refused), unpacking,
  reuse of installed models, es → en and en → es, tiny models (sv ↔ en),
  a route through English (fr → es); `translation-models.py fetch` (a
  changed SHA-256 fails it and removes the file); the window (WSLg, X11)
  opens, detects Spanish, downloads and shows the translation; Settings
  lists the downloaded models with their size. Untested by hand: the
  Translate button and Ctrl+T in the overlay, deleting a model from
  Settings, editing, swapping, changing languages, copying. Untested: Windows, macOS,
  32-bit, a real GitHub release (redirects), a slow or broken connection.

**OCR**
- Verified with Tesseract 5.5 on Linux: recognition, a missing language
  skipped, the "not found" message with the overlay kept open, and the
  bundled layout with both models (each uses its own folder); the bundled
  Windows build recognises text with both models on Windows 11.
- The bundled Tesseract is built with vcpkg at a pinned commit
  (`packaging/tesseract/`), static (one executable), models pinned by
  SHA-256. The release triplets are only built by the release workflow;
  the macOS 10.13 deployment target of the app is untested.
- macOS Intel: the app runs from 10.13, the bundled Tesseract from 10.15
  (it uses `std::filesystem`); on 10.13 and 10.14 OCR reports that
  Tesseract cannot run.
- Untested: installer locations on Windows, Homebrew on macOS, Tesseract
  4.x (`stdin` input needs 4.0+).

**Packages**
- macOS: ad-hoc signature only, so Gatekeeper blocks the first launch of a
  downloaded build. A Developer ID signature plus notarization (paid Apple
  account) would remove that. Ad-hoc signatures change on every build, so
  macOS may ask for Screen Recording again after an update.
- AppImage: no Tesseract inside (system install, as for the tarball). The
  AppImage tools are pinned with SHA-256
  (`packaging/linux/appimage-tools.txt`) and run extracted (no FUSE).
- The `.deb` was installed and removed on Ubuntu 24.04 (dependencies
  resolve, Tesseract `eng` + `spa` pulled in, zenity recommended). Release
  builds come from Ubuntu 22.04 runners: glibc 2.35+.
- Linux i686: system libraries need `:i386` packages in CI.
- winit loads `libX11`, `libXcursor`, `libXrandr`, `libXi` and
  `libxkbcommon(-x11)` at run time; the `.deb` depends on them.

**Settings**
- The settings window uses eframe with OpenGL (glow). Without a usable
  OpenGL driver (old VMs, remote desktops) `--settings` opens
  `settings.toml` in a text editor instead. No screen-reader support yet
  (accesskit disabled). Verified on X11: every tab in English and Spanish,
  the shortcut recorder, Save / Cancel / Reset, the passphrase in
  gnome-keyring. Untested: Windows, macOS, Wayland, HiDPI, the key file
  dialog.
- The import of an earlier `settings.xml` runs only when `settings.toml`
  does not exist (a machine that ran a test build is not imported again).
  Verified against a real file; the keychain write during import is
  untested on Windows and macOS.
- Logs tab: verified on Linux (WSLg, X11) that the tab and the viewer
  draw the log folder's lines, and that the running app switches level
  and folder and removes expired days when `[log]` changes. Untested:
  the filters, "Follow live", "Copy shown lines", "Open folder", "Delete
  logs" and the folder dialog by hand; Windows (emptying today's file
  while the app keeps it open) and macOS.

**SCP**
- The server needs the `scp` command; SFTP-only servers fail with the
  remote message (an SFTP fallback with `russh-sftp` is possible). Not
  supported: `ProxyJump` / `ProxyCommand`, host certificates, Windows
  servers (the remote command uses POSIX quoting).
- The passphrase keychain entry is verified with gnome-keyring only; the
  locked-keyring prompt, Windows Credential Manager and the macOS keychain
  are untested.

**Notifications and clipboard**
- macOS delivers notifications only from the `.app` bundle (`cargo run`
  logs "notifications are unavailable") and cannot report clicks.
- Windows writes `HKCU\Software\Classes\AppUserModelId\Borrageiros.CloudShot`
  and `notification-icon.png` in the local data folder on the first
  notification; the uninstaller removes both (remove them by hand after
  testing a debug build).
- Linux error boxes use zenity; without it the message only reaches the log.
- On Linux the clipboard is served by the CloudShot process: after it exits
  the content is gone unless a clipboard manager kept it.

**Update check**
- Verified on Linux against a fake `api.github.com`: newer release →
  notification click → download page, tray entry, up to date, server down,
  untrusted certificate rejected, notifications off, the About dialogs.
  Untested: the Windows toast click (especially from the Action Center) and
  the Windows / macOS certificate stores. GitHub limits unauthenticated
  calls to 60 per hour per IP.

**Crypto**
- `ring` is the crypto backend of russh and rustls. rustls 0.23 deprecates
  its ring provider (no post-quantum key exchange); aws-lc-rs would need
  CMake / NASM on every target. Revisit if rustls drops ring. The local
  cross-target lint stubs the C compiler (`scripts/lint-cc.sh`), so ring's C
  is only compiled by real builds.
