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

const extras = vi.hoisted(() => ({}) as Record<string, ReturnType<typeof vi.fn>>);
vi.mock("./extrasApi", () => ({ trayExtras: extras, EVENT_HOTKEYS_PAUSED: "hotkeys:paused" }));

/** The optional entries (S9, S11) are off unless a test turns them on. */
const settings = vi.hoisted(() => ({
  appearance: { customBackground: null },
  hotkeys: { dictation: "Alt+Shift+Space", capture: "Alt+Shift+KeyS", record: "Alt+Shift+KeyR", clipboard: "Alt+Shift+KeyV" },
  capture: { delayedCapture: false, delaySecs: 3 },
  app: { autostart: true, pauseHotkeysMenu: false },
}));
vi.mock("../shared/bootstrap", () => ({ useSettings: () => [settings, vi.fn()] }));

let root: Root;
let host: HTMLDivElement;

beforeEach(async () => {
  calls.length = 0;
  listeners.clear();
  settings.capture.delayedCapture = false;
  settings.capture.delaySecs = 3;
  settings.app.pauseHotkeysMenu = false;
  Object.assign(extras, {
    startDelayedCapture: rpc("extras.startDelayedCapture"),
    hotkeysPaused: rpc("extras.hotkeysPaused", false),
    setHotkeysPaused: rpc("extras.setHotkeysPaused"),
  });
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

  it("rests closed while hidden and opens on popup:opened", async () => {
    expect(host.querySelector(".tray")!.classList.contains("is-closed")).toBe(true);
    await act(async () => listeners.get("popup:opened")!(null));
    expect(host.querySelector(".tray")!.classList.contains("is-closed")).toBe(false);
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
    // The spinner is aria-hidden: the busy state reaches screen readers here.
    expect(key.getAttribute("aria-busy")).toBe("true");
    expect(key.querySelector(".sr-only")!.textContent).toBe(", transcribiendo");
  });

  it("drops the busy state once the transcription ends", async () => {
    await act(async () => listeners.get("status:changed")!({ dictation: "transcribing", video: false, replay: false, label: "transcribing" }));
    await act(async () => listeners.get("status:changed")!({ dictation: "idle", video: false, replay: false, label: "ready" }));
    const key = host.querySelector("#tray-dictation")!;
    expect(key.hasAttribute("aria-busy")).toBe(false);
    expect(key.querySelector(".sr-only")).toBeNull();
  });

  it("says the state in words in the header, with no coloured dot", () => {
    const state = host.querySelector(".tray__state")!;
    expect(state.textContent).toBe("Listo");
    expect(host.querySelector(".ct-status")).toBeNull();
  });

  it("runs the turquoise light round the dictation key while dictating and faster while transcribing", async () => {
    const rim = () => host.querySelector<HTMLElement>("#tray-dictation .tray-big__light")!;
    expect(rim().dataset.mode).toBe("off");
    await act(async () => listeners.get("status:changed")!({ dictation: "recording", video: false, replay: false, label: "recording" }));
    expect(rim().dataset.mode).toBe("voice");
    await act(async () => listeners.get("status:changed")!({ dictation: "transcribing", video: false, replay: false, label: "transcribing" }));
    expect(rim().dataset.mode).toBe("busy");
  });

  it("turns the update item into 'Actualizar Lightsper vX' when a version is available", async () => {
    await act(async () => listeners.get("update:state")!({ phase: "available", version: "2.0.0" }));
    expect(host.querySelector("#tray-update")!.textContent).toContain("Actualizar Lightsper v2.0.0");
  });
});

const BASE_ITEMS = ["dictation", "record", "capture", "clipboard", "transcribe", "settings", "update", "quit"];
const itemIds = () => [...host.querySelectorAll("[role=menuitem]")].map((e) => e.id.replace(/^tray-/, ""));
const rerender = async () => {
  const { TrayMenu } = await import("./TrayMenu");
  await act(async () => root.render(<TrayMenu />));
};

describe("optional tray entries (S0)", () => {
  it("with every optional entry off, the menu keeps exactly the base items and asks nothing more", () => {
    expect(itemIds()).toEqual(BASE_ITEMS);
    expect(host.querySelector(".tray")!.className).not.toContain("is-hk-paused");
    expect(listeners.has("hotkeys:paused")).toBe(false);
    expect(calls.filter((c) => c.startsWith("extras."))).toEqual([]);
    key("ArrowUp");
    expect(activeId()).toBe("tray-quit");
  });

  it("S9: 'Captura con espera' shows the wait, hides the menu, then starts the countdown", async () => {
    settings.capture.delayedCapture = true;
    settings.capture.delaySecs = 5;
    await rerender();
    expect(itemIds()).toEqual(["dictation", "record", "capture", "clipboard", "delayedCapture", "transcribe", "settings", "update", "quit"]);
    const row = host.querySelector<HTMLElement>("#tray-delayedCapture")!;
    expect(row.textContent).toContain("Captura con espera");
    expect(row.textContent).toContain("5 s");
    calls.length = 0;
    await act(async () => row.click());
    expect(calls).toEqual(["app.trayHide", "extras.startDelayedCapture"]);
  });

  it("S11: 'Pausar atajos' turns every hotkey off with one click and back on with another", async () => {
    settings.app.pauseHotkeysMenu = true;
    await rerender();
    // It asks the pause state only now that the entry is on.
    expect(calls).toContain("extras.hotkeysPaused");
    expect(itemIds()).toEqual(["dictation", "record", "capture", "clipboard", "transcribe", "pauseHotkeys", "settings", "update", "quit"]);
    const row = () => host.querySelector<HTMLElement>("#tray-pauseHotkeys")!;
    expect(row().textContent).toContain("Pausar atajos");
    calls.length = 0;
    await act(async () => row().click());
    expect(calls).toEqual(["app.trayHide", "extras.setHotkeysPaused"]);
    expect(extras.setHotkeysPaused).toHaveBeenLastCalledWith(true);

    await act(async () => listeners.get("hotkeys:paused")!(true));
    expect(row().textContent).toContain("Reanudar atajos");
    expect(host.querySelector(".tray")!.className).toContain("is-hk-paused");
    await act(async () => row().click());
    expect(extras.setHotkeysPaused).toHaveBeenLastCalledWith(false);

    await act(async () => listeners.get("hotkeys:paused")!(false));
    expect(row().textContent).toContain("Pausar atajos");
  });

  it("S11: stops listening for the pause when the entry is turned off", async () => {
    settings.app.pauseHotkeysMenu = true;
    await rerender();
    expect(listeners.has("hotkeys:paused")).toBe(true);
    settings.app.pauseHotkeysMenu = false;
    await rerender();
    expect(listeners.has("hotkeys:paused")).toBe(false);
    expect(itemIds()).toEqual(BASE_ITEMS);
  });

  it.each([
    { entry: "delayedCapture", turn: (v: boolean) => void (settings.capture.delayedCapture = v) },
    { entry: "pauseHotkeys", turn: (v: boolean) => void (settings.app.pauseHotkeysMenu = v) },
  ])("turning the $entry entry off while the menu hid on its last row keeps every entry working", async ({ entry, turn }) => {
    turn(true);
    await rerender();
    expect(itemIds()).toContain(entry);
    // The highlight is on «Salir de Lightsper» when the menu hides.
    key("ArrowUp");
    expect(activeId()).toBe("tray-quit");
    key("Escape");
    // Settings turns the entry off while the tray is hidden.
    turn(false);
    await rerender();
    expect(itemIds()).toEqual(BASE_ITEMS);
    expect(host.textContent).toContain("Salir de Lightsper");
    // The highlight never names a row that is gone.
    const id = activeId();
    expect(id === null || host.querySelector(`#${id}`) !== null).toBe(true);
    // The next open starts clean, and «Salir» still works from the keyboard.
    await act(async () => listeners.get("popup:opened")!(null));
    key("ArrowUp");
    expect(activeId()).toBe("tray-quit");
    calls.length = 0;
    key("Enter");
    expect(calls).toEqual(["app.quit"]);
  });
});

describe("tray menu: the light style", () => {
  const status = (s: object) => act(async () => listeners.get("status:changed")!({ video: false, replay: false, ...s }));

  it("tells the top edge which light to carry: none at rest, voice while dictating, video while recording", async () => {
    const tray = () => host.querySelector<HTMLElement>(".tray")!;
    expect(tray().dataset.tone).toBe("off");
    await status({ dictation: "recording", label: "recording" });
    expect(tray().dataset.tone).toBe("voice");
    await status({ dictation: "transcribing", label: "transcribing" });
    expect(tray().dataset.tone).toBe("voice");
    await status({ dictation: "idle", video: true, label: "video" });
    expect(tray().dataset.tone).toBe("video");
    await status({ dictation: "idle", label: "ready" });
    expect(tray().dataset.tone).toBe("off");
  });

  it("runs the dictation light round the icon's socket, not the whole key", () => {
    expect(host.querySelector("#tray-dictation .tray-big__icon > .tray-big__light")).not.toBeNull();
  });

  it("puts every list icon in a round socket", () => {
    const icons = [...host.querySelectorAll(".tray-row__icon")];
    expect(icons.length).toBe(5);
    for (const i of icons) expect(i.classList.contains("tray-sock")).toBe(true);
  });

  it("shows the hotkeys pause as a light tube, lit while paused", async () => {
    settings.app.pauseHotkeysMenu = true;
    await rerender();
    const tube = () => host.querySelector<HTMLElement>("#tray-pauseHotkeys .tray-tube")!;
    expect(tube().classList.contains("is-on")).toBe(false);
    await act(async () => listeners.get("hotkeys:paused")!(true));
    expect(tube().classList.contains("is-on")).toBe(true);
    expect(host.querySelector("#tray-pauseHotkeys")!.textContent).toContain("Reanudar atajos");
  });

  it("fills a light tube with the download progress", async () => {
    await act(async () => listeners.get("update:state")!({ phase: "downloading", version: "2.0.0", progress: 0.62 }));
    expect(host.querySelector("#tray-update")!.textContent).toContain("Descargando actualización… 62 %");
    const fill = host.querySelector<HTMLElement>(".tray-progress > i")!;
    expect(fill.style.transform).toBe("scaleX(0.62)");
  });

  describe("the dictation light's frames", () => {
    /** Frames the page asked for and has not been given yet. */
    const pending = new Map<number, FrameRequestCallback>();
    let lastId = 0;

    beforeEach(() => {
      pending.clear();
      vi.stubGlobal("requestAnimationFrame", (cb: FrameRequestCallback) => {
        pending.set(++lastId, cb);
        return lastId;
      });
      vi.stubGlobal("cancelAnimationFrame", (id: number) => void pending.delete(id));
    });
    afterEach(() => vi.unstubAllGlobals());

    /** Gives the page up to `n` frames, 16 ms apart, for as long as it keeps asking. */
    const runFrames = (n: number) => {
      let t = performance.now();
      for (let k = 0; k < n && pending.size > 0; k++) {
        t += 16;
        const due = [...pending.values()];
        pending.clear();
        for (const cb of due) cb(t);
      }
    };
    const look = () => {
      const css = host.querySelector<HTMLElement>("#tray-dictation .tray-big__light")!.style;
      return { angle: css.transform, alpha: css.getPropertyValue("--al"), tail: css.getPropertyValue("--tl") };
    };

    it("under less motion, draws the light still and stops asking for frames once it reaches each look", async () => {
      const alpha = () => Number(look().alpha);
      await status({ dictation: "recording", label: "recording" });
      expect(pending.size).toBe(1);
      // It eases in instead of jumping to the look.
      runFrames(1);
      expect(alpha()).toBeGreaterThan(0);
      expect(alpha()).toBeLessThan(0.7);
      runFrames(60);
      expect(pending.size).toBe(0);
      expect(look()).toEqual({ angle: "rotate(0deg)", alpha: "0.700", tail: "100%" });

      // A new mode still eases to its look, then rests again.
      await status({ dictation: "transcribing", label: "transcribing" });
      expect(pending.size).toBe(1);
      runFrames(1);
      expect(alpha()).toBeGreaterThan(0.7);
      expect(alpha()).toBeLessThan(0.95);
      runFrames(60);
      expect(pending.size).toBe(0);
      expect(look()).toEqual({ angle: "rotate(0deg)", alpha: "0.950", tail: "100%" });

      // Back at rest it fades out and stops, as before.
      await status({ dictation: "idle", label: "ready" });
      runFrames(300);
      expect(pending.size).toBe(0);
      expect(alpha()).toBeLessThanOrEqual(0.01);
    });

    it("with full motion, keeps the light circling for as long as the dictation lasts", async () => {
      window.matchMedia = (() => ({ matches: false })) as unknown as typeof window.matchMedia;
      await status({ dictation: "recording", label: "recording" });
      runFrames(60);
      const before = look();
      expect(pending.size).toBe(1);
      expect(before.angle).not.toBe("rotate(0deg)");
      // Its own layer only while it turns.
      const layer = () => host.querySelector<HTMLElement>("#tray-dictation .tray-big__light")!.style.willChange;
      expect(layer()).toBe("transform");
      expect(before.tail).not.toBe("100%");
      runFrames(10);
      expect(look().angle).not.toBe(before.angle);
      expect(pending.size).toBe(1);
      await status({ dictation: "idle", label: "ready" });
      runFrames(300);
      expect(layer()).toBe("");
    });
  });
});
