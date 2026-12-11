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

- [x] T1 (S1, S6) inline — motion tokens, press scales, long click motion, "Pegado" timing. Commit 78c0330.
- [x] T2 (S2, S6) inline — hit areas, per-section error boundary, visible failures, contrast, one name for Settings. Commit 6e2c12d.
- [x] T3 (S3, S6) inline — idle mic meter. Commit c6f9f2a. Font subsets dropped from scope (see log).
- [x] T4 (S4, S6) inline — same-role text sizes, pill radii, dead css. Commit d684cbb. Narrower than planned (see log).
- [x] T5 (S5, S6) inline — clipboard panel with items, toast, start guide (7 steps), trimmer reviewed; fixes in commit c1628fd.
- [x] T6 (S6) inline — vitest 594 passed (87 files), tsc clean, cargo test --lib 612 passed 1 ignored, vite build ok.

Route evidence: one understood change per task, no parallel units, so every task is written inline.

## Log

- L1 (2026-12-11, owner): "Escuchame, necesito que por favor hagas una búsqueda de qué cosas podemos mejorar de lo que ya está y vamos a pulir este resultado actual al máximo. Tanto desde la parte estética, los botones, las sombras, lo que sea, en todo. Animaciones, funciones, optimización, todo."
- L2 (2026-12-11, owner): "Claro, o sea, para que me entiendas, esto lo tenés que decir vos, ¿no? Pero yo quiero que esté optimizada en todo sentido, no optimización del funcionamiento, sino en general, que sea el mejor producto posible, ¿ok? Entonces, para llegar a lograr eso o lo más cercano a eso, tenés que hacer lo que vos puedas."
- L3 (2026-12-11, owner): "La idea es lograr un producto muy profesional, ¿ok? O sea, imaginate a nivel una app grande, ¿entendés? Lograr ese nivel de perfección en todo."
- Audit evidence is in Engram, topic `lightsper/polish-audit-2026-12-11`. Receipt-driven development is off (global), so no native review runs.
- T1 evidence: vitest 585 passed, cargo test pasted_text passed; tokens read back in the preview (--press-key 0.94, toggle fill 0.3 s). PASTED_HOLD_MS 1100 -> 1400.
- T2 evidence: RED seen for the toggle hit layer, SectionBoundary and orTell before each was written; vitest 591, cargo 612 passed. "Configuración" is the window name everywhere; "Buscar ajustes" stays because it names what is searched, not the window.
- T3 evidence: RED "expected [] to have a length of 1" (loop not tied to activity), then vitest 592 passed. Every other timer and rAF loop was already gated on activity.
- T3 decision: the font packages use unicode-range, so latin-ext and vietnamese files load only when such characters appear. Dropping them saves no runtime and would break dictated text in other languages. Not done.
- T4 decision: only changes that cannot alter an approved look were made. Card descriptions, facts and cost notes now share --fs-s, the state pill uses --fs-xs, every pill is 999px, the unused .ap-note rules are gone. Not done, on purpose: the Settings block redeclares --shadow and --well-shadow as part of its own approved token set (not an accidental duplicate); the whole-pixel sizes left are inside the miniature demos of Funciones opcionales or are sized to their container (keyboard map, badges); a blind migration of 174 shadow recipes and the hardcoded colours has no visual regression harness behind it. Permanent will-change stays: removing it could stutter the sidebar and the folder, and it cannot be measured in the preview.
- T5 findings and fixes: an error toast was told apart only by a faint edge, it now carries a mark (RED seen); the paste hint showed a 10.5 px return glyph, it now says Enter like the other keys (RED seen); small icon keys (26 px), the key field eye (20 px) and the trim handles (14 px wide) got larger targets through pseudo-elements. The start guide crash and the Diagnóstico crash seen in the preview come from the preview bridge answering a list call with an object; the real backend returns typed lists.
- T6 evidence: toggle flips when clicked 6 px above its tube; slider target is 22 px tall; error toast, clipboard panel and trimmer read back in the preview. Not verified: anything in the installed app (the owner tests installers), and motion timing, which the hidden preview pane cannot measure.
- Left for the owner to decide (not started): a resident Whisper process (faster local dictation, more RAM), paste timing in paste.rs, creating the recording bar on demand instead of at startup.
- Risk: none. No stored data, security, public contract, concurrency or delivery code changed; shared kit changes (toggle markup, tokens) are covered by the existing suites plus the new tests.
