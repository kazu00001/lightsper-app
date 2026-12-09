// Behavior of the real tray menu component: opening it makes no RPC call
// (S0: render from held state), keyboard navigation and actions.

import { act } from "react";
import { createRoot, type Root } from "react-dom/client";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

const listeners = new Map<string, (p: unknown) => void>();
const calls: string[] = [];
const rpc = (name: string, value: unknown = true) =>
  vi.fn(() => {
    calls.push(name);
    return Promise.resolve(value);
  });

vi.mock("../shared/rpc", () => {
  const subscribe = (event: string, cb: (p: unknown) => void) => {
    listeners.set(event, cb);
    return () => listeners.delete(event);
  };
  return { on: subscribe, onSelf: subscribe };
});

const api = vi.hoisted(() => ({}) as Record<string, Record<string, ReturnType<typeof vi.fn>>>);
vi.mock("../shared/api", () => api);

vi.mock("../shared/bootstrap", () => ({
  useSettings: () => [
    {
      appearance: { customBackground: null },
      hotkeys: { dictation: "Alt+Shift+Space", capture: "Alt+Shift+KeyS", record: "Alt+Shift+KeyR", clipboard: "Alt+Shift+KeyV" },
    },
    vi.fn(),
  ],
}));

let root: Root;
let host: HTMLDivElement;

beforeEach(async () => {
  calls.length = 0;
  listeners.clear();
  Object.assign(api, {
    app: {
      status: rpc("app.status", { dictation: "idle", video: false, replay: false, label: "ready" }),
      info: rpc("app.info", { version: "1.2.3", platform: "windows" }),
      trayResize: rpc("app.trayResize"),
      trayHide: rpc("app.trayHide"),
      openSettings: rpc("app.openSettings"),
      quit: rpc("app.quit"),
      toast: rpc("app.toast"),
      allowAssetDir: rpc("app.allowAssetDir"),
    },
    updates: { state: rpc("updates.state", { phase: "idle" }), check: rpc("updates.check", { phase: "upToDate" }), install: rpc("updates.install") },
    dictation: { toggle: rpc("dictation.toggle"), openTranscribeFile: rpc("dictation.openTranscribeFile") },
    recording: { toggle: rpc("recording.toggle") },
    capture: { start: rpc("capture.start") },
    clipboard: { togglePanel: rpc("clipboard.togglePanel") },
  });
  (globalThis as unknown as { IS_REACT_ACT_ENVIRONMENT: boolean }).IS_REACT_ACT_ENVIRONMENT = true;
  globalThis.ResizeObserver = class {
    observe() {}
    disconnect() {}
  } as unknown as typeof ResizeObserver;
  window.matchMedia = (() => ({ matches: true })) as unknown as typeof window.matchMedia;
  const { TrayMenu } = await import("./TrayMenu");
  host = document.createElement("div");
  document.body.appendChild(host);
  root = createRoot(host);
  await act(async () => root.render(<TrayMenu />));
});

afterEach(() => {
  act(() => root.unmount());
  host.remove();
});

const menu = () => host.querySelector<HTMLElement>("[role=menu]")!;
const activeId = () => menu().getAttribute("aria-activedescendant");
const key = (k: string) => act(() => void menu().dispatchEvent(new KeyboardEvent("keydown", { key: k, bubbles: true })));

describe("tray menu", () => {
  it("shows the spec header, buttons and options", () => {
    const text = host.textContent ?? "";
    for (const s of ["Lightsper", "v1.2.3", "Listo", "Dictado", "Video", "Captura", "Portapapeles", "Transcribir archivo…", "Configuración", "Buscar actualizaciones", "Salir de Lightsper"]) {
      expect(text).toContain(s);
    }
  });

  it("opening makes no RPC call before paint", async () => {
    calls.length = 0;
    await act(async () => listeners.get("popup:opened")!(null));
    expect(calls).toEqual([]);
    expect(document.activeElement).toBe(menu());
  });

  it("arrows cycle through the options and Escape closes", () => {
    key("ArrowDown");
    expect(activeId()).toBe("tray-dictation");
    key("ArrowUp");
    expect(activeId()).toBe("tray-quit");
    key("ArrowDown");
    expect(activeId()).toBe("tray-dictation");
    key("Escape");
    expect(calls).toContain("app.trayHide");
  });

  it("Enter runs the action after hiding the menu", () => {
    key("ArrowDown");
    key("ArrowDown");
    key("ArrowDown"); // Captura
    calls.length = 0;
    key("Enter");
    expect(calls).toEqual(["app.trayHide", "capture.start"]);
  });

  it("lights the dictation button and status while recording", async () => {
    await act(async () => listeners.get("status:changed")!({ dictation: "recording", video: false, replay: false, label: "recording" }));
    expect(host.querySelector("#tray-dictation")!.className).toContain("is-lit");
    expect(host.textContent).toContain("Grabando");
  });

  it("shows a spinner on the dictation key while transcribing, keeping the short label", async () => {
    await act(async () => listeners.get("status:changed")!({ dictation: "transcribing", video: false, replay: false, label: "transcribing" }));
    const key = host.querySelector("#tray-dictation")!;
    expect(key.querySelector(".tray-big__label")!.textContent).toBe("Dictado");
    expect(key.querySelector(".tray-big__icon .ct-spinner")).not.toBeNull();
  });

  it("turns the update item into 'Actualizar Lightsper vX' when a version is available", async () => {
    await act(async () => listeners.get("update:state")!({ phase: "available", version: "2.0.0" }));
    expect(host.querySelector("#tray-update")!.textContent).toContain("Actualizar Lightsper v2.0.0");
  });
});
