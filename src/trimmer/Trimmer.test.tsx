// Trimmer readouts keep their width while the time changes; the optional
// "Copiar como GIF" button (S3) shows only when its option is on. Marks,
// nudges and the preview stop follow the playing video itself, not its ~4 Hz
// time updates; the trim handles are keyboard sliders.

import { act } from "react";
import { createRoot, type Root } from "react-dom/client";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

const opts = vi.hoisted(() => ({ gif: false, probe: undefined as (() => Promise<unknown>) | undefined }));
const rpc = vi.hoisted(() => ({
  call: vi.fn((_module: string, method: string) => {
    if (method === "probe") return opts.probe?.() ?? Promise.resolve({ durationMs: 75_000, width: 1280, height: 720, hasAudio: true });
    if (method === "gifCopy") return Promise.resolve({ path: "C:\\v\\clip.gif" });
    if (method === "trim") return Promise.resolve({ path: "C:\\v\\clip-trim.mp4" });
    return Promise.resolve(true);
  }),
}));
const win = vi.hoisted(() => ({ close: vi.fn(() => Promise.resolve()) }));

vi.mock("../shared/rpc", () => ({ RpcError: class extends Error {}, call: rpc.call, on: () => () => {} }));
vi.mock("../shared/bootstrap", () => ({
  useSettings: () => [{ capture: { videoGifExport: opts.gif } }, vi.fn()],
}));
vi.mock("@tauri-apps/api/core", () => ({ convertFileSrc: (p: string) => `asset://${p}` }));
vi.mock("@tauri-apps/api/window", () => ({ getCurrentWindow: () => ({ close: win.close }) }));

const VIDEO = "C:\\v\\clip.mp4";

let root: Root;
let host: HTMLDivElement;

async function render() {
  const { Trimmer } = await import("./Trimmer");
  await act(async () => root.render(<Trimmer path={VIDEO} />));
}

/** A new window on the same video: the probe runs again. */
async function reopen() {
  act(() => root.unmount());
  root = createRoot(host);
  await render();
}

const buttons = () => [...host.querySelectorAll(".tr__controls button")].map((b) => b.getAttribute("aria-label") ?? b.textContent?.trim());
const buttonWith = (text: string) => [...host.querySelectorAll("button")].find((b) => b.textContent?.includes(text))!;
const marks = () => [...host.querySelectorAll(".tr__mark")].map((m) => m.textContent);
const keydown = (key: string, init: KeyboardEventInit = {}) => new KeyboardEvent("keydown", { key, bubbles: true, cancelable: true, ...init });
const press = (target: EventTarget, key: string, init?: KeyboardEventInit) => act(async () => void target.dispatchEvent(keydown(key, init)));

/** Hands the video's playback position to the test. A playing video moves on
 *  between its time updates without telling anyone; so does this one. */
function position(at: number) {
  const pos = { at };
  Object.defineProperty(host.querySelector("video")!, "currentTime", {
    configurable: true,
    get: () => pos.at,
    set: (t: number) => {
      pos.at = t;
    },
  });
  return pos;
}

beforeEach(async () => {
  (globalThis as unknown as { IS_REACT_ACT_ENVIRONMENT: boolean }).IS_REACT_ACT_ENVIRONMENT = true;
  opts.gif = false;
  opts.probe = undefined;
  rpc.call.mockClear();
  win.close.mockClear();
  host = document.createElement("div");
  document.body.appendChild(host);
  root = createRoot(host);
  await render();
});

afterEach(() => {
  act(() => root.unmount());
  host.remove();
});

describe("Trimmer readouts", () => {
  it("show every digit in a fixed-width cell", () => {
    const time = host.querySelector(".tr__time")!;
    expect(time.textContent).toBe("0:00.0 / 1:15.0");
    expect(time.querySelectorAll(".ct-dg")).toHaveLength(8);
    expect(host.querySelector(".tr__len")!.querySelectorAll(".ct-dg")).toHaveLength(4);
  });

  it("dim only the total: the current time's digit cells are not inside it", () => {
    const time = host.querySelector(".tr__time")!;
    const total = time.querySelector(":scope > .tr__total")!;
    expect(total.textContent).toBe("/ 1:15.0");
    // The current time's cells sit directly in the readout, outside the total.
    expect(time.querySelectorAll(":scope > .ct-dg")).toHaveLength(4);
    expect([...time.children].filter((c) => !c.classList.contains("ct-dg"))).toEqual([total]);
  });

  it("keep each mark's digits in one grid item", () => {
    const marks = [...host.querySelectorAll(".tr__mark")];
    expect(marks.map((m) => m.textContent)).toEqual(["0:00.0", "1:15.0"]);
    for (const m of marks) {
      expect(m.childNodes).toHaveLength(1);
      expect(m.querySelectorAll(".ct-dg")).toHaveLength(4);
    }
  });
});

describe("Copiar como GIF (optional)", () => {
  it("is not offered while the option is off: the controls are the same as before", () => {
    expect(buttons()).toEqual(["Reproducir el tramo", "Quitar el sonido", "Marcar inicio I", "Marcar fin O", "Guardar tramo"]);
    expect(host.textContent).not.toContain("GIF");
  });

  it("shows a button next to Guardar tramo when the option is on", async () => {
    opts.gif = true;
    await render();
    expect(buttons()).toEqual(["Reproducir el tramo", "Quitar el sonido", "Marcar inicio I", "Marcar fin O", "Copiar como GIF", "Guardar tramo"]);
  });

  it("turns the chosen span into a GIF, copies it and says so", async () => {
    opts.gif = true;
    await render();
    const gif = [...host.querySelectorAll("button")].find((b) => b.textContent?.includes("Copiar como GIF"))!;
    await act(async () => gif.click());
    expect(rpc.call).toHaveBeenCalledWith("recording", "gifCopy", { path: VIDEO, start: 0, end: 75 });
    const ok = host.querySelector(".tr__ok")!;
    expect(ok.textContent).toContain("GIF copiado para pegar");
    expect(ok.querySelector(".tr__ok-text")!.getAttribute("title")).toBe("C:\\v\\clip.gif");
  });

  it("says so when the folder cannot be shown", async () => {
    opts.gif = true;
    await render();
    const gif = [...host.querySelectorAll("button")].find((b) => b.textContent?.includes("Copiar como GIF"))!;
    await act(async () => gif.click());
    rpc.call.mockImplementationOnce(() => Promise.reject(new Error("gone")) as never);
    const reveal = host.querySelector<HTMLButtonElement>(".tr__ok button[aria-label='Mostrar en la carpeta']")!;
    await act(async () => reveal.click());
    await act(async () => new Promise((r) => setTimeout(r, 0)));
    expect(rpc.call).toHaveBeenCalledWith("app", "toast", { text: "No se pudo abrir la carpeta.", kind: "error" });
  });
});

describe("Keyboard shortcuts", () => {
  const trims = () => rpc.call.mock.calls.filter((c) => c[1] === "trim").length;

  it("Enter saves the span when focus is on the page", async () => {
    await press(document.body, "Enter");
    expect(trims()).toBe(1);
  });

  it("Enter on a focused button leaves it to the button: no save", async () => {
    opts.gif = true;
    await render();
    const gif = [...host.querySelectorAll("button")].find((b) => b.textContent?.includes("Copiar como GIF"))!;
    gif.focus();
    const ev = new KeyboardEvent("keydown", { key: "Enter", bubbles: true, cancelable: true });
    await act(async () => void gif.dispatchEvent(ev));
    expect(trims()).toBe(0);
    expect(ev.defaultPrevented).toBe(false);
  });

  it("Space on a focused button is not taken for playback", async () => {
    const mark = [...host.querySelectorAll("button")].find((b) => b.textContent?.includes("Marcar inicio"))!;
    const ev = new KeyboardEvent("keydown", { key: " ", bubbles: true, cancelable: true });
    await act(async () => void mark.dispatchEvent(ev));
    expect(ev.defaultPrevented).toBe(false);
  });
});

describe("Marks and nudges while the video plays", () => {
  // Time updates come about four times a second: the keys and buttons use the
  // frame on screen, not the last update.
  it("I and O mark the frame on screen", async () => {
    const pos = position(12.34);
    await press(document.body, "i");
    pos.at = 50.06;
    await press(document.body, "o");
    expect(marks()).toEqual(["0:12.3", "0:50.1"]);
  });

  it("Marcar inicio and Marcar fin mark the frame on screen", async () => {
    const pos = position(3.2);
    await act(async () => buttonWith("Marcar inicio").click());
    pos.at = 40.5;
    await act(async () => buttonWith("Marcar fin").click());
    expect(marks()).toEqual(["0:03.2", "0:40.5"]);
  });

  it("the arrows step from the frame on screen", async () => {
    const pos = position(12.34);
    await press(document.body, "ArrowRight");
    expect(pos.at).toBeCloseTo(12.44, 5);
    await press(document.body, "ArrowLeft", { shiftKey: true });
    expect(pos.at).toBeCloseTo(11.44, 5);
  });
});

describe("Escape", () => {
  it("closes the window once the video is open", async () => {
    await press(document.body, "Escape");
    expect(win.close).toHaveBeenCalledTimes(1);
  });

  it("closes the window while the video is still opening", async () => {
    opts.probe = () => new Promise(() => {});
    await reopen();
    expect(host.querySelector(".tr__stage")!.textContent).toContain("Abriendo el video…");
    await press(document.body, "Escape");
    expect(win.close).toHaveBeenCalledTimes(1);
  });

  it("closes the window after the video could not be opened", async () => {
    opts.probe = () => Promise.reject(new Error("unreadable"));
    await reopen();
    expect(host.querySelector(".tr__stage")!.textContent).toContain("Cerrá esta ventana y volvé a intentarlo.");
    await press(document.body, "Escape");
    expect(win.close).toHaveBeenCalledTimes(1);
  });
});

describe("Previewing the span", () => {
  /** The video plays from `at` (the end mark is at 1:15.0) and says so in a time update. */
  function playFrom(at: number) {
    const video = host.querySelector("video")!;
    const pos = position(at);
    Object.defineProperty(video, "paused", { configurable: true, get: () => false });
    const pause = vi.fn();
    video.pause = pause;
    act(() => void video.dispatchEvent(new Event("timeupdate")));
    return { pos, pause };
  }

  afterEach(() => {
    vi.useRealTimers();
  });

  it("stops right at the end mark, before the next time update", () => {
    vi.useFakeTimers();
    const { pos, pause } = playFrom(74.9);
    act(() => void vi.advanceTimersByTime(90));
    expect(pause).not.toHaveBeenCalled();
    act(() => void vi.advanceTimersByTime(10));
    expect(pause).toHaveBeenCalledTimes(1);
    expect(pos.at).toBe(75);
  });

  it("still stops at the end mark when a time update lands past it", () => {
    const { pos, pause } = playFrom(75.2);
    expect(pause).toHaveBeenCalledTimes(1);
    expect(pos.at).toBe(75);
  });

  it("stops at the end mark as it is when the moment comes", () => {
    vi.useFakeTimers();
    const { pos, pause } = playFrom(74.9);
    pos.at = 74.95;
    act(() => void document.body.dispatchEvent(keydown("o")));
    act(() => void vi.advanceTimersByTime(100));
    expect(pause).toHaveBeenCalledTimes(1);
    expect(pos.at).toBe(74.95);
  });

  it("a seek in the last stretch cancels the pending stop", () => {
    vi.useFakeTimers();
    const { pos, pause } = playFrom(74.9);
    act(() => void document.body.dispatchEvent(keydown("ArrowLeft")));
    expect(pos.at).toBeCloseTo(74.8, 5);
    act(() => void vi.advanceTimersByTime(300));
    expect(pause).not.toHaveBeenCalled();
  });
});

describe("Trim handles", () => {
  const handle = (which: "start" | "end") => host.querySelector<HTMLElement>(`.tr__handle--${which}`)!;
  const both = <T,>(read: (h: HTMLElement) => T) => [read(handle("start")), read(handle("end"))];

  it("are keyboard sliders that say where they are", () => {
    expect(both((h) => h.getAttribute("role"))).toEqual(["slider", "slider"]);
    expect(both((h) => h.tabIndex)).toEqual([0, 0]);
    expect(both((h) => h.getAttribute("aria-label"))).toEqual(["Inicio", "Fin"]);
    expect(both((h) => [h.getAttribute("aria-valuemin"), h.getAttribute("aria-valuemax")])).toEqual([
      ["0", "75"],
      ["0", "75"],
    ]);
    expect(both((h) => h.getAttribute("aria-valuenow"))).toEqual(["0", "75"]);
    expect(both((h) => h.getAttribute("aria-valuetext"))).toEqual(["0:00.0", "1:15.0"]);
  });

  it("Shift+→ moves the focused start handle 1 s and takes the playhead there, once", async () => {
    const pos = position(0);
    const start = handle("start");
    start.focus();
    await press(start, "ArrowRight", { shiftKey: true });
    expect(marks()[0]).toBe("0:01.0");
    expect(start.getAttribute("aria-valuenow")).toBe("1");
    expect(start.getAttribute("aria-valuetext")).toBe("0:01.0");
    // The window's own arrow step did not move the playhead on top of it.
    expect(pos.at).toBe(1);
  });

  it("← moves the focused end handle 0.1 s back", async () => {
    const pos = position(0);
    const end = handle("end");
    end.focus();
    await press(end, "ArrowLeft");
    expect(marks()[1]).toBe("1:14.9");
    expect(end.getAttribute("aria-valuetext")).toBe("1:14.9");
    expect(pos.at).toBeCloseTo(74.9, 5);
  });

  it("↑ and ↓ step like → and ←; Home and End go as far as the handle can", async () => {
    position(0);
    await press(handle("start"), "ArrowUp");
    await press(handle("end"), "ArrowDown", { shiftKey: true });
    expect(marks()).toEqual(["0:00.1", "1:14.0"]);
    // The start stops the shortest clip before the end.
    await press(handle("start"), "End");
    expect(marks()).toEqual(["1:13.5", "1:14.0"]);
    await press(handle("start"), "Home");
    await press(handle("end"), "End");
    expect(marks()).toEqual(["0:00.0", "1:15.0"]);
  });
});

describe("A video the window cannot show", () => {
  it("says so in the stage and keeps the bar working", async () => {
    const video = host.querySelector("video")!;
    await act(async () => void video.dispatchEvent(new Event("error")));
    const note = host.querySelector(".tr__stage [role='status']");
    expect(note?.textContent).toContain("Este video no se puede mostrar acá.");
    expect(note?.textContent).toContain("Igual podés marcar el tramo en la barra y guardarlo.");
    // Hidden, not removed: seeking still drives the readouts.
    expect(host.querySelector("video")).toBe(video);
    expect(video.hidden).toBe(true);
    await press(document.body, "ArrowRight");
    expect(host.querySelector(".tr__time")!.textContent).toBe("0:00.1 / 1:15.0");
  });

  it("does not try to play it, so I and O still mark where the readout says", async () => {
    const video = host.querySelector("video")!;
    const play = vi.fn(() => Promise.reject(new Error("not supported")));
    video.play = play;
    await act(async () => void video.dispatchEvent(new Event("error")));
    position(0);
    for (let i = 0; i < 3; i++) await press(document.body, "ArrowRight", { shiftKey: true });
    await press(document.body, "i");
    for (let i = 0; i < 2; i++) await press(document.body, "ArrowLeft", { shiftKey: true });
    // Before the start mark: playing would first jump back to it.
    await press(document.body, " ");
    expect(play).not.toHaveBeenCalled();
    await press(document.body, "i");
    expect(host.querySelector(".tr__time")!.textContent).toBe("0:01.0 / 1:15.0");
    expect(marks()[0]).toBe("0:01.0");
  });
});

describe("Dragging a trim handle", () => {
  it("moves the mark and seeks once per pointer move", async () => {
    const video = host.querySelector("video")!;
    let at = 0;
    let seeks = 0;
    Object.defineProperty(video, "currentTime", {
      configurable: true,
      get: () => at,
      set: (v: number) => {
        seeks++;
        at = v;
      },
    });
    const track = host.querySelector<HTMLElement>(".tr__track")!;
    track.getBoundingClientRect = () => ({ left: 0, top: 0, width: 100, height: 40, right: 100, bottom: 40, x: 0, y: 0, toJSON: () => ({}) });
    const handle = host.querySelector<HTMLElement>(".tr__handle--start")!;
    handle.setPointerCapture = () => {};
    const fire = (type: string, clientX: number) =>
      act(async () => void handle.dispatchEvent(new MouseEvent(type, { bubbles: true, cancelable: true, clientX })));
    await fire("pointerdown", 0);
    seeks = 0;
    await fire("pointermove", 50);
    expect(seeks).toBe(1);
    expect(host.querySelector(".tr__mark")!.textContent).toBe("0:37.5");
    await fire("pointerup", 50);
    await fire("pointermove", 80);
    expect(host.querySelector(".tr__mark")!.textContent).toBe("0:37.5");
  });
});

describe("Quitar el sonido", () => {
  const byLabel = (l: string) => host.querySelector<HTMLButtonElement>(`button[aria-label="${l}"]`);
  const button = (text: string) => [...host.querySelectorAll("button")].find((b) => b.textContent?.includes(text));
  const trims = () => rpc.call.mock.calls.filter((c) => c[1] === "trim").map((c) => (c as unknown[])[2]);

  it("saves with sound until it is turned off", async () => {
    await act(async () => button("Guardar tramo")!.click());
    expect(trims()).toEqual([{ path: VIDEO, start: 0, end: 75, mute: false }]);
  });

  it("silences the preview and saves without sound, and can be undone", async () => {
    await act(async () => byLabel("Quitar el sonido")!.click());
    expect(host.querySelector("video")!.muted).toBe(true);
    await act(async () => button("Guardar sin sonido")!.click());
    expect(trims()).toEqual([{ path: VIDEO, start: 0, end: 75, mute: true }]);
    await act(async () => byLabel("Volver a poner el sonido")!.click());
    expect(host.querySelector("video")!.muted).toBe(false);
    expect(button("Guardar tramo")).toBeTruthy();
  });

  it("is not offered for a video that has no sound", async () => {
    opts.probe = () => Promise.resolve({ durationMs: 75_000, width: 1280, height: 720, hasAudio: false });
    await reopen();
    expect(byLabel("Quitar el sonido")).toBeNull();
  });
});
