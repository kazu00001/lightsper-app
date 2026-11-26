import { describe, expect, it } from "vitest";
import { elapsedNow } from "./recApi";

describe("elapsedNow", () => {
  it("advances only while recording and ticking", () => {
    expect(elapsedNow({ phase: "recording", elapsedMs: 5000, ticking: true }, 1000, 1750)).toBe(5750);
    expect(elapsedNow({ phase: "recording", elapsedMs: 5000, ticking: false }, 1000, 1750)).toBe(5000);
    expect(elapsedNow({ phase: "paused", elapsedMs: 5000, ticking: true }, 1000, 9000)).toBe(5000);
  });

  it("treats a missing ticking flag as running and never goes back in time", () => {
    expect(elapsedNow({ phase: "recording", elapsedMs: 10, ticking: undefined }, 1000, 1100)).toBe(110);
    expect(elapsedNow({ phase: "recording", elapsedMs: 10, ticking: true }, 1000, 900)).toBe(10);
  });
});
