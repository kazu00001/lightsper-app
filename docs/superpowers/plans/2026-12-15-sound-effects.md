# Sound Effects in Dictation Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** While dictating, holding a user-set hotkey records a mouth sound as a WAV attachment and leaves a `[sonido N]` marker in the pasted text.

**Architecture:** A new hotkey action sends key down/up to the running dictation session. The session loop diverts raw mic blocks to a clip while the key is held and records the marker position in the speech buffer. When the session has clips, finalize skips the streaming uploader, transcribes the speech pieces between markers in parallel, joins them with markers, and writes the clips as WAV files. The paste step pastes the files first and then the text.

**Tech Stack:** Rust (Tauri 2, `src-tauri`), React 19 + TypeScript, vitest, `cargo test`.

**Spec:** `docs/superpowers/specs/2026-12-15-sound-effects-design.md`

## Global Constraints

- No default shortcut: `hotkeys.sound_effect` defaults to `""`; while empty the feature is off.
- A dictation where the key is never held behaves exactly as today (same uploader path, same polish, same paste).
- Sound audio never reaches Groq or the local model.
- Marker text `[sonido N]` / files `sonido-N.wav` when `settings.ui_language == "es"`; `[sound N]` / `sound-N.wav` when `"en"`. N starts at 1.
- WAV files at the microphone's own sample rate (the `rate` the session was started with), mono.
- Clips shorter than 150 ms are dropped (accidental tap), together with their marker.
- Files live in `paths::temp_dir(app)/<session id>/`; the existing startup sweep (`temp_sweep::start`, 24 h) removes them.
- UI copy in Spanish voseo; code, comments, tests in English. No status dots, no flicker.
- Commits: Conventional Commits, no AI attribution lines.
- Never stage `.atl/*` or `odd/tasks/product-polish.md`.

## Review Focus

1. Only sounds, no words: the result is the markers alone plus the files, not "no se escuchó nada" and not the dead-mic error. Test in Task 3.
2. Dictation cancelled (Escape / discard) while the key is held: no files written, nothing pasted. Test in Task 2.
3. Sound key pressed when no dictation runs: nothing happens, no error toast. Test in Task 2.
4. Target app refuses files (Claude today): the text with markers still pastes. Manual check in Task 6.
5. "Mantener apretado para hablar" on: holding the sound key does not stop the dictation. Test in Task 1.

---

### Task 1: Settings field and hotkey action

**Files:**
- Modify: `src-tauri/src/settings.rs` (`Hotkeys` struct ~line 200, its `Default`, tests)
- Modify: `src-tauri/src/hotkeys.rs` (`Action`, `active`, `label`, `get`, `patch_key`, `pressed`, `released_action`, tests)

**Interfaces:**
- Produces: `Hotkeys.sound_effect: String` (serde `soundEffect`, `#[serde(default)]`), `Action::SoundEffect`, calls `crate::dictation::sound_key(app: &AppHandle, down: bool)` (defined in Task 2; add a `#[cfg(not(feature = "dictation"))]`-safe call site like the others).

- [ ] **Step 1: Write the failing tests** in `settings.rs` and `hotkeys.rs`:

```rust
#[test]
fn the_sound_effect_hotkey_starts_empty() {
    assert_eq!(Settings::default().hotkeys.sound_effect, "");
}

#[test]
fn an_empty_sound_effect_hotkey_is_not_registered() {
    let s = Settings::default();
    assert!(Action::active(&s).contains(&Action::SoundEffect));
    assert!(!to_register(&Action::active(&s), &s.hotkeys, true).iter().any(|(a, _)| *a == Action::SoundEffect));
}

#[test]
fn the_sound_effect_key_is_never_timed_as_hold_to_talk() {
    assert!(!times_hold(true, Action::SoundEffect));
}
```

(Adapt the `to_register` call to its real signature/return shape; the assertion is "SoundEffect is not among the registered pairs".)

- [ ] **Step 2: Run** `cd src-tauri && CARGO_TARGET_DIR=C:/Users/franc/.cache/ctt cargo test --lib sound_effect` — expected: FAIL (field/variant missing).

- [ ] **Step 3: Implement.** Add the field (default `""`), the variant, label `"efecto de sonido"`, patch key `"soundEffect"`. `active()` always includes it (the empty-accel filter already keeps it unregistered). In `pressed`, `Action::SoundEffect` calls `sound_key(app, true)` before the hold-to-talk branch and returns; in `released_action`, `Action::SoundEffect` calls `sound_key(app, false)` regardless of hold-to-talk. `run()` gets a no-op arm for it.

- [ ] **Step 4: Run** the same command plus the full `cargo test --lib` — expected: PASS, 0 warnings.

- [ ] **Step 5: Commit** `feat(dictation): add the sound effect hotkey (no default)`

---

### Task 2: Capture clips during the session

**Files:**
- Create: `src-tauri/src/dictation/sounds.rs` (pure clip bookkeeping + WAV naming)
- Modify: `src-tauri/src/dictation/mod.rs` (export `sound_key`), `src-tauri/src/dictation/session.rs` (`Ctl`, `session_thread` loop, new `pub fn sound_key`)
- Modify: `src-tauri/src/dictation/dsp.rs` (`pub fn wav_bytes_at(samples: &[f32], rate: u32) -> Vec<u8>`; `wav_bytes` delegates to it with 16 000)

**Interfaces:**
- Consumes: `Action::SoundEffect` wiring from Task 1.
- Produces:
  - `pub struct SoundTake { pub rate: u32, pub marks: Vec<usize>, pub clips: Vec<Vec<f32>> }` with `fn new(rate: u32) -> Self`, `fn begin(&mut self, speech_len: usize)`, `fn feed(&mut self, raw: &[f32])`, `fn end(&mut self)`, `fn holding(&self) -> bool`, `fn is_empty(&self) -> bool`.
  - `pub const MIN_CLIP: Duration = Duration::from_millis(150);`
  - `pub fn clip_name(lang: &str, n: usize) -> String` and `pub fn marker(lang: &str, n: usize) -> String`.
  - `enum Ctl { …, Sound { down: bool } }`; `pub fn sound_key(app: &AppHandle, down: bool)` sends it only when a session is in the recording phase, otherwise returns silently.
  - Event `dictation:sound` (payload `bool`) emitted to the dictation window on begin/end.

- [ ] **Step 1: Write the failing tests** in `sounds.rs`:

```rust
#[test]
fn a_held_key_keeps_the_raw_audio_and_marks_where_it_was() {
    let mut t = SoundTake::new(48_000);
    t.begin(16_000);
    t.feed(&vec![0.1; 9_600]); // 200 ms at 48 kHz
    t.end();
    assert_eq!(t.marks, vec![16_000]);
    assert_eq!(t.clips.len(), 1);
    assert_eq!(t.clips[0].len(), 9_600);
}

#[test]
fn a_tap_shorter_than_150_ms_is_dropped_with_its_mark() {
    let mut t = SoundTake::new(48_000);
    t.begin(0);
    t.feed(&vec![0.1; 4_800]); // 100 ms
    t.end();
    assert!(t.is_empty());
}

#[test]
fn names_follow_the_ui_language() {
    assert_eq!(clip_name("es", 1), "sonido-1.wav");
    assert_eq!(marker("es", 2), "[sonido 2]");
    assert_eq!(clip_name("en", 1), "sound-1.wav");
    assert_eq!(marker("en", 3), "[sound 3]");
}
```

And in `dsp.rs`: `wav_bytes_at_writes_the_given_rate` — header bytes 24..28 equal `48_000u32.to_le_bytes()`.

- [ ] **Step 2: Run** `cargo test --lib sounds` — expected: FAIL (module missing).

- [ ] **Step 3: Implement** `sounds.rs` and `wav_bytes_at`. Then in `session_thread`: drain once per iteration; while `take.holding()` the raw block goes to `take.feed`, otherwise into `rs.process(…, &mut pcm)`. `Ctl::Sound { down: true }` → `take.begin(pcm.len())` and emit `dictation:sound` true; `down: false` → `take.end()` and emit false. `Ctl::Stop` ends a clip still held, then passes `take` to `finalize` (new last parameter `sounds: SoundTake`). `Ctl::Cancel` and `Disconnected` drop `take` (nothing written).

- [ ] **Step 4: Add the cancel test** (Review Focus 2/3) — in `session.rs` tests, the pure parts: `sound_key` on an idle state is a no-op (call the state-check helper you extract, e.g. `fn takes_sound(phase: Phase) -> bool`, assert false for `Idle`/`Transcribing`, true for `Recording`).

- [ ] **Step 5: Run** full `cargo test --lib` — expected: PASS.

- [ ] **Step 6: Commit** `feat(dictation): keep the audio of a held sound key as a clip`

---

### Task 3: Transcribe around the sounds and write the files

**Files:**
- Modify: `src-tauri/src/dictation/sounds.rs` (pure join/split helpers)
- Modify: `src-tauri/src/dictation/session.rs` (`finalize`, `Inner` gets `sound_files: Vec<PathBuf>`)

**Interfaces:**
- Consumes: `SoundTake`, `marker`, `clip_name`, `dsp::wav_bytes_at` (Task 2).
- Produces:
  - `pub fn pieces(speech_len: usize, marks: &[usize]) -> Vec<std::ops::Range<usize>>` — `marks.len() + 1` ranges covering `0..speech_len`.
  - `pub fn join(texts: &[Option<String>], lang: &str) -> String` — non-empty texts and markers in order, single spaces, trimmed.
  - `Inner.sound_files: Vec<PathBuf>` set for the current `gen` before `complete` runs (Task 4 reads it).

- [ ] **Step 1: Write the failing tests** in `sounds.rs`:

```rust
#[test]
fn speech_is_split_at_each_mark() {
    assert_eq!(pieces(100, &[30, 60]), vec![0..30, 30..60, 60..100]);
}

#[test]
fn markers_sit_between_the_spoken_pieces() {
    let t = [Some("Cuando bloqueás,".into()), Some("cuando pegás,".into()), None];
    assert_eq!(join(&t, "es"), "Cuando bloqueás, [sonido 1] cuando pegás, [sonido 2]");
}

#[test]
fn only_sounds_gives_only_markers() {
    assert_eq!(join(&[None, None], "es"), "[sonido 1]");
}
```

- [ ] **Step 2: Run** `cargo test --lib sounds` — expected: FAIL.

- [ ] **Step 3: Implement** the helpers. In `finalize`, when `!sounds.is_empty()`: abort the uploader; skip `is_silent_recording`; transcribe each piece with `transcribe_all` concurrently (`futures::future::join_all` or the runtime's equivalent); a piece whose error code is `no_speech` becomes `None`, any other error fails the dictation as today; run `finish_text` → `clean_end` → `dictation_text` on each `Some` piece; **skip AI polish** (it could rewrite the markers); `join` with `settings.ui_language`; write each clip with `wav_bytes_at(clip, sounds.rate)` to `temp_dir/<sid>/<clip_name>` and store the paths in `Inner.sound_files`. History stores the joined text. Without sounds, the code path is untouched.

- [ ] **Step 4: Run** full `cargo test --lib` — expected: PASS.

- [ ] **Step 5: Commit** `feat(dictation): transcribe around sound clips and save them as WAV`

---

### Task 4: Paste files, then text

**Files:**
- Modify: `src-tauri/src/dictation/paste.rs` (new `deliver_with_files`)
- Modify: `src-tauri/src/dictation/session.rs` (`complete` ~line 965)

**Interfaces:**
- Consumes: `Inner.sound_files` (Task 3), `platform::clipboard_set_files(paths, None, true)`, `platform::send_paste`, `platform::clipboard_snapshot/restore`.
- Produces: `pub fn deliver_with_files(text: &str, files: &[PathBuf], target: Option<&Target>, auto_copy: bool, auto_paste: bool, on_sent: impl FnOnce()) -> Delivery`.

- [ ] **Step 1: Implement.** Snapshot the user's clipboard once; focus the target as `deliver` does; put the files (transient) and send Ctrl+V; wait the same settle time `deliver` uses after a paste; then paste the text through the existing text path; restore the original snapshot (never the files). With `auto_paste` off, leave the text on the clipboard as `deliver` does today and skip the files paste. `complete` calls it when `sound_files` is non-empty, else `deliver` exactly as today.
- [ ] **Step 2: Run** full `cargo test --lib` — expected: PASS. (The Windows clipboard has no unit seam; Task 6 checks it live.)
- [ ] **Step 3: Commit** `feat(dictation): paste sound clips before the dictated text`

---

### Task 5: Settings row, overlay, Novedades

**Files:**
- Modify: `src/shared/types.ts` (`Hotkeys.soundEffect: string`, `HotkeyAction` adds `"soundEffect"`)
- Modify: `src/settings/sections/Hotkeys.tsx` (always-visible row, label "Efecto de sonido", no `defaultAccel`, one-line hint "Mantenelo apretado mientras dictás para grabar un sonido.")
- Modify: `src/dictation/App.tsx` (listen to `dictation:sound`; while true the indicator reads "Grabando sonido" instead of the level; no dot, no blinking)
- Modify: `src/whatsnew/changelog.json` (new entry for the release version: title "Efectos de sonido al dictar", body "Mantené un atajo mientras dictás y hacé un sonido: se pega como audio adjunto, con una marca en el texto. Configuralo en Atajos.")
- Test: `src/settings/sections/Hotkeys.test.tsx`, `src/dictation/App.test.tsx`

- [ ] **Step 1: Write the failing tests:** Hotkeys renders a "Efecto de sonido" field whose value is empty by default; App shows "Grabando sonido" after `listeners.get("dictation:sound")!(true)` and hides it after `(false)`.
- [ ] **Step 2: Run** `npx vitest run src/settings/sections/Hotkeys.test.tsx src/dictation/App.test.tsx` — expected: FAIL.
- [ ] **Step 3: Implement** the four file changes.
- [ ] **Step 4: Run** `npx vitest run` and `npx tsc --noEmit -p tsconfig.json` — expected: all pass.
- [ ] **Step 5: Commit** `feat(dictation): sound effect hotkey row, overlay label and Novedades card`

---

### Task 6: Build, install, live check

- [ ] **Step 1:** Build with `npx tauri build --config "$SP/noupd.json"` (no signing keys) and install via `run_in_terminal`, backing up settings first.
- [ ] **Step 2:** Confirm in the installed app: the "Efecto de sonido" row is empty; a normal dictation still pastes as before; the logs show no new errors.
- [ ] **Step 3:** Ask the owner to set the shortcut and try it in Codex and Claude (Review Focus 1, 4, 5). The agent never records or plays the owner's voice.
