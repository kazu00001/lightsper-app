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
  call: vi.fn((module: string, method: string) => {
    calls.push(`${module}.${method}`);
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
