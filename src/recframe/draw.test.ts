import { describe, expect, it } from "vitest";
import { addPoint, arrowHead, startShape, undo, type Shape } from "./draw";

describe("drawing shapes", () => {
  it("a pen stroke keeps every point it passes through", () => {
    let s = startShape("pen", "#f00", { x: 0, y: 0 });
    s = addPoint(s, { x: 5, y: 5 });
    s = addPoint(s, { x: 10, y: 0 });
    expect(s.points).toEqual([
      { x: 0, y: 0 },
      { x: 5, y: 5 },
      { x: 10, y: 0 },
    ]);
  });

  it("arrows, boxes and circles only keep where the drag started and where it is now", () => {
    for (const tool of ["arrow", "rect", "ellipse"] as const) {
      let s = startShape(tool, "#f00", { x: 0, y: 0 });
      s = addPoint(s, { x: 5, y: 5 });
      s = addPoint(s, { x: 20, y: 8 });
      expect(s.points).toEqual([
        { x: 0, y: 0 },
        { x: 20, y: 8 },
      ]);
    }
  });

  it("the arrow head points back from the tip on both sides of the line", () => {
    const [left, right] = arrowHead({ x: 0, y: 0 }, { x: 100, y: 0 }, 20);
    expect(left.x).toBeLessThan(100);
    expect(right.x).toBeLessThan(100);
    expect(left.y).toBeCloseTo(-right.y);
    expect(Math.hypot(100 - left.x, left.y)).toBeCloseTo(20);
  });

  it("undo removes only the last shape", () => {
    const a: Shape = startShape("pen", "#f00", { x: 0, y: 0 });
    const b: Shape = startShape("rect", "#0f0", { x: 1, y: 1 });
    expect(undo([a, b])).toEqual([a]);
    expect(undo([])).toEqual([]);
  });
});
