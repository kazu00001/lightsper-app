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
- L5 (2026-12-09) T4 S2 quick paste with numbers, commit 3da8181 (frontend only, `src/clipboard/`; no Rust change, no new listener, timer or hotkey: the check lives in the panel's existing keydown handler and reads `clipboard.quickPasteNumbers` through `useSettings`, so the toggle applies live). Ctrl+1..9 (top row or numpad, by physical key) paste row 1..9 of the shown list (filter and search applied) through the existing `clipboard.paste`; AltGr (Ctrl+Alt), Shift and auto-repeat are ignored. The first nine rows show their number as a small key at the right edge (`aria-keyshortcuts="Control+N"`). RED observed for 9 rule tests (listLogic, Row, Panel), then GREEN; off-state tests in `Panel.test.tsx`, `Row.test.tsx`, `listLogic.test.ts`. Checks: tsc clean, vitest 231/231. Differential (scratch harness outside the worktree): with the feature off, HEAD equals 47c24e8 and 891447a on 28 key presses (Ctrl+Digit/Numpad 1..9, AltGr+2, Ctrl+Shift+1, 1, Ctrl+0, arrows, Enter, Ctrl+C/P, Supr, Esc: same preventDefault and API calls) and on the rendered list and footer; the ON control differs.
- L5 (T5 shell, S9 S11, S0) Commits `30b391d` (S9 delayed capture: tray entry "Captura con espera" with "N s", Rust countdown in one toast pill "Captura en N…", then `capture::start` Image) and `f3614f0` (S11: tray entry "Pausar atajos"/"Reanudar atajos", own `PAUSED` flag in `hotkeys.rs` separate from the editor's `SUSPENDED`, PrintScreen included, tooltip "Lightsper — Atajos en pausa", turning the entry off resumes, not saved across restarts). RPC routes: `hotkeys.paused`/`hotkeys.setPaused`, `capture.startDelayed`; the tray calls them through `src/tray/extrasApi.ts` (`rpc.rs`/`api.ts` untouched). Both refuse with `feature_off` while their setting is off; resuming always works.
- L6 (T5 evidence) RED: vitest 4 failing (S9 entry, S11 pause and stop-listening, toast countdown clear) with the off-state test passing on unchanged code; cargo RED on missing `to_register`, `print_screen_wanted`, `status_look`, `delay_steps`, `countdown_text` (`countdown_id` test written with its code). GREEN: `tsc` clean, vitest 39 files 232/232, `cargo test --lib` 335 passed 1 ignored. Differential (scratch `C:/Users/franc/AppData/Local/Temp/tmp.TtJHjwRO9G`): tray menu and toast page with every extra off identical to `5dbc049`; against `47c24e8` only the earlier polish commits differ (`c26fe17` spinner, `ab9f2ab` toast tooltip); standalone rustc: tray status look and hotkey registration identical to `47c24e8` without a pause. Merge note: S10's dictate-send hotkey must register through `to_register` (or honor `hotkeys::is_paused()`) so a pause turns it off too.
- L5 T2 capture (branch `extras/capture`, after the polish commits up to 631d605): S7 numbered steps `fe8d7c3`, S4 window pick `d0f56f4` (+ `a3642e7` stable empty list), S5 offline OCR `6d0f909` (windows crate features `Graphics_Imaging`, `Media_Ocr`, `Storage_Streams`; no new crates, Cargo.lock unchanged). RED observed first for the frontend (16 failing: shapes, geometry, CaptureApp); Rust tests for `winpick`/`ocr` were written with the code (no separate RED run). Off-state tests: S4 click selects nothing and no `.cap-win`, `capture:begin` keeps exactly its 13 previous keys; S5 actions bar keeps its 5 keys; S7 tools bar unchanged and N does nothing. OCR end-to-end test reads GDI-drawn "Lightsper 2026" through Windows.Media.Ocr on this machine. Checks: tsc clean, vitest 243/243, cargo test --lib 338 passed (1 ignored, pre-existing).
- L6 T2 differential (scratch `C:/Users/franc/AppData/Local/Temp/tmp.2nKZLrNMi3`, not committed): one scripted overlay session with every extra off (image + editor, moves, click, drag, pen, arrow, rect, N, copy, save; windows in the payload) dumps DOM, rpc calls, toasts and every 2D-canvas call. HEAD equals 631d605 byte for byte; against 47c24e8 the only differences come from the earlier polish commits (HEAD output == 631d605 output). `begin_payload` for image/video/editor on two monitors: HEAD with detection off equals 47c24e8 byte for byte.
