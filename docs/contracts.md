# CaptionTool module contracts

Read this before touching a module. The rule: **you may change anything inside
your own module; you may not change another module's files or a shared
signature.** If a shared piece is missing, report it instead of adding it.

## Layout

| Area | Rust | UI pages (src/) |
|------|------|-----------------|
| Core (parent) | `lib.rs`, `rpc.rs`, `settings.rs`, `db.rs`, `hotkeys.rs`, `tray.rs`, `toast.rs`, `winmgr.rs`, `status.rs`, `secrets.rs`, `net.rs`, `paths.rs`, `media_history.rs`, `updater.rs`, `watchdog.rs`, `logbuf.rs`, `platform/**`, `stubs/**` | `src/shared/**` |
| Capture (A) | `src/capture/**` | `src/capture/**` |
| Dictation (B) | `src/dictation/**` | `src/dictation/**`, `src/recorder/**` |
| Recording (C) | `src/recording/**` | `src/recbar/**`, `src/recframe/**`, `src/trimmer/**` |
| Clipboard (D) | `src/clipboard/**` | `src/clipboard/**`, `src/shelf/**` |
| UI (E) | — | `src/settings/**`, `src/tray/**`, `src/onboarding/**`, `src/toast/**` |

Rust paths are under `src-tauri/`. Page entries (`<page>.html`) already exist at
the repo root and load `src/<page>/main.tsx`.

## Rust seams

- **Public module API** = the matching `src-tauri/src/stubs/<module>.rs`. Keep
  every signature; add private items freely. `lib.rs` calls `init`, then
  `prewarm` on startup; `hotkeys.rs` calls `toggle`/`start`/`replay_save`/`toggle_panel`.
- **RPC**: `pub async fn rpc(app, window, method, args) -> AppResult<Value>`.
  Method names and argument names are fixed by `src/shared/api.ts` (camelCase).
  Use `crate::error::{args, ok, AppError}`. Error messages are short Spanish
  sentences that say what happened and what to do.
- **Binary RPC** (`capture` only): `rpc_bin(app, window, method, args, body)`.
- **Protocol**: `protocol(app, path)` serves `http://ct.localhost/<module>/<path>`
  (path may carry `?query`). Runs on a worker thread; return quickly.
- **Shared helpers to reuse** (never re-implement):
  - `platform::*` — monitors (with friendly names), `capture_rect`/`capture_virtual_screen`,
    `Bitmap` (crop, PNG/BMP encode, thumbnail), clipboard writes (`clipboard_set_text/image/files`,
    `clipboard_snapshot/restore`, transient marker), `focus_window`, `foreground_window`,
    `send_paste`, `wait_modifiers_released`, `show_no_activate`, `show_and_focus`,
    `set_no_activate`, `exclude_from_capture`, `set_window_rect`, `reveal_path`,
    `open_path`, `print_file`, `kbhook::set_handler`, `audio::{list_inputs, list_outputs, input_device, output_device}`.
  - `winmgr::{WinOpts, build, show_when_ready, register_popup, toggle_popup_near_cursor}`.
  - `toast::{show, success, error}` — the only way to show short notices.
  - `status::{set_dictation, set_video, set_replay}` — tray state.
  - `settings::{get, update, subscribe, mutate}`; `secrets::groq_key()`; `net::client()`, `net::prewarm()`.
  - `media_history::{MediaItem, add, set_transcript, find_by_path}` — captures & videos history.
  - `db::{conn, now_ms}`; tables are created by each module in its `init`
    (`CREATE TABLE IF NOT EXISTS`, prefix table names with the module name).
  - `paths::*` — every file lives under these folders.
- **Never block the main thread or a Tauri async worker** with Win32 message
  loops, ffmpeg waits or audio callbacks: use dedicated threads.

## Events (Rust → UI)

| Event | Payload | Emitted by |
|-------|---------|-----------|
| `settings:changed` | `Settings` | core |
| `status:changed` | `AppStatus` | core |
| `update:state` | `UpdateState` | core |
| `media:changed` | — | core |
| `toast:show` | `{ id, text, kind, durationMs }` | core → toast window |
| `popup:opened` | — | core → popup window that just opened |
| `settings:navigate` | section id | core → settings |
| `watchdog:ping` | — | core (answered by `bootstrap.tsx`) |
| `dictation:state` | `DictationState` | B |
| `dictation:level` | `number` 0..1 (≤ 20 Hz) | B |
| `dictation:local-model` | `LocalModelStatus` | B |
| `recording:state` | `RecordingState` | C |
| `recording:tools` | `ToolStatus` | C |
| `clipboard:changed` | — | D |

Module-internal events are prefixed with the module name and documented in the
module: `capture:begin`, `capture:end`, `capture:claim` (capture/mod.rs),
`dictation:recorder-level` (dictation/session.rs), `clipboard:shelf-changed`.

Events Rust sends with `emit_to(label, …)` to one window (`popup:opened`,
`settings:navigate`, `toast:show`) must be heard with `onSelf()` from
`src/shared/rpc.ts`; `on()` hears events aimed at every window.

## UI seams

- Every page: `mount(<App/>, { transparent, allowBackground })` from
  `src/shared/bootstrap.tsx`; read settings with `useSettings()`.
- Call Rust only through `src/shared/api.ts` (add module-internal calls in
  your own `api.ts` inside your folder using `call()` from `src/shared/rpc.ts`).
- UI kit: `src/shared/ui` (Button, IconButton, Toggle, Select, Segmented,
  Slider, TextField, Keycaps, Field, Group, SaveIndicator, Spinner,
  ConfirmButton, StatusPill, Logo, CinemaCamera, format helpers). Themes are CSS
  variables in `src/shared/theme.css`; never hard-code theme colors.
- `src/dictation/Folder.tsx` — props are a contract (settings preview uses it).
- Sounds: `src/shared/sounds.ts` (`playSound(pair, start, volume)`).
- UI copy is Spanish (the user's language), sentence case, plain verbs,
  errors say what happened and how to fix it. Code, identifiers, comments: English.

## Window labels

`tray`, `toast`, `settings`, `onboarding` (core) · `capture-<n>` (A) ·
`dictation`, `recorder` (B) · `recbar`, `recframe`, `trimmer-<id>` (C) ·
`clipboard`, `shelf` (D).

## Latency rules (S0, S13)

- Windows used from a hotkey are prewarmed hidden and only shown/moved.
- Hide first, then do the work (copy, save, encode) off the UI thread.
- Animations: `transform`/`opacity` only; no per-frame JS loops; no SVG filters
  on animated layers; stop animations when hidden.
- No network or disk work on the path between a hotkey and the first visible
  feedback.

## Checks

- Rust: `cd src-tauri && cargo test --lib` and `cargo check`. Isolate a module:
  `cargo check --no-default-features --features <yours>`.
- UI: `npx tsc --noEmit -p tsconfig.json` (only errors in your files count),
  `npx vitest run src/<yours>`, `npx vite build`.
- Build artifacts go to `C:/Users/franc/.cache/ctt` (see `src-tauri/.cargo/config.toml`).
