import { describe, expect, it } from "vitest";
import { hexToHsv, hsvToHex, normalizeHex } from "./color";

describe("color helpers for the folder and selection pickers", () => {
  it("normalizes user-typed HEX codes", () => {
    expect(normalizeHex("#ABCDEF")).toBe("#abcdef");
    expect(normalizeHex("abc")).toBe("#aabbcc");
    expect(normalizeHex("  #8e55f0 ")).toBe("#8e55f0");
    expect(normalizeHex("#12345")).toBeNull();
    expect(normalizeHex("rojo")).toBeNull();
  });

  it("round-trips through hue/saturation/brightness", () => {
    for (const hex of ["#8e55f0", "#ff0000", "#00ff00", "#0000ff", "#ffffff", "#000000", "#1f6f78"]) {
      const { h, s, v } = hexToHsv(hex);
      expect(hsvToHex(h, s, v)).toBe(hex);
    }
  });

  it("reads hue and brightness", () => {
    expect(hexToHsv("#ff0000")).toEqual({ h: 0, s: 1, v: 1 });
    expect(hexToHsv("#000000").v).toBe(0);
    expect(Math.round(hexToHsv("#00ff00").h)).toBe(120);
  });
});

describe("color wheel (Recuadro)", () => {
  it("reads hue from the angle and intensity from the distance to the centre", async () => {
    const { wheelToHs } = await import("./color");
    expect(wheelToHs(0, 0, 100)).toEqual({ h: 0, s: 0 }); // centre: white
    expect(wheelToHs(100, 0, 100)).toEqual({ h: 0, s: 1 }); // right: red
    expect(wheelToHs(0, 50, 100)).toEqual({ h: 90, s: 0.5 }); // below, half way
    expect(wheelToHs(-300, 0, 100)).toEqual({ h: 180, s: 1 }); // outside: clamped to the rim
    expect(wheelToHs(0, -100, 100).h).toBe(270);
  });

  it("puts the knob back where the colour is", async () => {
    const { hsToWheel } = await import("./color");
    const p = hsToWheel(90, 0.5, 100);
    expect(Math.round(p.x)).toBe(0);
    expect(Math.round(p.y)).toBe(50);
  });
});
