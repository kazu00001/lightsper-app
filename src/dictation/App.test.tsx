// The dictation window: the folders get the voice smoothed (rises in about
// 90 ms, falls over about 500 ms), so their light and papers never flicker
// when the level drops between words.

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
  vi.restoreAllMocks();
});

const recording: DictationState = { phase: "recording", elapsedMs: 0, muted: false, text: null, error: null, sessionId: "s1" };
const level = (v: number) =>
  act(() => {
    listeners.get("dictation:level")!(v);
    now += 50;
  });
const folderLevel = () => Number(host.querySelector<HTMLElement>(".ctf")!.style.getPropertyValue("--lvl"));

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
});
