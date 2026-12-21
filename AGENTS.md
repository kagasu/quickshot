# AGENTS.md

Windows-only screenshot + OCR tray app. Single `windows-sys`-only crate,
no installer, ~1 MB binary. Behavior, shortcuts, and build instructions:
[README.md](README.md). License: MIT.

## Build / verify

```sh
cargo build --release   # needs rc.exe (MSVC) or llvm-rc on PATH (see build.rs)
cargo check             # fast gate before building
cargo fmt --check       # currently clean; keep it that way
cargo clippy --all-targets  # currently 10 pre-existing warnings, exit 0 — don't add more
```

- Windows-only (`x86_64-pc-windows-msvc`, `#![windows_subsystem = "windows"]`,
  no `cfg` portability). Do not add non-Windows targets.
- No test suite exists (no `#[test]` anywhere). `cargo test` passes vacuously —
  verify behavior by building and running the tray app, not by tests.
- Release profile in `Cargo.toml`: `lto`, `codegen-units = 1`, `strip`,
  `panic = "abort"`. A running instance locks `target/release/quickshot.exe`
  (os error 5) — quit the app before rebuilding.
- `src/lib.rs` is an empty stub; all modules are declared in `src/main.rs`
  only. There is no workspace, examples, or CI.

## Architecture

Entry: `src/main.rs:143` `main()` — sets DPI awareness once
(`PER_MONITOR_AWARE_V2`, all coordinates are physical pixels), single-instance
`Global\QuickshotMutex`, hidden `QuickshotHidden` window, installs the
keyboard hook + tray icon, then a classic `GetMessageW` loop.

Flow: `hook.rs` (`WH_KEYBOARD_LL`, Shift+Win+S/T → `WM_APP_CAPTURE` /
`WM_APP_OCR`) → `overlay.rs::run_selection` (captures full screen once,
shows a layered overlay; Esc/right-click cancels) → worker thread in
`main.rs` crops the frozen frame via `capture::crop` → `clipboard::set_image`
or `ocr::run`. `tray.rs` handles the tray icon/menu/balloon; `memory.rs`
trims the working set after every capture/OCR (keeps the ~1 MB footprint).

Key types: `capture::{Rect, CapturedImage}`, `hook::Mode`, `oneocr::Img`.

## Conventions

- `windows-sys 0.61` only; almost every Win32 call sits in explicit
  `unsafe {}`. Errors are `Result<T, String>` (`String::into()`, `?` on
  `Option`); clipboard failures in `main.rs` are swallowed with `let _ =`.
  No `panic!`/`todo!` in `src/` (only `expect`/`unwrap` in `build.rs`).
- Global state is hand-rolled: `static mut` (`overlay::STATE`,
  `tray::ICON`/`TRAY_HWND`), `AtomicBool`/`AtomicUsize` with `Relaxed`,
  `static Mutex<Option<LoadedOcr>>`, `Box::leak` for the `'static App`,
  `unsafe impl Send/Sync`. Respect existing ownership patterns; don't
  introduce `lazy_static`/`once_cell` without need.
- Handle discipline: pair `CreateCompatibleDC`/`CreateDIBSection` with
  `DeleteObject`/`DeleteDC`/`ReleaseDC`; clipboard uses `GlobalAlloc` +
  `SetClipboardData` ownership transfer. `overlay::run_selection` cleanup
  order (destroy window → reclaim state → delete GDI objects) is load-bearing.
- `wide()` (UTF-16 + NUL) is duplicated verbatim in `main.rs`, `ocr.rs`,
  `tray.rs` — keep the duplication; do not centralize without a reason.

## Pitfalls

- **Frozen-frame invariant**: `run_selection` returns
  `(Mode, CapturedImage, Rect, Rect)` (image, selection, virtual-screen
  origin). `capture::crop` cuts from that image — never re-capture live
  with `capture_area`/`capture_full` after selection, or the result can
  differ from what the user saw.
- **OneOCR is reverse-engineered**: `src/oneocr.rs` (13 `unsafe extern "C"`
  fn pointers, `transmute_copy` via `GetProcAddress`, opaque `i64` handles,
  `0 == success`) and `src/ocr.rs` (registry/glob lookup of SnippingTool's
  `oneocr.dll`, hardcoded `MODEL_KEY`, `Img` layout with magic `t: 3`)
  encode assumptions a SnippingTool/`oneocr.dll` update can silently
  break. OCR requires the Microsoft.ScreenSketch package installed.
  `ocr.rs` copies `oneocr.dll`/`oneocr.onemodel`/`onnxruntime.dll` to
  `%TEMP%\quickshot-ocr` **only if absent** — stale copies are never
  refreshed, so a broken OCR install may need that directory deleted.
  The pipeline is rebuilt from scratch on every `ocr::run` call.
- `Cargo.toml` lists `Win32_Security` twice (unused by code). Adding a new
  Win32 API likely needs a new `windows-sys` feature there — check the
  actual call, don't guess.
- Hook heuristics: `WIN_DOWN_TICK` 500 ms grace window, mixed
  `GetAsyncKeyState` (Shift) / `GetKeyState` (Alt/Ctrl) polling, and the
  non-atomic `capture_active` check-then-set in `main.rs` — don't "fix"
  these in isolation without testing repeated hotkeys.
- `clipboard::set_image` succeeds if *either* `CF_DIB` or PNG lands;
  PNG is hand-rolled stored-deflate (large for big captures) and
  `set_text`'s `CF_TEXT` payload is UTF-8 (non-ASCII is lossy; the real
  path is `CF_UNICODETEXT`).
- UI strings are Japanese (`終了`, `OCR に失敗しました。`) — keep them.
- `WM_APP_OCR_DONE` is defined and handled but never posted. Leave it
  unless asked.
