// @vitest-environment jsdom
import { describe, expect, it } from "vitest";
import { flipShifts, measureTops } from "./flip";

describe("shelf slide (FLIP)", () => {
  it("moves items that changed place from their old offset", () => {
    const prev = new Map([
      ["a", 8],
      ["b", 60],
      ["c", 112],
    ]);
    // "a" left: the others move up one row.
    const next = new Map([
      ["b", 8],
      ["c", 60],
    ]);
    expect(flipShifts(prev, next)).toEqual([
      ["b", 52],
      ["c", 52],
    ]);
  });

  it("leaves new items to their entrance and still items alone", () => {
    const prev = new Map([["a", 8]]);
    // "n" arrived on top and pushed "a" down.
    const next = new Map([
      ["n", 8],
      ["a", 60],
    ]);
    expect(flipShifts(prev, next)).toEqual([["a", -52]]);
    expect(flipShifts(next, next)).toEqual([]);
    expect(flipShifts(new Map(), next)).toEqual([]);
  });

  it("measures the list children that carry an id", () => {
    const ul = document.createElement("ul");
    ul.innerHTML = '<li data-id="a"></li><li data-id="b"></li><li></li>';
    expect([...measureTops(ul).keys()]).toEqual(["a", "b"]);
    expect(measureTops(null).size).toBe(0);
  });
});
