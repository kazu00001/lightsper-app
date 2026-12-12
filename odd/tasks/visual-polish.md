# Visual polish: the whole app at a professional level

Objective: polish every window and option of Lightsper (motion, transitions, shadows, consistency, usability) without changing its identity (matte black, turquoise light), and fold in the local dictation fixes.
Branch: feat/visual-polish (from feat/lightsper-model-parakeet 156a55d). Delivery: ask-on-risk. Tests: vitest (`npm test`), `cargo test --lib`, `npx tsc --noEmit -p .`; visual checks in the git-excluded preview harness `preview/win.html?w=<window>`.

## Specs
- S1. Owner, L1: "Pulí absolutamente toda la app Y cuando te digo toda la app Si ves una opción, tenés que llevarla Al máximo nivel profesional que se pueda lograr" — every window and every option is reviewed and brought to a professional level.
- S2. Owner, L1: "Estéticamente lo mismo. Necesito que sí o sí mejores todas las animaciones, transiciones, sombras, todo lo que exista dentro de la aplicación visual. Desde la animación de la sidebar hasta lo que sea que exista dentro de la app, mejorarlo también." — one motion vocabulary (easing, durations, press depth) and one elevation scale across all windows; the Settings sidebar animation improved; no layout-property animations; reduced motion and Liviano/Ultra ahorro still respected.
- S3. Owner, L1: "Si no sabes algo, continúa hasta terminar Y le dejá la pregunta para lo último Pero no te frenes por nada" — open questions are collected at the end of the Log; work never stops on them.
- S4. Owner, L2 and earlier in the session: "hay que optimizar al máximo lo que ya teníamos en la aplicación", "tenés que lograr que siga, igual que ahora todo, nada más que se entienda en español", "Y que no cambie los idiomas", "a veces cuando estoy terminando de hablar, lo último es como que no lo transcribe" — local dictation keeps its speed (stop->text under Groq's ~560 ms median), short phrases stay in Spanish, the end of a dictation is never lost; nothing of the owner's voice is stored.
- Standing owner rules (constraints, not new requirements): no coloured status dots; live indicators move smoothly (no flicker); neutral gray surfaces, amber only as a small accent; no contextual bottom action bar; Novedades cards only for new features (polish gets none); memory cuts never add perceptible wait; the saved design backlog (Fuelle/Rejilla folders, light-leak and split buttons, light-slot filters and settings list) is not built unless asked.

## Tasks
- [ ] T1 (S2) inline — motion: press depths, durations and easing from theme.css tokens everywhere; entrances never from below scale 0.9; no ease-in on UI; no layout-property animation; click-triggered motion within 300 ms (modals and drawers excepted).
- [ ] T2 (S2) inline — elevation: layered shadow tokens (ring + depth) for surfaces that lift; light/glow effects keep their look.
- [ ] T3 (S2) inline — Settings sidebar and section-change motion.
- [ ] T4 (S1) inline — consistency: font-size scale (no half pixels), radius tokens, hard-coded colors to tokens, one word for Settings ("Configuración" vs "Ajustes").
- [ ] T5 (S1) inline — usability: hit areas (toggle, range inputs), one error boundary per Settings section, contrast under 4.5 fixed.
- [ ] T6 (S1, S2) inline — window-by-window review in the preview: Settings sections, tray, island, recbar, clipboard, shelf, capture, trimmer, recorder, onboarding, whatsnew, toast.
- [ ] T7 (S1) inline — idle cost: recbar frame loop idles; fonts load only the subsets the UI uses.
- [ ] T8 (S4) delegated (three agents; owner asked "desplegar gente") — lost end of dictation, short phrases in Spanish, Argentine accent; merge only what measures better.
- [ ] T9 (S1-S4) inline — full checks, build, install, check in the installed app.

## Log
- L1 (2026-12-12, owner, verbatim): "Escuchame, Tomate, este trabajo muy en serio Pulí absolutamente toda la app Y cuando te digo toda la app Si ves una opción, tenés que llevarla Al máximo nivel profesional que se pueda lograr ¿Ok? Básicamente eso. Estéticamente lo mismo. Necesito que sí o sí mejores todas las animaciones, transiciones, sombras, todo lo que exista dentro de la aplicación visual. Desde la animación de la sidebar hasta lo que sea que exista dentro de la app, mejorarlo también. Bueno, listo Si no sabes algo, continúa hasta terminar Y le dejá la pregunta para lo último Pero no te frenes por nada, ¿ok? Yo me voy a ir a dormir, te dejo trabajando"
- L2 (2026-12-12, owner, verbatim, the request before L1): "Escúchame, hay que optimizar al máximo lo que ya teníamos en la aplicación, así que trata de hacerlo, desplegar gente y eso para hacerlo."
- L3 Baseline. Audit of 0.5.8 (Engram #813): 8 distinct :active scales (0.92-0.985), ~50 raw durations in settings.css and 10 easing curves, layout animated in recbar.css (grid-template-columns) and whatsnew.css (width), click motion over 300 ms in recbar/tray/settings, 12 half-pixel font sizes, 14 radii, 174 box-shadow recipes, hard-coded colors, toggle hit area 44x18, range inputs 6 px tall, one ErrorBoundary for all of Settings, contrast 4.47/4.24 on two controls, "Configuración" vs "Ajustes", recbar rAF loop never idles, whole font packages imported. Today's scan (0.6.0): 0 `transition: all`, 2 ease-in uses, 12 entrances at scale below 0.8, 1 layout transition in settings.css, 456 box-shadow lines, 97 keyframes, 29 reduced-motion blocks.

## Open questions for the owner
(collected here per S3; asked at the end)
