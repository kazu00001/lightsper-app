# Optional extras and polish pass

Objective: 12 new optional features (all off by default, in Settings › Funciones opcionales) plus a look-and-speed polish pass across six areas.
Branch: `feat/optional-extras` (from `feat/novedades` at v0.1.9). Work units on `extras/<area>` branches in short-path worktrees under `~/.cache/lx/`, merged back by the parent.
Delivery: `ask-on-risk`. Tests: `npx vitest run`, `npx tsc --noEmit -p tsconfig.json`, `cd src-tauri && cargo test --lib`.

## Specs

- **S0** Every new feature is optional and off by default. User: "que todas las opciones que no sean las que están de base ya en la aplicación, que sean opcionales, ¿ok? Y que vengan por defecto desactivadas." Toggles live in the new Settings section "Funciones opcionales" (`src/settings/sections/Extras.tsx`); setting fields are listed in T0.
- **S1** Hold to talk (`transcription.holdToTalk`): hold the dictation hotkey while talking; releasing it transcribes. A short tap keeps working as today; double Escape discards.
- **S2** Quick paste with numbers (`clipboard.quickPasteNumbers`): in the clipboard panel, Ctrl+1..Ctrl+9 pastes row 1..9 of the visible list; the first nine rows show their number.
- **S3** Copy as GIF (`capture.videoGifExport`): a trimmer button turns the chosen span into a light GIF and copies it, ready to paste.
- **S4** Pick a window with one click (`capture.windowDetect`): when capture opens, the window under the mouse is highlighted; a click takes it whole. Dragging works as always.
- **S5** Copy the capture's text (`capture.ocr`): a "Copiar texto" button reads the text inside the selection offline (Windows.Media.Ocr) and copies it.
- **S6** Transcript retention (`transcription.transcriptRetention`: "48h" default | "7d" | "30d" | "never"): transcripts are kept that long; audio is still deleted after 48 h.
- **S7** Numbered steps (`capture.stepTool`): an editor tool (key N) drops circles numbered 1, 2, 3 on each click; deleting one renumbers the rest.
- **S8** Voice commands (`transcription.voiceCommands`): "nueva línea" / "punto y aparte" insert line breaks instead of the words; "borrar eso" removes the last sentence of the same dictation.
- **S9** Delayed capture (`capture.delayedCapture`, `capture.delaySecs` 1..10, default 3): a tray entry "Captura con espera" counts down, then opens the capture.
- **S10** Dictate and send (`transcription.dictateAndSend`, `hotkeys.dictateSend` default "Alt+Shift+KeyE"): a separate hotkey that pastes the dictation and then presses Enter. Registered only when on.
- **S11** Pause hotkeys (`app.pauseHotkeysMenu`): a tray entry turns every Lightsper hotkey off (PrintScreen included) and back on with one click.
- **S12** Click highlight (`capture.videoClickHighlight`): each click shows in the recording as a coloured ring that grows and fades.
- **S13** Polish pass. User: "Cómo se ve y la velocidad". Implement the 67 verified look and speed improvements per area (saved from the review workflow, `scratchpad/polish-kept.json`), keeping the established look.

## Tasks

| ID | Specs | Route | Status | Commit |
|----|-------|-------|--------|--------|
| T0 | S0 settings fields, Extras section | inline | done | (this commit) |
| T1 | S13 dictation, then S1 S6 S8 S10 | delegated, worktree `dictation` (parallel units) | pending | |
| T2 | S13 capture, then S4 S5 S7 | delegated, worktree `capture` | pending | |
| T3 | S13 recording, then S3 S12 | delegated, worktree `recording` | pending | |
| T4 | S13 clipboard, then S2 | delegated, worktree `clipboard` | pending | |
| T5 | S13 shell, then S9 S11 | delegated, worktree `shell` | pending | |
| T6 | S13 settings | delegated, worktree `settings` | pending | |
| T7 | merge all, full checks | inline | pending | |
| T8 | test installer | inline | pending | |

Route evidence: six independent areas with disjoint main surfaces, each several hundred lines (writer trigger a: parallel units). Shared files (`hotkeys.rs`, `tray.rs`, `Hotkeys.tsx`) are merged by the parent.

## Log

- L1 (2026-12-09) User: "Desplega 50 agentes que mejoren la app al máximo" → chose "Cómo se ve y la velocidad", then "Agrega otros agentes que pulan la opción 3 que me dijiste hoy" (new features research).
- L2 (2026-12-09) User, on the ranked list of 12: "Escúchame, sí, agrega todo eso, pero que todas las opciones que no sean las que están de base ya en la aplicación, que sean opcionales, ¿ok? Y que vengan por defecto desactivadas."
- L3 The first polish run reviewed and verified 67 improvements, but every fix agent failed: Windows refused the automatic worktrees ("fatal: '$GIT_DIR' too big", path too long). Worktrees now live under `~/.cache/lx/`.
- L4 T0: fields and normalization in `settings.rs` (tests `optional_extras_are_off_by_default`, `optional_extras_values_are_normalized`), `types.ts`, Extras section registered in `sections.ts`, `App.tsx`, `Sidebar.tsx`. tsc clean, vitest 206/206, settings tests 23/23.
- L5 (2026-12-09) T1 dictation extras, worktree `dictation` (branch `extras/dictation`). S6 `cc4429a`: `store::cleanup` reads `transcriptRetention` (`transcript_ttl_ms`), audio still 48 h; Historial hints follow it (48h keeps the original wording). S8 `2d64024` + `855d80b`: `dictation/voice.rs` ("nueva línea", "punto y aparte", "borrar eso", `\r\n` breaks), applied to live dictations and their retries only. S10 `c3efbb2`: `hotkeys::Action::DictateSend` in `Action::active` only while on (re-registered live from the dictation settings watcher, since `lib.rs` re-registers only on hotkey changes), duplicate/PrintScreen checks among active actions, Enter (`paste::send_enter`) only after a sent paste, row in Atajos only while on. S1 `4c81b7e` + `3c857d7`: press ≥ 400 ms then release stops and transcribes, tap toggles as before; double Escape (700 ms) discards through a `kbhook` handler installed only for a hold-to-talk folder session.
- L6 T1 evidence: RED observed with each feature neutered (15 rule tests failed, off-state tests passed), then GREEN. Checks at `3c857d7`: tsc clean, vitest 217/217, cargo test --lib 348 passed (1 ignored), stub build (`--no-default-features --features capture,recording,clipboard`) clean. Differential, features off: hotkeys `check`/PrintScreen owner/registered set over 140 inputs identical between `47c24e8` and HEAD (scratch copies outside the worktree). Not runnable here: real hotkey release timing, SendInput Enter and UIA paste (need the running app; T8).
