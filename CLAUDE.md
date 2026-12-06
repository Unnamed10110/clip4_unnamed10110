# CLAUDE.md

This file provides guidance to Claude Code (claude.ai/code) when working with code in this repository.

clip4 is a system-tray clipboard manager for Windows 10/11, written in Rust as a rewrite of clip2. It records every clipboard format, stores history DPAPI-encrypted, and recalls and pastes items from a hotkey overlay. It never opens a socket.

## Commands

```powershell
.\build.ps1                                   # release build, copies clip4.exe to the repo root
.\build.ps1 -Rebuild                          # same, recompiling the clip4 crate from scratch
cargo test --lib                              # unit tests
cargo test --lib capture_retry_schedule       # one test (name substring)
cargo test --lib win::worker::tests::         # one module's tests
cargo clippy --all-targets                    # lint
```

- `build.ps1` builds into `%TEMP%\clip4-target`, not `.\target`. Set `$env:CARGO_TARGET_DIR` to the same path for bare cargo commands to share that cache. A running clip4 keeps `clip4.exe` locked.
- **The manifest declares `requireAdministrator`.** From a normal shell, `cargo run` and anything else that starts `clip4.exe` fails with "requires elevation (os error 740)". So does plain `cargo test`: the library tests pass, then the `src/main.rs` test harness cannot start. Use `--lib`.
- **Do not run `cargo fmt`.** The code is hand-formatted with long lines and there is no rustfmt config; formatting would rewrite most files.
- MSVC toolchain and the Windows SDK (`rc.exe`) are required.

Tests that need the real desktop are `#[ignore]`d:

```powershell
cargo test --test integration -- --ignored --test-threads=1   # elevated shell
cargo test --test clip2_real -- --ignored                     # reads the user's real clip2 history
cargo test --lib reads_focused_text -- --ignored              # needs a focused text control
cargo test --lib a_task_can_be_created -- --ignored           # elevated shell; temporary scheduled task
```

The integration tests overwrite the clipboard and send keystrokes. Ask the user before running them.

Fuzz targets (`history_parser`, `clip2_importer`) are in `fuzz/`, its own workspace, run with `cargo fuzz run <target>`.

Releases go through `.\publish_github.ps1 v1.2.0 -DryRun`, then without `-DryRun`. It bumps `Cargo.toml` and `Cargo.lock` to match the tag, and publishes to GitHub. `build.ps1` checks the version by searching the binary for `VERSION_STRING` (`src/lib.rs`).

### Running without touching real data

`CLIP4_PROFILE=name` moves history, blobs, logs, settings, snippets and the single-instance mutex into a sandbox (`%TEMP%\clip4-name`, `HKCU\Software\clip4-name`). "Start with Windows" is unavailable in a sandbox. It does **not** isolate global hotkeys or the clipboard itself. `tests/integration.rs` shows how to give a sandbox private hotkeys.

Real data: `%APPDATA%\clip4` (history), `%LOCALAPPDATA%\clip4` (log, crash dumps), `HKCU\Software\clip4` (settings). `DebugLog = 1` under that key enables debug logging.

## Spec

`CLIP4_SPEC.md` is the specification. Doc comments cite it as "spec 6.2" or "lesson 18.3"; section 18 lists clip2 defects that must not recur. Read the cited section before changing code that references it. `README.md` records user-visible behaviour and the deliberate deviations from the spec; update it when behaviour changes.

One mismatch to know about: the spec (4, 20.3) and README say clip4 runs `asInvoker` and never elevates, but `assets/clip4.manifest` requires administrator and code in `app.rs` and `commands.rs` assumes elevation. Do not "fix" either side without asking.

## Architecture

A library plus a thin `main.rs`. The split in `src/lib.rs` matters:

- `src/*.rs` is **pure logic** (data model, CLP4 codec, preview parsing, search, store, layout, theme, transforms, snippet format). No handles and no I/O. New testable logic belongs here.
- `src/win/` is everything that touches Win32, COM, the clipboard or the registry.

### Threads

| Thread | Code | Job |
|---|---|---|
| UI | `win/app.rs`, `win/overlay/`, `win/dialogs/` | owns `App`: store, settings, windows, tray. Never sleeps or does I/O |
| Hook | `win/hook.rs` | low-level keyboard hook; classifies a key and posts |
| Paste | `win/paste.rs` | clipboard writes, all `SendInput` sequencing and sleeping |
| Capture, stage 2 | `win/worker.rs`, `win/clipboard.rs` | clipboard reads |
| I/O | `win/worker.rs` | history load/save, blobs, DPAPI, thumbnails, clip2 import |

Threads report back by posting a boxed `UiMsg` (`win/msg.rs`) to a hidden main window; `App::on_ui_msg` dispatches it. The UI thread drives the others by channel (`Workers`) or by `Paster::submit(Job)`, which holds one job and drops requests while busy. Delays on the UI thread are `SetTimer`, not sleeps.

### Capture

`WM_CLIPBOARDUPDATE` → `App::on_clipboard_update` → capture thread → `UiMsg::Captured` → `Store::add`.

- Everything is keyed by the clipboard **sequence number**. It is marked consumed only once the bytes are safely copied; a busy clipboard is retried by a UI timer (`capture_retry_delay`).
- Two stages: stage 1 reads the essential formats so the item appears at once; after 600 ms without a newer copy, stage 2 reads the rest and merges them (`UiMsg::Completed`).
- A read stuck in a source app is ended with `TerminateThread` and the reader respawned (`Workers::unstick`). Reader threads must therefore hold none of our locks while inside a clipboard call.
- clip4's own writes are recognised and skipped (`clipboard::is_own`, plus the time-boxed `App::echo`). Privacy opt-out formats are never recorded.
- "Non-blocking mode" (default on; `--classic` / `--nonblocking`) changes retry, settle and stall timings throughout, so check `settings::nonblocking()` when touching timings.

### Model and persistence

An `Item` (`model.rs`) is a list of `(FormatKey, Payload)` with preview, kind and search index derived from all of them. A `Payload` is `Inline` or `OnDisk` (>= 256 KB, a blob file named by SHA-1), so code reading bytes must handle both.

`codec.rs` serialises plaintext only; `win/worker.rs` wraps it in DPAPI, writes atomically with a `.bak`, then garbage-collects blobs. Saves are debounced 1.5 s, and nothing is saved before history has loaded.

### UI and paste

The overlay is drawn with Direct2D; `layout.rs` is the single geometry source for painting, hit-testing, paging and scrolling. `win/commands.rs` implements every user command as `impl App`: it prepares data on the UI thread and submits a `Job` to the paste thread.

## Rules for changes

- `unwrap`, `expect` and `panic!` are denied by clippy in non-test code. `panic = "unwind"` is required: thread entry points use `guarded` and window procedures `wndproc_guard` (`win/util.rs`).
- Hold the clipboard open only for raw byte copies; parse, hash and write to disk after the guard drops.
- A thread that may own the clipboard waits with `util::sleep_pump`, never a bare sleep.
- Borrow `RefCell`s briefly and drop them before any Win32 call that can pump messages (`SetWindowText`, `MoveWindow`, message boxes, dialogs): the window procedure re-enters.
- "Operation in progress" state is an RAII guard, not a bare flag.
- Never log clipboard content; log lengths and format names.
- Treat clipboard payloads and history files as untrusted: bounds-check every offset.
- Persist registered clipboard formats by name, never numeric id. Append new theme presets only: the saved theme is an index.
- Do not add crates for what Windows provides (hashing is CNG, encryption DPAPI, images WIC, drawing Direct2D, audio `PlaySoundW`).
