// Recorder window: the live timer and the file tab copy.

import { act } from "react";
import { createRoot, type Root } from "react-dom/client";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import type { DictationState } from "../shared/types";

const status = vi.hoisted(() => ({ state: null as DictationState | null }));
const drop = vi.hoisted(() => ({ handler: null as ((e: { payload: unknown }) => void) | null }));
const pending = vi.hoisted(() => ({ list: [] as { sessionId: string; createdAt: number; durationMs: number; error: string | null }[], deleted: [] as string[], failDelete: false, calls: [] as string[] }));

vi.mock("../shared/rpc", () => ({
  RpcError: class extends Error {},
  call: vi.fn((module: string, method: string, args?: unknown) => {
    pending.calls.push(`${module}.${method}`);
    if (method === "recorderStatus") return Promise.resolve({ active: !!status.state, state: status.state });
    if (method === "recorderTab") return Promise.resolve(null);
    if (method === "pendingList") return Promise.resolve(pending.list);
    if (method === "deletePending") {
      if (pending.failDelete) return Promise.reject(new Error("locked"));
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
vi.mock("../shared/sounds", () => ({ warmUpSounds: () => {}, playSound: () => {}, keepSoundsAwake: () => {} }));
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
  pending.failDelete = false;
  pending.calls = [];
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

describe("Recorder discard", () => {
  it("asks once more before throwing a recording away", async () => {
    status.state = { phase: "recording", elapsedMs: 42_000, muted: false, text: null, error: null, sessionId: "s" };
    await render();
    const discard = () => [...host.querySelectorAll<HTMLButtonElement>(".rec-live__actions button")].at(-1)!;
    expect(discard().textContent).toBe("Descartar");
    await act(async () => discard().click());
    expect(pending.calls).not.toContain("dictation.cancel");
    expect(discard().textContent).toBe("Sí, descartar");
    await act(async () => discard().click());
    expect(pending.calls).toContain("dictation.cancel");
  });
});

describe("Recorder stop key", () => {
  const stops = async () => {
    const { call } = await import("../shared/rpc");
    return vi
      .mocked(call)
      .mock.calls.filter(([, method]) => method === "recorderStop")
      .map(([, , args]) => (args as { transcribe: boolean }).transcribe);
  };

  it("stops and transcribes from the key itself", async () => {
    status.state = { phase: "recording", elapsedMs: 42_000, muted: false, text: null, error: null, sessionId: "s" };
    await render();
    const main = host.querySelector<HTMLButtonElement>(".rec-live__actions .ct-split__main")!;
    expect(main.textContent).toBe("Detener y transcribir");
    const before = (await stops()).length;
    await act(async () => main.click());
    expect((await stops()).slice(before)).toEqual([true]);
  });

  it("keeps the audio without transcribing from behind its arrow", async () => {
    status.state = { phase: "recording", elapsedMs: 42_000, muted: false, text: null, error: null, sessionId: "s" };
    await render();
    const arrow = host.querySelector<HTMLButtonElement>(".rec-live__actions .ct-split__more")!;
    expect(arrow.getAttribute("aria-label")).toBe("Más formas de detener");
    await act(async () => arrow.click());
    const items = [...host.querySelectorAll<HTMLButtonElement>('[role="menuitem"]')];
    expect(items.map((i) => i.textContent)).toEqual(["Detener y transcribir", "Guardar sin transcribir"]);
    const before = (await stops()).length;
    await act(async () => items[1].click());
    expect((await stops()).slice(before)).toEqual([false]);
  });
});

describe("Recorder pending delete failure", () => {
  it("keeps the audio and says so when it could not be deleted", async () => {
    pending.list = [{ sessionId: "a", createdAt: Date.now(), durationMs: 4_000, error: null }];
    pending.failDelete = true;
    await render();
    const tab = [...host.querySelectorAll<HTMLButtonElement>('[role="tab"]')].find((t) => t.textContent === "Pendientes")!;
    await act(async () => tab.click());
    const del = () => [...host.querySelectorAll<HTMLButtonElement>(".rec-item button")].find((b) => b.textContent === "Eliminar" || b.textContent === "¿Seguro?")!;
    await act(async () => del().click());
    await act(async () => del().click());
    await act(async () => new Promise((r) => setTimeout(r, 200)));
    const items = host.querySelectorAll(".rec-item");
    expect(items).toHaveLength(1);
    expect(items[0].classList.contains("is-leaving")).toBe(false);
    expect(items[0].querySelector(".rec-notice--error")!.textContent).toBe("No se pudo eliminar este audio. Probá de nuevo.");
  });
});
