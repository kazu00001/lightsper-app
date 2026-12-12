# Lightsper Model v1 on Parakeet

Objective: replace the local engine (whisper.cpp + Large v3 Turbo) with Parakeet TDT 0.6B v3 as "Lightsper Model v1", keeping every app option and the dictionary, with versioned model updates that download only what changed.
Branch: feat/lightsper-model-parakeet. Delivery: ask-on-risk. Tests: vitest (frontend), cargo test --lib (src-tauri).

## Specs

- S1 Switch the local model to Parakeet and improve it: "yo lo que quiero es cambiar al modelo para kit Mejorar el modelo para kit"
- S2 Everything else stays the same: "Y que todo el resto de opciones que tengo en la app queden igual"
- S3 The dictionary keeps working: "Que no se pierda de diccionario"
- S4 Local only, not the cloud API: "No te hablo de lo de API sino de los modelos locales claramente, ¿no? Porque no tiene API parakeet"
- S5 Named Lightsper Model with versions: "quiero que le pongas likes per model y nada ponele b1 si querés y vamos sacando mejoras como v2 o v3 y que se vayas actualizando el modelo"
- S6 Updates apply without reinstalling the whole model: "que no se tenga que instalar el modelo de todo de nuevo cuando se saque una utilización del modelo sino que ya se aplique al modelo"
- S7 Standing rule: nothing may add perceptible wait ("no quiero resignar segundos").
- Assumption (owner told): a retrained encoder can only ship as a full download of that piece; config, hotwords, correction data and decoder/joiner ship small.

## Tasks

| ID | Specs | Route | Status | Evidence |
|---|---|---|---|---|
| T1 Side-by-side test: Parakeet (sherpa-onnx int8) vs current on the same Spanish audio: errors, latency, RAM, hotwords | S1 S3 S7 | inline | done | L4 |
| T2 Engine: resident Parakeet runtime, install flow, current model kept as fallback until v1 is installed | S1 S2 S4 S7 | inline | done | 28a6225, L5 |
| T3 Dictionary: hotword boosting + phonetic correction after transcription; rules unchanged | S3 | inline | done | 28a6225, L5 |
| T4 Parity: languages es/en/pt/auto, file transcription with timestamps | S2 | inline | partial | 28a6225, L6 |
| T5 Versioned model manifest; per-part download of only changed pieces | S5 S6 | inline | done | 28a6225, L5 |
| T6 Checks, Novedades card, release, measurement | S1-S7 | inline | open | |

## Log

- L1 (2026-12-12) "O sea, yo lo que quiero es cambiar al modelo para kit Mejorar el modelo para kit ¿Entendés? Y que todo el resto de opciones que tengo en la app queden igual, ¿ok? Que no se pierda de diccionario y no es nada de eso ¿Vos podés lograr eso?" then "Ok, pero entonces si lo podés hacer quiero que lo hagas. No te hablo de lo de API sino de los modelos locales claramente, ¿no? Porque no tiene API parakeet"
- L2 (2026-12-12) "quiero que le pongas likes per model y nada ponele b1 si querés y vamos sacando mejoras como v2 o v3 y que se vayas actualizando el modelo. Tienes que ver también eso que no se tenga que instalar el modelo de todo de nuevo cuando se saque una utilización del modelo sino que ya se aplique al modelo."
- L3 Current engine: whisper.cpp b5907 CLI + resident whisper-server (dictation/local.rs, resident.rs), model ggml-large-v3-turbo-q5_0; languages es/en/pt/auto; dictionary words go in as a Whisper prompt (frame_prompt). Parakeet v3 covers es/en/pt; hotwords in sherpa-onnx need modified_beam_search and are unconfirmed for Parakeet TDT (T1 checks).
- L4 (2026-12-12) T1 results on the owner's PC (8 threads, CPU). FLEURS es_419 dev, first 40 clips (452 s): Whisper Turbo q5_0 with the app's flags 3.7% WER, 335 s (whisper-cli without audio_ctx, so slower than the app); Parakeet TDT v3 int8 greedy 4.5% WER, 58-62 s (about 5.5x faster). Parakeet misses more rare/foreign words (caza->casa, Asia->hacia). 8 TTS sentences with 10 hard names: Whisper with its prompt 7/10; Parakeet greedy 3/10; hotwords score 7 gets 6/10 but invents `Slack` dozens of times in leading silence (normal-speech WER 4.5% -> 10.2%); score 3 leaves normal speech at 4.5% with no invented words and gets 4/10. Score 3 + sound-based correction (prototype: Spanish sound key + edit distance <= len/4, common words skipped) reaches 8/10 with 0 of 40 normal clips changed. Hotwords need the dictionary tokenized with the model's pieces (no bpe.vocab ships; greedy longest match on tokens.txt works). Peak private RAM per run of small clips about 1.2 GB for both engines. Prototype bug to avoid: a two-word span must not swallow a function word (`a Vercel` -> `Vercel`).
- L5 (2026-12-12) Owner: "Sí, seguí con Parakeet". Built in 28a6225. Engine runs in-process through the official sherpa-onnx 2.0.4 Rust crate (shared feature); sherpa-onnx-c-api.dll is delay-loaded (build.rs) and pre-loaded by full path with LoadLibraryExW from the model folder, so the installer does not grow and a missing library is an error, never a crash. Model files open by 8.3 short path (accented user folders). Probe on the owner's PC: load 2.2-2.6 s (while you speak), 690 MB loaded, 1.24 GB peak while decoding, 18 MB after drop; 4.4 s audio in 0.51 s, 30 s in 3.4 s (beam search). Audio over 30 s is cut at pauses. Manifest PARTS (engine tar.bz2 from the sherpa-onnx release, encoder/decoder/joiner/tokens pinned to HF commit ed5d7456), installed.json records each part's hash; plan() downloads only missing or changed parts; a complete older set keeps dictating; at start an outdated install updates in the background after 30 s (toast "Lightsper Model se actualizó a vN."); engine versions get their own engine-<sha12> folder because a loaded DLL cannot be replaced. Settings id "lightsper" (old ids normalize to it); whisper.cpp kept only as legacy fallback and deleted after v1 installs. Dictionary: rules_words (enabled targets, <=3 words, <=40 chars) -> hotwords (score 3) + soundfix. Real-engine test through app code (ignored test, env vars): d06 "Kastubsky" -> Kaszubski, d07 "Grop" -> Groq, 404 ms. Checks: cargo test --lib 712 pass + 1 ignored (passes with the model), vitest 670 pass, tsc clean. Risk: item 5 (new native dependency, build link flags) and item 3 (persisted local_model value changes, normalized on load). No independent verifier: the owner declined agents this session; real-app check instead (T6).
- L6 (2026-12-12) Languages: Parakeet picks the language itself (es/en/pt among 25); the language setting no longer constrains the local engine. English checked with a Windows voice (2 sentences correct, "three thirty" -> "330"). Portuguese not checked locally (no pt voice or audio on this PC); supported per the model card. File transcription uses token timestamps -> sentences (tested with a unit test; not yet run on a real file in the app).
