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

## Tasks

- [ ] T1 (S2) inline — language bug.
- [ ] T2 (S1) inline — resident whisper-server, lazy start, idle unload per level, job object, CLI fallback, RAM note. Risk: item 4 and 5.
- [ ] T3 (S3) inline — single "Lightsper Model" (ideas to owner first).
- [ ] T4 (S5) inline — no white focus box in the sidebar.
- [ ] T5 (S6) inline — sidebar collapse motion.
- [ ] T6 (S7) inline — "Transcribir un archivo" section.
- [ ] T7 (S15) inline — Novedades: three, then expandable.
- [ ] T8 (S17) inline — hotkeys help.
- [ ] T9 (S16) inline — sound buttons.
- [ ] T10 (S13) inline — colour picker.
- [ ] T11 (S14) inline — update download motion.
- [ ] T12 (S8) inline — feature card art.
- [ ] T13 (S9) inline — history paging.
- [ ] T14 (S10) inline — dictionary (ideas first).
- [ ] T15 (S11) inline — new sounds.
- [ ] T16 (S12) inline — folder names. Risk: item 1 (data location).
- [ ] T17 (S4) inline — power levels audit.
- [ ] T18 (S18, S19) — optimization pass and proposals.

## Log

- L1 (2026-12-11, owner): long request with 10 screenshots, quoted in S1-S19 (sidebar focus box, collapse button, Captura/Video/Hacia atrás cards, sound lab, Carpetas with CaptionTool paths, border colour picker, Novedades list, sound buttons, hotkeys help strip).
- L2: file transcription already exists in the recorder window (`src/recorder/App.tsx:279`, `dictation.transcribeFile`).
