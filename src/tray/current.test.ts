import { describe, expect, it } from "vitest";
import { CURRENT_REST, stepCurrent, type CurrentState } from "./current";

const run = (s: CurrentState, mode: "off" | "voice" | "busy", ms: number) => {
  for (let t = 0; t < ms; t += 16) s = stepCurrent(s, mode, 16);
  return s;
};

describe("the tray's turning light", () => {
  it("lights up and goes round while dictating", () => {
    const s = run(CURRENT_REST, "voice", 1000);
    expect(s.alpha).toBeGreaterThan(0.6);
    expect(s.angle).toBeGreaterThan(50);
  });

  it("speeds up for transcribing without jumping", () => {
    const a = run(CURRENT_REST, "voice", 1000);
    const b = stepCurrent(a, "busy", 16);
    // One frame later the light has moved on a little, not restarted.
    expect(b.angle - a.angle).toBeGreaterThan(0);
    expect(b.angle - a.angle).toBeLessThan(10);
    expect(run(a, "busy", 1000).speed).toBeGreaterThan(300);
  });

  it("fades out slowly when it stops", () => {
    const on = run(CURRENT_REST, "voice", 1000);
    expect(run(on, "off", 200).alpha).toBeGreaterThan(0.2);
    expect(run(on, "off", 3000).alpha).toBeLessThan(0.01);
  });
});
