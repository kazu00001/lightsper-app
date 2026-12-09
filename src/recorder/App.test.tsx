// Recorder window: the live timer and the file tab copy.

import { act } from "react";
import { createRoot, type Root } from "react-dom/client";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import type { DictationState } from "../shared/types";

const status = vi.hoisted(() => ({ state: null as DictationState | null }));

vi.mock("../shared/rpc", () => ({
  RpcError: class extends Error {},
  call: vi.fn((_module: string, method: string) => {
    if (method === "recorderStatus") return Promise.resolve({ active: !!status.state, state: status.state });
    if (method === "recorderTab") return Promise.resolve(null);
    return Promise.resolve(true);
  }),
  on: () => () => {},
}));
vi.mock("../shared/bootstrap", () => ({
  useSettings: () => [{ sounds: { enabled: false, pair: "a", volume: 0 } }, vi.fn()],
}));
vi.mock("../shared/sounds", () => ({ warmUpSounds: () => {}, playSound: () => {} }));
vi.mock("@tauri-apps/api/webview", () => ({
  getCurrentWebview: () => ({ onDragDropEvent: () => Promise.resolve(() => {}) }),
}));
vi.mock("@tauri-apps/api/window", () => ({ getCurrentWindow: () => ({ minimize: vi.fn(), close: vi.fn() }) }));
vi.mock("@tauri-apps/plugin-dialog", () => ({ open: vi.fn() }));

let root: Root;
let host: HTMLDivElement;

beforeEach(() => {
  (globalThis as unknown as { IS_REACT_ACT_ENVIRONMENT: boolean }).IS_REACT_ACT_ENVIRONMENT = true;
  status.state = null;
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
