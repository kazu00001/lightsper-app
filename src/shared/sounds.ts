// Recording start/end sounds, synthesized with WebAudio (no audio files, no
// licensing, zero decode latency). 10 pairs for the "Laboratorio de sonido".

export interface SoundPair {
  id: string;
  name: string;
  description: string;
}

export const SOUND_PAIRS: SoundPair[] = [
  { id: "original", name: "Lightsper Original", description: "Dos notas suaves que suben al empezar y bajan al terminar." },
  { id: "crystal", name: "Cristal", description: "Un toque de copa, claro y corto." },
  { id: "wood", name: "Madera", description: "Golpe seco de bloque de madera." },
  { id: "marimba", name: "Marimba", description: "Nota cálida con un rebote breve." },
  { id: "key", name: "Tecla", description: "Clic mecánico, discreto." },
  { id: "pulse", name: "Pulso", description: "Latido grave que no distrae." },
  { id: "spark", name: "Destello", description: "Brillo agudo y veloz." },
  { id: "orbit", name: "Órbita", description: "Barrido que gira y se apaga." },
  { id: "bubble", name: "Burbuja", description: "Gota redonda que sube." },
  { id: "bell", name: "Campana", description: "Campanita lejana con eco corto." },
];

let ctx: AudioContext | null = null;

// A running AudioContext keeps an audio stream open and renders silence all
// day, even with nothing to play. It sleeps after a quiet spell and wakes on
// the next sound; it stays awake while a sound must be instant (a recording
// is running and its stop sound will follow).
const SLEEP_AFTER_MS = 20_000;
let sleepTimer: ReturnType<typeof setTimeout> | undefined;
let keptAwake = false;
/** The engine has run once, so the browser lets it wake again: only then is
 *  it put to sleep (a blocked engine must not be left asleep and mute). */
let canWake = false;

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
      if (c.state === "running") canWake = true;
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

interface Tone {
  type: OscillatorType;
  freq: number;
  /** Frequency at the end of the tone (glide). */
  to?: number;
  at: number;
  dur: number;
  gain: number;
  attack?: number;
}

function play(tones: Tone[], volume: number, noise?: { at: number; dur: number; gain: number; hp: number }) {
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

type Recipe = (start: boolean) => [Tone[], { at: number; dur: number; gain: number; hp: number }?];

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
  crystal: (s) => [
    [
      { type: "sine", freq: s ? 2093 : 1568, at: 0, dur: 0.35, gain: 0.22, attack: 0.002 },
      { type: "sine", freq: s ? 3136 : 2349, at: 0, dur: 0.22, gain: 0.08, attack: 0.002 },
    ],
  ],
  wood: (s) => [[{ type: "triangle", freq: s ? 520 : 380, to: s ? 480 : 340, at: 0, dur: 0.07, gain: 0.5, attack: 0.001 }]],
  marimba: (s) => [
    [
      { type: "sine", freq: s ? 523 : 392, at: 0, dur: 0.28, gain: 0.4, attack: 0.002 },
      { type: "sine", freq: (s ? 523 : 392) * 4, at: 0, dur: 0.06, gain: 0.1, attack: 0.001 },
    ],
  ],
  key: () => [[{ type: "square", freq: 1800, at: 0, dur: 0.018, gain: 0.08, attack: 0.001 }], { at: 0, dur: 0.03, gain: 0.25, hp: 2500 }],
  pulse: (s) => [[{ type: "sine", freq: s ? 140 : 110, to: s ? 180 : 80, at: 0, dur: 0.16, gain: 0.6 }]],
  spark: (s) => [
    [
      { type: "triangle", freq: s ? 2400 : 3200, to: s ? 3600 : 2000, at: 0, dur: 0.1, gain: 0.16, attack: 0.002 },
    ],
  ],
  orbit: (s) => [[{ type: "sine", freq: s ? 300 : 900, to: s ? 900 : 300, at: 0, dur: 0.24, gain: 0.25, attack: 0.02 }]],
  bubble: (s) => [[{ type: "sine", freq: s ? 420 : 900, to: s ? 1100 : 380, at: 0, dur: 0.12, gain: 0.32, attack: 0.004 }]],
  bell: (s) => [
    [
      { type: "sine", freq: s ? 1318 : 988, at: 0, dur: 0.6, gain: 0.2, attack: 0.002 },
      { type: "sine", freq: (s ? 1318 : 988) * 2.76, at: 0, dur: 0.25, gain: 0.05, attack: 0.002 },
      { type: "sine", freq: s ? 1318 : 988, at: 0.18, dur: 0.4, gain: 0.06, attack: 0.002 },
    ],
  ],
};

/** Play the start (true) or end (false) sound of a pair. */
export function playSound(pairId: string, start: boolean, volume: number): void {
  try {
    const recipe = RECIPES[pairId] ?? RECIPES.original;
    const [tones, noise] = recipe(start);
    play(tones, volume, noise);
  } catch {
    /* audio unavailable: silently skip */
  }
}
