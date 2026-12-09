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
});
