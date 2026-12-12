# Local model and polish (round 2026-12-11)

Objective: make the local engine as fast and accurate as Groq (one Lightsper model), then the polish list the owner sent with screenshots.
Branch: `feat/epic-improvements`. Delivery: `ask-on-risk` (publish only when the owner says so). Tests: `npx vitest run`, `npx tsc --noEmit -p .`, `cargo test --lib` (src-tauri).

## Specs

- S1. Local model speed: "hay que agarrar y hacerlo ultra eficiente ok que sea lo mismo que usar el modelo de groq en nube pero al de instalar local"; "hay que lograr una una buena respuesta y mejor que la del modelo en la nube". Earlier approval: "que quede en segundo plano pero trata de que ese segundo plano sea lo mínimo indispensable para que sirva y que no se rompa nada y que también no gastes ram de más". The user must know it uses more RAM while active.
- S2. Language bug: "transcribía lo que yo decía en español lo transcribía bien pero en inglés así que eso tiene que ser un error del modelo local ok hay que arreglar eso".
- S3. One model: "Quiero que el método local no sea más el que aparece ahí, sino que aparezca un modelo nuevo editado por nosotros y que sea la única opción para el modelo local" ... "que se llame LightsPer Model o algo así. Que va a usar la base del large v3 turbo pero editada por nosotros y mejorada por nosotros." Owner asks for ideas on how far "un modelo propio de audio" can go.
- S4. Power levels: "ultra ahorro, liviano tienen que no romper nada de la aplicación ok tiene que ser lo mismo pero con esa falencia que le agregamos a propósito".
- S5. White focus box: "ese recuadro blanco no tiene que existir porque ya con la luz de la izquierda me gusta" (sidebar items and the collapse button).
- S6. Sidebar collapse: "hay que mejorar esa animación bastante".
- S7. Transcribe a file: "en el sector de tu espacio ponele ahí abajo transcribir un archivo como una opción de la sidebar ... que lo arrastres adentro de un recuadro ... Que no te aparezca una ventana aparte, sino dentro de esa misma ventana". (It exists today only inside the recorder window.)
- S8. Feature card art (Captura, Video, Hacia atrás): "quedaron muy de Apple y ya cambiamos esa visión ... Hacelo más con la estética actual".
- S9. History: "Es un historial infinito hacia abajo y aparece cargar 50 más Estaría bueno que busques una manera más cómoda".
- S10. Dictionary: "me parece muy incómodo agregar una palabra ... algún algoritmo dentro de la app que vaya detectando palabras que vos usás frecuentemente y que vos corregís" (ideas first).
- S11. Sounds: "el sonido que dice la[i]ghtsper original me gusta pero los demás son malísimos ... basate en el que me gustó original y trae variaciones ... que sean smooth".
- S12. Folder names: data and media folders show "CaptionTool" / com.captiontool.app; fix if every user sees it.
- S13. Border colour picker: "Hacé que sea más lindo de seleccionar ... Hacé algo más original ahí".
- S14. Update download: steps go by too fast and are from the old version: "hay que pensar en una versión mejor y una animación mejor".
- S15. Novedades list: "que te muestre las primeras tres y después que sea desplegable".
- S16. Sound buttons (Escuchar Inicio/Fin, Volumen): "Es como muy básico todavía ... hay que perfeccionarlos".
- S17. Hotkeys help: the hover hint goes next to the shortcuts, not the keyboard; "lo de que cada atajo tiene que ser distinto ... podrías explicarlo de otra manera"; the black steps strip: "busco una manera más estética".
- S18. After all of it: "una optimización completa del funcionamiento de la aplicación, para que cualquier delay que se haya agregado ... desaparezca", and faster cloud dictation; "Con el método local lo trabajamos aparte".
- S19. Proposals: recommendations for Diagnóstico, new optional features, and research on improving the current optional features.
- S20. Single-key hotkeys: "lo que tenemos que agregar sí o sí es que se pueda en dictado o en cualquier función que lleve un atajo seleccionar una sola tecla porque solamente combinaciones te dejan"; answer to which key: "Las dos cosas" (Ctrl, Alt or Shift alone, left and right apart, usable to hold and talk, never blocking typing; and any key alone with a warning for keys that type). Any key alone with the warning already exists; this adds the lone modifiers. Plus a Novedades card at the next release.

- S21: "ahora el programa está gastando demasiada RAM ... 600 o 700 ... No puede gastar tanto. Fijate que hay muchos subprocesos dentro del proceso main que tiene Lightsper"; then "Arreglalo directo".

## Tasks
- [x] T19 (S21) inline — RAM: toast and recording windows built on use and closed 30 s after hiding in every level; recording bar/frame load when a video capture opens. Risk: item 4. Verifier: one blocker (close skipped during a long save never retried) fixed. Not measured on the real app. Commits 0b6f5c1, 81eeb60.

- [x] T1 (S2) inline — language bug. Commit b0d8c56.
- [x] T2 (S1) inline — resident whisper-server, lazy start, idle unload per level, job object, CLI fallback, RAM note. Risk: item 4 and 5. Commit 40ae849, fd8e77f.
- [x] T3 (S3) inline — single "Lightsper Model" (option 1: Large v3 Turbo + Lightsper decoding). Older models keep dictating until it is installed, then are deleted. Commit b71fb04.
- [x] T4 (S5) inline — no white focus box in the sidebar. Commit 98e31b4.
- [x] T5 (S6) inline — sidebar collapse motion. Commit 98e31b4.
- [x] T6 (S7) inline — "Transcribir un archivo" section. Commit 6ad85a0.
- [x] T7 (S15) inline — Novedades: three, then expandable. Commit 36014bf.
- [x] T8 (S17) inline — hotkeys help. Commit 207dc53.
- [x] T9 (S16) inline — sound buttons. Commit 04d56cd.
- [ ] T10 (S13) inline — colour picker. Wheel built (9aa8d0d) and reverted at the owner's request (680a5d5); the original picker stays.
- [x] T11 (S14) inline — update download motion. Commit 3aebb57.
- [x] T12 (S8) inline — feature card art: matte wells lit turquoise, light slot on the chosen card. Commit 9d40028.
- [x] T13 (S9) inline — history paging. Commit 9cfb112.
- [x] T14 (S10) inline — dictionary learns: repeated fixes from transcript edits become suggested rules; capitalized uncommon words you keep saying become suggested vocabulary. Idea 3 (reading other apps) not built. Commit 485b15e.
- [x] T15 (S11) inline — new sounds. Commit 8bbf85b.
- [x] T16 (S12) inline — folder names: identifier com.lightsper.app, Pictures/Videos Lightsper, startup move + stored path rewrite with backups. Risk: items 1 and 5. Independent verifier: no blockers; minors fixed. Commits 9aab2d3, 27d945b.
- [x] T17 (S4) explorer map + inline fixes — power levels audit: countdown toast in Ultra ahorro, model kept while transcribing, no forced transitions. Low risks left: destroy/rebuild race of hidden windows, first recording overlays in Ultra ahorro, double press while the clipboard panel builds. Commit d3afc53.
- [x] T18 (S20) explorer map + inline — lone Ctrl/Alt/Shift hotkeys through the keyboard hook. Risk: item 4. Independent verifier: no blocker; fixed hold timing, release on reset, Alt mask once, lazy check. Known limits: mouse clicks with the modifier are not seen (Ctrl+click within 1 s fires a lone Ctrl tap), English UI shows Spanish side labels, a missed key-up heals after one press. Novedades card pending for the next release. Commits 13cb89b, c6c3926.
- [ ] T18 (S18, S19) — optimization pass and proposals.

## Log

- L1 (2026-12-11, owner): long request with 10 screenshots, quoted in S1-S19 (sidebar focus box, collapse button, Captura/Video/Hacia atrás cards, sound lab, Carpetas with CaptionTool paths, border colour picker, Novedades list, sound buttons, hotkeys help strip).
- L2: file transcription already exists in the recorder window (`src/recorder/App.tsx:279`, `dictation.transcribeFile`).
- L3 (2026-12-11, owner, about the wheel picker): "eso de los colores y su selector no me gusta, deja el q ya estaba". Reverted.
- L4: whisper-server.exe ships in the engine package (b5907). Resident engine verified by tests only, not on a real PC. Model hint said 1,6 GB; the real download is 575 MB (fixed).
- Next: T3 Lightsper Model (ideas to owner), T12 card art, T14 dictionary ideas, T16 folder rename (data migration, needs owner OK), T17 power audit, T18 optimization pass.
- L5 (2026-12-11, owner): "Sí, la opción 1". Option 2 (fine-tuning on Rioplatense audio) stays as a later idea.
- L6 (2026-12-11, owner): "Sí, renombralas". Not tested on a real install: the first start after updating does the move.
- L7 (2026-12-11, owner): "Sí, la 1 y la 2". Your-words uses a capital-letter rule plus a short built-in common-word list instead of a downloaded frequency list (no download needed).
- L8 (2026-12-11, owner): "Sí, seguí" (power levels audit). Read-only explorer mapped the levels; 3 real issues fixed, 4 low risks noted, nothing tested on the real app.
- L9 (2026-12-11, owner): "Sí, seguí" (single-key hotkeys). Owner had chosen "Las dos cosas" earlier; any key alone already existed, lone modifiers built.
- L10 (2026-12-12, owner): RAM complaint (S21), "Arreglalo directo". Measured v0.5.10: 17 processes, ~970 MB private, 11 renderers, GPU process 359 MB (172 MB shared, Intel iGPU, 2 monitors). Cloud-delay map done (no sleep to remove on the happy path); cloud work paused for RAM.
