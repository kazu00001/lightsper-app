# Pro polish

Objective: bring Lightsper to a professional product level: look, buttons, motion, states and performance. Branch `feat/pro-polish` from 0f44186 (v0.2.1). Delivery: work-unit commits per area; release only when the user asks. Test runners: `npx vitest run`, `npx tsc --noEmit -p tsconfig.json`, `cd src-tauri && cargo test --lib`.

## Specs

- S1. Audit every area for what a professional product would have and Lightsper lacks: "fijate que cosas faltan y todo eso".
- S2. Polish the look, "incluyendo estetica, y botones": spacing, type, alignment, button states (hover, press, focus, disabled, loading), consistency between windows. Keep the established look (warm dark panels, amber accent, 6 themes); no redesign, no new dependencies.
- S3. Motion: "las animaciones pulilas muy bien". Timing, easing, enter and exit, interruptible, reduced motion respected, transform and opacity only.
- S4. Performance: "desde el rendimiento hasta lo estetico". Startup, idle CPU, re-renders, leaks, blocking work on the main thread.
- S5. Missing product features are proposed to the user, not built without their decision (assumption, based on L1 of optional-extras: new features are optional and off by default).
- S7. Improve the buttons themselves, not only polish them: "pero tambien que mejoren los botones en si, no solo pulirlos". Redesign the shared Button and IconButton (shape, hierarchy between primary, secondary, ghost and danger, icon and label layout, sizes, press feedback) and bring the windows' own toolbar buttons in line. Keep the palette and the warm dark identity.
- S6. Existing behaviour and the 12 optional extras keep working; every check passes.

## Tasks

| ID | Specs | Route | Status | Commit |
|----|-------|-------|--------|--------|
| T1 | S1-S4, S6 | workflow wf_2a8a8816-0a7: one review-and-fix agent per area (7) plus a gaps scout; motion and look first (L2, L3) | done: 79 fixes | afda8b5..bb97f03 |
| T2 | S6 | inline: review the fixers' diffs, full checks, commit per area | done: tsc 0, vitest 406, cargo 385 | afda8b5..bb97f03 |
| T3 | S1, S5 | inline: report missing features for the user to choose | pending | |
| T4 | S7 | one agent after T1 (shell agent owns src/shared/ui while T1 runs): redesign Button and IconButton in src/shared/ui and the windows' own toolbar buttons to match | done; checked in a showcase page (dark and light ink) | 3f0c16e |

## Log

- L1 (2026-12-10, user): "Inicia neuvamente una tarea con muchos agentes y trata de llevar a un nivel de producto rpofesional esta app, fijate que cosas faltan y todo eso, pulila mucho, incluyendo estetica, y botones, las animaciones pulilas muy bien y mejora todo, que se sienta un producto profesional, desde el rendimiento hasta lo estetico. ok? podes hacer eso?"
- L2 (2026-12-10, user): "pero solo los necesarios tampoco la apvada". Route changed: 8 agents, one review-and-fix agent per area plus one product-gaps scout.
- L3 (2026-12-10, user): "quiero que hagas enfasis en el pedido de animaciones y estetica profesional". Workflow restarted before any edit, with motion and look as the first priority for every UI area (S2, S3 lead; S4 second).
- L4 (2026-12-10, user): "pero tambien que mejoren los botones en si, no solo pulirlos". Added S7 and T4; T1 keeps running because the shell agent is editing src/shared/ui right now.
- L5 (2026-12-10): T1 returned 79 fixes (settings 15, clipboard 9, shell 14, dictation 12, capture 13, recording 12, core 4); core change Risk: item 4 (winmgr show-when-ready state under one lock, 5 s fallback), reviewed inline. Full checks green: tsc 0, vitest 63 files / 406 tests, cargo 385 passed. Gaps scout listed 10 missing items for T3.
- L6 (2026-12-10): T4 agent redesigned Button and IconButton (key relief, lit amber primary, tinted danger, size scale) and moved the windows' own keys onto shared tokens. Parent check in a temporary showcase page: fine on dark and on light ink (ink attributes must sit on the root); fixed the disabled primary, which kept a dim amber and read as live. Agent note: the app has one theme plus light and dark ink custom-background modes, not 6 themes. Checks: tsc 0, vitest 406.
