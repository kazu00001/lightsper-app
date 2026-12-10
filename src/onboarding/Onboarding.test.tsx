// The hotkey step shows the failed list and reads it again when the backend
// says a retry registered a hotkey that start-up could not (S8).

import { act } from "react";
import { createRoot, type Root } from "react-dom/client";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import type { HotkeyStatus, Settings } from "../shared/types";
import { STRINGS } from "./i18n";

const api = vi.hoisted(() => ({
  HOTKEYS_STATUS_EVENT: "hotkeys:status",
  app: { status: vi.fn() },
  hotkeys: { status: vi.fn() },
  settingsApi: { defaults: vi.fn() },
}));
vi.mock("../shared/api", () => api);

const rpc = vi.hoisted(() => ({ listeners: new Map<string, (p: unknown) => void>() }));
vi.mock("../shared/rpc", () => ({
  on: (event: string, cb: (p: unknown) => void) => {
    rpc.listeners.set(event, cb);
    return () => rpc.listeners.delete(event);
  },
}));
// The field itself is not under test here.
vi.mock("../settings/HotkeyField", () => ({ HotkeyField: () => null }));

let root: Root;
let host: HTMLDivElement;

const settings = { hotkeys: { dictation: "Alt+Shift+KeyD", capture: "", record: "", clipboard: "" } } as unknown as Settings;
const status = (failed: HotkeyStatus["failed"]): HotkeyStatus => ({ suspended: false, registered: 4, failed });
const alert = () => host.querySelector('[role="alert"]')?.textContent ?? null;

async function render() {
  const { HotkeyStep } = await import("./Onboarding");
  await act(async () => root.render(<HotkeyStep t={STRINGS.es} lang="es" settings={settings} />));
}

beforeEach(() => {
  (globalThis as unknown as { IS_REACT_ACT_ENVIRONMENT: boolean }).IS_REACT_ACT_ENVIRONMENT = true;
  api.app.status.mockReset().mockResolvedValue({ dictation: "idle", video: false, replay: false, label: "ready" });
  api.hotkeys.status.mockReset();
  api.settingsApi.defaults.mockReset().mockResolvedValue(settings);
  rpc.listeners.clear();
  host = document.createElement("div");
  document.body.appendChild(host);
  root = createRoot(host);
});

afterEach(() => {
  act(() => root.unmount());
  host.remove();
});

describe("HotkeyStep failed list", () => {
  it("shows the failure on mount", async () => {
    api.hotkeys.status.mockResolvedValue(status([{ action: "dictation", reason: "taken" }]));
    await render();
    expect(alert()).toBe(STRINGS.es.hotkeyTaken);
  });

  it("reads the status again on hotkeys:status and drops a failure the retry fixed", async () => {
    api.hotkeys.status.mockResolvedValueOnce(status([{ action: "dictation", reason: "taken" }])).mockResolvedValue(status([]));
    await render();
    expect(alert()).toBe(STRINGS.es.hotkeyTaken);
    expect(api.hotkeys.status).toHaveBeenCalledTimes(1);

    await act(async () => rpc.listeners.get("hotkeys:status")!(undefined));
    expect(api.hotkeys.status).toHaveBeenCalledTimes(2);
    expect(alert()).toBeNull();
  });

  it("stops listening when the step goes away", async () => {
    api.hotkeys.status.mockResolvedValue(status([]));
    await render();
    expect(rpc.listeners.has("hotkeys:status")).toBe(true);
    await act(async () => root.render(<div />));
    expect(rpc.listeners.has("hotkeys:status")).toBe(false);
  });

  it("still reads the status again when the dictation hotkey changes", async () => {
    api.hotkeys.status.mockResolvedValue(status([]));
    await render();
    expect(api.hotkeys.status).toHaveBeenCalledTimes(1);
    const { HotkeyStep } = await import("./Onboarding");
    const next = { hotkeys: { ...settings.hotkeys, dictation: "Alt+Shift+KeyE" } } as unknown as Settings;
    await act(async () => root.render(<HotkeyStep t={STRINGS.es} lang="es" settings={next} />));
    expect(api.hotkeys.status).toHaveBeenCalledTimes(2);
  });

  it("listens for the event name the backend sends", async () => {
    const actual = await vi.importActual<typeof import("../shared/api")>("../shared/api");
    expect(actual.HOTKEYS_STATUS_EVENT).toBe("hotkeys:status");
  });
});
