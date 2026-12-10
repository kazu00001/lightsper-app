// Recorder window: the live timer and the file tab copy.

import { act } from "react";
import { createRoot, type Root } from "react-dom/client";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import type { DictationState } from "../shared/types";

const status = vi.hoisted(() => ({ state: null as DictationState | null }));
const drop = vi.hoisted(() => ({ handler: null as ((e: { payload: unknown }) => void) | null }));
const pending = vi.hoisted(() => ({ list: [] as { sessionId: string; createdAt: number; durationMs: number; error: string | null }[], deleted: [] as string[] }));

vi.mock("../shared/rpc", () => ({
  RpcError: class extends Error {},
  call: vi.fn((_module: string, method: string, args?: unknown) => {
    if (method === "recorderStatus") return Promise.resolve({ active: !!status.state, state: status.state });
    if (method === "recorderTab") return Promise.resolve(null);
    if (method === "pendingList") return Promise.resolve(pending.list);
    if (method === "deletePending") {
      pending.deleted.push((args as { sessionId: string }).sessionId);
      return Promise.resolve(true);
    }
    return Promise.resolve(true);
  }),
  on: () => () => {},
}));
vi.mock("../shared/bootstrap", () => ({
  useSettings: () => [{ sounds: { enabled: false, pair: "a", volume: 0 } }, vi.fn()],
}));
vi.mock("../shared/sounds", () => ({ warmUpSounds: () => {}, playSound: () => {} }));
vi.mock("@tauri-apps/api/webview", () => ({
  getCurrentWebview: () => ({
    onDragDropEvent: (cb: (e: { payload: unknown }) => void) => {
      drop.handler = cb;
      return Promise.resolve(() => {});
    },
  }),
}));
vi.mock("@tauri-apps/api/window", () => ({ getCurrentWindow: () => ({ minimize: vi.fn(), close: vi.fn() }) }));
vi.mock("@tauri-apps/plugin-dialog", () => ({ open: vi.fn() }));

let root: Root;
let host: HTMLDivElement;

beforeEach(() => {
  (globalThis as unknown as { IS_REACT_ACT_ENVIRONMENT: boolean }).IS_REACT_ACT_ENVIRONMENT = true;
  status.state = null;
  pending.list = [];
  pending.deleted = [];
  host = document.createElement("div");
  document.body.appendChild(host);
  root = createRoot(host);
});

afterEach(() => {
  act(() => root.unmount());
  host.remove();
});

async function render() {
  const { App } = await import("./App");
  await act(async () => root.render(<App />));
}

describe("Recorder live timer", () => {
  it("shows every digit in a fixed-width cell, inside one flex item", async () => {
    status.state = { phase: "paused", elapsedMs: 5_000, muted: false, text: null, error: null, sessionId: null };
    await render();
    const time = host.querySelector(".rec-live__time")!;
    const clock = time.querySelector(":scope > .rec-live__clock")!;
    expect(clock.textContent).toBe("0:05");
    expect(clock.querySelectorAll(".ct-dg")).toHaveLength(3);
    expect(time.querySelectorAll(":scope > .ct-dg")).toHaveLength(0);
  });
});

describe("Recorder file tab", () => {
  const openFileTab = async () => {
    await render();
    const tab = [...host.querySelectorAll<HTMLButtonElement>('[role="tab"]')].find((t) => t.textContent === "Transcribir archivo")!;
    await act(async () => tab.click());
  };

  it("invites an audio or a video", async () => {
    await openFileTab();
    const zone = host.querySelector(".rec-drop")!;
    expect(zone.querySelector("p")!.textContent).toBe("Arrastrá un audio o un video acá, o elegí uno");
    expect(zone.querySelector(".rec-hint")!.textContent).toBe("mp3, wav, m4a, mp4, mov y otros");
  });

  it("names audio and video formats when a file is not supported", async () => {
    await openFileTab();
    await act(async () => drop.handler!({ payload: { type: "drop", paths: ["C:\\notas.txt"] } }));
    expect(host.querySelector('[role="alert"]')!.textContent).toBe(
      "Ese archivo no es un audio o video compatible. Probá con mp3, wav, m4a, mp4 o mov.",
    );
  });
});

describe("Recorder pending tab", () => {
  it("fades a deleted audio out before it leaves the list", async () => {
    pending.list = [
      { sessionId: "a", createdAt: Date.now(), durationMs: 4_000, error: null },
      { sessionId: "b", createdAt: Date.now(), durationMs: 9_000, error: null },
    ];
    await render();
    const tab = [...host.querySelectorAll<HTMLButtonElement>('[role="tab"]')].find((t) => t.textContent === "Pendientes")!;
    await act(async () => tab.click());
    expect(host.querySelectorAll(".rec-item")).toHaveLength(2);
    vi.useFakeTimers();
    try {
      const del = () => [...host.querySelectorAll<HTMLButtonElement>(".rec-item button")].find((b) => b.textContent === "Eliminar" || b.textContent === "¿Seguro?")!;
      await act(async () => del().click());
      await act(async () => del().click());
      expect(pending.deleted).toEqual(["a"]);
      const items = host.querySelectorAll(".rec-item");
      expect(items).toHaveLength(2);
      expect(items[0].classList.contains("is-leaving")).toBe(true);
      await act(async () => void vi.advanceTimersByTime(130));
      expect([...host.querySelectorAll(".rec-item")].map((i) => i.classList.contains("is-leaving"))).toEqual([false]);
    } finally {
      vi.useRealTimers();
    }
  });
});
