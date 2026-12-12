import { describe, expect, it } from "vitest";
import { glideFrom, markerMove, markerSlideFrames, markerToggleFrames } from "./marker";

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

describe("markerSlideFrames", () => {
  const scaleY = (f: Keyframe) => Number(/scaleY\(([\d.]+)\)/.exec(String(f.transform))?.[1] ?? 1);
  const y = (f: Keyframe) => Number(/translateY\((-?[\d.]+)px\)/.exec(String(f.transform))?.[1]);

  // The light stretches along the rail while it travels, like a streak, and
  // is its own size again when it lands.
  it("stretches the light mid-way and lands at its own size on the new item", () => {
    const frames = markerSlideFrames(0, ROW * 2, ROW);
    expect(y(frames[0])).toBe(0);
    expect(scaleY(frames[0])).toBe(1);
    const peak = Math.max(...frames.map(scaleY));
    expect(peak).toBeGreaterThan(1.1);
    expect(y(frames[frames.length - 1])).toBe(ROW * 2);
    expect(scaleY(frames[frames.length - 1])).toBe(1);
  });
  it("stretches more for a longer hop, up to a limit", () => {
    const peak = (to: number) => Math.max(...markerSlideFrames(0, to, ROW).map(scaleY));
    expect(peak(ROW * 2)).toBeGreaterThan(peak(ROW));
    expect(peak(ROW * 30)).toBeLessThanOrEqual(1.5);
  });
  it("moves through the middle on the way, in either direction", () => {
    const up = markerSlideFrames(ROW * 3, 0, ROW);
    const mid = up.slice(1, -1).map(y);
    expect(mid.every((v) => v < ROW * 3 && v > 0)).toBe(true);
  });
});

describe("glideFrom", () => {
  const box = (x: number, y: number, w = 16, h = 16) => ({ left: x, top: y, width: w, height: h });

  // Collapsing the rail moves each icon sideways and up (the group titles
  // shrink), so the glide must start from both offsets, not just the side.
  it("starts the glide from the old place on both axes", () => {
    expect(glideFrom(box(38, 148), box(35, 130))).toBe("translate(3px, 18px)");
  });
  it("skips an icon that was not on screen before (hidden by the search)", () => {
    expect(glideFrom(box(0, 0, 0, 0), box(35, 130))).toBeNull();
  });
  it("skips moves too small to see", () => {
    expect(glideFrom(box(35.2, 130.3), box(35, 130))).toBeNull();
  });
});
