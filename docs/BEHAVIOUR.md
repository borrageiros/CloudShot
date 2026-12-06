# Behaviour specification

How CloudShot behaves, as users see it: sizes, colours, texts, defaults and
rules. Read it before changing user-visible behaviour, and update it in the
same change. Values that live in code are named rather than repeated:
annotation metrics (`model::annotation::metrics`), eraser (`model::eraser`),
undo (`model::history`), selection geometry (`model::selection`), colour
formats (`model::color`), default shortcuts (`model::shortcuts`), annotation
drawing (`render`).

Every size is at scale 1.0 (96 DPI) and is multiplied by the monitor's scale
factor. User-facing texts are in `locales/`.

## App flow

1. A tray-only process: no taskbar entry, no visible main window (macOS: a
   menu bar item, no Dock icon).
2. The tray menu offers **Capture Screen**, **Settings**, a separator and
   **Exit**. While a newer version exists, **Download CloudShot X** comes
   first. Double-clicking the tray icon (Windows) or activating it (Linux)
   starts a capture.
3. The capture shortcut is global and configurable: PrintScreen, or
   Cmd+Shift+2 on macOS (Mac keyboards have no Print Screen key, and
   Cmd+Shift+3/4/5 belong to the system). It captures every monitor, then
   shows the overlay. A capture cannot start while an overlay is open.
4. Pinned windows drop "always on top" while a capture is in progress and
   get it back afterwards.
5. On startup the app checks for updates **once**.
6. One instance per user: a second launch forwards its request (`--capture`
   or a plain start) to the running one and exits.
7. `--settings` opens only the settings window, in its own process, with no
   tray or hotkey. The installer offers it after installing. Settings
   changes reach the running app without a restart: at once when saved
   from the settings window, within 2 s when `settings.toml` is edited by
   hand.

## Overlay

**Windows**
- One borderless, topmost window per monitor, all showing the same state.
- The overlay appears and closes at once: no fade or other system
  animation when it opens, or when copying, saving, uploading, pinning or
  cancelling closes it.
- The screenshot is drawn underneath. Everything outside the selection is
  dimmed with ARGB(128, 0, 0, 0), annotations included.

**Selection border and handles**
- The selection border is always red, 2 px, whatever the drawing colour.
- In move mode a white 1 px dotted line is drawn under the red border.
- The 8 handles are 8×8, white with a 1 px black border. They are hidden
  while selecting, in move mode, and when the selection is smaller than
  10 px.

**Mouse-down priority**
1. Eyedropper pick.
2. Move mode, when the click is inside the selection.
3. Resize handle.
4. Drawing tool, if allowed at that point.
5. Otherwise a new selection starts. This cancels text editing and hides the
   toolbar, but **keeps the annotations**.

**Re-select on outside click** (`reselect_on_outside_click`, default on)
- On: tools only work inside the selection, and a click outside starts a new
  selection.
- Off: tools work anywhere once a selection exists.

**After a selection change**
- The toolbar appears on mouse-up after a select, move or resize.
- It is hidden while dragging and in eyedropper mode.

**Cursors**

| Where / mode | Cursor |
|---|---|
| Handles | resize arrows matching the handle |
| Outside the selection (re-select on) | cross |
| Pen and other tools | cross |
| Text tool | I-beam |
| Eraser | arrow plus a circle preview |
| Move mode | four-way arrows inside the selection, cross outside |
| Over the toolbar | default arrow |
| While OCR runs | wait |

**Eraser preview**
- A circle of radius 12, filled white at alpha 56.
- Outer ring: 2 px white at alpha 220.
- Inner ring: 1 px dotted RGB(30, 30, 30) at alpha 200.

**Live drawing**: the element being dragged is drawn exactly as it will be
committed (`render::draw_element`, anti-aliased).

### Inverted cursor

- The system cursor is hidden. A software cursor is drawn last into the
  frame: each of its pixels is `255 − c`, where `c` is the pixel shown under
  it (dim, annotations, lens and the rest included), so it stays visible on
  any background.
- Where that inverse is too close to `c` (luminance difference under 96,
  BT.601 weights: mid-tones, such as white under the 50 % dim), the pixel
  is black over light colours (luminance 127.5 or more) and white over dark
  ones.
- Shapes: cross, arrow, I-beam, size-all and the 4 resize cursors, from
  CloudShot's own masks, so they look the same on every OS.
  - Cross: arms of 11 px with a 2 px gap.
  - I-beam: 17 px tall with 7 px serifs.
- It is hidden over the toolbar or the text box, when the pointer leaves the
  window, and during the wait cursor.

### Text tool

- Clicking opens a single-line editor at the click point: 200×28 with a white
  background, text in the current colour, bold 16 pt (Noto Sans Bold, bundled
  so text looks the same on every OS). The text is drawn where it will be
  committed.
- **Enter** or losing focus commits; **Esc** cancels. Clicking again with the
  text tool commits the open editor and opens a new one.
- While the editor is open it receives every key: shortcuts such as Copy,
  Undo or the colour picker do not fire while typing. IME input is
  supported.
- The text is trimmed, and empty text is discarded.

### Toolbar

**Shape and colours**

| Part | Value |
|---|---|
| Container | rounded rectangle, radius 10, background RGB(33, 33, 33) |
| Buttons | circles, 36 px |
| Spacing | 4 px between buttons, 10 px between groups |
| Padding | 10 px on the long axis, 8 px on the short axis |
| Button: normal | RGB(48, 48, 48) |
| Button: hovered | RGB(66, 66, 66) |
| Button: active | RGB(46, 125, 50) |
| Icon: active | white |
| Icon: otherwise | RGB(210, 210, 210) |
| Icon strokes | about 1.7 px, round caps and joins |

**Groups, in order**
1. Pen, Eraser, Rectangle, Filled rectangle, Pixelate, Arrow, Highlighter,
   Line, Steps, Text.
2. Move, Color, Undo.
3. Copy, Save, OCR, Upload, Pin, Cancel.

**Visibility:** each button can be hidden in Settings. Upload also requires a
ready provider: always with qu.ax, a non-empty host with SCP.

**Placement**
1. Try the preferred side first (default Top), then Top, Bottom, Left, Right.
2. Top and Bottom are horizontal; Left and Right are vertical.
3. The toolbar is centred on that edge, 8 px away from the selection.
4. The first position that fits entirely inside the monitor of the
   selection wins.
5. If none fits, it goes Bottom, horizontal.
6. The result is always clamped 8 px inside that monitor's edges.

**Interaction**
- Actions fire on **mouse-down**.
- Tooltips read `Label (Shortcut)`, drawn in the toolbar style, with a 300 ms
  delay and 4 s auto-hide.

**Icons (all drawn in code)**

All icons share one outline style: an 18 px square at scale 1.0, strokes of
about 1.7 px with round caps and joins, and fills only where the meaning
needs them.

| Button | Icon |
|---|---|
| Pen | pencil |
| Eraser | eraser on a baseline |
| Rectangle | rounded rectangle outline |
| Filled rectangle | rounded rectangle, filled at alpha 110 |
| Pixelate | rounded square with four checker cells filled at alpha 110 |
| Arrow | diagonal line with an open head |
| Highlighter | marker |
| Line | diagonal line between two end dots |
| Steps | circle containing "1" |
| Text | "T" with serifs |
| Move | four-way arrows |
| Color | circle filled with the current colour |
| Undo | arrow bending back to the left |
| Copy | two overlapping rounded squares |
| Save | floppy disk |
| OCR | scan corners around lines of text |
| Upload | cloud with an up arrow |
| Pin | pushpin, upright |
| Cancel | X |

**The Color button is not the eyedropper.** It opens a palette drawn in the
overlay to pick the drawing colour; Esc closes the palette first. The
eyedropper is reachable only from the keyboard.

**Palette**
- Rows of 7 swatches (24 px, 6 px apart): the configured colours
  (`overlay.palette`), then the current colour when it is not one of them,
  then a "+" cell. The swatch of the current colour has a white ring.
- Clicking a swatch sets the colour and closes the palette.
- "+" unfolds a colour picker below the swatches (green while open; a second
  click folds it): a saturation / value square (140 px high), a hue bar
  (20 px wide, red at the top through the spectrum back to red) and a
  preview with the `#RRGGBB` value.
- Pressing or dragging in the square or the bar sets the colour at once; a
  drag continues past their edges (clamped). The palette stays open.
- It opens below the Color button, or above it when it does not fit; the
  open picker follows the same rule.

### Eyedropper (default Ctrl+V, macOS Cmd+V)

- Works without a selection. Shows the undimmed screenshot.
- **Lens:** 150×150, showing a 50×50 source area at 3× nearest-neighbour.
  2 px white frame plus a 1 px black border.
- **Lens position:** cursor +20/+20. If it would leave the right edge it moves
  to x − 310; off the bottom, to y − 160.
- **Info box:** 140×110, 10 px right of the lens, background
  ARGB(240, 230, 230, 230) with a black border. It holds:
  - a 120×40 colour swatch;
  - `FORMAT:` in bold, followed by the value;
  - `R: r, G: g, B: b`.
- **Hint:** "Click to copy to clipboard", 40 px from the bottom of the
  monitor under the pointer, white on ARGB(200, 0, 0, 0).
- **Click:** copies the formatted colour, closes the overlay and shows the
  colour picker notification. Rounding is half-to-even; `rgba()` alpha always
  uses `.` as the decimal separator.

### Overlay keyboard priority

Only the configured shortcuts count: there are no hidden aliases.

1. Text editor open: it takes every key (see Text tool).
2. Eyedropper shortcut.
3. Esc closes, in order: the eyedropper, the colour palette, the overlay.
4. Tool keys. These need a valid screenshot and the tool enabled.
5. Copy, Save and Pin need a selection. Copy closes the overlay; Save closes
   it only when the file was written.
6. Undo.
7. OCR and Upload need a selection.

## Actions

**Copy**
- Copies the selection *with* annotations to the clipboard (RGBA), then
  closes the overlay. One worker thread owns the clipboard.
- Notification: "CloudShot" / "Screenshot copied to clipboard".

**Save**
- Native dialog (Linux: the portal, else zenity). Default name
  `CloudShot_yyyyMMdd_HHmmss.png` (local time); the last folder is
  remembered for the session.
- Filter: PNG, JPEG, All. `.jpg` or `.jpeg` saves JPEG (quality 75); anything
  else saves PNG.
- Cancelling keeps the overlay open.
- Notification: "Screenshot saved to file."

**Pin**
- Opens a floating window holding the selection with annotations, then closes
  the overlay.
- Window details (`model::pin`, `render::pin`):
  - title "Pinned capture", shown in the taskbar;
  - background RGB(24, 24, 24), minimum size 320×220;
  - a 36 px top bar in RGB(32, 32, 32) with an "Always on top" check box
    drawn in the bar style, checked by default;
  - the image is fitted to the area below the bar keeping its aspect ratio
    and centred (it grows when the window is enlarged);
  - initial client size: the image at 1:1, shrunk (never enlarged) to fit
    the monitor of the selection minus 80 (width) and 140 (height), plus the
    bar; at least 320×180; centred on that monitor;
  - dragging the image or the bar moves the window; Esc closes it;
  - several pin windows can be open at once.
- Notification: "Capture pinned. It stays on screen until you close it."

**OCR** (Tesseract)
- Exports the selection **without** annotations, converted to grayscale and
  enlarged for small selections (`model::ocr`).
- Languages from the settings, in order of preference (default `spa`, `eng`);
  languages without data are skipped. Models: fast (default) or best, for
  the Tesseract bundled with the Windows and macOS packages.
- Tesseract is looked up in `tesseract/` next to the app (macOS:
  `Contents/Resources`), then in `PATH`, then in the usual install folders.
  30 s timeout.
- Success: copies the text (line breaks kept), closes the overlay and
  notifies "Text extracted" / "The text has been copied to the
  clipboard:\n{preview}". The preview is cut to 47 characters plus "..."
  when the text is longer than 50.
- Empty result: dialog "Could not extract text from the selected image."
  The overlay stays open.
- Errors are specific: Tesseract not found, language data missing, timed
  out.

**Upload**
- Goes to the provider of `upload.provider`: qu.ax (default) or SCP.
- File name: `cloudshot_yyyyMMdd_HHmmss.png` (local time), with annotations.
- The overlay closes and the upload runs in the background.
- qu.ax: anonymous upload to `https://qu.ax/upload` (HTTPS, 120 s in
  all) with the expiry of `upload.expiry`. Its JSON answer (`success`
  true) gives the link `https://qu.ax/<id>` in `files[0].url`, which goes
  to the clipboard as it is. Any other answer is a failure, shown with the server's text (first 200
  characters).
- SCP: after success, if the clipboard text template contains `<image>`,
  the clipboard gets the template with `<image>` replaced by the file name.
- Notification: "Upload Complete" / "Image {file} uploaded
  successfully." (+ "The link has been copied to the clipboard." only when
  it was).
- If the provider is not ready (SCP without host), the shortcut shows "SCP
  is not configured" and the overlay stays open.
- Failure: always a dialog with the reason, whatever the notification
  settings. Permission denials add hints: the host resolved from the ssh
  config, "use user@server or an ssh config alias", "set the key
  passphrase".

**Errors**: capture, overlay, copy and pin failures show a localised error
box; a cancelled portal capture shows nothing. On Linux error boxes need
zenity (otherwise the message only reaches the log).

## Notifications

All are gated by the master switch and a per-category flag (default on).

| Category | Title | Body |
|---|---|---|
| Copy | CloudShot | Screenshot copied to clipboard |
| Save | CloudShot | Screenshot saved to file. |
| Ocr | Text extracted | The text has been copied to the clipboard:\n{preview} |
| Scp | Upload Complete | Image {file} uploaded successfully.[\nThe link has been copied to the clipboard.] |
| Pin | CloudShot | Capture pinned. It stays on screen until you close it. |
| ColorPicker | Color Picked | Color {FORMAT}: {value}\nCopied to clipboard. |
| Update | CloudShot | A new version ({ver}) is available. Click to download. → opens https://borrageiros.github.io/CloudShot/ (macOS cannot report the click, so its text points to the menu bar entry) |

## Settings

**Storage:** `settings.toml` in the OS config folder (see the README).
Every section and key is optional; a missing value keeps its default. A
parse error falls back to all defaults and leaves the file untouched. The
main process watches the file and applies changes live (language, capture
shortcut, autostart).

| Setting | Default |
|---|---|
| `language` | empty: follow the OS (English or Spanish) |
| `start_with_os` | **true** |
| Shortcuts: Undo, Save, Copy, Cancel, Ocr, Scp, Pin, ColorPicker | Ctrl+Z, Ctrl+S, Ctrl+C, Escape, Ctrl+R, Ctrl+X, Ctrl+K, Ctrl+V (macOS: Cmd instead of Ctrl) |
| Shortcuts: Pen, Rectangle, FilledRectangle, Pixelate, Arrow, Highlighter, Line, Steps, Text, Eraser, MoveSelection | P R F X A H L N T E M |
| Shortcut: Capture (global) | PrintScreen (macOS: Cmd+Shift+2) |
| `overlay.color_format` | RGB (also HEX, HSL; unknown values become RGB) |
| `overlay.default_color` | #FF0000 |
| `overlay.palette` | #FF0000 #FF8000 #FFD600 #00C853 #00B8D4 #2962FF #AA00FF #FF4081 #FFFFFF #BDBDBD #616161 #000000 (at most 28; duplicates and extra colours are dropped; may be empty) |
| `overlay.default_tool` | Pen |
| `overlay.toolbar_position` | Top (Top / Bottom / Left / Right) |
| `overlay.reselect_on_outside_click` | true |
| `overlay.max_history` | 100 (clamped to 1–1000) |
| `toolbar.*` | every button visible |
| `notifications.*` | all on |
| `upload.provider` | `quax` (also `scp`). Missing or unknown in a file whose `scp.host` is set: `scp`, so an update keeps uploading to the same server |
| `upload.expiry` | `7d` (also `1d`, `30d`, `1y`, `permanent`; unknown values become `7d`) |
| `scp.host` `scp.remote_path` `scp.key_path` `scp.clipboard_text` | "" |
| `scp.port` | 22 |
| `ocr.languages` | `spa`, `eng` |
| `ocr.model` | fast |

The SCP key passphrase is not in the file: it is kept in the OS keychain
(service `CloudShot`, account `scp-key-passphrase`).

**Settings window**

| Tab | Contents |
|---|---|
| General | start at login; language; colour format; default colour; palette (add, change, remove, restore the defaults); default tool; toolbar position; re-select on outside click; history; OCR languages and model; 19 toolbar check boxes in 3 columns |
| Shortcuts | the global capture shortcut, 9 actions and 10 tools; each row can be recorded, set to its default or cleared; a combination used by another overlay action is refused. Print Screen and Pause cannot be recorded (the toolkit has no key for them) |
| Upload | provider (qu.ax / My server (SCP)); qu.ax shows how long images are kept (1 day, 7 days, 30 days, 1 year, permanent) and a note that links are public until they expire; SCP shows host (`root@server.com`), port, remote path (`/var/www/screenshots/`), key path + Browse, passphrase + show toggle, clipboard text (`https://my-server.com/screenshots/<image>`) |
| Notifications | master switch + 7 categories, disabled when the master is off |
| About | version; links to GitHub, borrageiros.com and the download page; "Check for updates" |

Save writes the file; Cancel discards; Reset restores the defaults on the
copy being edited (Cancel still discards it).

### Import from earlier versions (Windows)

When `settings.toml` does not exist yet, the `settings.xml` written by
earlier versions of CloudShot (`%APPDATA%\CloudShot\settings.xml`, root
element `<AppSettings>`) is imported once and never written
(`settings::xml_import`). The SCP passphrase it holds is moved to the keychain.

- Shortcuts use the .NET `Keys` flags format as `XmlSerializer` writes a
  `[Flags]` enum: every member name whose bits are all contained in the
  value, space-separated. Ctrl+Z (`0x2005A`) is written
  `RButton Back LineFeed ShiftKey Menu FinalMode B H J P R X Z Control`. The
  value is rebuilt by OR-ing the names; the key code is the low 16 bits,
  modifiers are Shift `0x10000`, Control `0x20000`, Alt `0x40000`. `None`
  means no shortcut (`model::dotnet_keys`).
- A missing element keeps its default; a file that cannot be parsed is
  ignored.
- `SettingsVersion` upgrades, applied in order to files below each version:

| Below | Change |
|---|---|
| 2 | enable all tools |
| 3 | enable Text |
| 4 | reset tool shortcuts |
| 5 | enable Eraser, shortcut E |
| 6 | re-select on outside click on |
| 7 | history 100 if ≤ 0 |
| 8 | default tool Pen |
| 9 | toolbar position Top |
| 10 | all notifications on |
| 11 | enable Pin, shortcut Ctrl+K, notify on Pin |

## SCP details

- Built-in SSH client; the server needs the `scp` command (`scp -d -t`).
- Port 22 when ≤ 0. Key path with `~` expanded. Without a key path, the SSH
  agent and the keys from `~/.ssh/config` are used.
- New hosts are added to `~/.ssh/known_hosts` (accept-new); a changed host
  key stops the upload.
- Timeouts: 15 s to connect, 120 s in all.
- **Target:** the remote path is a directory that must exist; empty means
  the remote home folder.
- **Host resolution against `~/.ssh/config`:**
  1. A host containing `@` is used unchanged.
  2. A host equal to a `Host` alias is used unchanged.
  3. A host equal to some entry's `HostName` is replaced by that entry's
     first non-wildcard alias.
  4. Otherwise, if that entry has a `User`, the result is `User@host`.
- Validation errors (no host, missing key file) are localised messages.

## Update check

- `GET https://api.github.com/repos/borrageiros/CloudShot/releases/latest`
  - `User-Agent: CloudShot-UpdateChecker`
  - 10 s timeout
- `tag_name` is reduced to its first `\d+(\.\d+)*` match and compared
  numerically with the current version (`2.10` > `2.9`; missing parts count
  as 0, so `3.0` = `3.0.0`).
- A network error is reported as such in Settings → About (never as "up to
  date"); at startup it is only logged.
- The update link always points to the download page.

## Autostart and installer

**Autostart** (on by default, applied on every launch): Windows
`HKCU\SOFTWARE\Microsoft\Windows\CurrentVersion\Run`, value `CloudShot`;
macOS a LaunchAgent; Linux `~/.config/autostart`.

**Windows installer** (NSIS, `packaging/windows/installer.nsi`):
- Per user, into `%LOCALAPPDATA%\CloudShot`, no administrator rights.
- Shows the licence. No desktop shortcut; the Start Menu entry
  `Programs\CloudShot.lnk` carries the notification AUMID
  `Borrageiros.CloudShot`.
- Finish page: "Launch CloudShot" and "Open configuration" (`--settings`),
  both on.
- If an earlier version installed for all users is found (uninstall key
  `CloudShot_is1`), it asks to uninstall it (one UAC prompt); skipped in
  silent installs.
- Uninstall closes CloudShot and removes the app, the Run value, the AUMID
  key, the logs and the notification icon; `settings.toml` is kept.

**Release assets:** `CloudShot-{ver}-{os}-{arch}` plus `-setup.exe`,
`-portable.zip`, `-portable.tar.gz`, `.deb`, `.AppImage` or `.dmg`, and
`SHA256SUMS.txt`, from a `v*` tag.
