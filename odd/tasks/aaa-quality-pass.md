# AAA quality pass

Objective: improve everything Lightsper already does, performance first. New features are out of scope; good ones are listed at the end.
Branch: `claude/aaa-quality-pass-702b00` (from `main` 376719d; `main` e421bed brought in on 2026-12-22). Delivery: `ask-on-risk`; nothing is pushed, merged or published without the owner's OK.
Tests: `npm run typecheck`, `npx vitest run`, `cargo test --lib` (from `src-tauri`; in this worktree with short icon paths in `TAURI_CONFIG`, see L3).

## Specs

- S1. Owner, L1: "mejorar absolutamente todo en la aplicación [...] Que mejore todo, de optimización, todo lo que ya está, pero al máximo, nivel AAA, digamos." What the app already does gets faster, smoother, more reliable and more polished.
- S2. Every frequent action feels instant: dictation start and stop, clipboard shelf, a capture, search, opening settings. Animations stay smooth under load; idle cost stays as low as it can be without adding any wait.
- S3. No lost words, settings or captures and no stuck states when something fails: no network, missing or slow microphone, locked file, killed child process, sleep and resume, monitors changing.
- S4. Every screen looks and behaves like one product: spacing, states, keyboard use, contrast, copy. The approved look stays.
- S5. The code is simpler than before, and tests pin the behaviour that matters.
- S6. Each performance change is measured before and after, and kept only if it helps.

## Tasks

- [x] T1 (S1, S6) inline: baseline and measurements (L4).
- [x] T2 (S1-S5) delegated: read-only audit, eight areas in parallel (the owner allows up to 15 agents in total; 8 used). The findings with the most weight are confirmed in the code by the parent (L6, L7); each smaller one is confirmed right before its edit.
- [x] T3 (S1) inline: ranked plan shown to the owner, approved in full (L8).

Approved work. Route: T4, T5 (engine) and T6 inline; the other areas one writer agent each, in separate worktrees, reviewed and merged by the parent:

- [ ] T4 (S2, S3, S6) Recording: sound in sync with the picture (R1), frames stay on the GPU with today's path as the next attempt (R2), transcript in parallel with the join and with a cap on the wait (R3), warm start (R4), a lost microphone is told and reopened (R5), smaller microphone copy (R6), trimming never sends system sound out (R7), long gaps (R8).
- [ ] T5 (S2, S3) Dictation: light from the stop to the text (I1, I3, I4), island motion without reallocating its canvas and faster (I2), bars follow the voice (I5), first sound (I6, I13), "Listo" only once pasted (I9), bubbles on screen (I10); pieces cut only at a pause (D1), failed pieces tried again at the end (D2), stalled microphone (D3), paste only in the chosen window (D4), timers and sessions that cross (D5, D8), a deadline for the field lookup (D6), errors say the audio is safe (D9), finer log (D7, I8).
- [ ] T6 (S3) Microphone test stops when its window closes (S1 of the settings audit).
- [ ] T7 (S2, S3) Capture: C1 to C8.
- [ ] T8 (S2, S3) Clipboard and shelf: K1 to K10.
- [ ] T9 (S3) System: hotkeys that cannot freeze the app (Y1), notices that last long enough and never hide an error (Y2, Y3, Y4), exports respected on quit and update (Y5), page reload, hotkeys, settings write and startup (Y6 to Y9).
- [ ] T10 (S3, S4) Settings: S2 to S13.
- [ ] T11 (S4) Look and accessibility: V2 to V11, I11, I12.
- [ ] T12 (S5) Code and checks: faster vitest, dead code, clippy warnings, CI time.
- [ ] T13 (S1, S6) Measure again, full checks, report for the owner with the feature ideas.

## Log

- L1 (2026-12-21, owner, verbatim, relayed by the session that started this one): "dale todo el trabajo pesado que puedas, tipo, para mejorar absolutamente todo en la aplicación. [...] Que mejore todo, de optimización, todo lo que ya está, pero al máximo, nivel AAA, digamos." Then: "puede desplegar hasta 15 agentes, ok?" Asked where the app feels laggy, the owner had answered "Al dictar".
- L2 (2026-12-21) Worktree gotcha: `cargo` fails here with `RC.EXE failed to compile specified resource file` because the worktree path is 222 characters long and long paths are off in Windows. Building through a directory junction with a short path fixes it; nothing in the repository changes.
- L3 (2026-12-22) L2 corrected: a junction does not help, because tauri-build canonicalizes the icon path and RC.EXE rejects strings over 255 characters. What works is `TAURI_CONFIG` with `bundle.icon` pointing at a copy of `src-tauri/icons` in a short folder (wrapper script `rt.sh` in the session scratchpad: `rt.sh test --lib`).
- L4 (2026-12-22) Baseline on 376719d. Typecheck clean (10 s). Vitest 102 files / 878 passed in 25.7 s, 86 % of it creating jsdom once per file; `--pool=vmThreads` runs the same suite in 7.3 s with 2 failures in `theme.test.ts` (it redefines `location`), `--no-isolate` in 8.4 s, `--pool=threads` in 16.0 s, both green. Front-end build: shared chunk 251.5 KB, settings chunk 153.6 KB plus 95 KB of CSS, capture 49 KB, dictation 10.7 KB plus island 12 KB. CI: 14.5 min, of which tests 362 s and installer 369 s; clippy 39 warnings.
  Timing lines of 2026-12-21 (p50 / p90 / max, ms): dictation hotkey->folder visible 3 / 5 / 9 (87 dictations), stop->text 477 / 850 / 1253, Ctrl+V after the text 7 / 12 / 102; capture grab 70 / 100 / 148, overlay loop 76 / 141 / 165 (focus 40 / 74 / 99), hotkey->shown 148 / 234 / 313, hotkey->frame painted 214 / 313 / 405, key->overlay gone 38 / 50 / 52, key->clipboard 44 / 58 / 61. On 12-14 and 12-15 the capture was slower: painted 368 / 512 / 738. Clipboard panel shown 31 / 54 / 138. Recording: controls 282 / 476, first frame encoded 1449 / 1988, stop->ffmpeg closed 338 / 667, stop->clipboard 1349 / 2488.
  Installed app idle (0.6.9): 12 processes, about 400 MB private, about 0.1 s of CPU in 20 s across all of them.
- L5 (2026-12-22) Audit: eight read-only agents (of the 15 allowed), one per area; reports in the session scratchpad `audit/`. The parent covers tests, CI, dead code and the browser preview.
- L6 (2026-12-22) Rust baseline: 797 passed, 0 failed, 8 ignored. Findings of seven audits read; the ones with the most weight were confirmed by the parent in the code:
  - Dictation page: the island's rim stays dark 420 ms after a stop (`Island.tsx`, `transcribing` emits only once `acc >= 420`); its `width` transition takes 550 ms and reallocates the canvas on each frame; the "done" lap is overlapped after 250 ms; the island empties on exit (`App.tsx` passes `idle` while leaving).
  - Dictation engine: `plan_cut` accepts a single quiet 20 ms frame, so a piece can end inside a word; the first failed piece makes the uploader drop the rest; only a reported stream error counts as a lost microphone; the remembered field is not tied to the target window; `schedule_hide` timers are not cancelled; `capture::end()` is not tied to a session.
  - Microphone test: closing Settings destroys the page, so the React cleanup that stops the test never runs; the session goes on to the 60 minute cap and is then transcribed.
  - Clipboard: `mergeFirstPage` keeps rows that were deleted; a file drop copies files on the UI thread holding the database lock; pruning reads every row; search builds every match before the page.
  - System: `unregister_all` of the global-shortcut plugin holds its lock across a hop to the main thread, which a hotkey press can turn into a deadlock; toasts last 1.6 s whatever their length and replace errors; quit, restart and update ignore a running export; `settings.json` is renamed once with no retry.
  - Settings and look: edited transcripts are lost when the window closes; history search does not fold accents; a failed next page shows "Cargando más…" forever; accent and state colours are not deepened over a bright picture; the recorder still has coloured status dots; spinners freeze in the light mode of consumption.
- L7 (2026-12-22) Recording audit in. R1 measured again by the parent with the app's own ffmpeg graph and an emulated audio gate, no video saved: with `h264_qsv` the sound runs 1051, 1214, 713 and 1317 ms ahead of the picture, and the second frame arrives 0.8 to 1.4 s after the first; with the frames kept on the GPU (`hwmap=derive_device=qsv,vpp_qsv=format=nv12`) it is -38, -20, -27 and -28 ms. Cause: the gate opens when the first frame reaches the encoder, and the QSV session takes that long to open after `ddagrab` stamped frame 0. App logs of December: `gate_wait` between 351 and 1329 ms on `h264_qsv`; the voice transcript takes 702 to 1416 ms of the 937 to 2488 ms from stop to clipboard. Not checked on a file recorded by the installed app.
- L8 (2026-12-22, owner, verbatim, answering the plan and its question "¿Arranco con el plan completo, o solo con lo urgente (1 a 3)?"): "Dale, todo". The plan named three behaviour changes: a trimmed video with system sound is no longer sent to Groq (no transcript for it); when a video transcript takes too long the video is copied first, alone; the notices' page stays loaded (instant, some more memory).
- L9 (2026-12-22) `main` moved to 8b5db31 (v0.6.11, version bump only) and was merged here. Six writer agents launched (capture, clipboard, settings, dictation window, look, system); 14 of the 15 used, one kept for the final verification.
- L10 (2026-12-22, owner, verbatim): "pausa todo". The six writers were stopped; only the capture and settings copies had a small, unreviewed beginning.
- L11 (2026-12-25, owner, verbatim, relayed by the session that started this one): "Escuchame, agarra Likesper y mejora todo lo que puedas Llega a una calidad AAA en todos los aspectos Inclusive mejora las animaciones y todo Mejora, enfocate la optimización mucho, mucho, mucho". Work resumes on the approved plan. Order: optimization first by a wide margin, then animations (explicitly in scope: smooth under load, compositor-only properties where possible, interruptible, no reallocation per frame). `main` moved to 103fdb6 (videos without sound, clearer screen picker) and is merged here; those changes stay.
