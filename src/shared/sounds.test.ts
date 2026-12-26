// The sound engine sleeps when nothing has played for a while, so an idle app
// keeps no audio stream open, and it is awake whenever a sound must be instant.

import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

const clientLog = vi.fn(() => Promise.resolve(true));
vi.mock("./api", () => ({ app: { clientLog } }));

class FakeContext {
  static made: FakeContext[] = [];
  static autoplay = true;
  state: AudioContextState = "suspended";
  currentTime = 0;
  destination = {};
  onstatechange: (() => void) | null = null;
  suspends = 0;
  constructor() {
    FakeContext.made.push(this);
    if (FakeContext.autoplay) queueMicrotask(() => this.set("running"));
  }
  set(s: AudioContextState) {
    this.state = s;
    this.onstatechange?.();
  }
  resume() {
    if (FakeContext.autoplay) this.set("running");
    return Promise.resolve();
  }
  suspend() {
    this.suspends++;
    this.set("suspended");
    return Promise.resolve();
  }
  private param = () => ({ value: 0, setValueAtTime() {}, exponentialRampToValueAtTime() {} });
  createGain() {
    return { gain: this.param(), connect: (n: unknown) => n };
  }
  createOscillator() {
    return { type: "sine", frequency: this.param(), connect: (n: unknown) => n, start() {}, stop() {} };
  }
}

async function load() {
  vi.resetModules();
  return import("./sounds");
}
const flush = () => vi.advanceTimersByTimeAsync(0);

beforeEach(() => {
  vi.useFakeTimers();
  clientLog.mockClear();
  FakeContext.made = [];
  FakeContext.autoplay = true;
  vi.stubGlobal("AudioContext", FakeContext);
});
afterEach(() => {
  vi.useRealTimers();
  vi.unstubAllGlobals();
});

describe("sound engine sleep", () => {
  it("sleeps 2 min after the last sound and wakes for the next one", async () => {
    const s = await load();
    s.warmUpSounds();
    await flush();
    s.playSound("original", true, 0.5);
    const ctx = FakeContext.made[0];
    await vi.advanceTimersByTimeAsync(119_000);
    expect(ctx.state).toBe("running");
    await vi.advanceTimersByTimeAsync(1_000);
    expect(ctx.state).toBe("suspended");
    s.playSound("original", false, 0.5);
    expect(ctx.state).toBe("running");
    expect(FakeContext.made).toHaveLength(1);
  });

  it("stays awake while kept awake, then sleeps 2 min after release", async () => {
    const s = await load();
    s.keepSoundsAwake(true);
    await flush();
    const ctx = FakeContext.made[0];
    await vi.advanceTimersByTimeAsync(600_000);
    expect(ctx.suspends).toBe(0);
    s.keepSoundsAwake(false);
    await vi.advanceTimersByTimeAsync(120_000);
    expect(ctx.state).toBe("suspended");
  });

  it("never puts to sleep an engine that was never allowed to run", async () => {
    FakeContext.autoplay = false;
    const s = await load();
    s.warmUpSounds();
    await vi.advanceTimersByTimeAsync(300_000);
    expect(FakeContext.made[0].suspends).toBe(0);
  });

  it("logs how long a start sound waited for a sleeping engine", async () => {
    let now = 1000;
    vi.spyOn(performance, "now").mockImplementation(() => now);
    const s = await load();
    s.warmUpSounds();
    await flush();
    s.playSound("original", true, 0.5);
    expect(clientLog).not.toHaveBeenCalled();
    await vi.advanceTimersByTimeAsync(120_000);
    // Asleep: the device takes a while to open again.
    FakeContext.autoplay = false;
    const ctx = FakeContext.made[0];
    s.playSound("original", true, 0.5);
    now = 1180;
    ctx.set("running");
    expect(clientLog).toHaveBeenCalledExactlyOnceWith("warn", "latency: start sound waited 180ms for the audio engine");
    ctx.set("suspended");
    s.playSound("original", false, 0.5);
    ctx.set("running");
    expect(clientLog).toHaveBeenCalledTimes(1);
    vi.restoreAllMocks();
  });
});

describe("sound pairs: all variations of Lightsper Original", () => {
  it("are smooth: only soft waves, no noise burst and no hard attack", async () => {
    const { SOUND_PAIRS, recipeOf } = await import("./sounds");
    expect(SOUND_PAIRS[0].id).toBe("original");
    expect(SOUND_PAIRS).toHaveLength(10);
    for (const p of SOUND_PAIRS) {
      for (const start of [true, false]) {
        const [tones, noise] = recipeOf(p.id, start);
        expect(noise, p.id).toBeUndefined();
        for (const t of tones) {
          expect(["sine", "triangle"], p.id).toContain(t.type);
          expect(t.attack ?? 0.006, p.id).toBeGreaterThanOrEqual(0.006);
          expect(t.gain, p.id).toBeLessThanOrEqual(0.36);
        }
      }
    }
  });

  it("rise to start and fall to end, like the original", async () => {
    const { SOUND_PAIRS, recipeOf } = await import("./sounds");
    for (const p of SOUND_PAIRS) {
      const lead = (start: boolean) => recipeOf(p.id, start)[0].filter((t) => t.gain >= 0.1).sort((a, b) => a.at - b.at);
      const up = lead(true);
      const down = lead(false);
      expect(up[up.length - 1].freq, p.id).toBeGreaterThan(up[0].freq);
      expect(down[down.length - 1].freq, p.id).toBeLessThan(down[0].freq);
    }
  });

  it("a pair saved before the new set plays the original and is shown as it", async () => {
    const { resolvePair } = await import("./sounds");
    expect(resolvePair("wood")).toBe("original");
    expect(resolvePair("original")).toBe("original");
  });
});
