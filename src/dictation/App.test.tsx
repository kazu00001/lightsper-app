// The dictation window: the folders get the voice smoothed (rises in about
// 90 ms, falls over about 500 ms), so their light and papers never flicker
// when the level drops between words. Rust sends the level on a 50 ms tick and
// only when it changes, so in a pause or with the mic muted one 0 arrives and
// then nothing: the folder must keep easing down on its own.

import { act } from "react";
import { createRoot, type Root } from "react-dom/client";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import type { DictationState } from "../shared/types";

const listeners = new Map<string, (p: unknown) => void>();

vi.mock("../shared/rpc", () => ({
  RpcError: class extends Error {},
  on: (event: string, cb: (p: unknown) => void) => {
    listeners.set(event, cb);
    return () => listeners.delete(event);
  },
  // The first state arrives as an event; every other call just succeeds.
  call: (_mod: string, method: string) => (method === "state" ? new Promise(() => {}) : Promise.resolve(true)),
}));
vi.mock("@tauri-apps/api/window", () => ({
  getCurrentWindow: () => ({ onMoved: () => Promise.resolve(() => {}), startDragging: () => Promise.resolve() }),
}));
vi.mock("../shared/sounds", () => ({ keepSoundsAwake: vi.fn(), playSound: vi.fn(), warmUpSounds: vi.fn() }));
const settings = vi.hoisted(() => ({
  appearance: { folderModel: "edge", folderColor: null, folderScale: 1, papersMotion: "wave", controlsPosition: "right", islandScale: 1 },
  sounds: {},
}));
vi.mock("../shared/bootstrap", () => ({ useSettings: () => [settings, () => Promise.resolve()] }));

let root: Root;
let host: HTMLDivElement;
let now = 0;

beforeEach(async () => {
  listeners.clear();
  now = 1000;
  vi.spyOn(performance, "now").mockImplementation(() => now);
  // Only the timers: the mocked performance.now above keeps the voice clock.
  vi.useFakeTimers({ toFake: ["setTimeout", "clearTimeout", "setInterval", "clearInterval"] });
  (globalThis as unknown as { IS_REACT_ACT_ENVIRONMENT: boolean }).IS_REACT_ACT_ENVIRONMENT = true;
  globalThis.ResizeObserver = class {
    observe() {}
    disconnect() {}
  } as unknown as typeof ResizeObserver;
  const { App } = await import("./App");
  host = document.createElement("div");
  document.body.appendChild(host);
  root = createRoot(host);
  await act(async () => root.render(<App />));
});

afterEach(() => {
  act(() => root.unmount());
  host.remove();
  vi.useRealTimers();
  vi.restoreAllMocks();
});

const recording: DictationState = { phase: "recording", elapsedMs: 0, muted: false, text: null, error: null, sessionId: "s1" };
const level = (v: number) =>
  act(() => {
    listeners.get("dictation:level")!(v);
    now += 50;
  });
const folderLevel = () => Number(host.querySelector<HTMLElement>(".ctf")!.style.getPropertyValue("--lvl"));
/** `ms` with no level from Rust: the clock and the timers move together. */
const quietFor = (ms: number) =>
  act(() => {
    for (let t = 0; t < ms; t += 10) {
      now += 10;
      vi.advanceTimersByTime(10);
    }
  });

describe("dictation window: the folder's voice level", () => {
  it("rises fast and falls slowly, so a pause between words doesn't blink the light off", () => {
    act(() => listeners.get("dictation:state")!(recording));
    for (let i = 0; i < 8; i++) level(1);
    expect(folderLevel()).toBeGreaterThan(0.9);
    level(0);
    // Raw, the light would drop straight to 0; smoothed it eases down.
    expect(folderLevel()).toBeGreaterThan(0.8);
    for (let i = 0; i < 40; i++) level(0);
    expect(folderLevel()).toBeLessThan(0.05);
  });

  it("starts each recording from silence", () => {
    act(() => listeners.get("dictation:state")!(recording));
    for (let i = 0; i < 8; i++) level(1);
    act(() => listeners.get("dictation:state")!({ ...recording, phase: "transcribing" }));
    act(() => listeners.get("dictation:state")!({ ...recording, sessionId: "s2" }));
    level(0);
    expect(folderLevel()).toBe(0);
  });

  it("reacts to each level at once while Rust keeps sending them every tick", () => {
    act(() => listeners.get("dictation:state")!(recording));
    for (let i = 0; i < 8; i++) {
      act(() => listeners.get("dictation:level")!(1));
      quietFor(50);
    }
    const speaking = folderLevel();
    act(() => listeners.get("dictation:level")!(0));
    // The light starts falling with this very level, not one tick later.
    expect(folderLevel()).toBeLessThan(speaking);
  });

  it("keeps falling after the last word, when Rust sends one 0 and then nothing", () => {
    act(() => listeners.get("dictation:state")!(recording));
    for (let i = 0; i < 8; i++) level(1);
    level(0);
    quietFor(250);
    // Still easing down: neither frozen at the last word nor blinked off.
    expect(folderLevel()).toBeLessThan(0.8);
    expect(folderLevel()).toBeGreaterThan(0.2);
    quietFor(750);
    expect(folderLevel()).toBeLessThan(0.2);
  });

  it("stops hearing when the mic is muted mid-word", () => {
    act(() => listeners.get("dictation:state")!(recording));
    for (let i = 0; i < 8; i++) level(1);
    act(() => listeners.get("dictation:state")!({ ...recording, muted: true }));
    level(0);
    quietFor(1000);
    expect(folderLevel()).toBeLessThan(0.2);
  });
});

describe("dictation window, a sound effect being recorded", () => {
  it("says so while the sound key is held, and stops saying it on release", () => {
    act(() => listeners.get("dictation:state")!(recording));
    expect(host.textContent).not.toContain("Grabando sonido");
    act(() => listeners.get("dictation:sound")!(true));
    expect(host.textContent).toContain("Grabando sonido");
    act(() => listeners.get("dictation:sound")!(false));
    expect(host.textContent).not.toContain("Grabando sonido");
  });
});

describe("dictation window, a sound label left over", () => {
  it("does not carry into the next dictation when the last one ended mid-sound", () => {
    act(() => listeners.get("dictation:state")!(recording));
    act(() => listeners.get("dictation:sound")!(true));
    act(() => listeners.get("dictation:state")!({ ...recording, phase: "idle" }));
    act(() => listeners.get("dictation:state")!({ ...recording, sessionId: "s2" }));
    expect(host.textContent).not.toContain("Grabando sonido");
  });
});
