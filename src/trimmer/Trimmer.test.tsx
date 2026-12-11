// Trimmer readouts keep their width while the time changes; the optional
// "Copiar como GIF" button (S3) shows only when its option is on.

import { act } from "react";
import { createRoot, type Root } from "react-dom/client";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

const opts = vi.hoisted(() => ({ gif: false }));
const rpc = vi.hoisted(() => ({
  call: vi.fn((_module: string, method: string) => {
    if (method === "probe") return Promise.resolve({ durationMs: 75_000, width: 1280, height: 720, hasAudio: true });
    if (method === "gifCopy") return Promise.resolve({ path: "C:\\v\\clip.gif" });
    if (method === "trim") return Promise.resolve({ path: "C:\\v\\clip-trim.mp4" });
    return Promise.resolve(true);
  }),
}));

vi.mock("../shared/rpc", () => ({ RpcError: class extends Error {}, call: rpc.call, on: () => () => {} }));
vi.mock("../shared/bootstrap", () => ({
  useSettings: () => [{ capture: { videoGifExport: opts.gif } }, vi.fn()],
}));
vi.mock("@tauri-apps/api/core", () => ({ convertFileSrc: (p: string) => `asset://${p}` }));
vi.mock("@tauri-apps/api/window", () => ({ getCurrentWindow: () => ({ close: () => Promise.resolve() }) }));

const VIDEO = "C:\\v\\clip.mp4";

let root: Root;
let host: HTMLDivElement;

async function render() {
  const { Trimmer } = await import("./Trimmer");
  await act(async () => root.render(<Trimmer path={VIDEO} />));
}

const buttons = () => [...host.querySelectorAll(".tr__controls button")].map((b) => b.getAttribute("aria-label") ?? b.textContent?.trim());

beforeEach(async () => {
  (globalThis as unknown as { IS_REACT_ACT_ENVIRONMENT: boolean }).IS_REACT_ACT_ENVIRONMENT = true;
  opts.gif = false;
  rpc.call.mockClear();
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
    expect(buttons()).toEqual(["Reproducir el tramo", "Inicio 0:00.0", "Fin 1:15.0", "Marcar inicio I", "Marcar fin O", "Guardar tramo"]);
    expect(host.textContent).not.toContain("GIF");
  });

  it("shows a button next to Guardar tramo when the option is on", async () => {
    opts.gif = true;
    await render();
    expect(buttons()).toEqual(["Reproducir el tramo", "Inicio 0:00.0", "Fin 1:15.0", "Marcar inicio I", "Marcar fin O", "Copiar como GIF", "Guardar tramo"]);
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
  const press = (target: EventTarget, key: string) =>
    act(async () => void target.dispatchEvent(new KeyboardEvent("keydown", { key, bubbles: true, cancelable: true })));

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
