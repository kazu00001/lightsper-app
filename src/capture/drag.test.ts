import { describe, expect, it } from "vitest";
import { cancelPlan } from "./drag";
import type { Ann } from "./shapes";

const R = { x: 1, y: 2, w: 30, h: 40 };
const ANN: Ann = { id: "a", kind: "line", color: "#f00", stroke: 2, a: { x: 0, y: 0 }, b: { x: 5, y: 5 } };

describe("cancelPlan (Escape mid-drag)", () => {
  it("puts the previous selection back after a new-selection drag", () => {
    expect(cancelPlan({ kind: "new", prevSel: R, prevEdit: true })).toEqual({ sel: R, phase: "edit" });
    expect(cancelPlan({ kind: "new", prevSel: null, prevEdit: false })).toEqual({ sel: null, phase: "idle" });
  });
  it("restores the original rect after move/resize", () => {
    expect(cancelPlan({ kind: "move", orig: R })).toEqual({ sel: R, phase: "edit" });
    expect(cancelPlan({ kind: "resize", orig: R })).toEqual({ sel: R, phase: "edit" });
  });
  it("restores a dragged annotation only if it moved", () => {
    expect(cancelPlan({ kind: "moveAnn", orig: ANN, moved: true })).toEqual({ ann: ANN });
    expect(cancelPlan({ kind: "moveAnn", orig: ANN, moved: false })).toEqual({});
    expect(cancelPlan({ kind: "draw" })).toEqual({});
  });
});
