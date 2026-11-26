import { describe, expect, it } from "vitest";
import { History } from "./history";

describe("History", () => {
  it("undoes and redoes in order", () => {
    const h = new History<number[]>([]);
    h.push([1]);
    h.push([1, 2]);
    expect(h.present).toEqual([1, 2]);
    expect(h.undo()).toEqual([1]);
    expect(h.undo()).toEqual([]);
    expect(h.canUndo).toBe(false);
    expect(h.undo()).toEqual([]);
    expect(h.redo()).toEqual([1]);
    expect(h.canRedo).toBe(true);
  });

  it("drops the redo branch on a new push", () => {
    const h = new History("a");
    h.push("b");
    h.undo();
    h.push("c");
    expect(h.canRedo).toBe(false);
    expect(h.redo()).toBe("c");
    expect(h.undo()).toBe("a");
  });

  it("ignores pushes equal to the present value", () => {
    const h = new History("a");
    h.push("a");
    expect(h.canUndo).toBe(false);
  });

  it("keeps at most `limit` undo steps", () => {
    const h = new History(0, 3);
    for (let i = 1; i <= 10; i++) h.push(i);
    expect(h.undo()).toBe(9);
    expect(h.undo()).toBe(8);
    expect(h.undo()).toBe(7);
    expect(h.canUndo).toBe(false);
  });

  it("resets to a fresh value with no history", () => {
    const h = new History("a");
    h.push("b");
    h.reset("z");
    expect(h.present).toBe("z");
    expect(h.canUndo || h.canRedo).toBe(false);
  });
});
