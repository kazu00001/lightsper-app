// Behavior of the real capture overlay in jsdom. jsdom has no layout, so each
// toolbar reports a size derived from its keys (36 px per child plus the
// bar's padding), and animation frames run only when a test flushes them.

import { act, createElement, memo, type ComponentType } from "react";
import { createRoot, type Root } from "react-dom/client";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import type { Begin } from "./api";

const listeners = new Map<string, (p: unknown) => void>();
const renders = vi.hoisted(() => ({ tools: 0, actions: 0 }));
const settings = vi.hoisted(() => ({
  uiState: {} as Record<string, unknown>,
  capture: { selectionColor: "#ffffff", copyOnRelease: false },
}));
// Stable, like the real useSettings() update.
const updateSettings = vi.hoisted(() => () => Promise.resolve());

vi.mock("../shared/rpc", () => ({
  on: (event: string, cb: (p: unknown) => void) => {
    listeners.set(event, cb);
    return () => listeners.delete(event);
  },
  ctUrl: (p: string) => `http://ct.localhost/${p}`,
  call: () => Promise.resolve(null),
  callBin: () => Promise.resolve({ status: "done" }),
}));
vi.mock("../shared/api", () => ({ app: { toast: () => Promise.resolve() } }));
vi.mock("../shared/bootstrap", () => ({ useSettings: () => [settings, updateSettings] }));
// Count how often each bar actually re-renders (its props changed).
vi.mock("./Toolbars", async (importOriginal) => {
  const mod = await importOriginal<typeof import("./Toolbars")>();
  const counted = <P extends object>(Inner: ComponentType<P>, key: "tools" | "actions") =>
    memo((p: P) => {
      renders[key]++;
      return createElement(Inner, p);
    });
  return { ...mod, ToolsBar: counted(mod.ToolsBar, "tools"), ActionsBar: counted(mod.ActionsBar, "actions") };
});

const VW = 1920;
const VH = 1080;

/** Fake layout: a bar is as long as its children and 46 px thick. */
function barSize(el: Element): { w: number; h: number } {
  const bar = el.classList.contains("cap-dock") ? el.querySelector(".cap-bar") : null;
  if (!bar) return { w: 0, h: 0 };
  const len = 14 + bar.children.length * 36;
  return bar.classList.contains("is-vertical") ? { w: 46, h: len } : { w: len, h: 46 };
}

let frames = new Map<number, FrameRequestCallback>();
let nextFrame = 0;
const runFrames = () => {
  const due = frames;
  frames = new Map();
  due.forEach((cb) => cb(performance.now()));
};

let root: Root;
let host: HTMLDivElement;

beforeEach(async () => {
  listeners.clear();
  renders.tools = 0;
  renders.actions = 0;
  frames = new Map();
  (globalThis as unknown as { IS_REACT_ACT_ENVIRONMENT: boolean }).IS_REACT_ACT_ENVIRONMENT = true;
  Object.defineProperty(window, "innerWidth", { configurable: true, value: VW });
  Object.defineProperty(window, "innerHeight", { configurable: true, value: VH });
  Object.defineProperty(window, "devicePixelRatio", { configurable: true, value: 1 });
  window.requestAnimationFrame = (cb) => {
    frames.set(++nextFrame, cb);
    return nextFrame;
  };
  window.cancelAnimationFrame = (id) => void frames.delete(id);
  Object.defineProperty(HTMLElement.prototype, "offsetWidth", { configurable: true, get: function (this: Element) { return barSize(this).w; } });
  Object.defineProperty(HTMLElement.prototype, "offsetHeight", { configurable: true, get: function (this: Element) { return barSize(this).h; } });
  HTMLElement.prototype.getBoundingClientRect = function (this: Element) {
    const { w, h } = barSize(this);
    return { x: 0, y: 0, left: 0, top: 0, width: w, height: h, right: w, bottom: h, toJSON() {} } as DOMRect;
  };
  // Decoding finishes after the session has rendered, as in the app.
  HTMLImageElement.prototype.decode = () => new Promise((r) => setTimeout(r, 0));
  HTMLCanvasElement.prototype.getContext = (() => null) as typeof HTMLCanvasElement.prototype.getContext;
  Element.prototype.setPointerCapture = () => {};
  const { CaptureApp } = await import("./CaptureApp");
  host = document.createElement("div");
  document.body.appendChild(host);
  root = createRoot(host);
  await act(async () => root.render(<CaptureApp />));
});

afterEach(() => {
  act(() => root.unmount());
  host.remove();
});

const SESSION: Begin = {
  gen: 1,
  mode: "image",
  monitor: 0,
  monitorName: "Pantalla",
  monitorCount: 1,
  monitors: [],
  primary: true,
  scale: 1,
  image: [VW, VH],
  framePath: "capture/frame/0?gen=1",
  focused: true,
  cursor: [0, 0],
  sourceName: null,
};

async function begin(patch: Partial<Begin> = {}) {
  await act(async () => listeners.get("capture:begin")!({ ...SESSION, ...patch }));
  await act(() => new Promise((r) => setTimeout(r, 0)));
}

/** Editor session of a 1200×800 image: the selection is the image, at (360, 124). */
const EDITOR_SEL = { x: 360, y: 124, w: 1200, h: 800 };
const beginEditor = () => begin({ mode: "editor", image: [1200, 800], sourceName: "foto.png" });

const capRoot = () => host.querySelector<HTMLElement>(".cap-root")!;
const docks = () => host.querySelectorAll<HTMLElement>(".cap-dock");
const toolsDock = () => docks()[0];
const actionsDock = () => docks()[1];
function pos(el: HTMLElement): { x: number; y: number } {
  const m = /translate\(([-\d.]+)px, ([-\d.]+)px\)/.exec(el.style.transform);
  if (!m) throw new Error(`not placed: "${el.style.transform}"`);
  return { x: Number(m[1]), y: Number(m[2]) };
}

const pointer = (el: Element, type: string, x: number, y: number) =>
  el.dispatchEvent(new PointerEvent(type, { bubbles: true, cancelable: true, clientX: x, clientY: y, button: 0, pointerId: 1 }));

/** Drag from one point to another through the overlay's frame-coalesced moves. */
async function drag(from: Element, a: { x: number; y: number }, b: { x: number; y: number }) {
  await act(async () => void pointer(from, "pointerdown", a.x, a.y));
  await act(async () => void pointer(capRoot(), "pointermove", b.x, b.y));
  await act(async () => runFrames());
  await act(async () => void pointer(capRoot(), "pointerup", b.x, b.y));
}

const key = (k: string, init: KeyboardEventInit = {}) =>
  act(async () => void window.dispatchEvent(new KeyboardEvent("keydown", { key: k, bubbles: true, ...init })));

const button = (scope: Element, label: string) => scope.querySelector<HTMLButtonElement>(`button[aria-label="${label}"]`);

describe("selection drag", () => {
  it("puts the new selection on screen within the animation frame that applied it", async () => {
    await begin();
    await act(async () => void pointer(capRoot(), "pointerdown", 100, 100));
    await act(async () => void pointer(capRoot(), "pointermove", 400, 300));
    // The frame callback runs outside any React batch, like a real rAF.
    const env = globalThis as unknown as { IS_REACT_ACT_ENVIRONMENT: boolean };
    env.IS_REACT_ACT_ENVIRONMENT = false;
    let sel: HTMLElement | null;
    try {
      runFrames();
      sel = host.querySelector<HTMLElement>(".cap-sel");
    } finally {
      env.IS_REACT_ACT_ENVIRONMENT = true;
    }
    expect(sel?.style.width).toBe("300px");
    expect(sel?.style.height).toBe("200px");
    await act(async () => void pointer(capRoot(), "pointerup", 400, 300));
  });

  it("does not re-render the toolbars while the selection moves", async () => {
    await begin();
    await drag(capRoot(), { x: 100, y: 100 }, { x: 600, y: 500 });
    expect(toolsDock()).toBeTruthy();
    await act(async () => void pointer(capRoot(), "pointerdown", 300, 300));
    renders.tools = 0;
    renders.actions = 0;
    for (const x of [320, 340, 360]) {
      await act(async () => void pointer(capRoot(), "pointermove", x, 300));
      await act(async () => runFrames());
    }
    await act(async () => void pointer(capRoot(), "pointerup", 360, 300));
    expect(pos(actionsDock()).x).toBeGreaterThan(0);
    expect(renders).toEqual({ tools: 0, actions: 0 });
  });
});

describe("toolbars", () => {
  it("keeps a dragged bar and its return key inside the screen margin", async () => {
    await beginEditor();
    await drag(actionsDock().querySelector(".cap-grip")!, { x: 1500, y: 950 }, { x: 5000, y: 950 });
    expect(button(actionsDock(), "Devolver a su lugar")).toBeTruthy();
    expect(pos(actionsDock()).x + actionsDock().offsetWidth).toBe(VW - 8);
  });

  it("docks a returned bar flush with the selection again", async () => {
    await beginEditor();
    await drag(toolsDock().querySelector(".cap-grip")!, { x: 1590, y: 200 }, { x: 1700, y: 300 });
    await key("p"); // re-measures while the return key is shown
    await act(async () => button(toolsDock(), "Devolver a su lugar")!.click());
    expect(button(toolsDock(), "Devolver a su lugar")).toBeNull();
    const p = pos(toolsDock());
    expect(p.x).toBe(EDITOR_SEL.x + EDITOR_SEL.w + 8);
    expect(p.y + toolsDock().offsetHeight).toBe(EDITOR_SEL.y + EDITOR_SEL.h);
  });

  it("keeps the vertical tools beside a wide image in the editor", async () => {
    await begin({ mode: "editor", image: [3600, 900], sourceName: "panorama.png" });
    const sel = host.querySelector<HTMLElement>(".cap-sel")!;
    const right = pos(sel).x + parseFloat(sel.style.width);
    expect(pos(toolsDock()).x).toBe(right + 8);
  });

  it("anchors the outer tooltips of a bar that touches the screen edge", async () => {
    await beginEditor();
    expect(actionsDock().querySelector(".cap-bar")!.hasAttribute("data-tip-align")).toBe(false);
    await begin();
    await key("a", { ctrlKey: true });
    expect(actionsDock().querySelector(".cap-bar")!.getAttribute("data-tip-align")).toBe("end");
  });
});

describe("text tool", () => {
  it("places the textarea so its glyphs start where the text is drawn", async () => {
    await beginEditor();
    await key("t");
    await act(async () => void pointer(capRoot(), "pointerdown", 500, 500));
    const ta = host.querySelector<HTMLTextAreaElement>(".cap-text")!;
    // .cap-text has 2px of left padding; the canvas draws the text at x = 500.
    expect(ta.style.transform).toMatch(/^translate\(498px, /);
  });
});

describe("video monitor picker", () => {
  it("draws a portrait monitor tall and narrow", async () => {
    await begin({
      mode: "video",
      image: null,
      framePath: null,
      monitorCount: 2,
      monitors: [
        { index: 0, name: "A", primary: true, width: 1920, height: 1080 },
        { index: 1, name: "B", primary: false, width: 1080, height: 1920 },
      ],
    });
    const screens = host.querySelectorAll<HTMLElement>(".cap-monitor__screen");
    expect(screens).toHaveLength(2);
    // The screen row is 84 px tall: a 9:16 screen is 47.25 px wide.
    expect(parseFloat(screens[1].style.maxWidth)).toBeCloseTo(47.25, 2);
    expect(parseFloat(screens[0].style.maxWidth)).toBeGreaterThan(132);
  });
});
