// @vitest-environment jsdom
import { afterEach, describe, expect, it, vi } from "vitest";
import { blockJitter, blurBlockSize, annBounds, arrowHead, drawAnn, hitAnn, polygonPoints, stepNumbers, stepRadiusFor, translateAnn, type Ann } from "./shapes";

describe("blur", () => {
  it("uses blocks far larger than the old 9 px", () => {
    expect(blurBlockSize(1)).toBeGreaterThanOrEqual(16);
    expect(blurBlockSize(2)).toBe(36);
  });
  it("jitter is deterministic and bounded", () => {
    for (let i = 0; i < 50; i++) {
      const j = blockJitter(i, i * 3);
      expect(j).toBeGreaterThanOrEqual(-1);
      expect(j).toBeLessThanOrEqual(1);
      expect(blockJitter(i, i * 3)).toBe(j);
    }
    expect(new Set(Array.from({ length: 20 }, (_, i) => blockJitter(i, 0))).size).toBeGreaterThan(10);
  });
});

describe("blur noise", () => {
  afterEach(() => vi.restoreAllMocks());

  /** Draw a 100×50 blur (6×3 blocks at scale 1) into a recording context. */
  function drawBlur(baseAlpha = 1) {
    // The block-average scratch canvas: jsdom has no 2D context.
    vi.spyOn(HTMLCanvasElement.prototype, "getContext").mockReturnValue({ drawImage() {} } as unknown as CanvasRenderingContext2D);
    const styleSets: string[] = [];
    const fills: { style: string; alpha: number; x: number; y: number }[] = [];
    let style = "#000";
    const ctx = {
      globalAlpha: baseAlpha,
      get fillStyle() {
        return style;
      },
      set fillStyle(v: string) {
        style = v;
        styleSets.push(v);
      },
      save() {},
      restore() {},
      drawImage() {},
      fillRect(x: number, y: number) {
        fills.push({ style, alpha: ctx.globalAlpha, x, y });
      },
    };
    const box = { x: 0, y: 0, w: 100, h: 50 };
    drawAnn(ctx as unknown as CanvasRenderingContext2D, { id: "b", kind: "blur", box }, { img: {} as CanvasImageSource, frame: box, scale: 1 });
    return { styleSets, fills };
  }

  /** White or black, and its total opacity, whatever form the style takes. */
  function ink(style: string, alpha: number): { white: boolean; a: number } {
    const m = /^rgba\((\d+),(\d+),(\d+),([\d.e-]+)\)$/.exec(style.replace(/\s/g, ""));
    if (m) return { white: m[1] === "255", a: alpha * Number(m[4]) };
    return { white: /^#f{3}(f{3})?$/i.test(style), a: alpha };
  }

  it("brightens or darkens each block by its jitter", () => {
    const { fills } = drawBlur(0.5);
    expect(fills).toHaveLength(18);
    fills.forEach((f, i) => {
      const j = blockJitter(i % 6, Math.floor(i / 6));
      const got = ink(f.style, f.alpha);
      if (j !== 0) expect(got.white).toBe(j > 0);
      expect(got.a).toBeCloseTo(0.5 * Math.abs(j) * 0.16, 9);
    });
  });

  it("changes the fill color only when the jitter changes sign", () => {
    const { styleSets } = drawBlur();
    let changes = 0;
    for (let i = 1; i < 18; i++) {
      if (blockJitter(i % 6, Math.floor(i / 6)) >= 0 !== blockJitter((i - 1) % 6, Math.floor((i - 1) / 6)) >= 0) changes++;
    }
    expect(styleSets.length).toBeLessThanOrEqual(changes + 1);
    expect(styleSets.length).toBeLessThan(18);
  });
});

const BOX = { x: 10, y: 20, w: 100, h: 80 };

describe("polygonPoints", () => {
  it.each([
    ["triangle", 3],
    ["rhombus", 4],
    ["hexagon", 6],
    ["star", 10],
  ] as const)("%s has %i vertices inside its box touching every side", (kind, n) => {
    const pts = polygonPoints(kind, BOX);
    expect(pts).toHaveLength(n);
    const xs = pts.map((p) => p.x);
    const ys = pts.map((p) => p.y);
    expect(Math.min(...xs)).toBeCloseTo(10, 5);
    expect(Math.max(...xs)).toBeCloseTo(110, 5);
    expect(Math.min(...ys)).toBeCloseTo(20, 5);
    expect(Math.max(...ys)).toBeCloseTo(100, 5);
  });
});

describe("arrowHead", () => {
  it("draws the head at the tip, scaled with the stroke", () => {
    const [l, tip, r] = arrowHead({ x: 0, y: 0 }, { x: 100, y: 0 }, 4);
    expect(tip).toEqual({ x: 100, y: 0 });
    expect(l.x).toBeLessThan(100);
    expect(r.x).toBeLessThan(100);
    expect(Math.sign(l.y)).toBe(-Math.sign(r.y));
    const small = arrowHead({ x: 0, y: 0 }, { x: 100, y: 0 }, 2);
    expect(100 - small[0].x).toBeLessThan(100 - l.x);
  });
});

describe("hitAnn", () => {
  const line: Ann = { id: "l", kind: "line", color: "#f00", stroke: 4, a: { x: 0, y: 0 }, b: { x: 100, y: 100 } };
  const rect: Ann = { id: "r", kind: "rect", color: "#f00", stroke: 4, box: BOX };
  const pen: Ann = { id: "p", kind: "pen", color: "#f00", stroke: 4, points: [{ x: 0, y: 0 }, { x: 50, y: 0 }, { x: 50, y: 50 }] };
  const text: Ann = { id: "t", kind: "text", color: "#f00", size: 20, at: { x: 0, y: 0 }, text: "hola", w: 60, h: 24 };

  it("hits near a line and misses far from it", () => {
    expect(hitAnn(line, { x: 52, y: 49 }, 6)).toBe(true);
    expect(hitAnn(line, { x: 80, y: 10 }, 6)).toBe(false);
  });
  it("hits a shape outline but not its empty middle", () => {
    expect(hitAnn(rect, { x: 11, y: 50 }, 6)).toBe(true);
    expect(hitAnn(rect, { x: 60, y: 60 }, 6)).toBe(false);
  });
  it("hits any segment of a pen stroke", () => {
    expect(hitAnn(pen, { x: 51, y: 30 }, 6)).toBe(true);
    expect(hitAnn(pen, { x: 20, y: 30 }, 6)).toBe(false);
  });
  it("hits anywhere inside a text box", () => {
    expect(hitAnn(text, { x: 30, y: 12 }, 0)).toBe(true);
    expect(hitAnn(text, { x: 90, y: 12 }, 0)).toBe(false);
  });
});

describe("translateAnn / annBounds", () => {
  it("moves every kind of annotation", () => {
    const line: Ann = { id: "l", kind: "arrow", color: "#f00", stroke: 4, a: { x: 0, y: 0 }, b: { x: 10, y: 10 } };
    const moved = translateAnn(line, 5, -5);
    expect(moved).toMatchObject({ a: { x: 5, y: -5 }, b: { x: 15, y: 5 } });
    const blur: Ann = { id: "b", kind: "blur", box: BOX };
    expect(annBounds(translateAnn(blur, 1, 2))).toEqual({ x: 11, y: 22, w: 100, h: 80 });
  });
});

describe("numbered steps (S7)", () => {
  const step = (id: string, x: number, y: number): Extract<Ann, { kind: "step" }> => ({ id, kind: "step", color: "#ff3b30", r: 16, at: { x, y } });
  const line: Ann = { id: "l", kind: "line", color: "#f00", stroke: 4, a: { x: 0, y: 0 }, b: { x: 10, y: 10 } };

  it("numbers steps 1, 2, 3 in the order they were placed, skipping other marks", () => {
    const n = stepNumbers([step("a", 0, 0), line, step("b", 50, 0), step("c", 100, 0)]);
    expect([n.get("a"), n.get("b"), n.get("c")]).toEqual([1, 2, 3]);
    expect(n.has("l")).toBe(false);
  });

  it("renumbers the rest when one is deleted", () => {
    const all = [step("a", 0, 0), step("b", 50, 0), step("c", 100, 0)];
    const n = stepNumbers(all.filter((a) => a.id !== "b"));
    expect([n.get("a"), n.get("c")]).toEqual([1, 2]);
  });

  it("is hit inside its circle, moves, and bounds its circle", () => {
    const s = step("a", 100, 100);
    expect(hitAnn(s, { x: 110, y: 108 }, 0)).toBe(true);
    expect(hitAnn(s, { x: 130, y: 100 }, 4)).toBe(false);
    expect(translateAnn(s, 5, -5)).toMatchObject({ at: { x: 105, y: 95 } });
    expect(annBounds(s)).toEqual({ x: 84, y: 84, w: 32, h: 32 });
  });

  it("grows with the stroke width", () => {
    expect(stepRadiusFor(2)).toBeLessThan(stepRadiusFor(4));
    expect(stepRadiusFor(10)).toBeGreaterThan(stepRadiusFor(6));
  });

  it("draws a filled circle with its number centered, dark on light colors", () => {
    const texts: { t: string; x: number; y: number; style: string }[] = [];
    let style = "";
    const ctx = {
      set fillStyle(v: string) {
        style = v;
      },
      get fillStyle() {
        return style;
      },
      save() {},
      restore() {},
      beginPath() {},
      arc() {},
      fill() {},
      stroke() {},
      fillText(t: string, x: number, y: number) {
        texts.push({ t, x, y, style });
      },
      // Digits 10 px tall sitting on the baseline.
      measureText: () => ({ width: 8, actualBoundingBoxAscent: 10, actualBoundingBoxDescent: 0 }),
    } as unknown as CanvasRenderingContext2D;
    const src = { img: null, frame: { x: 0, y: 0, w: 10, h: 10 }, scale: 1 };
    drawAnn(ctx, step("a", 40, 60), src, 3);
    drawAnn(ctx, { ...step("b", 0, 0), color: "#ffcc00" }, src, 12);
    expect(texts.map((t) => t.t)).toEqual(["3", "12"]);
    // Centered on the circle by the digits' ink, not the font's em box.
    expect(texts[0]).toMatchObject({ x: 40, y: 65 });
    expect(texts[0].style.toLowerCase()).toBe("#ffffff");
    expect(texts[1].style.toLowerCase()).not.toBe("#ffffff");
  });

  it("draws 9 and 10 at the same size, and shrinks only a number that does not fit", () => {
    const sizes: Record<string, number> = {};
    let font = "";
    const sizeOf = () => Number(/(\d+)px/.exec(font)![1]);
    const ctx = {
      set font(v: string) {
        font = v;
      },
      get font() {
        return font;
      },
      save() {},
      restore() {},
      beginPath() {},
      arc() {},
      fill() {},
      stroke() {},
      fillText(t: string) {
        sizes[t] = sizeOf();
      },
      // Each digit is 0.6 em wide.
      measureText: (t: string) => ({ width: t.length * 0.6 * sizeOf(), actualBoundingBoxAscent: 10, actualBoundingBoxDescent: 0 }),
    } as unknown as CanvasRenderingContext2D;
    const src = { img: null, frame: { x: 0, y: 0, w: 10, h: 10 }, scale: 1 };
    const s = { ...step("a", 0, 0), r: 13 };
    for (const n of [9, 10, 100]) drawAnn(ctx, s, src, n);
    expect(sizes["9"]).toBe(15);
    expect(sizes["10"]).toBe(15);
    // 3 digits at 15 px (27 px) overflow the 19.5 px of room: just enough smaller.
    expect(sizes["100"]).toBe(10);
  });
});
