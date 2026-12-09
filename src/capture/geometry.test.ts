import { describe, expect, it } from "vitest";
import {
  clampRect,
  dockToolbars,
  fitImage,
  screenFrame,
  hitHandle,
  moveRect,
  normRect,
  resizeRect,
  sizeLabelPos,
  tipAlign,
  toImagePx,
  fromImagePx,
  windowAt,
  type Rect,
  type Size,
} from "./geometry";

const SCREEN: Size = { w: 1920, h: 1080 };
const VBARS = { tools: { w: 44, h: 400 }, actions: { w: 220, h: 44 } };
const HBARS = { tools: { w: 400, h: 44 }, actions: { w: 220, h: 44 } };
const OPTS = { gap: 8, margin: 8 };

function box(p: { x: number; y: number }, s: Size): Rect {
  return { x: p.x, y: p.y, w: s.w, h: s.h };
}
function overlaps(a: Rect, b: Rect): boolean {
  return a.x < b.x + b.w && b.x < a.x + a.w && a.y < b.y + b.h && b.y < a.y + a.h;
}
function inside(r: Rect, s: Size, margin = 0): boolean {
  return r.x >= margin && r.y >= margin && r.x + r.w <= s.w - margin && r.y + r.h <= s.h - margin;
}

describe("dockToolbars", () => {
  it("docks tools to the right (bottom aligned) and actions below (right aligned) when there is room", () => {
    const sel = { x: 400, y: 300, w: 500, h: 300 };
    const d = dockToolbars(sel, SCREEN, VBARS, OPTS);
    expect(d.tools).toEqual({ x: 908, y: 200, side: "right" });
    expect(d.actions).toEqual({ x: 680, y: 608, side: "below" });
  });

  it("flips the tools bar to the left when the selection touches the right edge", () => {
    const sel = { x: 1400, y: 300, w: 500, h: 500 };
    const d = dockToolbars(sel, SCREEN, VBARS, OPTS);
    expect(d.tools.side).toBe("left");
    expect(d.tools.x).toBe(1400 - 8 - 44);
    expect(d.tools.y).toBe(400);
  });

  it("flips the actions bar above when the selection touches the bottom edge", () => {
    const sel = { x: 0, y: 900, w: 300, h: 180 };
    const d = dockToolbars(sel, SCREEN, VBARS, OPTS);
    expect(d.actions).toEqual({ x: 80, y: 848, side: "above" });
    // Tools stay to the right but are clamped inside the screen.
    expect(d.tools).toEqual({ x: 308, y: 1080 - 8 - 400, side: "right" });
  });

  it("puts both bars inside, stacked without overlapping, when the selection fills the screen", () => {
    const sel = { x: 0, y: 0, w: 1920, h: 1080 };
    const d = dockToolbars(sel, SCREEN, VBARS, OPTS);
    expect(d.tools.side).toBe("inside");
    expect(d.actions.side).toBe("inside");
    const t = box(d.tools, VBARS.tools);
    const a = box(d.actions, VBARS.actions);
    expect(overlaps(t, a)).toBe(false);
    expect(inside(t, SCREEN, 8)).toBe(true);
    expect(inside(a, SCREEN, 8)).toBe(true);
    // Lightshot-like: actions at the bottom-right corner, tools right above them.
    expect(a.x + a.w).toBe(1920 - 8);
    expect(a.y + a.h).toBe(1080 - 8);
    expect(t.y + t.h).toBe(a.y - 8);
  });

  it("keeps a tiny selection in the top-left corner usable", () => {
    const sel = { x: 2, y: 2, w: 6, h: 6 };
    const d = dockToolbars(sel, SCREEN, VBARS, OPTS);
    const t = box(d.tools, VBARS.tools);
    const a = box(d.actions, VBARS.actions);
    expect(inside(t, SCREEN, 8)).toBe(true);
    expect(inside(a, SCREEN, 8)).toBe(true);
    expect(overlaps(t, a)).toBe(false);
  });

  it("handles every corner of the screen", () => {
    const corners: Rect[] = [
      { x: 0, y: 0, w: 200, h: 120 },
      { x: 1720, y: 0, w: 200, h: 120 },
      { x: 0, y: 960, w: 200, h: 120 },
      { x: 1720, y: 960, w: 200, h: 120 },
    ];
    for (const sel of corners) {
      const d = dockToolbars(sel, SCREEN, VBARS, OPTS);
      const t = box(d.tools, VBARS.tools);
      const a = box(d.actions, VBARS.actions);
      expect(inside(t, SCREEN, 8)).toBe(true);
      expect(inside(a, SCREEN, 8)).toBe(true);
      expect(overlaps(t, a)).toBe(false);
    }
  });

  it("never leaves the screen nor overlaps for random selections (both orientations)", () => {
    let seed = 7;
    const rnd = () => ((seed = (seed * 16807) % 2147483647) / 2147483647);
    for (const bars of [VBARS, HBARS]) {
      for (let i = 0; i < 500; i++) {
        const x = Math.floor(rnd() * 1900);
        const y = Math.floor(rnd() * 1060);
        const sel = { x, y, w: 1 + Math.floor(rnd() * (1920 - x - 1)), h: 1 + Math.floor(rnd() * (1080 - y - 1)) };
        const d = dockToolbars(sel, SCREEN, bars, { ...OPTS, toolsOrientation: bars === HBARS ? "horizontal" : "vertical" });
        const t = box(d.tools, bars.tools);
        const a = box(d.actions, bars.actions);
        expect(inside(t, SCREEN, 8), `tools ${JSON.stringify(sel)}`).toBe(true);
        expect(inside(a, SCREEN, 8), `actions ${JSON.stringify(sel)}`).toBe(true);
        expect(overlaps(t, a), `overlap ${JSON.stringify(sel)}`).toBe(false);
      }
    }
  });

  it("docks a horizontal tools bar above the selection, right aligned", () => {
    const sel = { x: 400, y: 300, w: 500, h: 300 };
    const d = dockToolbars(sel, SCREEN, HBARS, { ...OPTS, toolsOrientation: "horizontal" });
    expect(d.tools).toEqual({ x: 500, y: 248, side: "above" });
    expect(d.actions.side).toBe("below");
  });

  it("moves a horizontal tools bar inside when the selection touches the top edge", () => {
    const sel = { x: 400, y: 0, w: 500, h: 300 };
    const d = dockToolbars(sel, SCREEN, HBARS, { ...OPTS, toolsOrientation: "horizontal" });
    expect(d.tools.side).toBe("inside");
    expect(d.tools.y).toBe(8);
  });
});

describe("fitImage", () => {
  it("shows a small image at one image pixel per device pixel, centered", () => {
    const f = fitImage({ w: 800, h: 600 }, { w: 1280, h: 720 }, 2, { x: 40, top: 40, bottom: 96 });
    // Free area: x 40..1240, y 40..624 → centered inside it.
    expect(f.frame).toEqual({ x: 440, y: 182, w: 400, h: 300 });
    expect(f.scale).toBe(2);
  });
  it("scales a large image down to fit the free area", () => {
    const f = fitImage({ w: 4000, h: 2000 }, { w: 1000, h: 800 }, 1, { x: 50, top: 50, bottom: 100 });
    expect(f.frame.w).toBe(900);
    expect(f.frame.h).toBe(450);
    expect(f.frame.x).toBe(50);
    expect(f.scale).toBeCloseTo(4000 / 900, 6);
  });
  it("keeps one image pixel per device pixel at a fractional scale", () => {
    // 1000 px at 175 %: 571.43 CSS px; rounding to 571 would paint 999 device px.
    const f = fitImage({ w: 1000, h: 600 }, { w: 1097, h: 617 }, 1.75, { x: 48, top: 64, bottom: 96 });
    expect(f.frame.w * 1.75).toBeCloseTo(1000, 6);
    expect(f.frame.h * 1.75).toBeCloseTo(600, 6);
    expect(f.scale).toBeCloseTo(1.75, 6);
    // The origin sits on a device pixel.
    expect(f.frame.x * 1.75).toBeCloseTo(Math.round(f.frame.x * 1.75), 6);
    expect(f.frame.y * 1.75).toBeCloseTo(Math.round(f.frame.y * 1.75), 6);
  });
  it("snaps a scaled-down image to device pixels at a fractional scale", () => {
    const f = fitImage({ w: 4000, h: 2000 }, { w: 1097, h: 617 }, 1.25, { x: 48, top: 64, bottom: 96 });
    for (const v of [f.frame.x, f.frame.y, f.frame.w, f.frame.h]) expect(v * 1.25).toBeCloseTo(Math.round(v * 1.25), 6);
    expect(f.frame.w).toBeLessThanOrEqual(1097 - 96);
  });
});

describe("selection geometry", () => {
  it("normalizes a drag in any direction", () => {
    expect(normRect({ x: 50, y: 40 }, { x: 10, y: 100 })).toEqual({ x: 10, y: 40, w: 40, h: 60 });
  });

  it("clamps a rect inside bounds, shrinking when larger", () => {
    const b = { x: 0, y: 0, w: 100, h: 100 };
    expect(clampRect({ x: -10, y: 90, w: 30, h: 30 }, b)).toEqual({ x: 0, y: 70, w: 30, h: 30 });
    expect(clampRect({ x: -10, y: -10, w: 300, h: 50 }, b)).toEqual({ x: 0, y: 0, w: 100, h: 50 });
  });

  it("moves a rect but keeps it inside the bounds", () => {
    const b = { x: 0, y: 0, w: 100, h: 100 };
    expect(moveRect({ x: 10, y: 10, w: 20, h: 20 }, 200, -50, b)).toEqual({ x: 80, y: 0, w: 20, h: 20 });
  });

  it("finds the handle under the pointer", () => {
    const r = { x: 100, y: 100, w: 200, h: 100 };
    expect(hitHandle(r, { x: 101, y: 99 }, 8)).toBe("nw");
    expect(hitHandle(r, { x: 200, y: 200 }, 8)).toBe("s");
    expect(hitHandle(r, { x: 303, y: 150 }, 8)).toBe("e");
    expect(hitHandle(r, { x: 200, y: 150 }, 8)).toBeNull();
  });

  it("resizes from a handle and flips when dragged across", () => {
    const b = { x: 0, y: 0, w: 1000, h: 1000 };
    const r = { x: 100, y: 100, w: 200, h: 100 };
    expect(resizeRect(r, "se", { x: 350, y: 260 }, b)).toEqual({ x: 100, y: 100, w: 250, h: 160 });
    expect(resizeRect(r, "e", { x: 50, y: 999 }, b)).toEqual({ x: 50, y: 100, w: 50, h: 100 });
    expect(resizeRect(r, "nw", { x: -40, y: -40 }, b)).toEqual({ x: 0, y: 0, w: 300, h: 200 });
  });

  it("maps a CSS selection to image pixels", () => {
    const frame = { x: 0, y: 0, w: 1280, h: 720 };
    expect(toImagePx({ x: 10.2, y: 20, w: 100.4, h: 50 }, frame, 1.5)).toEqual({ x: 15, y: 30, w: 151, h: 75 });
    // Editor mode: image drawn at an offset, scaled down.
    expect(toImagePx({ x: 110, y: 60, w: 100, h: 100 }, { x: 100, y: 50, w: 500, h: 400 }, 2)).toEqual({
      x: 20,
      y: 20,
      w: 200,
      h: 200,
    });
  });

  it("places the size label above the selection, inside when there is no room", () => {
    const label = { w: 80, h: 22 };
    expect(sizeLabelPos({ x: 100, y: 100, w: 50, h: 50 }, label, SCREEN)).toEqual({ x: 100, y: 72 });
    expect(sizeLabelPos({ x: 100, y: 0, w: 50, h: 50 }, label, SCREEN)).toEqual({ x: 106, y: 6 });
    expect(sizeLabelPos({ x: 1900, y: 100, w: 20, h: 50 }, label, SCREEN).x).toBe(1920 - 80 - 6);
  });
});

describe("screenFrame", () => {
  // Windows text size 110 % zooms web content by 1.1 on a 100 % monitor: the
  // frozen screen must still land one image pixel on one screen pixel.
  it("maps the frozen screen 1:1 to device pixels under a fractional zoom", () => {
    const { frame, scale } = screenFrame({ w: 3440, h: 1440 }, { w: 3127, h: 1309 }, 1.1);
    expect(scale).toBe(1.1);
    expect(frame.x).toBe(0);
    expect(frame.y).toBe(0);
    expect(frame.w * scale).toBeCloseTo(3440, 6);
    expect(frame.h * scale).toBeCloseTo(1440, 6);
    expect(toImagePx(frame, frame, scale)).toEqual({ x: 0, y: 0, w: 3440, h: 1440 });
  });

  it("is the plain viewport when the zoom divides evenly", () => {
    expect(screenFrame({ w: 1920, h: 1080 }, { w: 1920, h: 1080 }, 1)).toEqual({ frame: { x: 0, y: 0, w: 1920, h: 1080 }, scale: 1 });
    expect(screenFrame({ w: 2880, h: 1620 }, { w: 1920, h: 1080 }, 1.5)).toEqual({ frame: { x: 0, y: 0, w: 1920, h: 1080 }, scale: 1.5 });
  });

  it("stretches to the window when the image does not match this monitor", () => {
    // e.g. the monitor's scale changed after the screen was frozen.
    expect(screenFrame({ w: 3840, h: 2160 }, { w: 1920, h: 1080 }, 1)).toEqual({ frame: { x: 0, y: 0, w: 1920, h: 1080 }, scale: 2 });
  });
});

describe("tipAlign", () => {
  const BAR = { w: 220, h: 44 };
  it("anchors the end tooltips of a bar near the right edge", () => {
    expect(tipAlign({ x: SCREEN.w - 8 - BAR.w, y: 500 }, BAR, SCREEN)).toBe("end");
  });
  it("anchors the start tooltips of a bar near the left edge", () => {
    expect(tipAlign({ x: 8, y: 500 }, BAR, SCREEN)).toBe("start");
  });
  it("keeps centered tooltips away from the edges or before the bar is placed", () => {
    expect(tipAlign({ x: 800, y: 500 }, BAR, SCREEN)).toBeUndefined();
    expect(tipAlign(undefined, BAR, SCREEN)).toBeUndefined();
  });
});

describe("window detection (S4)", () => {
  it("maps image pixels back to CSS px and survives the round trip at a fractional zoom", () => {
    const frame = { x: 0, y: 0, w: 1745.4545, h: 981.8182 };
    const r = { x: 100, y: 40, w: 800, h: 600 };
    const css = fromImagePx(r, frame, 1.1);
    expect(css.x).toBeCloseTo(90.909, 2);
    expect(toImagePx(css, frame, 1.1)).toEqual(r);
  });

  it("picks the topmost window under the pointer (the list is front to back)", () => {
    const wins: Rect[] = [
      { x: 100, y: 100, w: 200, h: 200 },
      { x: 0, y: 0, w: 800, h: 600 },
    ];
    expect(windowAt(wins, { x: 150, y: 150 })).toEqual(wins[0]);
    expect(windowAt(wins, { x: 500, y: 500 })).toEqual(wins[1]);
    expect(windowAt(wins, { x: 900, y: 700 })).toBeNull();
    expect(windowAt([], { x: 1, y: 1 })).toBeNull();
  });
});
