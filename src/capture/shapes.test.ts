import { afterEach, describe, expect, it, vi } from "vitest";
import { blockJitter, blurBlockSize, annBounds, arrowHead, drawAnn, hitAnn, polygonPoints, translateAnn, type Ann } from "./shapes";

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
