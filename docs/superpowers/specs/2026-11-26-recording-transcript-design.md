# Recording transcript attached to the video

## Intent
CaptionTool is a vibecoding tool. After a screen recording, the user pastes the
video into an AI chat, and the AI should also get what was said, with timestamps,
so it can match each sentence to a moment in the video.

User (2026-11-26): "quiero que al terminar la grabacion y vaya a pegar el video
tambien se pegue en el mismo momento la transcripcion".

## Behavior
- Stop → the mic audio is transcribed with the dictation engine (Groq or local
  whisper.cpp), with segment timestamps.
- A Markdown file `<video name>.md` is written next to the video:
  ```
  # Transcripción — Grabación 2026-11-26 2243.mp4 (0:40)

  [00:00] First sentence.
  [00:07] Second sentence.
  ```
  `[h:mm:ss]` once the video passes one hour.
- The clipboard gets the video and the `.md` together, in one write, only after
  the transcript is ready. A toast "Transcribiendo…" shows while waiting.
- No mic audio, no speech, or setting off → the video is copied alone, as today.
- Transcription fails (no Groq key, local model missing, network) → the video is
  copied alone and a toast explains why.
- Setting: Configuración → Grabación → "Adjuntar transcripción", on by default.

## Approaches
- Segment timestamps from the engines (Groq `verbose_json`, whisper.cpp `-oj`)
  — chosen: one request per chunk, as today, with sentence-level timing.
- Many short chunks, timestamp = chunk start — rejected: many sequential
  requests, slower, and coarser timing.
- `.srt` — rejected: repeats indexes and end times, almost twice the tokens for
  an AI, with nothing it needs.
- Copy the video first, add the transcript later — rejected by the user: both
  must paste together.

## Left to the builder
- Silence trimming is skipped in timed mode (it would shift timestamps).
- Dictionary rules and hallucination filtering apply per segment.
