# Product polish

Objective: act on the 2026-12-11 polish audit of Lightsper 0.5.8 so the app feels like a large professional product, without redrawing designs the owner already approved.
Branch: `feat/epic-improvements`. Delivery: `ask-on-risk` (publish only when the owner says so). Tests: `npx vitest run`, `npx tsc --noEmit -p .`, `cargo test --lib` (src-tauri).

## Specs

- S1. Owner, L1: "Tanto desde la parte estética, los botones, las sombras, lo que sea, en todo. Animaciones, funciones, optimización, todo." Motion shares one rhythm: press feedback uses two shared scales (large controls, icon controls), easing and duration come from the shared tokens in `src/shared/theme.css`, click-triggered motion stays at or under 300 ms, and the island's "Pegado" label is readable for about one second.
- S2. Controls are easy to hit and failures are visible: toggles and sliders get a hit area of at least 28 px tall without changing their drawing; a crash in one Settings section leaves the sidebar usable; a failed save or load in a user-facing flow tells the user; text under 4.5:1 contrast is raised; the settings window has one name in the UI copy.
- S3. Nothing animates or polls while idle: the recording bar's mic meter stops when there is no recording; only the font subset Spanish needs is bundled.
- S4. One visual scale: font sizes, radii and shadows that are near-duplicates of the shared scale move onto it. Approved looks stay recognisable; no amber or brown surfaces, no coloured status dots, no flicker, no contextual bottom bar.
- S5. Owner, L2: "yo quiero que esté optimizada en todo sentido, no optimización del funcionamiento, sino en general, que sea el mejor producto posible". Owner, L3: "imaginate a nivel una app grande... Lograr ese nivel de perfección en todo." The windows the audit could not see (clipboard panel with items, toasts, start guide, trimmer) are reviewed in the preview and their defects fixed.
- S6. Existing behaviour is unchanged: every setting saves the same values, shortcuts, navigation and themes keep working, and all suites stay green.

Assumptions (mine): changes with a real cost stay out until the owner decides — a resident Whisper process (more RAM), paste timing (needs a real PC to tune), lazy creation of the recording bar (slower first recording).

## Tasks

- [ ] T1 (S1, S6) inline — motion tokens, press scales, long click motion, "Pegado" timing.
- [ ] T2 (S2, S6) inline — hit areas, per-section error boundary, visible failures, contrast, one name for Settings.
- [ ] T3 (S3, S6) inline — idle mic meter, font subsets.
- [ ] T4 (S4, S6) inline — font-size, radius and shadow outliers onto the shared scale.
- [ ] T5 (S5, S6) inline — preview review of the unseen windows, fixes.
- [ ] T6 (S6) inline — full suites, preview readback.

Route evidence: one understood change per task, no parallel units, so every task is written inline.

## Log

- L1 (2026-12-11, owner): "Escuchame, necesito que por favor hagas una búsqueda de qué cosas podemos mejorar de lo que ya está y vamos a pulir este resultado actual al máximo. Tanto desde la parte estética, los botones, las sombras, lo que sea, en todo. Animaciones, funciones, optimización, todo."
- L2 (2026-12-11, owner): "Claro, o sea, para que me entiendas, esto lo tenés que decir vos, ¿no? Pero yo quiero que esté optimizada en todo sentido, no optimización del funcionamiento, sino en general, que sea el mejor producto posible, ¿ok? Entonces, para llegar a lograr eso o lo más cercano a eso, tenés que hacer lo que vos puedas."
- L3 (2026-12-11, owner): "La idea es lograr un producto muy profesional, ¿ok? O sea, imaginate a nivel una app grande, ¿entendés? Lograr ese nivel de perfección en todo."
- Audit evidence is in Engram, topic `lightsper/polish-audit-2026-12-11`. Receipt-driven development is off (global), so no native review runs.
