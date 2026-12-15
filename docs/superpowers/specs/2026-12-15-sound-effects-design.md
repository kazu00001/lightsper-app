# Sound effects in dictation — design

Date: 2026-12-15 · Status: approved · Size: small change (short design)

## Intent

While dictating to an AI (Codex, Claude), the owner wants to make a sound with
their mouth ("bonk", a growl, a hit) and have the AI *hear* it as a reference,
the way Superwhisper's "xQc mode" video shows. The sound is not meant to be
used as an asset; it is an example the AI can listen to. Claude cannot play
audio attachments yet; the owner wants the feature ready before every AI can.

## Goals

- A held key marks a sound while dictating; that stretch becomes an audio file
  instead of text.
- The pasted result is the transcript with a marker where each sound was, plus
  each sound as a file attachment.

## Non-goals

- Detecting sounds automatically (rejected: Whisper writes "bonk" as a word or
  invents text, so cuts would be wrong).
- Naming the sound from what it sounds like.
- Pasting file paths in the text instead of attachments (the owner chose
  attachments).

## Anti-goals

- A normal dictation (key never held) behaves exactly as today.
- A sound is never sent to the transcription engine and never shows up as
  invented words.

## Approaches considered

1. **Held key (chosen).** Reliable, works with Groq and the local model.
2. Automatic detection, like the video. Rejected for wrong cuts (see above).

Delivery: attachments (chosen) vs. text with file locations. The owner chose
attachments because the AI should listen to the sound, not reuse it.

## Design

- **Hotkey:** new action `soundEffect`, hold-to-mark, active only while a
  dictation is running. **No default shortcut** (owner's decision): it ships
  empty and the person sets it in the hotkeys section; while empty, the
  feature is off.
- **Capture:** audio between key down and key up goes to a clip, not to the
  transcript. Each clip is cut out of the speech audio; the speech pieces
  around it are transcribed separately (in parallel) and joined in order.
- **Marker text:** `[sonido 1]`, `[sonido 2]`… in the transcript, matching
  files `sonido-1.wav`, `sonido-2.wav`. Marker copy follows the UI language.
- **Files:** WAV at the microphone's own sample rate, saved in a Lightsper temp
  folder; deleted automatically after 24 h. *Builder's call.*
- **Paste:** files first (clipboard file list), then the text, then the user's
  clipboard is restored. If the target app refuses the files, the text still
  pastes with its markers.
- **Silence rules:** the speech-detection trim (`dsp::trim_silence`,
  `has_speech`) applies only to speech pieces, never to sound clips. A clip
  shorter than 150 ms is dropped (accidental tap).
- **Overlay:** while the key is held, the dictation overlay shows that a sound
  is being captured (no status dots, no flicker).
- **Novedades:** one card for the new feature.

## Left to the builder

- How clips are sliced from the session buffer and how parallel pieces are
  ordered.
- The exact overlay treatment, within the design rules above.
