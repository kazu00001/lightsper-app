// Behavior of the real capture overlay in jsdom. jsdom has no layout, so each
// toolbar reports a size derived from its keys (36 px per child plus the
// bar's padding), and animation frames run only when a test flushes them.

import { act, createElement, memo, type ComponentType } from "react";
import { createRoot, type Root } from "react-dom/client";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import type { Begin } from "./api";
import { POP_LEAVE_MS, TIP_COOL_MS, TIP_DELAY_MS } from "./Toolbars";

const listeners = new Map<string, (p: unknown) => void>();
const renders = vi.hoisted(() => ({ tools: 0, actions: 0 }));
const settings = vi.hoisted(() => ({
  uiState: {} as Record<string, unknown>,
  capture: { selectionColor: "#ffffff", copyOnRelease: false, windowDetect: false, ocr: false, stepTool: false },
}));
// Stable, like the real useSettings() update.
const updateSettings = vi.hoisted(() => () => Promise.resolve());
const rpc = vi.hoisted(() => ({
  calls: [] as { mod: string; method: string; args: Record<string, unknown> }[],
  /** Reply per method (default null); a function replies later. */
  replies: {} as Record<string, unknown>,
  toasts: [] as { text: string; kind?: string }[],
}));

vi.mock("../shared/rpc", () => ({
  on: (event: string, cb: (p: unknown) => void) => {
    listeners.set(event, cb);
    return () => listeners.delete(event);
  },
  ctUrl: (p: string) => `http://ct.localhost/${p}`,
  call: (mod: string, method: string, args: Record<string, unknown>) => {
    rpc.calls.push({ mod, method, args });
    const r = rpc.replies[method];
    return typeof r === "function" ? (r as () => Promise<unknown>)() : Promise.resolve(r ?? null);
  },
  callBin: () => Promise.resolve({ status: "done" }),
}));
vi.mock("../shared/api", () => ({
  app: {
    toast: (text: string, kind?: string) => {
      rpc.toasts.push({ text, kind });
      return Promise.resolve();
    },
  },
}));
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
let CaptureApp: ComponentType;

beforeEach(async () => {
  listeners.clear();
  rpc.calls = [];
  rpc.replies = {};
  rpc.toasts = [];
  settings.capture.windowDetect = false;
  settings.capture.ocr = false;
  settings.capture.stepTool = false;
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
  CaptureApp = (await import("./CaptureApp")).CaptureApp;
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

describe("overlay parked small while hidden", () => {
  it("lays the editor out for the whole monitor even before the window has grown", async () => {
    // Hidden overlays wait as a tiny window (its graphics memory follows its
    // size) and grow to the monitor as they show: the session may arrive first.
    Object.defineProperty(window, "innerWidth", { configurable: true, value: 16 });
    Object.defineProperty(window, "innerHeight", { configurable: true, value: 16 });
    await begin({
      mode: "editor",
      image: [1200, 800],
      sourceName: "foto.png",
      scale: 2,
      monitors: [{ index: 0, name: "Pantalla", primary: true, x: 0, y: 0, width: VW * 2, height: VH * 2 }],
    });
    const sel = host.querySelector<HTMLElement>(".cap-sel")!;
    expect(pos(sel)).toEqual({ x: EDITOR_SEL.x, y: EDITOR_SEL.y });
  });
});

describe("editor selection and the real viewport", () => {
  it("follows the image once the window has its real size", async () => {
    // With Windows "Text size" above 100 % the page is narrower than the
    // monitor's size says, so the estimate the editor opens with is off.
    Object.defineProperty(window, "innerWidth", { configurable: true, value: 16 });
    Object.defineProperty(window, "innerHeight", { configurable: true, value: 16 });
    await begin({
      mode: "editor",
      image: [1200, 800],
      sourceName: "foto.png",
      monitors: [{ index: 0, name: "Pantalla", primary: true, x: 0, y: 0, width: VW, height: VH }],
    });
    const sel = () => host.querySelector<HTMLElement>(".cap-sel")!;
    expect(pos(sel())).toEqual({ x: EDITOR_SEL.x, y: EDITOR_SEL.y });
    Object.defineProperty(window, "innerWidth", { configurable: true, value: 1720 });
    Object.defineProperty(window, "innerHeight", { configurable: true, value: VH });
    await act(async () => void window.dispatchEvent(new Event("resize")));
    // 200 px narrower: the centred image moves 100 px left, and so does the frame.
    expect(pos(sel())).toEqual({ x: EDITOR_SEL.x - 100, y: EDITOR_SEL.y });
    await key("c", { ctrlKey: true });
    expect(rpc.calls.find((c) => c.method === "output")?.args.rect).toEqual({ x: 0, y: 0, w: 1200, h: 800 });
  });
});

describe("annotation canvas", () => {
  it("is not cleared while it is already blank, and still is after drawing", async () => {
    const clearRect = vi.fn();
    const ctx = new Proxy({ clearRect } as Record<string, unknown>, {
      get: (t, k) => (k in t ? t[k as string] : () => ({ width: 0 })),
      set: () => true,
    });
    HTMLCanvasElement.prototype.getContext = (() => ctx) as unknown as typeof HTMLCanvasElement.prototype.getContext;
    await begin();
    clearRect.mockClear();
    await drag(capRoot(), { x: 100, y: 100 }, { x: 600, y: 500 });
    expect(clearRect).not.toHaveBeenCalled();

    // A line is drawn, then undone: the canvas has to be wiped.
    await act(async () => void button(toolsDock(), "Línea")!.click());
    await drag(capRoot(), { x: 200, y: 200 }, { x: 300, y: 300 });
    expect(clearRect).toHaveBeenCalled();
    clearRect.mockClear();
    await key("z", { ctrlKey: true });
    expect(clearRect).toHaveBeenCalledTimes(1);
  });
});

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

describe("size readout", () => {
  it("gives the size of the image Copy produces, even at a fractional zoom", async () => {
    // 2560 × 1440 at 150 %: the window is 1707 CSS px wide, the image covers
    // 1706.67 of them.
    Object.defineProperty(window, "devicePixelRatio", { configurable: true, value: 1.5 });
    Object.defineProperty(window, "innerWidth", { configurable: true, value: 1707 });
    Object.defineProperty(window, "innerHeight", { configurable: true, value: 960 });
    rpc.replies.output = { status: "done" };
    await begin({ image: [2560, 1440], scale: 1.5 });
    const size = () => host.querySelector(".cap-size")?.textContent;
    await drag(capRoot(), { x: 100, y: 100 }, { x: 400, y: 300 });
    expect(size()).toBe("450 × 300");
    await key("a", { ctrlKey: true });
    expect(size()).toBe("2560 × 1440");
    await key("c", { ctrlKey: true });
    const out = rpc.calls.find((c) => c.method === "output");
    expect(out?.args.rect).toEqual({ x: 0, y: 0, w: 2560, h: 1440 });
  });

  it("reads the width of a selection that is still flat while it is drawn", async () => {
    await begin();
    await act(async () => void pointer(capRoot(), "pointerdown", 100, 100));
    await act(async () => void pointer(capRoot(), "pointermove", 400, 100));
    await act(async () => runFrames());
    expect(host.querySelector(".cap-size")?.textContent).toBe("300 × 0");
    await act(async () => void pointer(capRoot(), "pointerup", 400, 100));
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

  it("tells each docked bar which side of the selection it enters from", async () => {
    await begin();
    await drag(capRoot(), { x: 100, y: 100 }, { x: 400, y: 300 });
    expect(toolsDock().dataset.dock).toBe("right");
    expect(actionsDock().dataset.dock).toBe("below");
    // A bar the user moved is no longer docked to a side.
    await drag(actionsDock().querySelector(".cap-grip")!, { x: 300, y: 320 }, { x: 900, y: 700 });
    expect(actionsDock().dataset.dock).toBeUndefined();
    expect(toolsDock().dataset.dock).toBe("right");
  });

  it("shows a closed hand while a bar is carried, and the usual cursor after", async () => {
    await beginEditor();
    const grip = actionsDock().querySelector(".cap-grip")!;
    await act(async () => void pointer(grip, "pointerdown", 1500, 950));
    expect(capRoot().style.cursor).toBe("grabbing");
    await act(async () => void pointer(capRoot(), "pointermove", 1400, 900));
    await act(async () => runFrames());
    expect(capRoot().style.cursor).toBe("grabbing");
    await act(async () => void pointer(capRoot(), "pointerup", 50, 50));
    expect(capRoot().style.cursor).toBe("crosshair");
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
        { index: 0, name: "A", primary: true, x: 0, y: 0, width: 1920, height: 1080 },
        { index: 1, name: "B", primary: false, x: 1920, y: 0, width: 1080, height: 1920 },
      ],
    });
    const screens = host.querySelectorAll<HTMLElement>(".cap-monitor__screen");
    expect(screens).toHaveLength(2);
    // The screen row is 84 px tall: a 9:16 screen is 47.25 px wide.
    expect(parseFloat(screens[1].style.maxWidth)).toBeCloseTo(47.25, 2);
    expect(parseFloat(screens[0].style.maxWidth)).toBeGreaterThan(132);
  });

  // The owner's desk: a small screen on the left, the main one on the right.
  // As "Pantalla 1" the empty small one was recorded by mistake.
  const DESK = {
    mode: "video" as const,
    image: null,
    framePath: null,
    monitorCount: 2,
    monitors: [
      { index: 1, name: "2460G4", primary: false, x: -1920, y: 237, width: 1920, height: 1080 },
      { index: 0, name: "Mi monitor", primary: true, x: 0, y: 0, width: 3440, height: 1440 },
    ],
  };
  const choices = () => [...host.querySelectorAll<HTMLButtonElement>(".cap-monitor")];
  const hover = (el: Element, type: "pointerover" | "pointerout") =>
    act(async () => void el.dispatchEvent(new MouseEvent(type, { bubbles: true, relatedTarget: document.body })));

  it("puts the screen you are on first and says where the other one is", async () => {
    await begin(DESK);
    expect(choices().map((c) => c.querySelector(".cap-monitor__name")!.textContent)).toEqual(["Esta pantallaprincipal", "La otra pantallaa la izquierda"]);
    await act(async () => choices()[0].click());
    expect(rpc.calls.find((c) => c.method === "pickVideo")?.args).toEqual({ gen: 1, monitor: 0, rect: null, fullScreen: true });
  });

  it("tells every screen which one is pointed at, and when none is", async () => {
    await begin(DESK);
    await hover(choices()[1], "pointerover");
    expect(rpc.calls.filter((c) => c.method === "aim").map((c) => c.args)).toEqual([{ gen: 1, monitor: 1 }]);
    await hover(choices()[1], "pointerout");
    expect(rpc.calls.filter((c) => c.method === "aim").at(-1)?.args).toEqual({ gen: 1, monitor: null });
  });

  it("lights this screen's edge while it is the one pointed at", async () => {
    await begin(DESK);
    const aim = (monitor: number | null, gen = 1) => act(async () => void listeners.get("capture:aim")!({ gen, monitor }));
    // The mouse is here, so its edge is lit; not while the other one is pointed at.
    expect(host.querySelector(".is-hover")).toBeTruthy();
    expect(host.querySelector(".cap-aim")).toBeNull();
    await aim(1);
    expect(host.querySelector(".cap-aim")).toBeNull();
    expect(host.querySelector(".is-hover")).toBeNull();
    await aim(0);
    expect(host.querySelector(".cap-aim")).toBeTruthy();
    await aim(null);
    expect(host.querySelector(".cap-aim")).toBeNull();
    await aim(0, 99);
    expect(host.querySelector(".cap-aim")).toBeNull();
    await aim(0);
    await begin(DESK);
    expect(host.querySelector(".cap-aim")).toBeNull();
  });
});

/** Every key of the tools bar, in order. */
const toolLabels = () => [...toolsDock().querySelectorAll("button")].map((b) => b.getAttribute("aria-label"));
/** Settings changed in another window: the page renders again with them. */
const rerender = () => act(async () => root.render(<CaptureApp />));

async function click(x: number, y: number) {
  await act(async () => void pointer(capRoot(), "pointerdown", x, y));
  await act(async () => void pointer(capRoot(), "pointerup", x, y));
}

describe("pick a window with one click (S4)", () => {
  // Front to back, in image px of this monitor.
  const WINDOWS = [
    { x: 200, y: 100, w: 800, h: 600 },
    { x: 0, y: 0, w: 1920, h: 1040 },
  ];
  const winBox = () => host.querySelector<HTMLElement>(".cap-win");
  const selBox = () => host.querySelector<HTMLElement>(".cap-sel");

  it("off: shows no window and a click selects nothing, as before", async () => {
    await begin({ windows: WINDOWS, cursor: [300, 300] });
    expect(winBox()).toBeNull();
    expect(host.querySelector(".cap-hint")?.textContent).toContain("Arrastrá para elegir un área");
    await click(300, 300);
    expect(selBox()).toBeNull();
    expect(docks()).toHaveLength(0);
  });

  it("on: marks the window under the mouse as soon as the capture opens", async () => {
    settings.capture.windowDetect = true;
    await begin({ windows: WINDOWS, cursor: [300, 300] });
    expect(pos(winBox()!)).toEqual({ x: 200, y: 100 });
    expect(winBox()!.style.width).toBe("800px");
    expect(winBox()!.style.height).toBe("600px");
    expect(host.querySelector(".cap-hint")?.textContent).toContain("clic en una ventana");
  });

  it("on: follows the mouse to the window under it", async () => {
    settings.capture.windowDetect = true;
    await begin({ windows: WINDOWS, cursor: [300, 300] });
    await act(async () => void pointer(capRoot(), "pointermove", 1500, 900));
    expect(pos(winBox()!)).toEqual({ x: 0, y: 0 });
    expect(winBox()!.style.width).toBe("1920px");
    await act(async () => void pointer(capRoot(), "pointermove", 1500, 1060));
    expect(winBox()).toBeNull();
  });

  it("on: a click takes the window whole", async () => {
    settings.capture.windowDetect = true;
    await begin({ windows: WINDOWS, cursor: [300, 300] });
    await click(300, 300);
    expect(selBox()!.style.width).toBe("800px");
    expect(selBox()!.style.height).toBe("600px");
    expect(pos(selBox()!)).toEqual({ x: 200, y: 100 });
    expect(winBox()).toBeNull();
    expect(toolsDock()).toBeTruthy();
  });

  it("on: a click that wobbles a pixel or two keeps the window lit until it is picked", async () => {
    settings.capture.windowDetect = true;
    await begin({ windows: WINDOWS, cursor: [300, 300] });
    await act(async () => void pointer(capRoot(), "pointerdown", 300, 300));
    await act(async () => void pointer(capRoot(), "pointermove", 302, 301));
    await act(async () => runFrames());
    expect(selBox()).toBeNull();
    expect(winBox()).toBeTruthy();
    expect(host.querySelector(".cap-size")).toBeNull();
    expect(host.querySelector(".cap-hint")?.textContent).toContain("clic en una ventana");
    await act(async () => void pointer(capRoot(), "pointerup", 302, 301));
    expect(selBox()!.style.width).toBe("800px");
    expect(pos(selBox()!)).toEqual({ x: 200, y: 100 });
  });

  it("on: dragging still selects an area", async () => {
    settings.capture.windowDetect = true;
    await begin({ windows: WINDOWS, cursor: [300, 300] });
    await drag(capRoot(), { x: 100, y: 100 }, { x: 400, y: 300 });
    expect(selBox()!.style.width).toBe("300px");
    expect(selBox()!.style.height).toBe("200px");
  });

  it("on: copies exactly the window's pixels under a fractional zoom", async () => {
    Object.defineProperty(window, "devicePixelRatio", { configurable: true, value: 1.25 });
    settings.capture.windowDetect = true;
    rpc.replies.output = { status: "done" };
    const win = { x: 250, y: 125, w: 1000, h: 750 };
    await begin({ image: [2400, 1350], scale: 1.25, windows: [win], cursor: [400, 400] });
    await click(320, 320);
    await key("c", { ctrlKey: true });
    const out = rpc.calls.find((c) => c.method === "output");
    expect(out?.args.rect).toEqual(win);
  });

  it("on: the editor ignores windows", async () => {
    settings.capture.windowDetect = true;
    await begin({ mode: "editor", image: [1200, 800], sourceName: "foto.png", windows: WINDOWS, cursor: [300, 300] });
    expect(winBox()).toBeNull();
  });
});

/** Every key of the actions bar, in order. */
const actionLabels = () => [...actionsDock().querySelectorAll("button")].map((b) => b.getAttribute("aria-label"));

describe("copy the capture's text (S5)", () => {
  const BEFORE = ["Volver a seleccionar", "Imprimir", "Guardar", "Copiar y cerrar", "Cerrar"];
  const READ = "Copiar texto y cerrar";

  it("off: the actions bar keeps exactly its previous keys", async () => {
    await begin();
    await drag(capRoot(), { x: 100, y: 100 }, { x: 400, y: 300 });
    expect(actionLabels()).toEqual(BEFORE);
  });

  it("on: «Copiar texto» reads the selection's pixels", async () => {
    settings.capture.ocr = true;
    let finish: (v: unknown) => void = () => {};
    rpc.replies.ocr = () => new Promise((r) => (finish = r));
    await begin();
    await drag(capRoot(), { x: 100, y: 100 }, { x: 400, y: 300 });
    expect(actionLabels()).toEqual(["Volver a seleccionar", "Imprimir", "Guardar", READ, "Copiar y cerrar", "Cerrar"]);
    await act(async () => button(actionsDock(), READ)!.click());
    const ocr = rpc.calls.find((c) => c.method === "ocr");
    expect(ocr).toMatchObject({ mod: "capture", args: { gen: 1, monitor: 0, rect: { x: 100, y: 100, w: 300, h: 200 }, masks: [] } });
    expect(host.querySelector(".cap-hint")?.textContent).toContain("Leyendo el texto…");
    await act(async () => finish({ status: "done" }));
    expect(rpc.toasts).toEqual([]);
  });

  it("on: says so and stays open when there is no text, focus kept on the key", async () => {
    settings.capture.ocr = true;
    rpc.replies.ocr = { status: "empty" };
    await begin();
    await drag(capRoot(), { x: 100, y: 100 }, { x: 400, y: 300 });
    const key = button(actionsDock(), READ)!;
    key.focus();
    await act(async () => key.click());
    expect(rpc.toasts).toEqual([{ text: "No hay texto en el recuadro. Probá con un área más grande o más nítida.", kind: "info" }]);
    expect(host.querySelector(".cap-hint")).toBeNull();
    expect(capRoot().classList.contains("is-reading")).toBe(false);
    // Same element: the bar was not remounted, so focus stays put.
    expect(button(actionsDock(), READ)).toBe(key);
    expect(document.activeElement).toBe(key);
  });

  it("on: while reading, the bars stay, show they are busy, and the cursor says so", async () => {
    settings.capture.ocr = true;
    rpc.replies.ocr = () => new Promise(() => {});
    await begin();
    await drag(capRoot(), { x: 100, y: 100 }, { x: 400, y: 300 });
    const bar = actionsDock().querySelector(".cap-bar")!;
    await act(async () => button(actionsDock(), READ)!.click());
    expect(actionsDock().querySelector(".cap-bar")).toBe(bar);
    expect(bar.getAttribute("aria-busy")).toBe("true");
    // capture.css dims the tools under this class and turns the key's icon into a spinner.
    expect(capRoot().classList.contains("is-reading")).toBe(true);
    expect(button(actionsDock(), READ)!.querySelector(".cap-spin")).toBeTruthy();
    expect(capRoot().style.cursor).toBe("progress");
    await act(async () => void pointer(capRoot(), "pointermove", 200, 200));
    expect(capRoot().style.cursor).toBe("progress");
  });

  it("on: Escape cancels while reading, even with a drawing tool picked", async () => {
    settings.capture.ocr = true;
    rpc.replies.ocr = () => new Promise(() => {});
    await begin();
    await drag(capRoot(), { x: 100, y: 100 }, { x: 400, y: 300 });
    await key("p");
    await act(async () => button(actionsDock(), READ)!.click());
    expect(host.querySelector(".cap-hint")?.textContent).toContain("Esc");
    await key("Escape");
    expect(rpc.calls.filter((c) => c.method === "cancel")).toEqual([{ mod: "capture", method: "cancel", args: { gen: 1 } }]);
  });

  it("on: no toast when the capture closed while reading", async () => {
    settings.capture.ocr = true;
    let finish: (v: unknown) => void = () => {};
    rpc.replies.ocr = () => new Promise((r) => (finish = r));
    await begin();
    await drag(capRoot(), { x: 100, y: 100 }, { x: 400, y: 300 });
    await act(async () => button(actionsDock(), READ)!.click());
    await act(async () => listeners.get("capture:end")!({ gen: 1 }));
    expect(capRoot().style.cursor).toBe("");
    await act(async () => finish({ status: "empty" }));
    expect(rpc.toasts).toEqual([]);
  });

  it("on: leaves the areas hidden with Difuminar out of the reading", async () => {
    settings.capture.ocr = true;
    rpc.replies.ocr = () => new Promise(() => {});
    await beginEditor();
    await key("b");
    // One blur inside the image, one half outside it.
    await drag(capRoot(), { x: 400, y: 200 }, { x: 500, y: 260 });
    await drag(capRoot(), { x: 300, y: 300 }, { x: 420, y: 340 });
    await act(async () => button(actionsDock(), READ)!.click());
    const ocr = rpc.calls.find((c) => c.method === "ocr");
    expect(ocr?.args.masks).toEqual([
      { x: 40, y: 76, w: 100, h: 60 },
      { x: 0, y: 176, w: 60, h: 40 },
    ]);
  });

  it("turns on live, without reopening the capture", async () => {
    await begin();
    await drag(capRoot(), { x: 100, y: 100 }, { x: 400, y: 300 });
    expect(button(actionsDock(), READ)).toBeNull();
    settings.capture.ocr = true;
    await rerender();
    expect(button(actionsDock(), READ)).toBeTruthy();
  });
});

describe("numbered steps (S7)", () => {
  /** A 2D context that keeps the texts of the last redraw. */
  function recordCanvas(): () => string[] {
    let texts: string[] = [];
    const store: Record<string | symbol, unknown> = {};
    const ctx = new Proxy(store, {
      get(t, k) {
        if (k === "fillText") return (s: string) => void texts.push(s);
        if (k === "clearRect") return () => void (texts = []);
        if (k === "measureText") return () => ({ width: 8, actualBoundingBoxAscent: 10, actualBoundingBoxDescent: 0 });
        if (k in t) return t[k];
        return () => {};
      },
      set(t, k, v) {
        t[k] = v;
        return true;
      },
    });
    HTMLCanvasElement.prototype.getContext = (() => ctx) as unknown as typeof HTMLCanvasElement.prototype.getContext;
    return () => texts;
  }

  it("off: no step tool, N does nothing and a click adds no mark", async () => {
    await beginEditor();
    const before = toolLabels();
    expect(before).not.toContain("Pasos numerados");
    await key("n");
    expect(button(toolsDock(), "Puntero")!.getAttribute("aria-pressed")).toBe("true");
    await click(500, 500);
    expect(button(toolsDock(), "Borrar todo")!.disabled).toBe(true);
    expect(toolLabels()).toEqual(before);
  });

  it("on: N picks the tool and each click drops the next number", async () => {
    settings.capture.stepTool = true;
    const texts = recordCanvas();
    await beginEditor();
    expect(toolLabels()).toContain("Pasos numerados");
    await key("n");
    expect(button(toolsDock(), "Pasos numerados")!.getAttribute("aria-pressed")).toBe("true");
    for (const x of [500, 600, 700]) await click(x, 500);
    expect(texts()).toEqual(["1", "2", "3"]);
  });

  it("on: deleting a step renumbers the rest, and undo brings it back", async () => {
    settings.capture.stepTool = true;
    const texts = recordCanvas();
    await beginEditor();
    await key("n");
    for (const x of [500, 600, 700]) await click(x, 500);
    await key("v");
    await click(600, 500);
    await key("Delete");
    expect(texts()).toEqual(["1", "2"]);
    await key("z", { ctrlKey: true });
    expect(texts()).toEqual(["1", "2", "3"]);
  });

  it("turning it off while in use goes back to the pointer", async () => {
    settings.capture.stepTool = true;
    await beginEditor();
    await key("n");
    settings.capture.stepTool = false;
    await rerender();
    expect(toolLabels()).not.toContain("Pasos numerados");
    expect(button(toolsDock(), "Puntero")!.getAttribute("aria-pressed")).toBe("true");
  });
});

describe("tooltips", () => {
  const over = (el: Element, related: Element | null = null) =>
    act(async () => {
      el.dispatchEvent(new PointerEvent("pointerover", { bubbles: true, relatedTarget: related }));
    });
  const leave = (bar: Element) =>
    act(async () => {
      // React derives pointerleave from pointerout towards an element outside the bar.
      bar.dispatchEvent(new PointerEvent("pointerout", { bubbles: true, relatedTarget: capRoot() }));
      capRoot().dispatchEvent(new PointerEvent("pointerover", { bubbles: true, relatedTarget: bar }));
    });

  it("after the first one has shown, the next keys of the bar show theirs at once", async () => {
    await begin();
    await drag(capRoot(), { x: 100, y: 100 }, { x: 400, y: 300 });
    const bar = toolsDock().querySelector<HTMLElement>(".cap-bar")!;
    vi.useFakeTimers();
    try {
      await over(button(bar, "Lápiz")!, capRoot());
      await act(async () => void vi.advanceTimersByTime(TIP_DELAY_MS - 1));
      expect(bar.dataset.tipWarm).toBeUndefined();
      await act(async () => void vi.advanceTimersByTime(1));
      expect(bar.dataset.tipWarm).toBe("");
      // Moving inside the bar keeps it warm.
      await over(button(bar, "Línea")!, button(bar, "Lápiz"));
      expect(bar.dataset.tipWarm).toBe("");
      // Leaving the bar: the last tooltip fades normally...
      await leave(bar);
      expect(bar.dataset.tipWarm).toBeUndefined();
      // ...and coming straight back skips the delay again.
      await over(button(bar, "Flecha")!, capRoot());
      expect(bar.dataset.tipWarm).toBe("");
    } finally {
      vi.useRealTimers();
    }
  });

  it("a key left before its tooltip showed does not warm the bar", async () => {
    await begin();
    await drag(capRoot(), { x: 100, y: 100 }, { x: 400, y: 300 });
    const bar = toolsDock().querySelector<HTMLElement>(".cap-bar")!;
    vi.useFakeTimers();
    try {
      await over(button(bar, "Lápiz")!, capRoot());
      await act(async () => void vi.advanceTimersByTime(200));
      await leave(bar);
      await act(async () => void vi.advanceTimersByTime(TIP_COOL_MS + TIP_DELAY_MS));
      expect(bar.dataset.tipWarm).toBeUndefined();
      // Coming back later waits for the delay as usual.
      await over(button(bar, "Línea")!, capRoot());
      expect(bar.dataset.tipWarm).toBeUndefined();
    } finally {
      vi.useRealTimers();
    }
  });
});

describe("color of the selected annotation", () => {
  /** A 2D context that keeps the stroke color of each rectangle of the last redraw. */
  function recordRects(): () => string[] {
    let rects: string[] = [];
    const store: Record<string | symbol, unknown> = {};
    const ctx = new Proxy(store, {
      get(t, k) {
        if (k === "strokeRect") return () => void rects.push(String(t.strokeStyle));
        if (k === "clearRect") return () => void (rects = []);
        if (k in t) return t[k];
        return () => {};
      },
      set(t, k, v) {
        t[k] = v;
        return true;
      },
    });
    HTMLCanvasElement.prototype.getContext = (() => ctx) as unknown as typeof HTMLCanvasElement.prototype.getContext;
    return () => rects;
  }
  const pickColor = async (name: string) => {
    await act(async () => button(toolsDock(), "Color")!.click());
    await act(async () => button(toolsDock(), name)!.click());
  };
  const canClear = () => !button(toolsDock(), "Borrar todo")!.disabled;
  /** A rectangle in the default red, selected with the pointer. */
  async function selectedRect() {
    await beginEditor();
    await key("r");
    await drag(capRoot(), { x: 400, y: 200 }, { x: 500, y: 260 });
    await key("v");
    await click(400, 230); // on its left side
  }

  it("a Difuminar box has no color: picking one adds no undo step", async () => {
    await beginEditor();
    await key("b");
    await drag(capRoot(), { x: 400, y: 200 }, { x: 500, y: 260 });
    await key("v");
    await click(450, 230);
    await pickColor("Azul");
    // A single Ctrl+Z takes the blur away.
    await key("z", { ctrlKey: true });
    expect(canClear()).toBe(false);
  });

  it("picking the color it already has adds no undo step", async () => {
    await selectedRect();
    await pickColor("Rojo");
    await key("z", { ctrlKey: true });
    expect(canClear()).toBe(false);
  });

  it("picking another color recolors it, undone with one Ctrl+Z", async () => {
    const rects = recordRects();
    await selectedRect();
    await pickColor("Azul");
    expect(rects()[0]).toBe("#0a84ff");
    await key("z", { ctrlKey: true });
    expect(rects()).toEqual(["#ff3b30"]);
    expect(canClear()).toBe(true);
  });
});

describe("tool popovers and the keyboard", () => {
  const POPOVERS = [
    { opener: "Formas", choice: "Elipse" },
    { opener: "Color", choice: "Azul" },
    { opener: "Grosor", choice: "Grueso" },
  ];

  /** Opens a popover of the tools bar and focuses one of its choices. */
  async function focusChoice(opener: string, choice: string): Promise<HTMLButtonElement> {
    await begin();
    await drag(capRoot(), { x: 100, y: 100 }, { x: 400, y: 300 });
    await act(async () => button(toolsDock(), opener)!.click());
    const item = button(toolsDock(), choice)!;
    item.focus();
    expect(document.activeElement).toBe(item);
    return item;
  }

  it.each(POPOVERS)("a choice in $opener hands the focus back to the $opener key", async ({ opener, choice }) => {
    const item = await focusChoice(opener, choice);
    vi.useFakeTimers();
    try {
      await act(async () => item.click());
      await act(async () => void vi.advanceTimersByTime(POP_LEAVE_MS));
      expect(toolsDock().querySelector(".cap-pop")).toBeNull();
      expect(document.activeElement).toBe(button(toolsDock(), opener));
    } finally {
      vi.useRealTimers();
    }
  });

  it("Escape closes the popover, hands the focus back to its key and keeps the capture open", async () => {
    const item = await focusChoice("Color", "Azul");
    vi.useFakeTimers();
    try {
      await act(async () => void item.dispatchEvent(new KeyboardEvent("keydown", { key: "Escape", bubbles: true })));
      await act(async () => void vi.advanceTimersByTime(POP_LEAVE_MS));
      expect(toolsDock().querySelector(".cap-pop")).toBeNull();
      expect(document.activeElement).toBe(button(toolsDock(), "Color"));
      expect(rpc.calls.some((c) => c.method === "cancel")).toBe(false);
    } finally {
      vi.useRealTimers();
    }
  });
});
