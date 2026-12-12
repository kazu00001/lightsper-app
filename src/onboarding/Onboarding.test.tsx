// The first-run guide in jsdom. The hotkey step shows the failed list and
// reads it again when the backend says a retry registered a hotkey that
// start-up could not (S8). The whole guide: what a skip on the engine step
// hides, the welcome screen's focus and language save, and what keyboard and
// screen-reader users get from each step.

import { act } from "react";
import { createRoot, type Root } from "react-dom/client";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import type { HotkeyStatus, LocalModelStatus, Settings } from "../shared/types";
import { STRINGS } from "./i18n";

const api = vi.hoisted(() => ({
  HOTKEYS_STATUS_EVENT: "hotkeys:status",
  app: { status: vi.fn(), info: vi.fn(), audioInputs: vi.fn(), setAutostart: vi.fn() },
  hotkeys: { status: vi.fn() },
  settingsApi: { defaults: vi.fn() },
  secrets: { groqStatus: vi.fn() },
  dictation: { localModelStatus: vi.fn(), localModelInstall: vi.fn() },
}));
vi.mock("../shared/api", () => api);

// The stored settings, and the write behind every change made in the guide.
const boot = vi.hoisted(() => ({ settings: null as unknown, update: vi.fn() }));
vi.mock("../shared/bootstrap", () => ({ useSettings: () => [boot.settings, boot.update] }));

const opener = vi.hoisted(() => ({ openUrl: vi.fn() }));
vi.mock("@tauri-apps/plugin-opener", () => opener);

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

const notInstalled: LocalModelStatus = { model: "lightsper", version: "v1", installed: false, legacy: false, installing: false, progress: null, sizeBytes: 0, error: null };

/** Where a first run starts: Groq picked, no key stored, a dictation hotkey set. */
function firstRun(uiLanguage: "es" | "en" = "es"): Settings {
  return {
    uiLanguage,
    transcription: { engine: "groq", language: "es", localModel: "lightsper", micDevice: null, autoPaste: true, autoCopy: false },
    hotkeys: { dictation: "Alt+Shift+KeyD", capture: "", record: "", clipboard: "" },
    appearance: { customBackground: null },
    app: { autostart: false },
  } as unknown as Settings;
}

const keyNamed = (name: string) => Array.from(host.querySelectorAll("button")).find((b) => b.textContent?.trim() === name);
const radio = (name: string) => Array.from(host.querySelectorAll<HTMLElement>('[role="radio"]')).find((r) => r.textContent?.includes(name));
const texts = (selector: string) => Array.from(host.querySelectorAll(selector)).map((e) => e.textContent);

/** Lets pending replies, and the renders they cause, land. */
const settle = () =>
  act(async () => {
    await new Promise((r) => setTimeout(r, 0));
  });

async function press(el: Element | null | undefined) {
  expect(el, "the key to press is on screen").toBeTruthy();
  await act(async () => (el as HTMLElement).click());
  await settle();
}

async function renderGuide() {
  const { Onboarding } = await import("./Onboarding");
  await act(async () => root.render(<Onboarding />));
  await settle();
}

async function render() {
  const { HotkeyStep } = await import("./Onboarding");
  await act(async () => root.render(<HotkeyStep t={STRINGS.es} lang="es" settings={settings} />));
}

beforeEach(() => {
  (globalThis as unknown as { IS_REACT_ACT_ENVIRONMENT: boolean }).IS_REACT_ACT_ENVIRONMENT = true;
  api.app.status.mockReset().mockResolvedValue({ dictation: "idle", video: false, replay: false, label: "ready" });
  api.app.info.mockReset().mockResolvedValue({ platform: "windows" });
  api.app.audioInputs.mockReset().mockResolvedValue([]);
  api.app.setAutostart.mockReset().mockResolvedValue(undefined);
  api.hotkeys.status.mockReset().mockResolvedValue(status([]));
  api.settingsApi.defaults.mockReset().mockResolvedValue(settings);
  api.secrets.groqStatus.mockReset().mockResolvedValue({ present: false, masked: null });
  api.dictation.localModelStatus.mockReset().mockResolvedValue(notInstalled);
  api.dictation.localModelInstall.mockReset();
  opener.openUrl.mockReset().mockResolvedValue(undefined);
  boot.settings = firstRun();
  // A write that has not returned yet keeps the change on screen, as a landed one would.
  boot.update.mockReset().mockReturnValue(new Promise(() => {}));
  rpc.listeners.clear();
  host = document.createElement("div");
  document.body.appendChild(host);
  root = createRoot(host);
});

afterEach(() => {
  act(() => root.unmount());
  host.remove();
  document.documentElement.lang = "";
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

describe("Onboarding engine step skip", () => {
  it("shows the model download, not a skip note, when Local is picked after skipping Groq", async () => {
    await renderGuide();
    await press(keyNamed(STRINGS.es.start));
    await press(keyNamed(STRINGS.es.skip));
    expect(host.textContent).toContain(STRINGS.es.skipped);

    await press(radio(STRINGS.es.engineLocal));
    expect(keyNamed("Descargar Lightsper Model (unos 680 MB)")).toBeDefined();
    expect(host.textContent).not.toContain(STRINGS.es.localSkipped);
  });

  it("shows the key field again when Groq is picked after skipping Local", async () => {
    await renderGuide();
    await press(keyNamed(STRINGS.es.start));
    await press(radio(STRINGS.es.engineLocal));
    await press(keyNamed(STRINGS.es.skip));
    expect(host.textContent).toContain(STRINGS.es.localSkipped);

    await press(radio(STRINGS.es.engineGroq));
    expect(host.querySelector('input[aria-label="Clave de Groq"]')).not.toBeNull();
    expect(host.textContent).not.toContain(STRINGS.es.skipped);
  });

  it("offers to download the model, not to add a key, after skipping Local", async () => {
    await renderGuide();
    await press(keyNamed(STRINGS.es.start));
    await press(radio(STRINGS.es.engineLocal));
    await press(keyNamed(STRINGS.es.skip));
    expect(keyNamed("Mejor la pongo ahora")).toBeUndefined();

    await press(keyNamed("Mejor lo descargo ahora"));
    expect(keyNamed("Descargar Lightsper Model (unos 680 MB)")).toBeDefined();
  });

  it("still offers to add the key after skipping Groq, and the skip still lets the guide go on", async () => {
    await renderGuide();
    await press(keyNamed(STRINGS.es.start));
    await press(keyNamed(STRINGS.es.skip));
    expect(keyNamed("Mejor la pongo ahora")).toBeDefined();

    await press(keyNamed(STRINGS.es.next));
    expect(host.querySelector("h2")?.textContent).toBe(STRINGS.es.voiceTitle);
  });
});

describe("Onboarding welcome screen", () => {
  it("puts the focus on Empezar once it can be used", async () => {
    await renderGuide();
    expect(document.activeElement).toBe(keyNamed(STRINGS.es.start));
  });

  it("leaves the focus where the user put it while Empezar was still off", async () => {
    let platformKnown!: (info: { platform: string }) => void;
    api.app.info.mockReturnValue(new Promise((r) => (platformKnown = r)));
    await renderGuide();
    expect(keyNamed(STRINGS.es.start)?.disabled).toBe(true);
    const english = radio("English")!;
    english.focus();

    await act(async () => platformKnown({ platform: "windows" }));
    expect(keyNamed(STRINGS.es.start)?.disabled).toBe(false);
    expect(document.activeElement).toBe(english);
  });

  it("says so when the language cannot be saved, until the next try", async () => {
    boot.update.mockRejectedValue(new Error("disk full"));
    await renderGuide();
    await press(radio("English"));
    expect(texts('[role="alert"]')).toEqual([STRINGS.es.saveError]);
    expect(radio("Español")?.getAttribute("aria-checked")).toBe("true");

    boot.update.mockReturnValue(new Promise(() => {}));
    await press(radio("English"));
    expect(texts('[role="alert"]')).toEqual([]);
  });
});

describe("Onboarding for keyboard and screen-reader users", () => {
  it("moves the focus to Siguiente when Empezar leaves the screen", async () => {
    await renderGuide();
    await press(keyNamed(STRINGS.es.start));
    expect(document.activeElement).toBe(keyNamed(STRINGS.es.next));
  });

  it("reads the step count, and why Siguiente does nothing, from a status line", async () => {
    await renderGuide();
    await press(keyNamed(STRINGS.es.start));
    expect(texts('[role="status"]')).toContain(STRINGS.es.stepOf(1, 7));

    await press(keyNamed(STRINGS.es.next));
    expect(texts('[role="status"]')).toContain(STRINGS.es.groqNeeded);
  });

  it("names the guide's language and its progress", async () => {
    boot.settings = firstRun("en");
    await renderGuide();
    const bar = host.querySelector('[role="progressbar"]')!;
    expect(document.documentElement.lang).toBe("en");
    expect(bar.getAttribute("aria-label")).toBe("Guide progress");

    await press(radio("Español"));
    expect(document.documentElement.lang).toBe("es");
    expect(bar.getAttribute("aria-label")).toBe("Progreso de la guía");
    expect(bar.hasAttribute("aria-valuetext")).toBe(false);

    await press(keyNamed(STRINGS.es.start));
    expect(bar.getAttribute("aria-valuetext")).toBe(STRINGS.es.stepOf(1, 7));
  });

  it("announces that autostart could not be changed", async () => {
    api.app.setAutostart.mockRejectedValue(new Error("denied"));
    await renderGuide();
    await press(keyNamed(STRINGS.es.start));
    await press(keyNamed(STRINGS.es.skip));
    for (let i = 0; i < 4; i++) await press(keyNamed(STRINGS.es.next));
    expect(host.querySelector("h2")?.textContent).toBe(STRINGS.es.autostartTitle);

    await press(host.querySelector(`[role="switch"][aria-label="${STRINGS.es.autostart}"]`));
    expect(texts('[role="alert"]')).toContain(STRINGS.es.autostartError);
  });

  it("announces that the macOS settings could not be opened", async () => {
    api.app.info.mockResolvedValue({ platform: "macos" });
    opener.openUrl.mockRejectedValue(new Error("no handler"));
    await renderGuide();
    await press(keyNamed(STRINGS.es.start));
    expect(host.querySelector("h2")?.textContent).toBe(STRINGS.es.permissionsTitle);

    await press(keyNamed(STRINGS.es.permOpen));
    expect(texts('[role="alert"]')).toContain(STRINGS.es.permOpenError);
  });
});
