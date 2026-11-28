# CaptionTool v1

Objective: build CaptionTool from scratch (Windows first, macOS-ready code): voice dictation, Lightshot-style captures, screen recording with replay buffer, clipboard history — all from the tray, hotkeys and a settings window.
Branch: `feat/captiontool-v1` · Delivery: `ask-on-risk` (local only, no remote yet) · Tests: `cargo test` (src-tauri), `npx vitest run` (frontend).
Stack: Tauri 2 + Rust + React 19/TypeScript (Vite multi-page). Contracts: `docs/contracts.md`.

## Specs

S0 (priority, from L3): "tene en cuenta q el usuario va a sufrir mas el delay y opciones poco pulidas, enfocate en eso". Latency budgets (measured, warm app):
- capture hotkey → frozen overlay visible: ≤ 120 ms (target 80 ms)
- tray click → custom menu visible: ≤ 60 ms (window prewarmed)
- clipboard hotkey → panel visible: ≤ 80 ms (prewarmed)
- dictation hotkey → mic recording + visual feedback: ≤ 120 ms
- Ctrl+C in editor → overlay gone ≤ 30 ms, clipboard filled ≤ 200 ms
- dictation stop → text pasted: one Groq round trip for the last chunk only (chunked streaming)
- every window prewarmed or opened without white flash; no layout jumps; every action gives feedback.
S1: Name is "CaptionTool" (L2: "arrancá con CaptionTool"). Never "Whispera".
S2: Lightshot-style capture frame (L1 + L2: "toma en cuenta el marco de lighshot"): freeze all monitors, dim outside, thin border, round handles, size label at the corner, vertical tools bar docked to the right of the selection and horizontal actions bar docked below, both flipping inward at screen edges; draggable/collapsible/orientable bars with "return to place". Full tool and shortcut list = L1 section 5 "Captura de imagen".
S3: Tray icon and custom menu = L1 section 1, verbatim behaviors and states ("Listo, Grabando, En pausa, Transcribiendo y Video en curso").
S4: Settings window = L1 section 2 (Preferencias, Tu espacio, Aplicación) with autosave indicators "Guardando…" / "Guardado automáticamente".
S5: Onboarding = L1 section 3 (es/en, 7 steps, Groq key guide, macOS permissions screen).
S6: Dictation = L1 section 4 (floating folder, controls, global toggle hotkey, smart paste, full recorder window, transcribe file).
S7: Screen recording = L1 section 5 "Grabación de video de pantalla" (area or full screen, "¿Qué querés grabar?", controls bar, move/resize while recording, double Escape, GPU encode with CPU fallback, video copied ready to paste with optional transcript).
S8: Trim video + replay buffer = L1 section 5 "Recortar video" and "Grabación hacia atrás" (5 s – 10 min, audio options, opens trimmer on save).
S9: Clipboard panel = L1 section 6 + clipboard settings in L1 section 2 "Portapapeles".
S10: Other details = L1 section 7 (short toasts "Copiado", "Elemento fijado", "Video copiado para pegar"; prewarm; reduced motion; privacy; settings migration; macOS equivalents).
S11: Hotkeys rules = L1 section 2 "Atajos" (four distinct hotkeys + replay hotkey, Escape reserved, conflict detection, missing-key detection, locked during recording, suspended while editing, "Impr Pant para CaptionTool").
S12: Updates and diagnostics = L1 section 2 "Actualizaciones" and "Diagnóstico".
S13 (from L5): "si laa carpeta da lag delay o cosas asi que afecten a la app y su funcionamiento busca otras alternativas". The floating dictation folder must never cost latency: compositor-only animation (transform/opacity), no per-frame JS, no SVG filters on animated layers, animations stop when hidden or idle; measured CPU while recording ≤ 3 % on this machine. If a folder model cannot meet it, ship a lighter indicator ("Píldora" minimal model) and make it the fallback.
Assumptions (mine, marked): UI copy in Spanish (the user's spec language and strings), onboarding bilingual es/en; macOS code paths compile-gated but untested; updater endpoint is a placeholder until the user picks a release host; ffmpeg is fetched/bundled as a tool for video; local Whisper runs whisper.cpp as a subprocess.

## Tasks

| ID | Specs | Route | Status | Commit |
|----|-------|-------|--------|--------|
| T0 | S0 S1 S3 S10 S11 S12 | inline (contracts, core, shared UI kit) | done | 8d472d2, 76db067 |
| T1 | S0 S2 | delegated writer A (parallel units) | done (live run pending) | 0580fe6 |
| T2 | S0 S6 | delegated writer B (parallel units) | partial: live latency, folder CPU, paste unproven | a3d63ce |
| T3 | S0 S7 S8 | delegated writer C (parallel units) | partial: ffmpeg runtime not run (download needs consent) | 12ecd87 |
| T4 | S0 S9 | delegated writer D (parallel units) | done (live run pending) | a564246 |
| T5 | S0 S3 S4 S5 | delegated writer E (parallel units) | done (live run pending) | 40c37b6 |
| T6 | all | inline seam check: full build, tests, live run with latency measurements | in progress | |

Route evidence: T1–T5 are independent units of behavior with disjoint edit surfaces, each several thousand lines, launched together → Writer trigger (a). T0 defines every seam first so the units can run in parallel.

## Log

L1 (2026-11-26, user, verbatim original request):

quiero crear una app con estas ideas, hacela desde 0 y tomate tu tiempo para hacerla bien de una, esas son todas mis ideas, quiero que al sacar capturas sea fluido toma en cuenta el marco de lighshot para eso. algo importante que no se llame whispera, ponele un nombre distinto teniendo en cuenta su funcionalidad

Whispera: todo lo que tiene la app
Whispera es una app de escritorio para Windows, con versión para Mac. Tiene cuatro grandes áreas: dictado por voz, capturas de imagen, grabación de video de pantalla (con grabación hacia atrás) y un portapapeles con historial. Todo se maneja desde el icono de la bandeja del sistema, con atajos de teclado y desde una ventana de configuración.

1. Icono de la bandeja (la flechita de Windows)
* Clic en el icono: abre un menú propio de Whispera, no el nativo de Windows.
   * Aparece al lado del cursor y se acomoda hacia adentro según dónde esté la barra de tareas.
   * Un segundo clic en el icono lo cierra.
   * El menú está precargado, así que el primer clic es instantáneo, y se cierra solo si hacés clic en otro lado.
* Encabezado: logo "Cristal", nombre de la app, versión y un estado en vivo con color. Los estados son Listo, Grabando, En pausa, Transcribiendo y Video en curso.
* Tres botones grandes, cada uno con su atajo dibujado como teclas:
   * Dictado: se ilumina mientras se graba.
   * Video: se ilumina con un video en curso.
   * Captura.
* Opciones del menú:
   * Portapapeles, con su atajo.
   * Transcribir archivo…
   * Configuración.
   * Buscar actualizaciones. Si hay una versión nueva cambia a "Actualizar Whispera", resaltado y con el número de versión.
   * Salir de Whispera, en rojo.
* Teclado: al abrirse toma el foco. Las flechas recorren las opciones en ciclo y Escape lo cierra.
* Aspecto: usa el mismo tema y fondo que la app, y su alto se ajusta al contenido.

2. Ventana principal (configuración)
* Ventana: tiene botones propios de minimizar, maximizar y cerrar.
* Barra lateral: se contrae y se expande con efecto de líquido. Muestra un aviso cuando hay actualización y tiene el botón "Abrir grabadora" abajo.
* Guardado automático: todo se guarda solo y cada sección muestra "Guardando…" o "Guardado automáticamente".
* Secciones: están agrupadas en Preferencias, Tu espacio y Aplicación.

Preferencias
Transcripción ("Tu voz, con tus preferencias")
* Motor:
   * Groq, en la nube, que necesita clave e internet.
   * Local, en la PC, sin internet y sin que el audio salga de la computadora. Requiere instalar un modelo.
* Modelo de Groq: Whisper Large v3 Turbo o Whisper Large v3.
* Idioma del audio: español, inglés, portugués o detección automática.
* Micrófono: el predeterminado del sistema o uno específico.
* Clave de Groq: se guarda en el almacén seguro del sistema y se muestra enmascarada.
* Opciones al terminar:
   * Copiar el texto automáticamente.
   * Pegarlo en el campo exacto donde estabas.
   * Transcribir mientras grabás, por tramos en segundo plano.
   * Reducir los silencios antes de enviar el audio.

Apariencia ("Tus indicadores, a tu manera")
* Temas de la app: Ciruela (por defecto), Arena, Azul noche, Bosque, Grafito y Pizarra.
* Fondo personalizado, con textos que se adaptan para mantener el contraste.
* Carpeta de dictado, con tres modelos:
   * Animada original, en violeta.
   * Metálica, que se puede teñir de cualquier color conservando los brillos.
   * Realista 3D, de obsidiana y oro.
* Ajustes de la carpeta:
   * Color, con paleta, selector de tono y brillo, código HEX y botón para volver al original.
   * Tamaño, de 60 % a 125 %.
   * Posición de los controles: derecha, izquierda, arriba o abajo.
   * Movimiento de los papeles: Ola o Escalera.
* Muestras de otros indicadores: la cámara de cine que se usa en capturas y video, y el icono de la bandeja en varios tamaños.
* Modo oculto de prototipos: sirve para simular una grabación con modo claro, oscuro o negro.

Atajos
* Cuatro atajos propios que tienen que ser distintos entre sí: dictado, captura de imagen, grabación de pantalla y portapapeles.
* Cómo se configuran: hacés clic en el campo y presionás la combinación.
* Validaciones:
   * Escape queda reservado para salir.
   * Avisa si otra app ya usa ese atajo.
   * Avisa si la tecla no existe en tu teclado.
   * No deja cambiar atajos durante una grabación.
   * Mientras editás, suelta los atajos actuales para que puedas escribirlos.
* Opción "Impr Pant para Whispera": la tecla Imprimir Pantalla pasa a abrir la captura de Whispera, y la de Windows se mueve a otra combinación.

Capturas y video
* Copiar al soltar: la captura va directo al portapapeles sin abrir el editor.
* Color del recuadro de selección, blanco por defecto.
* Sonido del video: sin audio, micrófono, sonido del sistema o ambos. Se puede elegir el dispositivo y actualizar la lista.
* Historial de capturas: las últimas 12 imágenes y videos, para volver a copiarlos o abrir el archivo.
* Videos pendientes de recuperación, por si una grabación falló.
* Grabación hacia atrás, que se explica en la sección 5.

Sonidos
* Sonidos de inicio y fin de grabación, con botones para escucharlos.
* Laboratorio de sonido:
   * 10 pares para elegir (Whispera Original, Cristal, Madera, Marimba, Tecla, Pulso, Destello, Órbita y otros), cada uno con una descripción corta.
   * Ajuste de volumen.
   * Créditos.

Tu espacio
Diccionario personal
* Reglas de corrección: cada regla dice "palabra detectada → corrección" y se aplica en cada transcripción.
* Gestión: agregar, editar, borrar, activar o desactivar cada regla, y buscar entre ellas.

Historial
* Dos pestañas: Transcripciones, y Capturas y videos.
* Transcripciones: tienen búsqueda, fecha y hora, y se cargan de a 50. Al abrir una podés editarla, copiarla y guardar los cambios.
* Borrado automático: las sesiones de audio y las transcripciones se eliminan solas a las 48 horas.

Portapapeles
* Qué guarda: lo que copiás en cualquier app (textos, enlaces, imágenes y archivos), todo local.
* Modo incógnito: pausa el historial y no guarda nada nuevo.
* Borrado automático: nunca, 24 h, 48 h, 7 días o 30 días. Lo fijado nunca se borra.
* Limpiar al reiniciar, dejando solo lo fijado.
* Capacidad máxima y color de fondo del panel.
* Voz de los videos:
   * Transcribe el micrófono de los videos con Groq.
   * Opcionalmente incluye esa transcripción al copiar el video.
* Abrir el estante.

Aplicación
Aplicación
* Iniciar con la computadora, oculta en la bandeja.

Actualizaciones
* Búsqueda automática al iniciar y cada media hora. Vos elegís cuándo instalar.
* Pasos visibles: buscando, al día, nueva versión, descargando con barra (mientras seguís usando la app), verificando la firma e instalando.
* "Actualizar y reiniciar": la app se cierra y vuelve a abrirse sola, sin perder la configuración ni el historial.
* Novedades de la versión.

Diagnóstico
* Vigilancia: si la interfaz deja de responder, la app la recupera sola.
* Botón para reiniciar Whispera.
* Registro de eventos de la sesión.

3. Primer uso
* Configuración guiada en español o inglés, con barra de progreso:
   1. Conectar Groq, validando la clave antes de guardarla.
   2. Elegir idioma y micrófono.
   3. Elegir el atajo.
   4. Activar el pegado en la ventana original.
   5. Elegir si arranca con la computadora.
   6. Leer la nota de privacidad: no hace falta una cuenta de Whispera.
   7. Cerrar con "Listo para dictar".
* Guía para sacar la clave de Groq, en 4 pasos ilustrados y con enlace a la consola.
* En Mac, pantalla de permisos (micrófono, grabación de pantalla y accesibilidad), con su estado y un botón a los ajustes del sistema.

4. Dictado por voz
* Grabadora flotante: la carpeta animada, que se puede arrastrar.
   * Los papeles se mueven mientras escucha, y la carpeta se abre y cierra mientras transcribe.
   * Muestra un reloj.
   * Al terminar, si el texto se pegó, la carpeta se cierra sin burbuja; si solo se copió o no se entregó, ofrece "Copiar transcripción".
   * Los errores aparecen en una burbuja que se puede tocar para ver detalles.
* Controles alrededor de la carpeta, que se despliegan con efecto líquido: silenciar, pausar o reanudar, y detener.
* Atajo global: se pulsa una vez para empezar y otra para terminar.
* Pegado inteligente:
   * Recuerda el campo exacto donde estabas escribiendo, incluso dentro de navegadores.
   * Vuelve ahí y pega una sola vez.
   * Si ese campo ya no existe, pega donde esté el foco en la misma ventana.
* Ventana de grabadora completa:
   * Grabar, detener y transcribir, o guardar sin transcribir.
   * Editar y copiar el texto, y reintentar la transcripción.
   * Ver los audios pendientes y abrir su carpeta.
* Transcribir archivo: arrastrás o elegís un audio (wav, mp3, ogg, flac, webm y otros) y lo transcribe para editarlo y copiarlo.

5. Capturas, video y grabación hacia atrás
Captura de imagen
* Selección:
   * La pantalla se congela en todos los monitores a la vez.
   * Arrastrás para elegir un área, y el resto se oscurece.
   * El recuadro tiene borde fino y puntos redondos para moverlo y cambiar su tamaño.
   * Ctrl+A selecciona la pantalla entera.
* Editor sobre la captura, con estas herramientas:
   * Puntero (tecla V).
   * Lápiz y resaltador.
   * Línea y flecha.
   * Formas: rectángulo, elipse, triángulo, rombo, hexágono y estrella.
   * Texto.
   * Difuminado, para tapar información.
   * Color y grosor del trazo.
   * Deshacer, rehacer, borrar lo seleccionado y borrar todo.
* Con una herramienta de dibujo elegida el recuadro queda fijo, para no moverlo sin querer al dibujar cerca del borde.
* Acciones: copiar, guardar, imprimir y volver a seleccionar.
   * Ctrl+C copia y cierra.
   * Ctrl+S guarda.
   * Ctrl+Z y Ctrl+Y deshacen y rehacen.
   * Escape cierra.
* Barra de herramientas flotante: se puede arrastrar, contraer, poner en horizontal o vertical y devolver a su lugar.

Grabación de video de pantalla
* Qué grabar: un área o una pantalla completa. Con varios monitores pregunta "¿Qué querés grabar?" y muestra el nombre de cada pantalla.
* Arranque: empieza al soltar la selección. Ni el recuadro ni los controles salen en el video.
* Barra de controles:
   * Tiempo grabado.
   * Pausar.
   * Sacar una foto del área grabada.
   * Dibujar encima mientras grabás.
   * Detener y guardar.
   * Cancelar y descartar.
* Se puede mover o achicar el área durante la grabación.
* Para terminar: se vuelve a pulsar el atajo. Escape necesita dos pulsaciones seguidas para no cortar por accidente.
* Rendimiento: usa la placa de video si hay una compatible y, si no, el procesador.
* Al terminar: el video queda copiado listo para pegar, opcionalmente con la transcripción de tu voz como texto adjunto.

Recortar video
* Elegir el tramo: marcás el inicio y el fin.
* Guardar: guarda solo ese tramo, con su transcripción si tiene audio.

Grabación hacia atrás
* Qué hace: graba en segundo plano el monitor principal. Con un atajo guardás lo que acaba de pasar.
* Configuración:
   * Carpeta donde se guardan los videos.
   * Atajo propio.
   * Duración: de 5 segundos a 10 minutos.
   * Audio: ninguno, el de la computadora, el micrófono o los dos.
   * Activar o desactivar.
* Al guardar: se abre el recortador para elegir el tramo.

6. Panel del portapapeles
* Panel flotante: se abre con su atajo o desde la bandeja y se cierra al hacer clic afuera.
* Filtros: todos, textos, enlaces, imágenes, videos y archivos.
* Búsqueda.
* Por elemento: copiar, fijar, editar la imagen en el editor de capturas, recortar el video, abrir su ubicación y eliminar con confirmación.
* Arrastrar y soltar: podés arrastrar elementos directo a otras apps.
* Orden: lo que volvés a copiar sube al principio.
* Estante.

7. Otros detalles
* Avisos cortos del tipo "Copiado", "Elemento fijado" o "Video copiado para pegar".
* Arranque rápido: precarga lo necesario para que la primera captura sea instantánea.
* Animaciones: respeta la opción del sistema para reducir el movimiento.
* Privacidad: las capturas y los videos se procesan en la PC. Si usás Groq, a la nube solo va el audio.
* Configuración guardada: se conserva al pasar de una versión anterior a una nueva.
* Mac: tiene los mismos equivalentes de bandeja, atajos, pegado y permisos.

L2 (2026-11-26, user, verbatim): dale, arrancá con CaptionTool. trata de oneshotearla, no le erres y revisa bien todo

L3 (2026-11-26, user, verbatim): tene en cuenta q el usuario va a sufrir mas el delay y opciones poco pulidas, enfocate en eso, porq sino todo muy lindo pero termina siendo una basura

L4 (2026-11-26, decision): Stack Tauri 2.12 + Rust 1.99 + React 19 + Vite 8. Toolchain present: VS 2022, Node 22, RTX 4060. No cmake → local Whisper via whisper.cpp prebuilt CLI subprocess, not whisper-rs. No ffmpeg on PATH → video tool manager fetches/bundles ffmpeg. Module seams: one generic `rpc` command dispatching to module handlers, `ct` custom protocol for frames/thumbnails, Cargo features per module with stubs so parallel writers compile in isolation.

L5 (2026-11-26, user, verbatim): si laa carpeta da lag delay o cosas asi que afecten a la app y su funcionamiento busca otras alternativas

L6 (2026-11-26, progress): T0 partial. Done: Rust core compiles clean, 24 unit tests pass (settings schema/merge/migration, hotkeys validation, tray placement, platform bitmap/BMP, rpc decode, status, secrets mask). Module stubs + Cargo features in place; build target dir moved to C:/Users/franc/.cache/ctt (MAX_PATH). Frontend shared: types.ts, rpc.ts, api.ts (contract), theme.css (6 themes), base.css, theme.ts, bootstrap.tsx, hotkeyFormat.ts. Icons generated from assets/crystal.svg.
Next: shared UI kit (src/shared/ui), sounds.ts, vite.config.ts multi-page + 12 html entries, tsconfig, docs/contracts.md; then launch writers A–E (T1–T5); then T6 live latency verification.

L7 (2026-11-26): T0 done. Core + UI kit committed (8d472d2, 76db067). Dev boot observed: "startup core ready in 804 ms", tray visible. Writers A-E launched in parallel (Writer trigger (a): five independent units with disjoint surfaces, each several files / 100+ lines).

L8 (2026-11-26): Writers A-E finished inside their surfaces. Seam check on all features: cargo test --lib 150 passed, cargo check 0 warnings, tsc 0 errors, vitest 111 passed (17 files), vite build OK. Core fixes from writer reports: monitor-name cache, onSelf() for window-targeted events, settings section via URL on first open, custom background dir re-allowed at startup (a3585dc). RDD assess: high_risk (process_boundary), 152 files / 28742 lines; consent relayed to user. Next: live run (ffmpeg 119 MB download needs user OK), latency measurements.

L9 (2026-11-26, user): "Claro q se active al iniciar y se desactive al terminar" — the microphone opens when a dictation starts and closes as soon as it ends (20 s warm stream and 200 ms pre-roll removed).

L10 (2026-11-26, T6 live test): Fixes from the live run.
- ffmpeg 9 rejects input `-thread_queue_size`, so it was removed.
- Hybrid GPU: the encoder now follows the DXGI adapter vendor; DDA works with QSV, first frame at 623 ms.
- `platform::hide_window` now really hides raw-shown windows.
- A tray popup blurred within 350 ms of opening refocuses instead of closing.
- favicon data URI added.

L11 (2026-11-26, user): "Sigue ese error y el de grabar también".
- Root causes:
  - Windows Text size 110 % (TextScaleFactor 0x6e) enlarges WebView2 content, but windows were sized without it. The tray lost its "Salir" row; the recbar lost its X button.
  - tao hides raw-shown windows on any flag change, so the frame's click-through poller hid the frame.
- Fix: `platform::web_px` / `text_scale` for overlay sizes, a `SetWindowRgn` ring for the frame (no poller), and recframe maps coordinates with devicePixelRatio.
- Checks: cargo test 159 passed, vitest 111 passed, tsc clean. Live re-test pending.

L12 (2026-11-26, live evidence): The tray log shows "page dpr 1.1, text 1.1", and the menu is now 374x478 (was 340x434). The text-size root cause is confirmed. The user's two test recordings started and stopped normally.

L13 (2026-11-26, user, verbatim): "quiero que al terminar la grabacion y vaya a pegar el video tambien se pegue en el mismo momento la transcripcion". Also "en el que consideres mejor para darle a la IA … es una herramienta de vibecoding".
- Design: docs/superpowers/specs/2026-11-26-recording-transcript-design.md.
- What was built:
  - Groq `verbose_json` and whisper.cpp `-oj` give per-sentence timestamps.
  - `<video>.md` is written next to the video.
  - On stop, the video and the `.md` are copied together once the transcript is ready.
  - Copying a video from history also attaches its `.md`.
  - Settings v2 migration turns "Voz de los videos" on.
- Checks: cargo test 169 passed, vitest 111 passed, tsc clean. Live test pending.

L14 (2026-11-27, user, verbatim): "eso que aparece ahí al terminar, que no aparezca, que directamente se pegue en el lugar de donde está la pantalla … ese cartelito que aparece ahí que se queda en la carpeta, que no aparezca más."
- After a dictation that was pasted, the folder closes at once with no bubble (session.rs `done_hide_after`, logic.ts `showDoneBubble`). When the text was only copied or not delivered, the bubble still offers "Copiar transcripción", since the user needs it to paste. Smart paste itself is unchanged.
- Checks: cargo test 171 passed, vitest 114 passed, tsc clean.

L15 (2026-11-27, user, verbatim): "Eso tampoco quiero que esté" (about the bubble "No escuchamos nada. Revisá el micrófono y probá de nuevo.").
- When nothing was heard (`no_speech`), the folder closes at once with no error bubble (session.rs `closes_silently`, logic.ts `showErrorBubble`). Other errors (no key, offline, mic unavailable) still show their bubble. The log showed both test dictations (3 s and 2 s) had no speech, so nothing was sent to transcribe.
- Checks: cargo test 172 passed, vitest 116 passed, tsc clean.
