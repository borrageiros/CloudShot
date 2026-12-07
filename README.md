# 📸 CloudShot

Lightweight screenshot tool for Windows, Linux and macOS. Capture a region,
annotate it, copy or save it, extract text with OCR, pin it on screen, or
upload it to qu.ax or your own server (SCP).

![CloudShot capture preview](https://raw.githubusercontent.com/borrageiros/CloudShot/refs/heads/main/assets/screenshot.png)

## ⬇️ Download

Get the latest release from the [download page](https://borrageiros.github.io/CloudShot/):

| System | Installer | Portable |
|---|---|---|
| Windows 10 / 11 (64-bit `x64`, 32-bit `x86`) | `CloudShot-{version}-windows-{arch}-setup.exe` | `CloudShot-{version}-windows-{arch}-portable.zip` |
| Linux (64-bit `x64`, 32-bit `x86`) | `CloudShot-{version}-linux-{arch}.deb`, `CloudShot-{version}-linux-x64.AppImage` | `CloudShot-{version}-linux-{arch}-portable.tar.gz` |
| macOS (Apple Silicon `arm64`, Intel `x64`) | `CloudShot-{version}-macos-{arch}.dmg` | `CloudShot-{version}-macos-{arch}-portable.zip` |

Each release also lists the `SHA256SUMS.txt` of its files.

## ✨ Features

- Region capture across multiple monitors, sharp at any display scaling
- Move and resize the selection before exporting
- Drawing tools: pen, rectangle, filled rectangle, pixelate, arrow, highlighter, line, numbered steps, text, and eraser
- Configurable toolbar — show or hide each tool individually
- Color picker with zoom preview (RGB, HEX, HSL)
- OCR (text recognition) with clipboard copy, in English and Spanish out of the box
- Translate the text of a capture on your computer, without an account (models downloaded on first use)
- Pin a capture in a floating window that stays on top
- Upload with one click to qu.ax (no setup) or to your own server over SCP with a built-in SSH client; the link is copied to the clipboard
- Configurable keyboard shortcuts, including the capture shortcut
- English and Spanish interface
- Optional start at login

## 🖱️ Usage

Press `PrintScreen` (macOS: `Cmd+Shift+2`) or use the tray icon to start a
capture. Select an area, then copy, save, pin, run OCR, translate, or upload.

CloudShot runs in the system tray (macOS: the menu bar). Its menu has
**Capture Screen**, **Settings**, **Check for Updates** and **Exit**.

### Drawing tools

After selecting a region, use the floating toolbar to annotate:

| Tool | Description |
|------|-------------|
| Pen | Freehand stroke in the chosen drawing color |
| Rectangle | Outline rectangle in the chosen drawing color |
| Filled rectangle | Solid rectangle filled with the chosen drawing color |
| Pixelate | Drag a rectangle to pixelate that area of the capture |
| Arrow | Drag from tail to tip to draw an arrow |
| Highlighter | Semi-transparent stroke to highlight an area |
| Line | Straight line in the chosen drawing color |
| Steps | Click to place numbered step markers (1, 2, 3, …) |
| Text | Click to place editable text in the chosen drawing color |
| Eraser | Drag over annotations to erase them (splits pen strokes, removes other shapes on contact) |
| Move | Reposition the selection without changing its size |

Set the drawing color with the **Color** button on the toolbar. Each drawing
tool has a configurable keyboard shortcut in Settings.

### Default shortcuts

| Action | Windows / Linux | macOS |
|--------|-----|-----|
| Start capture | `PrintScreen` | `Cmd+Shift+2` |
| Copy | `Ctrl+C` | `Cmd+C` |
| Save | `Ctrl+S` | `Cmd+S` |
| Undo | `Ctrl+Z` | `Cmd+Z` |
| Pin | `Ctrl+K` | `Cmd+K` |
| OCR | `Ctrl+R` | `Cmd+R` |
| Translate | `Ctrl+T` | `Cmd+T` |
| Upload | `Ctrl+X` | `Cmd+X` |
| Color picker | `Ctrl+V` | `Cmd+V` |
| Pen | `P` | `P` |
| Rectangle | `R` | `R` |
| Filled rectangle | `F` | `F` |
| Pixelate | `X` | `X` |
| Arrow | `A` | `A` |
| Highlighter | `H` | `H` |
| Line | `L` | `L` |
| Steps | `N` | `N` |
| Text | `T` | `T` |
| Eraser | `E` | `E` |
| Move selection | `M` | `M` |
| Cancel | `Esc` | `Esc` |

Every shortcut can be changed in Settings.

## ⚙️ Settings

Open **Settings** from the tray menu (or run `cloudshot --settings`).

- **General** — start at login, language, color picker format, default drawing color, palette colors, default tool, toolbar position, history size, OCR languages and model, translation language and downloaded models, toolbar tool visibility
- **Shortcuts** — the capture shortcut and every overlay key
- **Upload** — qu.ax (and how long it keeps images) or your server (SCP) and its configuration
- **Notifications** — which actions show a notification
- **About** — version, links and "Check for updates"

Settings are saved in `settings.toml`:

| System | Folder |
|---|---|
| Windows | `%APPDATA%\CloudShot\config` |
| Linux | `~/.config/cloudshot` |
| macOS | `~/Library/Application Support/CloudShot` |

### Toolbar tools

In **General → Toolbar tools**, enable or disable each toolbar button. The
capture toolbar resizes automatically based on the visible tools. The
**Upload** button is shown only when the tool is enabled **and** the upload
is ready: always with qu.ax, once a host is configured with SCP.

### OCR

Text recognition uses [Tesseract](https://github.com/tesseract-ocr/tesseract).

- **Windows and macOS:** included, with English and Spanish. **General → Models**
  chooses between *Fast* (default) and *Most accurate (slower)*.
- **Linux:** the `.deb` installs the distribution's `tesseract-ocr` with
  English and Spanish. With the AppImage or the portable build, install
  Tesseract from your distribution (for example
  `sudo apt install tesseract-ocr tesseract-ocr-spa`).

**General → Text recognition** sets the languages, in order of preference
(default `spa, eng`). Other languages need their Tesseract data
(`<code>.traineddata`); languages without data are skipped.

### Upload

**Settings → Upload** chooses where the **Upload** button sends the capture:

- **qu.ax** (default): anonymous upload, nothing to set up. The link is
  copied to the clipboard. Anyone with the link can see the image until it
  expires (1 day, 7 days — the default —, 30 days, 1 year or permanent);
  it cannot be deleted from CloudShot.
- **My server (SCP)**: your own server, configured below. If you already
  had an SCP host set up, CloudShot keeps using it after updating.

#### SCP

Uploads use a built-in SSH client: no OpenSSH installation is needed.

| Field | Description |
|-------|-------------|
| Host | `user@server` or an alias from `~/.ssh/config` |
| Port | SSH port (default 22) |
| Remote path | Destination folder on the server (empty: your home folder) |
| SSH private key | Path to your key file; empty to use your SSH agent and `~/.ssh/config` |
| Key passphrase | Optional, for encrypted keys; kept in the system keychain |
| Clipboard text | Optional text copied after upload; `<image>` is replaced with the filename |

Example clipboard text: `https://myserver.com/screenshots/<image>`

New servers are added to `~/.ssh/known_hosts` on the first upload; a changed
host key stops the upload. The server needs the `scp` command.

### Color picker

During capture, press `Ctrl+V` (macOS: `Cmd+V`), move the cursor to pick a
pixel, and click to copy the color. Set the format in **General → Color
picker**.

### Drawing

Set the default annotation color in **General → Drawing**. It applies to pen,
rectangle, filled rectangle, arrow, highlighter, line, steps, and text.

## 💻 System notes

**Windows**
- Windows 10 or 11.
- CloudShot installs for the current user only, in
  `%LOCALAPPDATA%\CloudShot`, and needs no administrator rights.
- If an earlier CloudShot installed for all users is found, the installer
  offers to remove it (Windows asks for permission once). Its settings
  (`settings.xml`) are imported on the first start and the file is left
  untouched.
- Windows SmartScreen may warn that the publisher is unknown: choose
  **More info → Run anyway**.

**macOS**
- macOS 10.13 or later (Apple Silicon: macOS 11 or later); OCR needs macOS
  10.15 or later.
- The first launch is blocked because the app is not notarized by Apple:
  right-click **CloudShot.app → Open**, or allow it in **System Settings →
  Privacy & Security**.
- Capturing needs the **Screen Recording** permission. macOS asks on the
  first capture; enable CloudShot in **System Settings → Privacy & Security →
  Screen Recording** and capture again.

**Linux**
- X11 and Wayland. On Wayland the screen is captured through the desktop's
  screenshot portal, which may show its own dialog.
- The capture shortcut uses the desktop's global shortcuts portal where
  available. Otherwise, add a keyboard shortcut in your desktop settings
  that runs `cloudshot --capture`.
- GNOME shows tray icons only with the *AppIndicator* extension. Without a
  tray, use the capture shortcut and `cloudshot --settings`.
- Error messages are shown with `zenity` when it is installed.

## 🗑️ Uninstall

- **Windows:** *Settings → Apps → CloudShot → Uninstall*. It removes the
  app, its logs and its start-at-login entry, and keeps your settings.
- **Linux:** `sudo apt remove cloudshot` (deb), or delete the AppImage /
  folder.
- **macOS:** move `CloudShot.app` to the Trash.

## 🏗️ Build

```bash
cargo build --release
```

Requires [Rust](https://rustup.rs/). See [docs/DEVELOPMENT.md](docs/DEVELOPMENT.md)
for packaging, checks and the project documentation.

## 📄 License

[MIT](LICENSE) © borrageiros. Bundled components keep their own licences:
the Noto Sans font (SIL Open Font License), the translation engine
[fxtranslate](https://crates.io/crates/fxtranslate) and Mozilla's
[Firefox Translations](https://github.com/mozilla/translations) models
(MPL-2.0, downloaded on first use) and, in the Windows and macOS packages,
Tesseract and its libraries (texts in `tesseract/LICENSES/`).
