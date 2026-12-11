Objective: finish every approved redesign piece that 0.5.0 left out, bring every window to the new look, and publish 0.5.1.
Branch: feat/epic-improvements. Delivery: release as the user asked (L1, L2). Test runner: vitest (`npx vitest run`), `npx tsc --noEmit`, `cargo test` in src-tauri.

## Specs

- S1. The dictation island replaces the folder. Approved mockup (preview/rediseno-aprobado.html): "Isla: la luz «Flujo» y sus estados" (Escuchando, Transcribiendo, Pegado) and "Isla: desaparece cuando no se usa". The light is turquoise (rgb 84,224,208, dim rgb 20,64,62), not amber. It sits at the top centre of the screen, drops in when dictation starts and is gone when idle. The old folder models stay selectable in Apariencia; existing users move to the island once.
- S2. User, L1: "cuando saco Captura, por ejemplo, me sigue apareciendo copiado abajo. Es como que esas cosas no se cambiaron a la nueva UI. Y el copiado me aparece con el color de antes. Y las opciones de la carpeta al grabar también." Every window (the Copiado notice, the recording controls and frame, the tray menu, the clipboard panel, the capture editor, the trimmer, the recorder, the shelf, onboarding, Novedades) takes the matte black and turquoise look. No amber or brown surfaces; no coloured status dots.
- S3. Atajos shows the approved keyboard map ("Atajos: mapa de teclado"): each shortcut lit on a keyboard, no coloured dots.
- S4. The tray menu takes the approved P3 design (preview/tray-raycast-arc.html): matte black, glass keys for Dictado, Video and Captura, a continuous turquoise light on the Dictado key while dictating, no bottom bar that changes with the hovered item.
- S5. User, L3: "Algo en lo que quiero que trabajemos también es en estos apartados internos. Hay que mejorar la estética porque es básicamente la estética que tenía antes, nada más que le cambiaste tipo la disposición en la que estaba antes y solamente le cambiamos la estética y los colores. Hay que tratar de cambiar todas esas." Every Settings section gets a new inner layout in the language of Funciones opcionales (approved), not only new colours. Per L5 this ships as mockups for the user to approve, not in 0.5.1.
- S6. Existing behaviour is unchanged: every setting saves the same values, shortcuts, light mode and custom backgrounds keep working.
- S7. Release 0.5.1 holds S1-S4 and S6 (L5). User, L2: "hacelas y publicala. Como la versión 5.1. O sea, la que le sigue más un punto." Release 0.5.1 as Latest.

## Tasks

- T1 (S2, S6) Shared tokens to matte black + turquoise, neutral light mode; sweep hard-coded warm colours from every window stylesheet. Route: delegated (one writer, parallel with T2) for the window sweep; parent edits theme.css. Done: c322b3c.
- T2 (S1, S6) Island model, Flujo rim, top-centre anchor, settings migration v3, Apariencia option. Route: inline. Done: e32d031. Risk: item 1 (migration rewrites the stored folderModel once).
- T3 (S3) Atajos keyboard map. Route: inline. Done: ed1e624.
- T4 (S4) Tray P3. Route: inline. Done: 7063ff1.
- T5 (S5) Mockups of the Settings sections inner redesign, brought to the user after the release (L5). Route: inline. Round 1 sent: preview/secciones-internas.html (Apariencia, Capturas y video).
- T6 (S7) Checks, Novedades cards, release 0.5.1. Route: inline. Done: 9749625 (cards), 9adb470 (release).

## Log

- L1 (2026-12-10) User: "Escuchame, ¿qué pasó con el nuevo coso para dictar? Me siguen apareciendo las carpetas a mí." / "Y después cuando saco Captura, por ejemplo, me sigue apareciendo copiado abajo. Es como que esas cosas no se cambiaron a la nueva UI. Y el copiado me aparece con el color de antes. Y las opciones de la carpeta al grabar también."
- L2 (2026-12-10) User: "Claro, sí, sí. Chequea bien qué cosas quedaron en el medio que no hicimos de las que habíamos dicho que íbamos a hacer. Hace un recuento, hacelas y publicala. Como la versión 5.1. O sea, la que le sigue más un punto."
- L3 (2026-12-10) User, with screenshots of Apariencia and Capturas y video: "Algo en lo que quiero que trabajemos también es en estos apartados internos. Hay que mejorar la estética porque es básicamente la estética que tenía antes, nada más que le cambiaste tipo la disposición en la que estaba antes y solamente le cambiamos la estética y los colores. Hay que tratar de cambiar todas esas. Te mando dos ejemplos. Espero que hay que cambiar todos los apartados internamente."
- L4 Recount of approved but not built (Engram #784, #792): the island (Flujo states, hides when idle), the Atajos keyboard map, the tray P3 (matte black, glass keys, continuous light, no bottom bar). 0.5.0 shipped only the Settings look; settings-redesign S1 had put the other windows out of scope without telling the user.
- L5 (2026-12-10) User: "Claro, cuando termines, traeme las maquetas de los rediseños internos. Lo demás sí, publicábelo y todo. Pero lo de los rediseños internos hay que ponerlo bien, así que andá trayéndome eso."
- L6 (2026-12-10) T1-T4 checks: tsc clean; vitest 80 files / 521 passed; cargo test --lib 593 passed / 1 ignored (after the v3 migration). Browser preview: island listening, transcribing and pasted states; keyboard map lights Alt+Shift+S on hover over Captura; tray P3 with the light running on Dictado; toast "Copiado" neutral. Next: T6 release 0.5.1, then T5 mockups.
- L7 (2026-12-10) Released 0.5.1: release script checks typecheck, vitest 80 files / 521 passed, cargo 593 passed / 1 ignored; installer names Lightsper 0.5.1; published as Latest 2026-12-11T02:04:41Z with 4 assets; latest.json 0.5.1; branch and tag v0.5.1 pushed to origin/feat/captiontool-v1. The .atl edits stay in stash@{0}. Next: verdict on the inner-sections mockup round 1.
