import { describe, expect, it } from "vitest";
import { dragRect, toCss, toPhysical } from "./geometry";

const MON = { x: 1920, y: 0, w: 2560, h: 1440 };

describe("coordinates", () => {
  it("maps physical desktop px to CSS px of the monitor window and back", () => {
    const css = toCss({ x: 2120, y: 300, w: 800, h: 600 }, MON, 1.25);
    expect(css).toEqual({ x: 160, y: 240, w: 640, h: 480 });
    expect(toPhysical(css, MON, 1.25)).toEqual({ x: 2120, y: 300, w: 800, h: 600 });
  });
});

describe("dragRect", () => {
  const b = { x: 0, y: 0, w: 1000, h: 800 };
  const r = { x: 100, y: 100, w: 300, h: 200 };

  it("moves and stays inside the bounds", () => {
    expect(dragRect(r, "move", 50, -20, b, 40)).toEqual({ x: 150, y: 80, w: 300, h: 200 });
    expect(dragRect(r, "move", 5000, 5000, b, 40)).toEqual({ x: 700, y: 600, w: 300, h: 200 });
    expect(dragRect(r, "move", -5000, 0, b, 40)).toEqual({ x: 0, y: 100, w: 300, h: 200 });
  });

  it("resizes from edges and corners", () => {
    expect(dragRect(r, "e", 40, 0, b, 40)).toEqual({ x: 100, y: 100, w: 340, h: 200 });
    expect(dragRect(r, "nw", 20, 10, b, 40)).toEqual({ x: 120, y: 110, w: 280, h: 190 });
    expect(dragRect(r, "s", 0, 9999, b, 40)).toEqual({ x: 100, y: 100, w: 300, h: 700 });
  });

  it("never shrinks below the minimum or flips", () => {
    expect(dragRect(r, "w", 500, 0, b, 40)).toEqual({ x: 360, y: 100, w: 40, h: 200 });
    expect(dragRect(r, "n", 0, 500, b, 40)).toEqual({ x: 100, y: 260, w: 300, h: 40 });
  });
});
