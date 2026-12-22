import { describe, expect, it } from "vitest";
import { Envelope, Flow, FramePace, VoiceTrigger, rimPoint } from "./flow";

describe("rimPoint", () => {
  it("starts at the top centre and runs clockwise", () => {
    const top = rimPoint(0, 200, 48);
    expect(top.x).toBeCloseTo(100);
    expect(top.y).toBeCloseTo(0);
    // A quarter of the way round is on the right half.
    expect(rimPoint(0.25, 200, 48).x).toBeGreaterThan(150);
    // Halfway round is the bottom centre.
    const half = rimPoint(0.5, 200, 48);
    expect(half.x).toBeCloseTo(100);
    expect(half.y).toBeCloseTo(48);
  });
});

describe("VoiceTrigger", () => {
  it("fires when the voice rises above 0.5 after dropping under 0.3", () => {
    const t = new VoiceTrigger();
    expect(t.step(0.6, 0)).toBe(true);
    // Still loud: no second pulse.
    expect(t.step(0.7, 400)).toBe(false);
    // A pause re-arms it.
    t.step(0.2, 500);
    expect(t.step(0.6, 900)).toBe(true);
  });

  it("waits at least 320 ms between pulses", () => {
    const t = new VoiceTrigger();
    expect(t.step(0.6, 0)).toBe(true);
    t.step(0.1, 100);
    expect(t.step(0.6, 200)).toBe(false);
    t.step(0.1, 250);
    expect(t.step(0.6, 400)).toBe(true);
  });
});

describe("Envelope", () => {
  it("rises fast and falls slowly, so the light never flickers", () => {
    const e = new Envelope();
    e.step(1, 90);
    const up = e.value;
    expect(up).toBeGreaterThan(0.55);
    e.step(0, 90);
    // After the same time it has fallen far less than it rose.
    expect(up - e.value).toBeLessThan(up * 0.25);
  });
});

describe("Flow", () => {
  it("a pulse travels clockwise and fades over its lap", () => {
    const f = new Flow(120);
    f.emit({ a: 1, v: 0.2 });
    // Just past the top centre, so the brightest segment is unambiguous.
    f.tick(100);
    const lit = (w: number[]) => w.indexOf(Math.max(...w));
    const first = f.levels();
    f.tick(1000);
    const later = f.levels();
    expect(lit(later)).toBeGreaterThan(lit(first));
    expect(Math.max(...later)).toBeLessThan(Math.max(...first));
  });

  it("a finished pulse is dropped", () => {
    const f = new Flow(60);
    f.emit({ a: 1, v: 1 });
    f.tick(1100);
    expect(Math.max(...f.levels())).toBe(0);
  });

  it("the done pulse is green and holds the whole rim lit", () => {
    const f = new Flow(60);
    f.emit({ a: 1, v: 0.9, green: true, hold: true });
    f.tick(600);
    expect(f.greens().some((g) => g > 0.5)).toBe(true);
    f.base = 0.85;
    f.tick(16);
    expect(Math.min(...f.greens())).toBeGreaterThanOrEqual(0.85);
  });
});

describe("FramePace", () => {
  it("counts the frames, the late ones and the longest wait", () => {
    const p = new FramePace();
    for (const t of [0, 16, 33, 50, 130, 146, 200]) p.frame(t);
    expect(p.summary()).toEqual({ frames: 6, late: 2, worstMs: 80 });
  });
  it("does not count the time the page was hidden as a late frame", () => {
    const p = new FramePace();
    p.frame(0);
    p.frame(16);
    p.pause();
    p.frame(9000);
    p.frame(9016);
    expect(p.summary()).toEqual({ frames: 2, late: 0, worstMs: 16 });
  });
  it("has nothing to say without two frames", () => {
    const p = new FramePace();
    expect(p.summary()).toBeNull();
    p.frame(5);
    expect(p.summary()).toBeNull();
  });
});
