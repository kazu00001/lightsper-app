// The frame window is prewarmed and reused across recordings; its page
// unmounts the canvas while hidden and mounts a fresh one on the next show.

import { act } from "react";
import { createRoot, type Root } from "react-dom/client";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import type { FrameInfo } from "../recbar/recApi";
import { call } from "../shared/rpc";

const listeners = new Map<string, (p: unknown) => void>();
const INFO: FrameInfo = {
  visible: true,
  rect: { x: 100, y: 100, w: 400, h: 300 },
  monitor: { x: 0, y: 0, w: 1920, h: 1080 },
  scale: 1,
  fullScreen: false,
  drawMode: false,
};

vi.mock("../shared/rpc", () => ({
  RpcError: class extends Error {},
  call: vi.fn((_module: string, method: string) => Promise.resolve(method === "frameInfo" ? INFO : true)),
  on: (event: string, cb: (p: unknown) => void) => {
    listeners.set(event, cb);
    return () => listeners.delete(event);
  },
}));

let root: Root;
let host: HTMLDivElement;

beforeEach(async () => {
  listeners.clear();
  (globalThis as unknown as { IS_REACT_ACT_ENVIRONMENT: boolean }).IS_REACT_ACT_ENVIRONMENT = true;
  HTMLCanvasElement.prototype.getContext = (() => null) as unknown as typeof HTMLCanvasElement.prototype.getContext;
  HTMLElement.prototype.setPointerCapture = () => {};
  const { Frame } = await import("./Frame");
  host = document.createElement("div");
  document.body.appendChild(host);
  root = createRoot(host);
  await act(async () => root.render(<Frame />));
});

afterEach(() => {
  act(() => root.unmount());
  host.remove();
});

const frame = (info: Partial<FrameInfo>) => act(() => listeners.get("recording:frame")!({ ...INFO, ...info }));
const canvas = () => host.querySelector("canvas")!;
const pointer = (el: Element, type: string, clientX: number, clientY = 0) =>
  act(() => void el.dispatchEvent(new MouseEvent(type, { bubbles: true, clientX, clientY })));

describe("Frame drawing layer", () => {
  it("sizes the backing store to the area on every show, even with the same area", () => {
    expect([canvas().width, canvas().height]).toEqual([400, 300]);
    frame({ visible: false });
    expect(host.querySelector("canvas")).toBeNull();
    frame({ visible: true });
    expect([canvas().width, canvas().height]).toEqual([400, 300]);
  });

  it("keeps the backing store while a grip drags and sizes it once after", () => {
    const grip = host.querySelector(".rf-grip--e")!;
    pointer(grip, "pointerdown", 0);
    pointer(grip, "pointermove", 50);
    expect(canvas().style.width).toBe("450px");
    expect(canvas().width).toBe(400);
    pointer(grip, "pointerup", 50);
    frame({ rect: { ...INFO.rect, w: 450 } });
    expect([canvas().width, canvas().height]).toEqual([450, 300]);
  });
});

describe("Frame drag cut short by the recording's end", () => {
  // Stopping the recording mid-drag hides the frame, which unmounts the held
  // grip, so its pointerup never arrives. The hidden page is reused for the
  // next recording, which must show its real area, not the dragged one.
  const box = (el: HTMLElement) => [el.style.left, el.style.top, el.style.width, el.style.height];
  const REAL = ["100px", "100px", "400px", "300px"];

  it.each([
    ["a grip", ".rf-grip--e"],
    ["the move tab", ".rf-move"],
  ])("drops a drag held on %s when the frame hides", (_name, selector) => {
    vi.mocked(call).mockClear();
    const held = host.querySelector(selector)!;
    pointer(held, "pointerdown", 0);
    pointer(held, "pointermove", 50);
    frame({ visible: false });
    frame({ visible: true });

    const border = host.querySelector<HTMLElement>(".rf-frame")!;
    expect(box(canvas())).toEqual(REAL);
    expect(box(border)).toEqual(REAL);
    expect(border.classList.contains("is-dragging")).toBe(false);
    expect(host.querySelector(".rf-size")).toBeNull();
    expect([canvas().width, canvas().height]).toEqual([400, 300]);
    // The cut-short drag never moves the recorded area, and a pointer that
    // later passes over a grip does not resume it.
    expect(vi.mocked(call).mock.calls.some(([, method]) => method === "moveArea")).toBe(false);
    pointer(host.querySelector(".rf-grip--e")!, "pointermove", 80);
    expect(box(canvas())).toEqual(REAL);
  });
});

describe("Frame size readout", () => {
  // The recording bar sits just below the area and the frame leaves a hole
  // over it, so a readout below a small area was never drawn.
  const dragEast = () => {
    const grip = host.querySelector(".rf-grip--e")!;
    pointer(grip, "pointerdown", 0);
    pointer(grip, "pointermove", 10);
    return host.querySelector(".rf-size")!;
  };

  it("shows above the area", () => {
    const size = dragEast();
    expect(size.textContent).toBe("410 × 300");
    expect(size.classList.contains("rf-size--below")).toBe(false);
  });

  it("goes below only when there is no room above", () => {
    frame({ rect: { ...INFO.rect, y: 20 } });
    expect(dragEast().classList.contains("rf-size--below")).toBe(true);
  });
});

describe("Frame look", () => {
  it("marks the area with four corners and a tab to move it that shows its size", () => {
    frame({});
    expect(host.querySelectorAll(".rf-corner")).toHaveLength(4);
    const tab = host.querySelector<HTMLButtonElement>(".rf-move")!;
    expect(tab.getAttribute("aria-label")).toBe("Mover el área");
    expect(tab.textContent).toContain("Mover");
    expect(tab.querySelector(".rf-move__size")!.textContent).toMatch(/^\d+ × \d+$/);
  });

  it("lights the edge while drawing", () => {
    frame({ drawMode: true });
    expect(host.querySelector(".rf-frame")!.classList.contains("is-drawing")).toBe(true);
  });

  it("hides the move tab and the grips while drawing, they do nothing then", () => {
    frame({ drawMode: true });
    expect(host.querySelector(".rf-move")).toBeNull();
    expect(host.querySelectorAll(".rf-grip")).toHaveLength(0);
    frame({ drawMode: false });
    expect(host.querySelector(".rf-move")).not.toBeNull();
    expect(host.querySelectorAll(".rf-grip")).toHaveLength(8);
  });

  it("repaints the whole window when a tool turns on or off", () => {
    // A region change leaves WebView2 white until the page paints a new
    // frame; a fresh full-window layer makes that frame cover everything.
    frame({ drawMode: true });
    const on = host.querySelector(".rf-flush");
    expect(on).not.toBeNull();
    frame({ drawMode: false });
    const off = host.querySelector(".rf-flush");
    expect(off).not.toBeNull();
    expect(off).not.toBe(on);
  });
});
