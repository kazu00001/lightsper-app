// The dictation window: the folders get the voice smoothed (rises in about
// 90 ms, falls over about 500 ms), so their light and papers never flicker
// when the level drops between words. Rust sends the level on a 50 ms tick and
// only when it changes, so in a pause or with the mic muted one 0 arrives and
// then nothing: the folder must keep easing down on its own.

import { act } from "react";
import { createRoot, type Root } from "react-dom/client";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { playSound } from "../shared/sounds";
import type { DictationState } from "../shared/types";

const listeners = new Map<string, (p: unknown) => void>();
/** Every call the page made to Rust, as "module.method". */
const calls = vi.hoisted(() => [] as string[]);

vi.mock("../shared/rpc", () => ({
  RpcError: class extends Error {},
  on: (event: string, cb: (p: unknown) => void) => {
    listeners.set(event, cb);
    return () => listeners.delete(event);
  },
  // The first state arrives as an event; every other call just succeeds.
  call: (mod: string, method: string, args?: { held?: boolean }) => {
    calls.push(`${mod}.${method}${args?.held === undefined ? "" : `:${args.held}`}`);
    return method === "state" ? new Promise(() => {}) : Promise.resolve(true);
  },
}));
vi.mock("@tauri-apps/api/window", () => ({
  getCurrentWindow: () => ({ onMoved: () => Promise.resolve(() => {}), startDragging: () => Promise.resolve() }),
}));
vi.mock("../shared/sounds", () => ({ keepSoundsAwake: vi.fn(), playSound: vi.fn(), warmUpSounds: vi.fn() }));
const settings = vi.hoisted(() => ({
  appearance: { folderModel: "edge", folderColor: null, folderScale: 1, papersMotion: "wave", controlsPosition: "right", islandScale: 1 },
  sounds: { enabled: true, pair: "original", volume: 0.5 },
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

const state = (s: Partial<DictationState>) => act(() => listeners.get("dictation:state")!({ ...recording, ...s }));
const press = (name: string) => act(() => [...host.querySelectorAll("button")].find((b) => b.textContent?.includes(name))!.click());

describe("dictation window, the start sound", () => {
  beforeEach(() => vi.mocked(playSound).mockClear());
  const starts = () => vi.mocked(playSound).mock.calls.filter((c) => c[1]).length;

  it("plays once, when the recording starts with the mic open", () => {
    state({});
    state({ micOpen: true });
    state({ phase: "paused" });
    state({});
    expect(starts()).toBe(1);
  });

  it("waits for the mic to open, then plays once", () => {
    state({ micOpen: false });
    expect(starts()).toBe(0);
    state({ micOpen: true });
    state({ micOpen: true });
    expect(starts()).toBe(1);
  });

  it("is not played for a dictation that ended before the mic opened", () => {
    state({ micOpen: false });
    state({ phase: "transcribing" });
    state({ phase: "idle" });
    expect(starts()).toBe(0);
    // The stop sound stays as it was.
    expect(playSound).toHaveBeenCalledTimes(1);
  });
});

describe("dictation window, when the island is painted", () => {
  let queue: FrameRequestCallback[] = [];
  const frame = () => act(() => queue.splice(0).forEach((f) => f(0)));
  const painted = () => calls.filter((c) => c === "dictation.islandPainted").length;
  beforeEach(() => {
    queue = [];
    calls.length = 0;
    vi.spyOn(globalThis, "requestAnimationFrame").mockImplementation((f) => queue.push(f));
  });

  it("reports it once per dictation, two frames after the recording state", () => {
    state({});
    expect(painted()).toBe(0);
    frame();
    expect(painted()).toBe(0);
    frame();
    expect(painted()).toBe(1);
    state({ phase: "paused" });
    state({});
    frame();
    frame();
    expect(painted()).toBe(1);
    state({ sessionId: "s2" });
    frame();
    frame();
    expect(painted()).toBe(2);
  });
});

describe("dictation window, fixing what an error asks for", () => {
  const failed = (code: string): Partial<DictationState> => ({ phase: "error", error: { code, message: "Falló." } });
  const leaveBubble = () => act(() => void host.querySelector(".dw-bubble")!.dispatchEvent(new MouseEvent("pointerout", { bubbles: true, relatedTarget: document.body })));
  beforeEach(() => void (calls.length = 0));

  it("keeps the bubble up for a bad key, so the dictation can be retried", () => {
    state(failed("groq_key_invalid"));
    press("Configuración");
    leaveBubble();
    expect(calls).toContain("app.openSettings");
    expect(calls).toContain("dictation.hold:true");
    expect(calls).not.toContain("dictation.hold:false");
    expect(calls).not.toContain("dictation.dismiss");
  });

  it("closes the bubble as before when there is nothing to retry", () => {
    state(failed("mic_unavailable"));
    press("Configuración");
    leaveBubble();
    expect(calls).toContain("dictation.hold:false");
    expect(calls).toContain("dictation.dismiss");
  });
});
