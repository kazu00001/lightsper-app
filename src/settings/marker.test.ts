import { describe, expect, it } from "vitest";
import { markerMove, markerToggleFrames } from "./marker";

const ROW = 36;

describe("markerMove", () => {
  it("slides to a neighbor a couple of rows away", () => {
    expect(markerMove(0, ROW, ROW)).toBe("slide");
    expect(markerMove(ROW * 3, ROW, ROW)).toBe("slide");
  });
  it("does not travel across the whole list: far jumps fade in place", () => {
    expect(markerMove(0, ROW * 9, ROW)).toBe("fade");
    expect(markerMove(ROW * 9, 0, ROW)).toBe("fade");
  });
  it("appears in place when there was no previous item, and hides when the item is not in the list", () => {
    expect(markerMove(null, ROW, ROW)).toBe("appear");
    expect(markerMove(ROW, null, ROW)).toBe("hide");
  });
  it("stays put when the item did not move", () => {
    expect(markerMove(ROW, ROW, ROW)).toBe("none");
  });
});

describe("markerToggleFrames", () => {
  // The sheet slides for a while after a collapse or expand, but the rail
  // already has its new width, so the tab can't stay joined to the sheet.
  it("keeps the active tab hidden while the sheet slides, then fades it in", () => {
    const frames = markerToggleFrames();
    expect(frames[0].opacity).toBe(0);
    const held = frames.find((f) => f.offset !== undefined);
    expect(held?.opacity).toBe(0);
    expect(held?.offset).toBeGreaterThanOrEqual(0.5);
    expect(frames[frames.length - 1].opacity).toBe(1);
  });
});
