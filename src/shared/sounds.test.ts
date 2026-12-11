// The sound engine sleeps when nothing has played for a while, so an idle app
// keeps no audio stream open, and it is awake whenever a sound must be instant.

import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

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
  FakeContext.made = [];
  FakeContext.autoplay = true;
  vi.stubGlobal("AudioContext", FakeContext);
});
afterEach(() => {
  vi.useRealTimers();
  vi.unstubAllGlobals();
});

describe("sound engine sleep", () => {
  it("sleeps 20 s after the last sound and wakes for the next one", async () => {
    const s = await load();
    s.warmUpSounds();
    await flush();
    s.playSound("original", true, 0.5);
    const ctx = FakeContext.made[0];
    await vi.advanceTimersByTimeAsync(19_000);
    expect(ctx.state).toBe("running");
    await vi.advanceTimersByTimeAsync(1_000);
    expect(ctx.state).toBe("suspended");
    s.playSound("original", false, 0.5);
    expect(ctx.state).toBe("running");
    expect(FakeContext.made).toHaveLength(1);
  });

  it("stays awake while kept awake, then sleeps 20 s after release", async () => {
    const s = await load();
    s.keepSoundsAwake(true);
    await flush();
    const ctx = FakeContext.made[0];
    await vi.advanceTimersByTimeAsync(120_000);
    expect(ctx.suspends).toBe(0);
    s.keepSoundsAwake(false);
    await vi.advanceTimersByTimeAsync(20_000);
    expect(ctx.state).toBe("suspended");
  });

  it("never puts to sleep an engine that was never allowed to run", async () => {
    FakeContext.autoplay = false;
    const s = await load();
    s.warmUpSounds();
    await vi.advanceTimersByTimeAsync(60_000);
    expect(FakeContext.made[0].suspends).toBe(0);
  });
});
