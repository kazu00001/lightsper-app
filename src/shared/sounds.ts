// Recording start/end sounds, synthesized with WebAudio (no audio files, no
// licensing, zero decode latency). 10 pairs for the "Laboratorio de sonido".

import { app } from "./api";

export interface SoundPair {
  id: string;
  name: string;
  description: string;
}

export const SOUND_PAIRS: SoundPair[] = [
  { id: "original", name: "Lightsper Original", description: "Dos notas suaves que suben al empezar y bajan al terminar." },
  { id: "breeze", name: "Brisa", description: "Las mismas dos notas, una octava más arriba y más livianas." },
  { id: "velvet", name: "Terciopelo", description: "Grave y cálido, entra despacio." },
  { id: "aurora", name: "Aurora", description: "Un intervalo dulce con un brillo que queda flotando." },
  { id: "lumen", name: "Lumen", description: "Tres notas que se encienden una tras otra." },
  { id: "echo", name: "Eco", description: "El original, con un eco lejano." },
  { id: "dew", name: "Rocío", description: "Un paso corto y delicado." },
  { id: "cloud", name: "Nube", description: "Dos notas con un leve brillo de coro." },
  { id: "serene", name: "Sereno", description: "Un salto de cuarta, con colas largas." },
  { id: "halo", name: "Halo", description: "Un salto de octava que se abre." },
];

/** The pair to play and show: one saved before the current set (an id that
 *  no longer exists) is the original. */
export function resolvePair(id: string): string {
  return SOUND_PAIRS.some((p) => p.id === id) ? id : "original";
}

let ctx: AudioContext | null = null;

// A running AudioContext keeps an audio stream open and renders silence all
// day, even with nothing to play. It sleeps after a quiet spell and wakes on
// the next sound; it stays awake while a sound must be instant (a recording
// is running and its stop sound will follow). Dictations often come a minute
// or so apart, so the spell is long enough for the next start sound not to
// wait for the device.
const SLEEP_AFTER_MS = 120_000;
let sleepTimer: ReturnType<typeof setTimeout> | undefined;
let keptAwake = false;
/** The engine has run once, so the browser lets it wake again: only then is
 *  it put to sleep (a blocked engine must not be left asleep and mute). */
let canWake = false;
/** When a start sound was asked of an engine that was not running: how long
 *  it waits goes to the log. */
let waitingSince: number | null = null;

function reportWait() {
  if (waitingSince === null) return;
  const ms = Math.round(performance.now() - waitingSince);
  waitingSince = null;
  try {
    void app.clientLog("warn", `latency: start sound waited ${ms}ms for the audio engine`).catch(() => {});
  } catch {
    /* a measurement must never cost the sound */
  }
}

function scheduleSleep() {
  clearTimeout(sleepTimer);
  if (keptAwake) return;
  sleepTimer = setTimeout(() => {
    if (ctx && canWake && !keptAwake && ctx.state === "running") void ctx.suspend().catch(() => {});
  }, SLEEP_AFTER_MS);
}

function audio(): AudioContext {
  if (!ctx) {
    const c = new AudioContext({ latencyHint: "interactive" });
    c.onstatechange = () => {
      if (c.state !== "running") return;
      canWake = true;
      reportWait();
    };
    ctx = c;
  }
  if (ctx.state === "running") canWake = true;
  else void ctx.resume().catch(() => {});
  scheduleSleep();
  return ctx;
}

/** Create the AudioContext early so the first sound plays instantly. */
export function warmUpSounds(): void {
  try {
    audio();
  } catch {
    /* no audio device */
  }
}

/** Keep the engine awake (a recording runs: its stop sound must be instant);
 *  released, it sleeps after a quiet spell. */
export function keepSoundsAwake(on: boolean): void {
  keptAwake = on;
  if (on) warmUpSounds();
  else scheduleSleep();
}

export interface Tone {
  type: OscillatorType;
  freq: number;
  /** Frequency at the end of the tone (glide). */
  to?: number;
  at: number;
  dur: number;
  gain: number;
  attack?: number;
}

function play(tones: Tone[], volume: number, noise?: Noise) {
  const ac = audio();
  const t0 = ac.currentTime + 0.005;
  const master = ac.createGain();
  master.gain.value = Math.max(0, Math.min(1, volume));
  master.connect(ac.destination);
  for (const t of tones) {
    const o = ac.createOscillator();
    const g = ac.createGain();
    o.type = t.type;
    o.frequency.setValueAtTime(t.freq, t0 + t.at);
    if (t.to) o.frequency.exponentialRampToValueAtTime(t.to, t0 + t.at + t.dur);
    const a = t.attack ?? 0.006;
    g.gain.setValueAtTime(0.0001, t0 + t.at);
    g.gain.exponentialRampToValueAtTime(t.gain, t0 + t.at + a);
    g.gain.exponentialRampToValueAtTime(0.0001, t0 + t.at + t.dur);
    o.connect(g).connect(master);
    o.start(t0 + t.at);
    o.stop(t0 + t.at + t.dur + 0.02);
  }
  if (noise) {
    const len = Math.ceil(ac.sampleRate * noise.dur);
    const buf = ac.createBuffer(1, len, ac.sampleRate);
    const ch = buf.getChannelData(0);
    for (let i = 0; i < len; i++) ch[i] = (Math.random() * 2 - 1) * (1 - i / len);
    const src = ac.createBufferSource();
    src.buffer = buf;
    const hp = ac.createBiquadFilter();
    hp.type = "highpass";
    hp.frequency.value = noise.hp;
    const g = ac.createGain();
    g.gain.value = noise.gain;
    src.connect(hp).connect(g).connect(master);
    src.start(t0 + noise.at);
  }
}

type Noise = { at: number; dur: number; gain: number; hp: number };
type Recipe = (start: boolean) => [Tone[], Noise?];

/** Every pair is a variation of the original: soft notes that rise to start
 *  and fall to end. `notes` go low to high; the end plays them reversed. */
function notes(
  freqs: number[],
  { gap = 0.07, dur = 0.14, gain = 0.32, attack = 0.008, type = "sine" as OscillatorType, overtone = 0, detune = 0, echo = 0 } = {},
): Recipe {
  return (start) => {
    const seq = start ? freqs : [...freqs].reverse();
    const tones: Tone[] = [];
    seq.forEach((f, i) => {
      const at = i * gap;
      const d = dur + (i === seq.length - 1 ? 0.04 : 0);
      const g = gain * (i === 0 ? 1 : 0.9);
      tones.push({ type, freq: f, at, dur: d, gain: g, attack });
      if (overtone) tones.push({ type: "sine", freq: f * 2, at, dur: d * 0.7, gain: g * overtone, attack });
      if (detune) tones.push({ type: "sine", freq: f + detune, at, dur: d, gain: g * 0.45, attack });
      if (echo) tones.push({ type: "sine", freq: f, at: at + echo, dur: d, gain: g * 0.22, attack });
    });
    return [tones];
  };
}

const RECIPES: Record<string, Recipe> = {
  original: (s) => [
    s
      ? [
          { type: "sine", freq: 660, at: 0, dur: 0.12, gain: 0.35 },
          { type: "sine", freq: 990, at: 0.07, dur: 0.16, gain: 0.3 },
        ]
      : [
          { type: "sine", freq: 990, at: 0, dur: 0.12, gain: 0.3 },
          { type: "sine", freq: 660, at: 0.07, dur: 0.18, gain: 0.32 },
        ],
  ],
  breeze: notes([1320, 1980], { gain: 0.22, dur: 0.12, type: "triangle" }),
  velvet: notes([330, 495], { gain: 0.34, dur: 0.2, attack: 0.02, gap: 0.09 }),
  aurora: notes([660, 831], { gain: 0.3, dur: 0.22, overtone: 0.18, gap: 0.08 }),
  lumen: notes([660, 831, 990], { gain: 0.28, dur: 0.11, gap: 0.06 }),
  echo: notes([660, 990], { gain: 0.32, dur: 0.12, echo: 0.2 }),
  dew: notes([784, 880], { gain: 0.26, dur: 0.1, gap: 0.055, type: "triangle" }),
  cloud: notes([587, 880], { gain: 0.28, dur: 0.18, detune: 3, attack: 0.012 }),
  serene: notes([523, 698], { gain: 0.3, dur: 0.3, gap: 0.1, attack: 0.014 }),
  halo: notes([523, 1046], { gain: 0.28, dur: 0.18, overtone: 0.12, gap: 0.08 }),
};

/** The tones of one sound (exported for tests). */
export function recipeOf(pairId: string, start: boolean): [Tone[], Noise?] {
  return (RECIPES[resolvePair(pairId)] ?? RECIPES.original)(start);
}

/** Play the start (true) or end (false) sound of a pair. */
export function playSound(pairId: string, start: boolean, volume: number): void {
  try {
    waitingSince = start && ctx?.state !== "running" ? performance.now() : null;
    const [tones, noise] = recipeOf(pairId, start);
    play(tones, volume, noise);
  } catch {
    /* audio unavailable: silently skip */
  }
}
