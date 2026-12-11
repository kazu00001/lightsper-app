// The dictation island (approved design): a black pill at the top of the
// screen with the turquoise "Flujo" light on its border. It shows what the
// dictation is doing and is gone when nothing is happening.

import { act } from "react";
import { createRoot, type Root } from "react-dom/client";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { ISLAND_SCALE, Island, type IslandProps } from "./Island";

let root: Root;
let host: HTMLDivElement;
beforeEach(() => {
  (globalThis as unknown as { IS_REACT_ACT_ENVIRONMENT: boolean }).IS_REACT_ACT_ENVIRONMENT = true;
  host = document.createElement("div");
  document.body.appendChild(host);
  root = createRoot(host);
});
afterEach(() => {
  act(() => root.unmount());
  host.remove();
});

const handlers = () => ({ onStop: vi.fn(), onPause: vi.fn(), onResume: vi.fn(), onMute: vi.fn() });

async function show(p: Partial<IslandProps>) {
  const h = handlers();
  await act(async () => root.render(<Island state="listening" elapsedMs={0} muted={false} level={0} delivery={null} {...h} {...p} />));
  return h;
}
const island = () => host.querySelector<HTMLElement>(".isl")!;

// The light is drawn on a canvas; jsdom has none, so a stub context counts
// the frames it draws (each one starts by clearing the canvas).
function stubCanvas() {
  let strokes = 0;
  const ctx = new Proxy({}, { get: (_, k) => (k === "clearRect" ? () => void strokes++ : () => {}), set: () => true });
  vi.spyOn(HTMLCanvasElement.prototype, "getContext").mockImplementation(() => ctx as unknown as CanvasRenderingContext2D);
  return () => strokes;
}

describe("Island light in Liviano", () => {
  afterEach(() => {
    delete document.documentElement.dataset.lite;
    vi.restoreAllMocks();
  });

  it("runs a frame loop normally", async () => {
    stubCanvas();
    const raf = vi.spyOn(globalThis, "requestAnimationFrame").mockImplementation(() => 1);
    await show({ state: "listening" });
    expect(raf).toHaveBeenCalled();
  });

  it("draws the rim once per state, with no frame loop", async () => {
    const strokes = stubCanvas();
    const raf = vi.spyOn(globalThis, "requestAnimationFrame").mockImplementation(() => 1);
    document.documentElement.dataset.lite = "on";
    await show({ state: "listening" });
    expect(raf).not.toHaveBeenCalled();
    const first = strokes();
    expect(first).toBeGreaterThan(0);
    await show({ state: "listening", level: 0.8 });
    expect(strokes()).toBe(first);
    await show({ state: "transcribing" });
    expect(strokes()).toBeGreaterThan(first);
    expect(raf).not.toHaveBeenCalled();
  });

  it("redraws the rim at the new width once the island has resized", async () => {
    stubCanvas();
    vi.spyOn(globalThis, "requestAnimationFrame").mockImplementation(() => 1);
    document.documentElement.dataset.lite = "on";
    let width = 272;
    vi.spyOn(HTMLElement.prototype, "offsetWidth", "get").mockImplementation(() => width);
    vi.spyOn(HTMLElement.prototype, "offsetHeight", "get").mockImplementation(() => 48);
    await show({ state: "listening" });
    const rim = host.querySelector<HTMLCanvasElement>(".isl__rim")!;
    const before = rim.style.width;
    // The state changes first; the width follows with a short transition.
    await show({ state: "transcribing" });
    width = 196;
    await act(async () => island().dispatchEvent(new Event("transitionend", { bubbles: true })));
    expect(rim.style.width).not.toBe(before);
    expect(parseFloat(rim.style.width) - parseFloat(before)).toBe(196 - 272);
  });
});

describe("Island size", () => {
  const zoom = () => island().style.getPropertyValue("--isl-zoom");

  it("is drawn at the chosen size", async () => {
    await show({ scale: 1.15 });
    expect(zoom()).toBe("1.15");
  });

  it("never gets smaller than legible or larger than a pill", async () => {
    await show({ scale: 0.3 });
    expect(zoom()).toBe(String(ISLAND_SCALE.min));
    await show({ scale: 9 });
    expect(zoom()).toBe(String(ISLAND_SCALE.max));
  });

  it("is full size when no size is given", async () => {
    await show({});
    expect(zoom()).toBe("1");
  });
});
const button = (name: string) => host.querySelector<HTMLButtonElement>(`button[aria-label='${name}']`);

describe("Island", () => {
  it('is dragged by its body, never by its keys', async () => {
    const onDragStart = vi.fn();
    await show({ state: 'listening', onDragStart });
    const down = (el: Element) => act(async () => { el.dispatchEvent(new MouseEvent('pointerdown', { bubbles: true, button: 0 })); });
    await down(host.querySelector('.isl__body')!);
    expect(onDragStart).toHaveBeenCalledTimes(1);
    await down(button('Detener y transcribir')!);
    expect(onDragStart).toHaveBeenCalledTimes(1);
  });

  it("while listening shows the time and stops, pauses and mutes", async () => {
    const h = await show({ state: "listening", elapsedMs: 5000 });
    expect(island().dataset.shown).toBe("true");
    expect(island().textContent).toContain("0:05");
    await act(async () => button("Detener y transcribir")!.click());
    await act(async () => button("Pausar")!.click());
    await act(async () => button("Silenciar")!.click());
    expect(h.onStop).toHaveBeenCalledTimes(1);
    expect(h.onPause).toHaveBeenCalledTimes(1);
    expect(h.onMute).toHaveBeenCalledWith(true);
  });

  it("when paused says so and resumes", async () => {
    const h = await show({ state: "paused", elapsedMs: 12000 });
    expect(island().textContent).toContain("En pausa");
    await act(async () => button("Reanudar")!.click());
    expect(h.onResume).toHaveBeenCalledTimes(1);
  });

  it("muted offers to turn the microphone back on", async () => {
    const h = await show({ state: "listening", muted: true });
    expect(island().textContent).toContain("Silenciado");
    await act(async () => button("Activar micrófono")!.click());
    expect(h.onMute).toHaveBeenCalledWith(false);
  });

  it("says it is transcribing, with no buttons", async () => {
    await show({ state: "transcribing" });
    expect(island().textContent).toContain("Transcribiendo");
    expect(host.querySelectorAll("button").length).toBe(0);
  });

  it("says where the text went when it is done", async () => {
    await show({ state: "done", delivery: "pasted" });
    expect(island().textContent).toContain("Pegado");
    await show({ state: "done", delivery: "copied" });
    expect(island().textContent).toContain("Copiado");
  });

  it("is hidden when nothing is happening", async () => {
    await show({ state: "idle" });
    expect(island().dataset.shown).toBe("false");
    expect(island().getAttribute("aria-hidden")).toBe("true");
  });
});
