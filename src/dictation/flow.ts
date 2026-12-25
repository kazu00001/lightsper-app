// The island's "Flujo" light (approved design): soft pulses that leave the
// top centre and run clockwise round the island's border.
//
// - Listening: a pulse leaves each time you start speaking (VoiceTrigger).
// - Transcribing: pulses leave on their own at an even pace.
// - Done: one green pulse runs a full lap, then the whole rim lights green.
//
// Pure and DOM-free so it can be tested; Island.tsx draws it on a canvas.

/** A point on the island's stadium-shaped border. `u` in 0..1 goes round
 *  clockwise from the top centre; `w` × `h` is the island box. `out` receives
 *  the point, so a frame loop can ask for hundreds without making objects. */
export function rimPoint(u: number, w: number, h: number, out = { x: 0, y: 0 }): { x: number; y: number } {
  const r = h / 2;
  const sl = Math.max(0, w - h);
  const arc = Math.PI * r;
  const per = 2 * sl + 2 * arc;
  let s = (((u % 1) + 1) % 1) * per + sl / 2;
  s %= per;
  const at = (x: number, y: number) => {
    out.x = x;
    out.y = y;
    return out;
  };
  if (s < sl) return at(r + s, 0);
  s -= sl;
  if (s < arc) {
    const t = -Math.PI / 2 + s / r;
    return at(r + sl + r * Math.cos(t), r + r * Math.sin(t));
  }
  s -= arc;
  if (s < sl) return at(r + sl - s, h);
  s -= sl;
  const t = Math.PI / 2 + s / r;
  return at(r + r * Math.cos(t), r + r * Math.sin(t));
}

/** The CSS `cubic-bezier()` curve as a function of time 0..1, for motion that
 *  has to be driven frame by frame (the island's shape and its light). */
export function cubicBezier(x1: number, y1: number, x2: number, y2: number): (x: number) => number {
  const axis = (a: number, b: number, t: number) => ((1 - 3 * b + 3 * a) * t + (3 * b - 6 * a)) * t * t + 3 * a * t;
  return (x) => {
    if (x <= 0) return 0;
    if (x >= 1) return 1;
    // x(t) only grows, so halving the interval always finds t.
    let lo = 0;
    let hi = 1;
    for (let i = 0; i < 20; i++) {
      const mid = (lo + hi) / 2;
      if (axis(x1, x2, mid) < x) lo = mid;
      else hi = mid;
    }
    return axis(y1, y2, (lo + hi) / 2);
  };
}

/** Smooths the microphone level: rises in about 45 ms, so it answers the
 *  voice, and falls over about 500 ms, so nothing driven by it flickers. */
export class Envelope {
  value = 0;
  step(target: number, dtMs: number): number {
    const tau = target > this.value ? 45 : 500;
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
  /** Turquoise light per segment, 0..1; rewritten in place on every tick. */
  readonly light: number[];
  /** Green light per segment, 0..1; rewritten in place on every tick. */
  readonly green: number[];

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
    for (let i = 0; i < this.pulses.length; i++) {
      const p = this.pulses[i];
      if (p.green && p.hold && p.u >= 1) return true;
    }
    return false;
  }

  tick(dtMs: number): void {
    // Finished pulses are compacted away in place: nothing is allocated here,
    // this runs on every frame.
    const pulses = this.pulses;
    let kept = 0;
    for (let j = 0; j < pulses.length; j++) {
      const p = pulses[j];
      p.u += (dtMs / 1000) * p.v;
      if (p.u >= 1) {
        if (p.hold) {
          p.u = 1;
          p.a -= dtMs / 250;
        } else p.a = 0;
      }
      if (p.a > 0) pulses[kept++] = p;
    }
    pulses.length = kept;
    for (let i = 0; i < this.segments; i++) {
      const u = (i + 0.5) / this.segments;
      let l = 0;
      let g = 0;
      for (let j = 0; j < kept; j++) {
        const p = pulses[j];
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

  /** A copy of `light`. */
  levels(): number[] {
    return [...this.light];
  }

  /** A copy of `green`. */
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
  /** 95 % of the frames came within this many ms, to one decimal. */
  p95: number;
}

/** Gaps are counted in 0.1 ms steps up to here; longer ones share one step. */
const GAP_STEPS = 2000;

/** How evenly the frames of an animation came. */
export class FramePace {
  private last: number | null = null;
  private frames = 0;
  private late = 0;
  private worst = 0;
  /** How many gaps fell on each step: a fixed size however long it runs. */
  private gaps = new Uint32Array(GAP_STEPS + 2);

  frame(now: number): void {
    if (this.last !== null) {
      const gap = now - this.last;
      this.frames++;
      if (gap > LATE_MS) this.late++;
      this.worst = Math.max(this.worst, gap);
      this.gaps[Math.min(GAP_STEPS + 1, Math.round(gap * 10))]++;
    }
    this.last = now;
  }

  /** Frames stop while the page is hidden: the next one is not late. */
  pause(): void {
    this.last = null;
  }

  summary(): Pace | null {
    return this.frames ? { frames: this.frames, late: this.late, worstMs: Math.round(this.worst), p95: this.p95() } : null;
  }

  private p95(): number {
    const want = Math.ceil(this.frames * 0.95);
    let seen = 0;
    for (let i = 0; i <= GAP_STEPS; i++) {
      seen += this.gaps[i];
      if (seen >= want) return i / 10;
    }
    return Math.round(this.worst * 10) / 10;
  }
}
