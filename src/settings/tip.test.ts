import { describe, expect, it } from "vitest";
import { sameTip, type Tip } from "./tip";

const tip: Tip = { text: "Historial", x: 72, y: 140, side: "right" };

describe("sameTip", () => {
  it("is true for the same label at the same spot, so the sidebar skips a render", () => {
    expect(sameTip(tip, { ...tip })).toBe(true);
    expect(sameTip(null, null)).toBe(true);
  });

  it("is false when the label, the spot or the side changes", () => {
    expect(sameTip(tip, { ...tip, text: "Diccionario" })).toBe(false);
    expect(sameTip(tip, { ...tip, y: 176 })).toBe(false);
    expect(sameTip(tip, { ...tip, side: "top" })).toBe(false);
    expect(sameTip(null, tip)).toBe(false);
    expect(sameTip(tip, null)).toBe(false);
  });
});
