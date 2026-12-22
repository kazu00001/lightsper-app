// The island's "Flujo" light (approved design): soft pulses that leave the
// top centre and run clockwise round the island's border.
//
// - Listening: a pulse leaves each time you start speaking (VoiceTrigger).
// - Transcribing: pulses leave on their own at an even pace.
// - Done: one green pulse runs a full lap, then the whole rim lights green.
//
// Pure and DOM-free so it can be tested; Island.tsx draws it on a canvas.

/** A point on the island's stadium-shaped border. `u` in 0..1 goes round
 *  clockwise from the top centre; `w` × `h` is the island box. */
export function rimPoint(u: number, w: number, h: number): { x: number; y: number } {
  const r = h / 2;
  const sl = Math.max(0, w - h);
  const arc = Math.PI * r;
  const per = 2 * sl + 2 * arc;
  let s = (((u % 1) + 1) % 1) * per + sl / 2;
  s %= per;
  if (s < sl) return { x: r + s, y: 0 };
  s -= sl;
  if (s < arc) {
    const t = -Math.PI / 2 + s / r;
    return { x: r + sl + r * Math.cos(t), y: r + r * Math.sin(t) };
  }
  s -= arc;
  if (s < sl) return { x: r + sl - s, y: h };
  s -= sl;
  const t = Math.PI / 2 + s / r;
  return { x: r + r * Math.cos(t), y: r + r * Math.sin(t) };
}

/** Smooths the microphone level: rises in about 90 ms, falls over about
 *  500 ms, so nothing driven by the voice ever flickers. */
export class Envelope {
  value = 0;
  step(target: number, dtMs: number): number {
    const tau = target > this.value ? 90 : 500;
    this.value += (target - this.value) * (1 - Math.exp(-Math.max(0, dtMs) / tau));
    return this.value;
  }
}

/** One pulse per start of speech: the voice must rise above 0.5 after having
 *  dropped under 0.3, at most once every 320 ms. */
export class VoiceTrigger {
  private armed = true;
  private last = -Infinity;
  step(env: number, nowMs: number): boolean {
    let fire = false;
    if (this.armed && env > 0.5 && nowMs - this.last >= 320) {
      fire = true;
      this.armed = false;
      this.last = nowMs;
    }
    if (env < 0.3) this.armed = true;
    return fire;
  }
}

export interface Pulse {
  /** Position round the rim, 0..1. */
  u: number;
  /** Brightness at birth. */
  a: number;
  /** Laps per second. */
  v: number;
  /** How fast it fades over its lap (0 = never). */
  decay: number;
  green: boolean;
  /** At the end of its lap it stays and fades out over 250 ms. */
  hold: boolean;
}

export class Flow {
  /** A steady green over the whole rim (the end of "done"). */
  base = 0;
  private pulses: Pulse[] = [];
  private light: number[];
  private green: number[];

  constructor(readonly segments = 160) {
    this.light = new Array(segments).fill(0);
    this.green = new Array(segments).fill(0);
  }

  emit(p: Partial<Pulse>): void {
    // The green done pulse keeps its brightness for the whole lap.
    this.pulses.push({ u: 0, a: 0.8, v: 0.2, decay: p.green ? 0 : 1.2, green: false, hold: false, ...p });
  }

  clear(): void {
    this.pulses = [];
    this.base = 0;
  }

  /** Whether a held green pulse has finished its lap. */
  get lapDone(): boolean {
    return this.pulses.some((p) => p.green && p.hold && p.u >= 1);
  }

  tick(dtMs: number): void {
    for (const p of this.pulses) {
      p.u += (dtMs / 1000) * p.v;
      if (p.u >= 1) {
        if (p.hold) {
          p.u = 1;
          p.a -= dtMs / 250;
        } else p.a = 0;
      }
    }
    this.pulses = this.pulses.filter((p) => p.a > 0);
    for (let i = 0; i < this.segments; i++) {
      const u = (i + 0.5) / this.segments;
      let l = 0;
      let g = 0;
      for (const p of this.pulses) {
        let d = Math.abs(u - p.u);
        d = Math.min(d, 1 - d);
        const k = d / 0.03;
        const val = p.a * Math.pow(Math.max(0, 1 - p.u), p.decay) * Math.exp(-k * k);
        if (p.green) g += val;
        else l += val;
      }
      this.light[i] = Math.min(1, l);
      this.green[i] = Math.min(1, g + this.base);
    }
  }

  /** Turquoise light per segment, 0..1. */
  levels(): number[] {
    return [...this.light];
  }

  /** Green light per segment, 0..1. */
  greens(): number[] {
    return [...this.green];
  }
}

/** A frame later than this is one the eye sees as a stutter. */
const LATE_MS = 50;

export interface Pace {
  frames: number;
  late: number;
  worstMs: number;
}

/** How evenly the frames of an animation came. */
export class FramePace {
  private last: number | null = null;
  private frames = 0;
  private late = 0;
  private worst = 0;

  frame(now: number): void {
    if (this.last !== null) {
      const gap = now - this.last;
      this.frames++;
      if (gap > LATE_MS) this.late++;
      this.worst = Math.max(this.worst, gap);
    }
    this.last = now;
  }

  /** Frames stop while the page is hidden: the next one is not late. */
  pause(): void {
    this.last = null;
  }

  summary(): Pace | null {
    return this.frames ? { frames: this.frames, late: this.late, worstMs: Math.round(this.worst) } : null;
  }
}
