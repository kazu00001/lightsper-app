 running | running | running | running |# Estudio redesign

Objective: give every CaptionTool window the "Estudio" look (studio hardware: warm walnut, lit lamps, keys with relief).
Branch: feat/captiontool-v1. Delivery: ask-on-risk; work-unit commits on this branch. Tests: cargo test --lib, vitest, tsc.

## Specs

- S1 — The user chose the Estudio direction from the three prototypes ("estudio"). Reference: https://claude.ai/artifact/B4LNAMEtGz3DjWz4fSCEnn#artboard-Main
- S2 — "tu reco": Estudio becomes the only appearance. The six color themes (Ciruela, Arena, Noche, Bosque, Grafito, Pizarra) and their picker go away. The custom background image stays.
- S3 — Every window uses the look: tray menu, recording bar and frame, toasts, dictation folder, recorder, capture overlay and editor, trimmer, clipboard panel, shelf, settings, onboarding.
- S4 — Visual language, from the prototype:
  - Walnut grounds (#2A2420 / panel #362E28), warm ivory text (#F1E6D6).
  - Lamps for live states: amber = dictation, red = recording, green = ready.
  - Keys with a bevel and a hard bottom shadow; LED dots for state.
  - Type: Big Shoulders Display for titles, timers and lamp labels; Schibsted Grotesk for interface text.
- S5 — Behavior does not change. Copy, flows, hotkeys and latency stay as they are; existing tests stay green.
- Assumption: the settings field `appearance.theme` is kept in the schema but ignored, so old settings files still load.

## Tasks

| ID | Specs | Route | Status | Commit |
|----|-------|-------|--------|--------|
| T1 | S2 S4 | inline (foundation: tokens, fonts, shared UI kit, theme picker removal) | done | 77249db |
| T2 | S3 S4 | inline (tray, toast, recording bar, frame) | done | d79f597 |
| T3 | S3 S4 | delegated, Writer trigger (a): dictation folder and recorder | done | 408ecf8 |
| T4 | S3 S4 | delegated, Writer trigger (a): capture overlay, editor and trimmer | done | 5cdf858 |
| T5 | S3 S4 | delegated, Writer trigger (a): clipboard panel and shelf | done | 8e33738 |
| T6 | S3 S4 | delegated, Writer trigger (a): settings and onboarding | done | 42a6ef5 |
| T7 | S5 | inline: seam check, release build, live look | done (live look pending) | |

## Log

- L1 (2026-11-26, user, verbatim): "proponeme formas de mejorar la estetica, traeme 3 prototipos originales, que no sean aburridos, que sean esteeticamente innovadores y que no sean una basura, tomate tu tiempo y traeme algo bueno"
- L2 (2026-11-26, user, verbatim): "estudio"
- L3 (2026-11-26, user, verbatim): "tu reco". This answers whether to drop the six themes; the recommendation was Estudio as the only appearance.
- L4 (2026-11-26): The forecast is about 2,500–3,000 authored lines, mostly CSS across 13 windows. T3–T6 are independent units with disjoint surfaces, each several files and 100+ lines, so they run as parallel writers after T1. The parent owns git.
- L5 (2026-11-26): T1 and T2 done inline; tsc clean, vitest 111/111, cargo test --lib 169/169. The recording-bar pen palette swapped paused yellow for the transcribing blue, because amber and the new paused yellow were too close to tell apart. The app and tray icons were regenerated from the new lamp mark (rasterized with a small Node script, then `tauri icon`). T3–T6 launched as four parallel writers with disjoint surfaces.
- L6 (2026-11-27): T3–T6 writers stayed within their surfaces and changed mostly CSS (one TSX change in Folder.tsx, one in clipboard/Panel.tsx). Seam check on the combined tree: tsc clean, vitest 111/111, cargo test --lib 169/169, release build OK, app reopened. Not yet seen live. Open notes: the pill model's default color is still violet (MODEL_COLORS.pill in src/dictation/logic.ts and `original` in Appearance.tsx must change together); the Clipboard settings still say "Usar el del tema".
- L7 (2026-11-27, user, verbatim): "Dejalo violeta". This answers whether the pill folder default becomes amber: it stays violet.
- L8 (2026-11-28, user, verbatim): "hay que mejorar las transiciones cuando vos apretas botones en la sidebar izquierda … Al sector de tu espacio quiero moverlo de ahí … me gustaría que ni siquiera esté en la sidebar o si está en la sidebar que esté en un lugar que no moleste … si yo toco el primer botón de transcripción y toco el último diagnóstico, la transición es como que es exageradamente movida … Estar linda estética y llevarla al siguiente nivel."
- L9 (2026-11-28): Settings pass. "Tu espacio" (Diccionario, Historial, Portapapeles) moved from the middle of the list to a small dock of three keys above "Abrir grabadora"; search still lists those sections. The active plate now slides only across up to 3 rows (190 ms ease-out, no spring) and fades in place for longer jumps (marker.ts). Page change drifts 6 px in the direction you moved. Also: darker room behind the pages, lighter console, hidden nav scrollbar, an engraved seam under page titles, and the collapse button beside "Abrir grabadora". Checked in a browser preview of the settings page (dev-only harness, not committed). Checks: tsc clean, vitest 121 passed.
