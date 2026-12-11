// The recording bar's window is re-centred under the area whenever the bar
// changes width, so nothing inside it may change width while recording.

import { act } from "react";
import { createRoot, type Root } from "react-dom/client";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import type { RecState } from "./recApi";

const listeners = new Map<string, (p: unknown) => void>();
const calls: string[] = [];

vi.mock("../shared/rpc", () => ({
  RpcError: class extends Error {},
  call: vi.fn((module: string, method: string, args?: { phase?: string }) => {
    calls.push(`${module}.${method}${args?.phase ? `:${args.phase}` : ""}`);
    return method === "state" ? new Promise(() => {}) : Promise.resolve(true);
  }),
  on: (event: string, cb: (p: unknown) => void) => {
    listeners.set(event, cb);
    return () => listeners.delete(event);
  },
}));
vi.mock("@tauri-apps/api/event", () => ({ emit: vi.fn(() => Promise.resolve()) }));

let root: Root;
let host: HTMLDivElement;

beforeEach(async () => {
  calls.length = 0;
  listeners.clear();
  (globalThis as unknown as { IS_REACT_ACT_ENVIRONMENT: boolean }).IS_REACT_ACT_ENVIRONMENT = true;
  globalThis.ResizeObserver = class {
    observe() {}
    disconnect() {}
  } as unknown as typeof ResizeObserver;
  const { RecBar } = await import("./RecBar");
  host = document.createElement("div");
  document.body.appendChild(host);
  root = createRoot(host);
  await act(async () => root.render(<RecBar />));
});

afterEach(() => {
  act(() => root.unmount());
  host.remove();
});

const push = (s: Partial<RecState>) =>
  act(() =>
    listeners.get("recording:state")!({
      phase: "recording",
      elapsedMs: 65_000,
      drawMode: false,
      rect: null,
      monitorId: null,
      escArmed: false,
      ticking: true,
      ...s,
    }),
  );

describe("RecBar clock", () => {
  it("shows every digit in a fixed-width cell", () => {
    push({ phase: "paused" });
    const clock = host.querySelector(".rb__clock")!;
    expect(clock.textContent).toBe("1:05");
    expect(clock.querySelectorAll(".ct-dg")).toHaveLength(3);
  });

  it("ticks outside the live region; only the lamp announces", () => {
    push({ phase: "paused" });
    const clock = host.querySelector(".rb__clock")!;
    expect(clock.getAttribute("role")).toBe("timer");
    expect(clock.closest("[aria-live]")).toBeNull();
    expect(host.querySelector(".rb__onair")!.getAttribute("aria-live")).toBe("polite");
  });
});

describe("RecBar discard", () => {
  const closeKey = () => host.querySelector<HTMLButtonElement>('button[aria-label="Cancelar y descartar"], button[aria-label="Tocá otra vez para descartar"]')!;
  const shownLamp = () => host.querySelector(".rb__lamp.is-shown")!.textContent;
  const click = (el: Element) => act(() => void el.dispatchEvent(new MouseEvent("click", { bubbles: true })));

  it("reserves the confirm label in the lamp from the start", () => {
    push({});
    const labels = [...host.querySelectorAll(".rb__lamp")].map((l) => l.textContent);
    expect(labels).toContain("¿Descartar?");
    expect(shownLamp()).toBe("Grabando");
  });

  it("arms on the same key and shows the confirm in the lamp, so the bar keeps its width", () => {
    push({});
    const key = closeKey();
    click(key);
    expect(closeKey()).toBe(key);
    expect(key.getAttribute("aria-label")).toBe("Tocá otra vez para descartar");
    expect(key.classList.contains("is-armed")).toBe(true);
    // A one-shot destructive action, not a pressed toggle.
    expect(key.hasAttribute("aria-pressed")).toBe(false);
    expect(host.querySelector(".rb__discard")).toBeNull();
    expect(shownLamp()).toBe("¿Descartar?");
    expect(host.querySelector(".rb__onair")!.classList.contains("is-esc")).toBe(true);
    expect(calls).not.toContain("recording.cancel");
  });

  it("discards on the second tap", () => {
    push({});
    click(closeKey());
    click(closeKey());
    expect(calls).toContain("recording.cancel");
  });
});

describe("RecBar look", () => {
  it("keeps pause, photo and draw in one track and makes Detener a round shutter", () => {
    push({});
    const track = host.querySelector(".rb__track")!;
    expect(track).not.toBeNull();
    const labels = [...track.querySelectorAll("button")].map((b) => b.getAttribute("aria-label"));
    expect(labels).toEqual(["Pausar", "Sacar una foto del área", "Dibujar encima"]);
    const shutter = host.querySelector<HTMLButtonElement>(".rb__shutter")!;
    expect(shutter.getAttribute("aria-label")).toBe("Detener y guardar");
    expect(shutter.querySelector(".rb__ring")).not.toBeNull();
    expect(host.querySelector(".rb__stop")).toBeNull();
  });

  it("turns the close key into a bin with a draining ring and asks to tap again", () => {
    push({});
    const key = host.querySelector<HTMLButtonElement>('button[aria-label="Cancelar y descartar"]')!;
    expect(host.querySelector(".rb__hint.is-shown")).toBeNull();
    act(() => void key.dispatchEvent(new MouseEvent("click", { bubbles: true })));
    expect(key.querySelector(".rb__wait")).not.toBeNull();
    expect(host.querySelector(".rb__hint.is-shown")!.textContent).toBe("Tocá otra vez");
    // The clock stays in place (hidden), so the bar keeps its width.
    expect(host.querySelector(".rb__clock")!.classList.contains("is-hidden")).toBe(true);
  });

  it("gives the discard ask 3 seconds, as long as the ring takes to empty", () => {
    push({});
    vi.useFakeTimers();
    try {
      const key = host.querySelector<HTMLButtonElement>('button[aria-label="Cancelar y descartar"]')!;
      act(() => void key.dispatchEvent(new MouseEvent("click", { bubbles: true })));
      act(() => void vi.advanceTimersByTime(2900));
      expect(key.classList.contains("is-armed")).toBe(true);
      act(() => void vi.advanceTimersByTime(150));
      expect(key.classList.contains("is-armed")).toBe(false);
    } finally {
      vi.useRealTimers();
    }
  });

  it("reads the microphone level only while the clock runs", () => {
    vi.useFakeTimers();
    try {
      push({});
      calls.length = 0;
      act(() => void vi.advanceTimersByTime(300));
      expect(calls).toContain("recording.micLevel");
      push({ phase: "paused" });
      calls.length = 0;
      act(() => void vi.advanceTimersByTime(300));
      expect(calls).not.toContain("recording.micLevel");
    } finally {
      vi.useRealTimers();
    }
  });
});

// The voice meter draws only while there is a voice to draw: paused or idle,
// it settles and then asks for no more frames.
describe("RecBar voice meter", () => {
  it("animates while recording, rests when paused, and wakes up again", () => {
    const frames: FrameRequestCallback[] = [];
    vi.spyOn(globalThis, "requestAnimationFrame").mockImplementation((cb) => frames.push(cb));
    vi.spyOn(globalThis, "cancelAnimationFrame").mockImplementation(() => {});
    let now = 1_000;
    const run = (count: number) => {
      for (let i = 0; i < count; i++) frames.shift()?.((now += 16));
    };
    try {
      push({});
      expect(frames).toHaveLength(1);
      run(10);
      expect(frames).toHaveLength(1);

      push({ phase: "paused" });
      run(600); // about ten seconds: far longer than the bars take to settle
      expect(frames).toHaveLength(0);
      const bar = host.querySelector<HTMLElement>(".rb__meter i")!;
      expect(bar.style.transform).toBe("scaleY(0.120)");

      push({ phase: "recording" });
      expect(frames).toHaveLength(1);
    } finally {
      vi.restoreAllMocks();
    }
  });

  it("stays still in Bajo consumo: no level reads, no frames", () => {
    const frames: FrameRequestCallback[] = [];
    vi.spyOn(globalThis, "requestAnimationFrame").mockImplementation((cb) => frames.push(cb));
    vi.spyOn(globalThis, "cancelAnimationFrame").mockImplementation(() => {});
    document.documentElement.dataset.lite = "on";
    vi.useFakeTimers();
    try {
      push({});
      calls.length = 0;
      act(() => void vi.advanceTimersByTime(300));
      expect(calls).not.toContain("recording.micLevel");
      expect(frames).toHaveLength(0);
      // Never driven: the bars keep their resting pose from the stylesheet.
      const bar = host.querySelector<HTMLElement>(".rb__meter i")!;
      expect(bar.style.transform).toBe("");
    } finally {
      vi.useRealTimers();
      delete document.documentElement.dataset.lite;
      vi.restoreAllMocks();
    }
  });
});

// The bar is moved by its body (on any monitor, full screen included); its
// buttons keep working as buttons.
describe("RecBar drag", () => {
  const fire = (el: Element, type: string) =>
    act(() => void el.dispatchEvent(new MouseEvent(type, { bubbles: true, button: 0, clientX: 10, clientY: 10 })));

  it("moves the bar when dragged by its body", () => {
    push({});
    calls.length = 0;
    const body = host.querySelector(".rb__time")!;
    fire(body, "pointerdown");
    fire(body, "pointermove");
    fire(body, "pointerup");
    expect(calls.filter((c) => c.startsWith("recording.barDrag"))).toEqual([
      "recording.barDrag:start",
      "recording.barDrag:move",
      "recording.barDrag:end",
    ]);
  });

  it("does not drag from a button", () => {
    push({});
    calls.length = 0;
    const btn = host.querySelector("button")!;
    fire(btn, "pointerdown");
    fire(btn, "pointermove");
    fire(btn, "pointerup");
    expect(calls.some((c) => c.startsWith("recording.barDrag"))).toBe(false);
  });
});
