<p align="center">
  <img src="docs/assets/banner.svg" alt="Lightsper" width="100%">
</p>

<p align="center">
  <img alt="Version" src="https://img.shields.io/badge/version-0.1.4-f3a63c?style=flat-square&labelColor=2b211b">
  <img alt="Tauri 2" src="https://img.shields.io/badge/Tauri-2-f3a63c?style=flat-square&labelColor=2b211b">
  <img alt="Rust" src="https://img.shields.io/badge/Rust-backend-f3a63c?style=flat-square&labelColor=2b211b">
  <img alt="React 19" src="https://img.shields.io/badge/React-19-f3a63c?style=flat-square&labelColor=2b211b">
  <img alt="Windows" src="https://img.shields.io/badge/Windows-10%20%C2%B7%2011-f3a63c?style=flat-square&labelColor=2b211b">
</p>

<p align="center">
  Source code of the Lightsper desktop app.<br>
  Installers and the update feed live in the public repo
  <a href="https://github.com/kazu00001/lightsper"><b>kazu00001/lightsper</b></a>.
</p>

<br>

## What it does

| Feature | Default shortcut | Module |
|---|---|---|
| Dictation into the focused app (Groq or local Whisper) | <kbd>Alt</kbd> <kbd>Shift</kbd> <kbd>Space</kbd> | `dictation` |
| Screenshots of an area or a whole screen | <kbd>Alt</kbd> <kbd>Shift</kbd> <kbd>S</kbd> | `capture` |
| Screen recording with optional voice transcript | <kbd>Alt</kbd> <kbd>Shift</kbd> <kbd>R</kbd> | `recording` |
| Replay: save the last seconds of the screen | <kbd>Alt</kbd> <kbd>Shift</kbd> <kbd>B</kbd> | `recording` |
| Clipboard history: text, images and files | <kbd>Alt</kbd> <kbd>Shift</kbd> <kbd>V</kbd> | `clipboard` |

The app lives in the tray, starts with Windows and checks for signed updates on its own.

## Stack

- **Shell:** [Tauri 2](https://tauri.app), one Rust process with several prewarmed webview windows.
- **Backend:** Rust, with Win32 and UI Automation for focus, paste and capture, SQLite (`rusqlite`) for history, and ffmpeg for video.
- **UI:** React 19 + TypeScript, built with Vite. Each window is its own page (`settings.html`, `capture.html`, `recbar.html`…).
- **Tests:** `cargo test` for Rust, Vitest for the UI.

## Project layout

```text
src/                 UI, one folder per window
  shared/            design tokens, UI kit, RPC client
  settings/          settings window and its sections
  capture/  dictation/  recbar/  clipboard/  onboarding/  tray/ …
src-tauri/src/       Rust backend
  capture/           screenshots and overlays
  dictation/         audio, transcription and paste
  recording/         screen recording, replay and trimming
  clipboard/         clipboard listener, history and shelf
  platform/          Win32 layer (fallback stubs for other OSes)
  updater.rs         update checks and silent install
scripts/release.mjs  builds, signs and publishes a version
docs/                contracts between modules, release guide
design/              logo source and design explorations
```

Module boundaries are described in [docs/contracts.md](docs/contracts.md).

## Development

Requirements: Node.js, Rust stable and the Tauri prerequisites for Windows (WebView2, MSVC build tools).

```powershell
npm install
npx tauri dev
```

Checks:

```powershell
cd src-tauri; cargo test --lib; cd ..
npm run typecheck
npm test
```

Release build without an installer:

```powershell
npx tauri build --no-bundle
```

## Releasing

```powershell
npm run release -- 0.1.4
```

First add the version's "what's new" cards to `src/whatsnew/changelog.json`: the release refuses to start without them, and builds its notes from them.

This builds the signed installer and publishes it to [kazu00001/lightsper](https://github.com/kazu00001/lightsper). Installed copies offer it on their next check and install it silently when the user accepts. Details and the signing-key rules are in [docs/releasing.md](docs/releasing.md).

## Data

| What | Where |
|---|---|
| Settings, database, logs | `%APPDATA%\com.lightsper.app` |
| Caches and downloaded tools | `%LOCALAPPDATA%\com.lightsper.app` |
| Groq API key | Windows Credential Manager |
| Recordings and captures | `Videos\Lightsper`, `Pictures\Lightsper` |

Versions up to 0.5.10 used `com.captiontool.app` and `CaptionTool`. On startup, before anything opens a file, those folders are renamed to the names above and the file paths stored in the database and settings are rewritten (`src-tauri/src/dir_rename.rs`). Both files are backed up first as `*.before-rename`. A folder that cannot be moved yet (a file in use) stays in use where it is, and the next start tries again.

<br>

<p align="center">
  <img src="docs/assets/logo.png" alt="" width="48">
</p>

## Code signing

Windows builds come from [`.github/workflows/build.yml`](.github/workflows/build.yml).
See [CODE_SIGNING_POLICY.md](CODE_SIGNING_POLICY.md) for who approves signing and what data the app sends.

## License

[MIT](LICENSE)
