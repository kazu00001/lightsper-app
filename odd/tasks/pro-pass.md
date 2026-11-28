# Professional pass

Objective: take CaptionTool to a professional version: every option works better, then the look and animations, then performance.
Branch: feat/captiontool-v1. Delivery: ask-on-risk; work-unit commits. Tests: cargo test --lib, vitest, tsc.

## Specs

- S1 — "puli todo, tene en ceunta que hay q llevar la app a una version profesional"
- S2 — Functions first: "literal tenes q ir opcion por opcion y mejorarla individualmente, y eso hablando solo de funciones"
- S3 — Then visuals: "luego de eso te enfocas en la parte visual de la app, vas a seguir esa linea visual que tenemos y mejorar todo, desde la estetica hasta las aniamciones que tien cada cosa"
- S4 — Last, code: "como ultimo paso buscas dentro del codigo cosas que mejorar q nos aportarian mejor funcionamiento de cada opcion, desde delay hasta optimizacion general"
- Assumption: behavior changes in S2 are improvements to existing options (fixes, clearer feedback, missing edge cases); new features or removing options are proposed to the user first.

## Tasks

| ID | Specs | Route | Status | Commit |
|----|-------|-------|--------|--------|
| T0 | S3 | delegated, Writer trigger (a): 4 parallel visual polish writers already running when S2 arrived | done | e39b4b9, 64c8976, 1c16db4, 310420a |
| T1 | S2 | delegated explorer (Mapping trigger): inventory of every option and its functional gaps | done | (read-only) |
| T2 | S2 | per option, from T1's list, inline (small units, no Writer reason) | done | see T2.x |
| T2.1 | S2 | quit, restart and update refuse while a dictation or recording runs | done | 3349d97, ebda060 |
| T2.2 | S2 | hotkeys: startup failures toast, clearable hotkeys, PrintScreen takeover conflict | done | 97f0c1c, ebda060 |
| T2.3 | S2 | transcription: "Quitar" removes only the selected local model | done | 3af1cbe |
| T2.4 | S2 | clipboard: confirm before a lower limit deletes history (Risk: item 1) | done, verifier pass | 1c6249c, 6bd4cf4 |
| T2.5 | S2 | dictionary duplicates on edit; history autosave on close, paging dedupe, live refresh; updates announce/keep/check-on-enable; replay start reason, real folder, audio devices; local model status per selection; logs folder; missing background warning; video-voice mic hint | done | 6bd4cf4, 638a7f8, 2e8c245, 2bf0d2e, 170440c, a77ad65, 005fb24, 1222a0c, b10d10f |
| T2.6 | S2 | onboarding engine choice (user picked only this one) | done | 456a2fd |
| T3 | S3 | motion and finish pass, delegated Writer trigger (a): 5 parallel units (overlays, settings+guide, capture+trimmer, clipboard+shelf, shared controls) | done, motion not seen running (preview pane hidden) | 67ebd3c, 98de15a, 0c5201d, 7b9bda5, 0420aa3 |
| T4 | S4 | latency and optimization pass: explorer maps hotspots, then inline fixes | done | 515f022, d86fffa, 5e26462, 35e3bf0 |

## Log

- L1 (2026-11-28, user, verbatim): "en el orden que quieras pero puli todo, tene en ceunta que hay q llevar la app a una version profesional"
- L2 (2026-11-28, user, verbatim): "literal tenes q ir opcion por opcion y mejorarla individualmente, y eso hablando solo de funciones, luego de eso te enfocas en la parte visual de la app, vas a seguir esa linea visual que tenemos y mejorar todo, desde la estetica hasta las aniamciones que tien cada cosa, y como ultimo paso buscas dentro del codigo cosas que mejorar q nos aportarian mejor funcionamiento de cada opcion, desde delay hasta optimizacion general"
- L3 (2026-11-28): L2 arrived while four CSS-first visual writers (T0) were running; they are left to finish and are committed as part of S3, so the functional pass starts on a stable tree.
- L4 (2026-11-28): T1 inventory found about 40 gaps. Checked against code before fixing: "Shift is not treated as a modifier" is intended (Shift+letter types text), and "auto_copy ignored when paste fails" is intended (a failed paste keeps the text on the clipboard so it is not lost); both dropped.
- L5 (2026-11-28): RDD assess over 1c16db4..HEAD = high (agent escalation item 1, clipboard prune refactor). Review deferred until the T2 batch closes, so it covers one slice instead of several.
- L6 (2026-11-28): Verifier on 1c6249c: pass, no blockers. Advisory fixed in 6bd4cf4 (slider kept an unsaved value when retention replaced a pending capacity change).
- L7 (2026-11-28): More T1 findings dropped after checking code: Groq key hint is accurate (Windows Credential Manager); "Recuperación automática: Activa" is true (the watchdog always runs); an unknown sound pair falls back to the original; autostart does not override Task Manager (Windows keeps that in StartupApproved, which the plugin never writes); switching to the local engine without a model already shows "Instalar modelo" right below.
- L8 (2026-11-28): Deferred to T4 (latency): copying a video waits for its transcript. Left as is: the watchdog only judges windows that reported ready (judging earlier could reload windows that are still starting).
- L9 (2026-11-28, user, verbatim, sent instead of answering the review consent for 1c16db4..456a2fd): "al finalizar chequeas todo". Review consent left unanswered (no invocation run, lineage review-ab561b82f93fbc88 pending); the full check and the review consent are presented again when S2-S4 are done.
- L10 (2026-11-28): T2.6 decided by the user: build only "Motor en la guía inicial" (456a2fd). Tray additions not wanted. Guide-language coupling dropped after checking: it only proposes a default that the next step lets you change.
- L11 (2026-11-28): T3 left for later: exit animations (bubble, tray notices, notices) need a "stay mounted while leaving" helper in TSX; the settings section's `.ct-seg button:active` dips the label but not the shared sliding key. Shared controls change is Risk item 3 (every window) + 6 (motion untested), covered by the final check.
- L12 (2026-11-28): T4 done inline: media history path index (515f022); watchdog pings only visible, ready windows and the replay poll pauses while hidden (d86fffa); clipboard restore after a dictation paste moved off the paste path, skipped if anything copied meanwhile (5e26462, Risk item 4); hidden windows built after startup so the tray is usable sooner, with an on-demand fallback for the dictation folder (35e3bf0). Measured "startup core ready" 0.7-1.5 s before.
- L13 (2026-11-28): T4 left out on purpose: copying a video without waiting for its transcript (the user wants both pasted together); a long-lived whisper server instead of one whisper-cli per chunk, a GPU-only replay pipeline, and encoding the screenshot PNG once (each is a larger change with its own risk or a file-ownership decision).
- L14 (2026-11-28): Final check. The verifier found no blockers; its advisories were fixed in 07e340e, df2e8ec, 4676e51 and f318aea. Gentle AI was updated to 5.1.0 (4.2.0 hit the known issue Gentleman-Programming/gentle-ai#4571; an occurrence was reported with the user's consent). Review of e61d08d..HEAD: both lenses flagged a "stale pong on show" in watchdog.rs. That is refuted by code: hidden or not-ready windows call pong() on every tick, and this line is unchanged since the baseline. The bounded correction (pinning test, 6c282ad) was rejected by the targeted validator, which only read the patch, not the unchanged pong() line, so the lineage is escalated (needs the user's decision). The full range 1c16db4..HEAD exceeds the lens context budget; the functions and visual slices are not reviewed.
- L15 (2026-11-28, user, verbatim): "Leave it, it's refuted". The escalated review lineage is left as is; the watchdog code is not changed.
