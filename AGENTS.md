# Optima-Compress

A Slint desktop app for compressing gameplay clips to the size limits of the places they get
shared to. `ui/app-window.slint` composes the interface from theme and component modules; the Rust
host imports and probes dropped or picked files, runs two-pass GStreamer compression, and puts a
finished clip's output path on the system clipboard.

Supported desktop platforms are Linux, Windows and macOS. Android and iOS are not supported.

## Setup

Rust toolchain, plus the Slint CLI tools on `PATH`: `slint-viewer` (compile check, headless
render) and `slint-lsp` (editor support). Take both from the Slint release matching the version
pinned in `Cargo.toml` (1.19.1).

Building also requires the GStreamer development libraries for `gstreamer-1.0` and
`gstreamer-pbutils-1.0`, discoverable through `pkg-config`. Runtime plugins must cover the
containers and codecs being imported; missing plugins are reported as import errors.

The app is winit-only and renders with FemtoVG, with Slint's software renderer as fallback; Skia is
not built. Text uses the bundled Liberation Sans (`OFL-1.1`, `ui/fonts/`), which renders crisply
in FemtoVG on every platform. `slint-viewer` renders with Skia: use it for markup and layout
checks, not as the app's pixel reference.

## Build

`cargo` is the entry point. `build.rs` compiles the UI markup into the binary, so `cargo build`
fails on `.slint` errors as well as Rust ones, and `cargo run` opens the window. `src/main.rs` is
the product binary; `src/lib.rs` owns the UI and host wiring.

## Verify before finishing

UI interactions must work in `slint-viewer --style cosmic-dark --auto-reload ui/app-window.slint`,
which does not run Rust callback handlers. File choosing, import validation, compression and the
Copy action need the Rust host and therefore require compiled-host verification. Feedback
presentation and dismissal must still work in the viewer.

`cargo test` exercises media validation, host imports and two-pass compression with real media
generated through GStreamer and a display-free Slint testing backend. The UI test binary is
separate from the product: `test-clips` seeds its sample rows.

Only one test in the crate may drive the Slint event loop. The testing backend installs one
process-wide platform, so a second `#[test]` that creates a window on another test thread fails
with "The Slint platform was initialized in another thread". The suites that need a window are
therefore plain functions called from a single `#[test]`; label each scenario so a failure names
the behaviour that broke.

UI work is not done until it has been looked at. Four levels, cheapest first:

- `slint-viewer --style cosmic-dark --check ui/app-window.slint` — diagnostics for the markup alone.
- `slint-viewer --style cosmic-dark --screenshot ~/tmp/ui.png ui/app-window.slint` — renders at the component's
  preferred size with no display server (no X, no Xvfb). Write the state to a JSON file and pass
  its path: `--load-data ~/tmp/state.json`, e.g. `{"codec":0}`. Inline JSON is not accepted.
- Text quality needs the app's own renderer. Build, then capture with FemtoVG under Xvfb while
  Wayland variables are unset:
  `env -u WAYLAND_DISPLAY -u WAYLAND_SOCKET DISPLAY=:98 SLINT_BACKEND=winit-femtovg ./target/debug/ui-test-app`
  and `import -display :98 -window root capture.png`. Inspect text at 1:1, not only scaled down.
- Interactive behaviour needs the embedded MCP server:

  ```
  SLINT_EMIT_DEBUG_INFO=1 cargo build --features slint/mcp,test-clips
  SLINT_MCP_PORT=9315 SLINT_BACKEND=headless ./target/debug/ui-test-app
  ```

  Point your MCP client at `http://127.0.0.1:9315/mcp`. `SLINT_EMIT_DEBUG_INFO` must be set at
  build time, otherwise element ids are unavailable to the inspector. Issue pointer actions one
  at a time; parallel clicks drop one.

  `python3 tests/ui_selection.py` runs the selection and per-video option regressions in its own
  short-lived headless app processes; the scenarios live in the `tests/ui_*.py` modules it loads.
  Rebuild after editing markup or the test clips. The binary
  embeds the markup from its last build, while the viewer compiles at each launch. `test-clips`
  only exists in the test binary; a plain `cargo build` selects no test data.

## Map

- `ui/` — the interface: theme tokens, components, layout, interaction state, bundled fonts.
- `src/lib.rs` — generated UI and host entry points (`run_product`, `run_ui`).
- `src/main.rs` — product binary, wiring only.
- `src/bin/ui-test-app.rs` — test-only binary behind `test-clips`.
- `src/test_clips.rs` — sample rows, compiled only for the test binary.
- `src/drag_drop/`, `src/picker/`, `src/clipboard.rs` — native I/O boundaries.
  `drag_drop/wayland.rs` speaks wl_data_device on Linux, `drag_drop/native.rs` relies on winit's own
  drop events, `picker/portal.rs` is the Linux XDG portal, and `picker/native.rs` the Windows/macOS
  dialog.
- `src/import/`, `src/media/`, `src/clip_view.rs`, `src/feedback.rs` — discovery, clip rows, and feedback.
- `src/compress/` — the encode API (`mod.rs`), job preparation (`job.rs`), the error taxonomy
  (`error.rs`), option planning (`plan/`), output files (`files.rs`), and the GStreamer pipeline
  (`pipeline/`).
- `src/compression/` — UI-thread job registry (`jobs.rs`), selection actions (`selection.rs`), the
  source-to-row rule (`rows.rs`), worker protocol, and model updates.
- `src/<module>/tests/` — a suite with more than a handful of tests, declared from its module.
- `build.rs` — compiles the UI markup.

## License

GPL-3.0-only, Copyright (C) 2026 Alexei Mozaidze. The bundled Liberation Sans fonts are under the SIL
Open Font License 1.1; see `FONT-LICENSES.md`.

## Conventions

Follow the [UI and backend boundary](CONTRIBUTING.md#ui-and-backend-boundary) for every change.

See [CONTRIBUTING.md](CONTRIBUTING.md) for formatting, the component and theme patterns, and the
Slint behaviours that fail silently.
