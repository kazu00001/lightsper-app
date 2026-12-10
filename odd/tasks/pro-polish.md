# Pro polish

Objective: bring Lightsper to a professional product level: look, buttons, motion, states and performance. Branch `feat/pro-polish` from 0f44186 (v0.2.1). Delivery: work-unit commits per area; release only when the user asks. Test runners: `npx vitest run`, `npx tsc --noEmit -p tsconfig.json`, `cd src-tauri && cargo test --lib`.

## Specs

- S1. Audit every area for what a professional product would have and Lightsper lacks: "fijate que cosas faltan y todo eso".
- S2. Polish the look, "incluyendo estetica, y botones": spacing, type, alignment, button states (hover, press, focus, disabled, loading), consistency between windows. Keep the established look (warm dark panels, amber accent, 6 themes); no redesign, no new dependencies.
- S3. Motion: "las animaciones pulilas muy bien". Timing, easing, enter and exit, interruptible, reduced motion respected, transform and opacity only.
- S4. Performance: "desde el rendimiento hasta lo estetico". Startup, idle CPU, re-renders, leaks, blocking work on the main thread.
- S5. Missing product features are proposed to the user, not built without their decision (assumption, based on L1 of optional-extras: new features are optional and off by default).
- S7. Improve the buttons themselves, not only polish them: "pero tambien que mejoren los botones en si, no solo pulirlos". Redesign the shared Button and IconButton (shape, hierarchy between primary, secondary, ghost and danger, icon and label layout, sizes, press feedback) and bring the windows' own toolbar buttons in line. Keep the palette and the warm dark identity.
- S8. Tray menu and clipboard panel enter (and leave, where the app closes them) with a short motion instead of popping (gap 1).
- S9. The installer is in Spanish and carries Lightsper's look: icon, header and sidebar images (gap 2).
- S10. An "Acerca de" group in Aplicación: version and build date, repository link, Lightsper's license and third-party notices (gap 3).
- S11. Windows high contrast (forced-colors) is respected everywhere, and an optional colour mode "Oscuro | Claro | Como Windows", default Oscuro (gap 4; optional and off by default per the optional-extras rule).
- S12. Restablecer, exportar e importar la configuración in Aplicación; reset keeps history and the Groq key; export never includes secrets (gap 5).
- S13. Diagnóstico shows version, Windows build and active engine, and "Copiar información para soporte" (gap 6).
- S14. Keyboard basics: Esc (when nothing is capturing keys or holding search text) and Ctrl+W close Settings; Enter and Esc work in the onboarding (gap 7).
- S15. After an unexpected exit, the next start tells the user once, without false alarms on normal quit, restart, update or Windows shutdown (gap 8).
- S16. Uninstalling removes the "start with Windows" entry (gap 9).
- S17. The dictation bubble and the recording bar use the shared motion tokens instead of fixed durations (gap 10).
- S6. Existing behaviour and the 12 optional extras keep working; every check passes.

## Tasks

| ID | Specs | Route | Status | Commit |
|----|-------|-------|--------|--------|
| T1 | S1-S4, S6 | workflow wf_2a8a8816-0a7: one review-and-fix agent per area (7) plus a gaps scout; motion and look first (L2, L3) | done: 79 fixes | afda8b5..bb97f03 |
| T2 | S6 | inline: review the fixers' diffs, full checks, commit per area | done: tsc 0, vitest 406, cargo 385 | afda8b5..bb97f03 |
| T3 | S1, S5 | inline: report missing features for the user to choose | pending | |
| T4 | S7 | one agent after T1 (shell agent owns src/shared/ui while T1 runs): redesign Button and IconButton in src/shared/ui and the windows' own toolbar buttons to match | done; checked in a showcase page (dark and light ink) | 3f0c16e |
| T5 | S11 | inline: base field appearance.mode | done | f19687e |
| T6 | S8, S11, S17 | agent A (motion and appearance), parallel unit | done (S8 partial: no leave motion when Rust hides the popup on blur or an action) | a8704e7 |
| T7 | S10, S12, S13, S14 | agent B (settings and support), parallel unit | done | 07b4b57 |
| T8 | S9, S15, S16 | agent C (install and robustness), parallel unit; Risk: item 5 | done | f9f08e7 |
| T9 | S6 | inline: review, visual check, full checks, installer build | done | this doc commit |

## Log

- L1 (2026-12-10, user): "Inicia neuvamente una tarea con muchos agentes y trata de llevar a un nivel de producto rpofesional esta app, fijate que cosas faltan y todo eso, pulila mucho, incluyendo estetica, y botones, las animaciones pulilas muy bien y mejora todo, que se sienta un producto profesional, desde el rendimiento hasta lo estetico. ok? podes hacer eso?"
- L2 (2026-12-10, user): "pero solo los necesarios tampoco la apvada". Route changed: 8 agents, one review-and-fix agent per area plus one product-gaps scout.
- L3 (2026-12-10, user): "quiero que hagas enfasis en el pedido de animaciones y estetica profesional". Workflow restarted before any edit, with motion and look as the first priority for every UI area (S2, S3 lead; S4 second).
- L4 (2026-12-10, user): "pero tambien que mejoren los botones en si, no solo pulirlos". Added S7 and T4; T1 keeps running because the shell agent is editing src/shared/ui right now.
- L5 (2026-12-10): T1 returned 79 fixes (settings 15, clipboard 9, shell 14, dictation 12, capture 13, recording 12, core 4); core change Risk: item 4 (winmgr show-when-ready state under one lock, 5 s fallback), reviewed inline. Full checks green: tsc 0, vitest 63 files / 406 tests, cargo 385 passed. Gaps scout listed 10 missing items for T3.
- L6 (2026-12-10): T4 agent redesigned Button and IconButton (key relief, lit amber primary, tinted danger, size scale) and moved the windows' own keys onto shared tokens. Parent check in a temporary showcase page: fine on dark and on light ink (ink attributes must sit on the root); fixed the disabled primary, which kept a dim amber and read as live. Agent note: the app has one theme plus light and dark ink custom-background modes, not 6 themes. Checks: tsc 0, vitest 406.
- L7 (2026-12-10, user): "Todas" (all 10 missing items). Added S8-S17. Writer trigger (a): three independent units with disjoint surfaces, each several minutes of work. The colour mode is optional and dark by default, per the optional-extras rule.
- L8 (2026-12-10): T6-T8 done by three agents. Parent additions: the updater path closes the session (updater.rs on_before_exit, which never fires RunEvent::Exit); bootstrap re-applies the theme when the mode changes; opaque windows open on the mode's ground (winmgr bg_for + AppsUseLightTheme, test first). Licenses in About checked against package.json, the Gyan essentials build URL, local.rs and LICENSE. Checks: tsc 0; vitest 68 files / 452 passed; cargo test --lib 399 passed, 1 ignored. Light and dark checked in a temporary kit page; forced-colors and the real windows not seen on screen. Uninstall guard ($UpdateMode <> 1) confirmed from the Tauri NSIS template and plugin source, not by running an installer. S17 changed the dictation and recbar pacing slightly (140-220ms to the enter and exit tokens, stagger 24ms).
- L9 (2026-12-10): unsigned installer build OK (makensis, 6.55 MiB); the generated installer.nsi has MUI_LANGUAGE "Spanish", the header and sidebar bitmaps, the installer icon and includes hooks.nsh with NSIS_HOOK_POSTUNINSTALL. Not installed or run (MSIX sandbox rule). Next: the user decides on publishing.
- L10 (2026-12-10, user): "Sí, publicá 0.3.0". Cards 2b20aa6; release 9b480dd tagged v0.3.0, pushed feat/pro-polish:feat/captiontool-v1 plus the tag; GitHub: not draft, Latest, 4 assets, latest.json 0.3.0. Native review: assess high (review_due high_risk, 109 paths, 4837 lines); START stopped with lens_context_budget_exceeded, no authority created. Open: review the high-risk commits (bb97f03, f9f08e7, 07b4b57) one by one if the user wants.
