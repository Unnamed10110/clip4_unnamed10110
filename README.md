# clip4

A system-tray clipboard manager for Windows 10/11, written in Rust. A ground-up rewrite of
clip2 (see `CLIP4_SPEC.md` for the full specification and the clip2 defects it avoids).

clip4 records everything you copy (text, RTF, HTML, images, file lists), and lets you recall,
search, transform and paste any past item from a keyboard-driven overlay that appears on a
global hotkey. It never opens a socket, never requests elevation, and stores history encrypted
with DPAPI.

## Build, test, run

Requirements: Windows 10 1809+/11, the stable Rust toolchain with the MSVC target, and the
Windows SDK (for `rc.exe`, used by the build script to embed the icon and manifest).

```powershell
.\build.ps1                    # release build; puts clip4.exe in the repo root (checked to carry Cargo.toml's version)
cargo build --release          # -> target\release\clip4.exe (single file, no installer)
cargo test                     # unit tests (pure logic, parsers, fuzz-style loops)
cargo test --test integration -- --ignored --test-threads=1
                               # opt-in real-clipboard/keyboard tests; see "Integration tests"
cargo run --release            # start it; look for the tray icon
```

To publish a GitHub release (needs the GitHub CLI, logged in with `gh auth login`, and a pushed commit):

```powershell
.\publish_github.ps1 v1.2.0 -DryRun   # build, package dist\clip4-v1.2.0-windows-x64.zip (+ .sha256), check everything
.\publish_github.ps1 v1.2.0           # same, then asks before publishing release v1.2.0
.\publish_github.ps1                  # no tag: releases the version Cargo.toml already has
```

The tag (`v1.2.0` or `1.2.0`; a suffix such as `1.2.0-rc.1` makes it a pre-release) is the first
parameter. If it differs from `Cargo.toml`, the script bumps `Cargo.toml` + `Cargo.lock` so the
binary reports the version it ships as, and commits and pushes that bump only after you confirm
(a dry run, a cancel or a failure restores both files). Other options: `-NotesFile`/`-Notes`,
`-Draft`, `-Prerelease`, `-NoBump`, `-Update` (replace the assets of an existing release), `-Yes`.

Tip: if the repository lives in a synced folder (OneDrive), build with
`CARGO_TARGET_DIR=%TEMP%\clip4-target` to keep build output out of the sync.

## Using it

| Action | Default key |
|---|---|
| Toggle the clipboard overlay | `Ctrl + NumPad .` |
| Toggle the snippets overlay | *(unbound)* |
| Copy text from the focused control (UI Automation, then Ctrl+C / Ctrl+A fallback) | `Ctrl + F10` |
| Paste the selected/newest item as keystrokes (clipboard untouched) | `Ctrl + F11` |
| Paste via clipboard swap + Ctrl+V, restoring your clipboard afterwards | `Ctrl + Shift + F11` |

In the overlay (press `?` or `F1` for the in-app sheet):

* Type to fuzzy-search; digits jump to an item number; `↑ ↓ PgUp PgDn Home End` move;
  `Shift+↑↓` / `Ctrl+click` multi-select; `Tab` switches between the main and pinned panes;
  `Ctrl+→/←` switch between *All* and *Snippets*; `Ctrl+F` focuses the search box.
* `Enter` pastes. With 2+ selected: plain text and browser text (HTML with inline styles) is merged
  into ONE paste, a line break between items; Office/RTF text, images and files are pasted one at a
  time (~0.2 s each), each with all its own formats, the line break written into the item's own
  paste (never as a paste of its own, which some targets dropped), and your clipboard is restored
  afterwards;
  `Ctrl+Enter`/`P` plain text; with 2+ selected, `I` pastes them in the opposite order (bottom of the
  list first; everything else as `Enter`) and `Y` the same as plain text (as `P`), while `Enter`
  and `P` paste top to bottom, the order the list shows; `U` strips tracking parameters from a URL; `M` Markdown link
  (2+ selected: merge into a new item); `H` HTML as plain text; `E` edit then paste;
  `X` edit then save as a new item; `Z` Excel fill (2+ selected); `Delete` removes.
* Single-letter commands apply while the *list* has focus; press `Ctrl+F` first to search
  for words that begin with a command letter.
* Right-click an item for pin/unpin, transforms, "paste as", image export, etc. Pinned items
  appear only in the pinned (left) pane and leave the main list; unpinning returns them to it.
  Item numbers (for number jump) count the rows of each pane's own list.
* **Image preview on hover:** rest the mouse on an image row for a moment and a larger copy of the
  image (up to 480 px on its longest side, never enlarged beyond its real size) opens beside the
  overlay — on the right if there is room, else on the left. It never takes the focus or the mouse,
  and disappears when the mouse leaves the row, scrolls, or a key is pressed.
* **Move** the overlay by dragging its header or footer; **resize** it by dragging the outer edges
  (main pane: right edge, bottom edge, corner; pinned pane: left edge, bottom edge, corner — the
  cursor changes over them). Position and size are remembered across runs (per monitor layout; a
  saved spot that is still on a connected monitor is kept after a dock/undock).
* The overlay closes by itself as soon as another window takes the focus (and if it cannot get the
  focus within 3 s).
* Snippets scope: `Enter` pastes, `A` adds, `E` edits; type `*set` + `Enter` for the manager.
  Placeholders: `{{date}} {{time}} {{datetime}} {{year}} {{month}} {{day}} {{hour}}
  {{minute}} {{second}} {{clipboard}}`.

Tray menu: Show clipboard, Copy from focused control, Snippets, Start with Windows,
Expand selected item, Settings, Restart, Exit.

Anything your password manager marks with `ExcludeClipboardContentFromMonitorProcessing`,
`CanIncludeInClipboardHistory = 0` or `Clipboard Viewer Ignore` is never recorded (and makes no sound).

Every copy you make plays clip2's click sound (`assets/click.wav`, converted once from clip2's
`click.mp3` with the silence trimmed off) — including copying the same thing again, which the
history keeps as one entry. Each copy restarts the sound, so fast copies are all audible. It plays
the moment the clipboard changes, so it never waits for (or depends on) clip4 managing to read
the data. Your own pastes from clip4 do not click, and neither does content marked private. Mute
it in Settings.

## Settings

Tray menu -> *Settings*: hotkeys, theme (15 presets), content font and size, UI size, per-element
colours (click to pick, double-click to reset), history size (10-2000, default 300), expand
selected item, start with Windows, capture sound, non-blocking mode, and *Clear history*. Theme,
font, size and colour changes apply live; hotkeys and history size apply on *Save*.

### Non-blocking mode (on by default)

Other programs use the clipboard too (Remote Desktop's `msrdc.exe`, Flow Launcher, ShareX,
AutoHotkey scripts, Windows services) and some hold it open for seconds, or even 30 s: while they do,
nobody can copy or paste, **with or without clip4**. clip4 cannot take the clipboard away from
them, but in this mode it never waits long for it and keeps working from its own history:

* **Paste** waits at most ~0.3 s for the clipboard; if it is still held, the item's text is *typed*
  as keystrokes instead (formatting is lost, line breaks become Enter), so picking an item in the
  overlay works while the clipboard is blocked. Images and files report "clipboard busy".
* **Copy**: a copy made while another program holds the clipboard is retried quietly for up to
  60 s and recorded the moment it is released (classic mode: ~10 s). clip4 waits 150 ms after a
  change before reading, so the other watchers finish first, and ends a read that stalls after 3 s
  (a source such as a remote clipboard that does not answer) instead of holding everyone up.
* The log names the blocker: `clipboard held by msrdc.exe; the capture will retry`, and
  `capture of sequence N abandoned ...; clipboard holder now: X`.

`--classic` (or the checkbox) switches it off for the old, patient behaviour; `--nonblocking`
forces it on for one run.

If the log keeps naming `msrdc.exe`: end it in Task Manager to confirm, then turn off clipboard
redirection for that Remote Desktop / Azure Virtual Desktop connection (Local Resources, or
`redirectclipboard:i:0` in the `.rdp` file) or update the client; that is the only real cure.

## Where things live

| What | Where |
|---|---|
| History (DPAPI-encrypted, CLP4) | `%APPDATA%\clip4\history.dat` (+ `history.dat.bak`) |
| Large payloads (>= 256 KB, DPAPI-encrypted one by one) | `%APPDATA%\clip4\blobs\<sha1>` |
| Settings | `HKCU\Software\clip4` |
| Start with Windows | Task Scheduler task `clip4 startup <your user SID>` |
| Snippets | `HKCU\Software\clip4\Snippets` |
| Log (1 MB x 3, never contains clipboard content) | `%LOCALAPPDATA%\clip4\clip4.log` |
| Crash dumps | `%LOCALAPPDATA%\clip4\crash\` |

Set the registry DWORD `HKCU\Software\clip4\DebugLog = 1` for debug logging.

The overlay's remembered placement is stored next to the settings: `OverlayPosX`/`OverlayPosY`/
`OverlayPosCfg` (main pane's top-left in pixels + a hash of the monitor layout) and
`OverlayPinnedWidth`/`OverlayMainWidth`/`OverlayHeight` (logical, 96-dpi pixels; clamped on load).
Delete them to get the default centred 972 x 520 layout back.

First run: if a clip2 history exists, clip4 offers to import it (clip2's settings and snippets
are imported automatically, once).

Developer sandbox: `set CLIP4_PROFILE=name` before starting redirects every file, registry
key and the single-instance mutex to a private sandbox (`%TEMP%\clip4-name`,
`HKCU\Software\clip4-name`), and disables the clip2 import and "Start with Windows". The
integration tests use it.

## Architecture (spec section 5)

| Thread | Job |
|---|---|
| UI | overlay windows, tray, dialogs, the hidden main window; plain blocking message loop; never sleeps or does I/O |
| Hook | `WH_KEYBOARD_LL` only; classifies a key and posts a message; re-armed every 60 s |
| Paste | owns clipboard writes; all `SendInput` sequencing and sleeping |
| Capture | opens the clipboard, copies raw bytes, closes it; then builds the item |
| I/O worker | history load/save, blobs, DPAPI, WIC thumbnails, clip2 import |

Key rules (spec section 18): the clipboard lock is held only for raw byte copies; the hook
thread never blocks; every "in progress" state is RAII; registered clipboard formats are stored
by name; preview text comes from all formats; one layout function drives paint, hit-testing,
paging and scrolling.

Notes on deliberate choices:

* **Start with Windows is a scheduled task, not a `Run` entry** (deviation from spec 16.5). The
  manifest requires administrator, and Windows does not start such a program from the `Run` key at
  sign-in. The task starts clip4 with the highest privileges and no prompt, on battery too, with no
  time limit. A `Run` entry left by an earlier version that names this `clip4.exe` is turned into
  the task at startup. The task keeps the path it was created with: after moving `clip4.exe`, untick
  and tick the option. **Keep `clip4.exe` where only administrators can write** (such as
  `C:\Program Files\clip4`): any program that can replace it runs as administrator at your next
  sign-in.
* **OLE sources are read without holding the clipboard lock** (deviation from spec 6.2's letter,
  in service of its rule 18.1). When the clipboard holds a live OLE data object (`"DataObject"`:
  DBeaver/Java, Office, .NET apps, ...) every read is a cross-process render that can take
  hundreds of ms, and holding the global lock meanwhile makes other apps' Ctrl+C fail. clip4 takes
  the lock only to read the sequence number, the format list and the privacy formats, then
  releases it and reads the data through `OleGetClipboard`, which talks to the source directly.
  If the clipboard changes during that read, the result is discarded and the newer change is
  captured instead. All other sources are still read under the lock as plain byte copies.
* **Retries are long enough for other clipboard watchers** (deviation from spec 6.3 / 12.6).
  Tools such as Flow Launcher or ShareX read the clipboard after every change, sometimes for
  seconds. A capture that finds the clipboard busy is retried for about 10 s (50 ms rising to
  500 ms; a newer change restarts the count). A capture where the source announced data but handed
  none over is retried only 4 times (~2 s), because each try holds the clipboard while the source
  fails again. OLE sources that refuse direct reads (DBeaver/SWT) are read the classic way, under
  the lock; Chromium/WebView2-internal formats are skipped (slow to render, useless to paste
  targets). Writes (paste, restore,
  backup) keep trying for about 1.5 s, and every wait on the paste thread keeps dispatching
  messages, so another app emptying a clipboard we own is never stalled by us.
* Windows synthesises `CF_TEXT`/`CF_OEMTEXT`/`CF_LOCALE` from `CF_UNICODETEXT` and
  `CF_DIB`/`CF_BITMAP` from `CF_DIBV5`, so only one of each family is stored; the others are
  regenerated by Windows at paste time. If the preferred member of a family can't be read, the
  next one is tried (`CF_UNICODETEXT` → `CF_TEXT`; `CF_DIBV5` → `CF_DIB` → `CF_BITMAP`).
* The capture thread waits 25 ms after a change notification before opening the clipboard, so
  OLE/.NET sources can finish their own `OleFlushClipboard` (otherwise their write fails while
  we wait on their delayed rendering).
* **clip4 never keeps the clipboard hostage** (a source app that does not answer used to hold it
  for 30 s and more, so nothing could be copied or pasted until clip4 was restarted). Before
  reading, clip4 pings the content owner (`WM_NULL`, 250 ms); an owner that is busy or hung is left
  alone and retried later, without opening the clipboard. A read that still stalls is ended after 5 s
  (750 ms when a paste is waiting for it) and replaced by a fresh capture thread; that one copy is
  skipped, with a notice and a log line naming the app. When a paste still finds the clipboard held
  by another app, text is typed out as keystrokes instead of failing (line breaks become Enter);
  images and files still report the error.
* **A copy is captured in two stages** (so the source app is not hammered right after Ctrl+C).
  Excel and other delayed-rendering sources produce each format on request on their own UI thread:
  reading all ~10 of them (RTF alone took up to 3.8 s) froze the app and delayed the new item.
  Stage 1 reads only the essentials — the file list, the text, and the image only when there is
  nothing else (a screenshot) — and the item appears at once. Stage 2 reads *every other format*
  (HTML, RTF, PNG, Excel's native formats, the image next to text, ...) on its own thread once no
  newer copy has happened for 600 ms, and merges them into the item; nothing is dropped. A copy
  that a newer one overtakes before then keeps only its essentials, and pasting an item within
  about a second of its copy pastes just the essentials.
* Blob files carry a small cleartext header copy of DIB headers only, so image dimensions
  show at startup without decrypting megabytes.
* The overlay is drawn with Direct2D/DirectWrite into the window's paint DC
  (`ID2D1DCRenderTarget`), which keeps the native search `EDIT` controls flicker-free.
* **Opening is instant by design:** the panes disable DWM's show/hide animation
  (`DWMWA_TRANSITIONS_FORCEDISABLED`), and the first frame is painted *before* the main pane asks
  for the foreground, so a busy previous app cannot delay it. With `DebugLog = 1` the log shows
  `overlay first frame N ms after show()` and `foreground taken in N ms`.

## Integration tests

`tests/integration.rs` starts a sandboxed `clip4.exe` (private hotkeys Ctrl+Alt+Shift+F13..F16, private
data and registry key) and drives it through the real Windows clipboard and keyboard: contention
(another process holds the clipboard for 1.5 s), lock time for a 10 MB image, other apps not being
starved by large captures, privacy-format exclusion, clipboard preservation after the swap-paste
hotkey, and keystroke latency while the paste thread is typing. They are `#[ignore]`d because they
overwrite your clipboard and send keystrokes; run them only on a machine you are not using:

```powershell
cargo test --test integration -- --ignored --test-threads=1
```

`tests/clip2_real.rs` (also ignored) checks the clip2 importer against the clip2 history of the current
user and prints counts only.

## Dependencies

`windows` (Win32/COM/WIC/Direct2D/DirectWrite/DPAPI/CNG), `windows-numerics` (the point type of
the Direct2D bindings) and, at build time only, `embed-resource` (compiles the icon + manifest
resource). Nothing else: hashing is CNG, encryption is DPAPI, decoding is WIC, audio is
`PlaySoundW`.

## Developer

**Unnamed10110**

- trojan.v6@gmail.com
- sergiobritos10110@gmail.com
