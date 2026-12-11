# Settings redesign

Objective: bring the approved mockups (`preview/funciones-opcionales.html` with the "Riel de luz" sidebar, `preview/settings-raycast-arc.html`) into the real Settings window.
Branch: `feat/epic-improvements`. Delivery: `ask-on-risk`. Tests: `npx vitest run`, `npm run typecheck`, `cargo test` (src-tauri).

## Specs

- S1. The Settings window takes the mockup look: matte black, neutral gray hairlines, the turquoise light as the only accent. No amber or brown surfaces; amber stays a small accent at most. No coloured status dots. Other windows (tray menu, island, clipboard panel, onboarding) are out of this feature.
- S2. The sidebar is the "Riel de luz": plain section names beside a hairline rail, a tick per item, and one turquoise light that travels along the rail to the current section. Search and collapse (Ctrl+B) keep working. "Tu espacio" (Diccionario, Historial, Portapapeles) is a normal group on the rail.
- S3. Funciones opcionales looks and works like the mockup: one row per feature with a glyph, a title, one plain line, fact chips (its shortcut as keys, whether it sends something to Groq or stays on this PC, where it appears), a switch that lights the row's edge, and a "Cómo se usa" expander with numbered steps. All features stay off by default.
- S4. User, L2: "las explicaciones deben ser mas claras, que atajo? donde esta? todo eso debe ser claro, en todas las opciones de la app, sobre todo en funciones que no sabes como funcionan". Every option says which shortcut it uses (the user's real one, shown as keys) and where the thing appears.
- S5. Existing behaviour is unchanged: every setting saves the same values, navigation ids, search, keyboard shortcuts, light mode and custom backgrounds keep working.

## Tasks

- [x] T1 (S1, S2, S5) Settings look and the Riel de luz sidebar. Route: inline. Commit: see L4.
- [x] T2 (S3, S5) Funciones opcionales rows, chips, switch light and "Cómo se usa". Route: inline. Commit: see L4.
- [x] T3 (S4) Clear hints in every section, with the real shortcut as keys. Route: inline. Commit: see L5.
- [x] T4 (S1-S5) Full checks and a look in the browser preview. Route: inline. See L4, L5.

## Log

- L1 (2026-12-10) User: "Me gusta si, el logo y todo eso cámbialo también a oscuro como en la imagen, incluyendo el de la app en segundo plano de windows" (logo done in ced089d). Then, asked "¿Paso a la app el rediseño de Configuración con el Riel de luz?": "Si".
- L2 (2026-12-10) User, earlier in the redesign track: "las explicaciones deben ser mas claras, que atajo? donde esta? todo eso debe ser claro, en todas las opciones de la app, sobre todo en funciones que no sabes como funcionan".
- L3 Route: inline for every task (no writer reason: one person-sized change per task; agent policy is one agent at most).
- L4 (2026-12-10) T1+T2 in one commit (the sidebar and the row styles share settings.css). RED seen for sections.test.ts, nav.test.ts, Extras.test.ts and ExtrasSection.test.tsx before the code. Checks: typecheck 0; vitest 74 files / 491 passed. Browser preview: rows, switch, "Cómo se usa" demos, no-key notice (`&key=0`) and Capturas y video checked by screenshot. Deviation from the mockup: a feature's options show under its row while it is on (not hidden in the expander), so they are easy to find.
- L5 (2026-12-10) T3: every section's hints read; the ones that did not say which shortcut or where now do. Transcripción, Capturas y video and Portapapeles show their shortcut with the user's keys at the top (a chip that leads to Atajos); in Atajos, "Grabación hacia atrás" and "Editar con la voz" link to the section that turns them on; the replay hint shows its keys; Apariencia says the controls and papers belong to the dictation folder. RED seen for ShortcutChip.test.tsx and HotkeysVoiceEdit.test.tsx. Checks: typecheck 0; vitest 75 files / 495 passed; preview checked (chips, link navigation). Left for the user (L24 of epic-improvements): "Dictar y enviar" and "Mantener apretado para hablar" work but have no switch; Atajos still says "Se activa en Funciones opcionales" for Dictar y enviar, shown only while it is on.
- L6 (2026-12-10) User: "Sí, agregalos". T5 (S3): rows "Mantener apretado para hablar" (`transcription.holdToTalk`) and "Dictar y enviar" (`transcription.dictateAndSend`, its own shortcut) restored in Funciones opcionales, off by default, with steps and examples; both apply without a restart (`dictation/mod.rs` re-registers and sets the hold flag on settings change). Escape twice discards only while holding to talk (`session.rs`). RED seen in ExtrasSection.test.tsx. Checks: typecheck 0; vitest 75 files / 497 passed; preview checked. "Comandos de voz" stays out: not wired.
