// Tu espacio › Transcribir un archivo: drop an audio or a video in the box
// (or pick one) and get its text, inside Settings.

import { act } from "react";
import { createRoot, type Root } from "react-dom/client";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

type Drop = { payload: { type: string; paths?: string[] } };
const web = vi.hoisted(() => ({ handler: null as null | ((e: Drop) => void) }));
const api = vi.hoisted(() => ({ dictation: { transcribeFile: vi.fn(), copyText: vi.fn(() => Promise.resolve(true)) } }));
vi.mock("@tauri-apps/api/webview", () => ({
  getCurrentWebview: () => ({
    onDragDropEvent: (cb: (e: Drop) => void) => {
      web.handler = cb;
      return Promise.resolve(() => (web.handler = null));
    },
  }),
}));
vi.mock("@tauri-apps/plugin-dialog", () => ({ open: vi.fn() }));
vi.mock("../../shared/api", () => api);
vi.mock("../parts", () => ({ SectionHeader: () => null }));
vi.mock("../ShortcutChip", () => ({ SectionLink: ({ children }: { children: unknown }) => <a>{children as never}</a> }));

let root: Root;
let host: HTMLDivElement;
beforeEach(() => {
  (globalThis as unknown as { IS_REACT_ACT_ENVIRONMENT: boolean }).IS_REACT_ACT_ENVIRONMENT = true;
  api.dictation.transcribeFile.mockReset();
  host = document.createElement("div");
  document.body.appendChild(host);
  root = createRoot(host);
});
afterEach(() => {
  act(() => root.unmount());
  host.remove();
});

async function show() {
  const { TranscribeFileSection } = await import("./TranscribeFile");
  await act(async () => root.render(<TranscribeFileSection />));
}
const drop = (type: string, paths?: string[]) => act(async () => web.handler?.({ payload: { type, paths } }));

describe("Transcribir un archivo", () => {
  it("offers a drop box and a picker", async () => {
    await show();
    expect(host.textContent).toContain("Arrastrá un audio o un video acá");
    expect([...host.querySelectorAll("button")].some((b) => b.textContent === "Elegir archivo")).toBe(true);
  });

  it("lights the box while a file is over it", async () => {
    await show();
    await drop("over");
    expect(host.querySelector(".tf-drop")?.classList.contains("is-hover")).toBe(true);
    await drop("leave");
    expect(host.querySelector(".tf-drop")?.classList.contains("is-hover")).toBe(false);
  });

  it("transcribes a dropped file and shows its text, saved in the history", async () => {
    let finish: (v: { text: string; historyId: string }) => void = () => {};
    api.dictation.transcribeFile.mockReturnValue(new Promise((r) => (finish = r)));
    await show();
    await drop("drop", ["C:\\Users\\a\\Música\\reunión.mp3"]);
    expect(api.dictation.transcribeFile).toHaveBeenCalledWith("C:\\Users\\a\\Música\\reunión.mp3");
    expect(host.textContent).toContain("Transcribiendo «reunión.mp3»");
    await act(async () => finish({ text: "Hola a todos", historyId: "h1" }));
    expect(host.querySelector<HTMLTextAreaElement>("textarea")?.value).toBe("Hola a todos");
    expect(host.textContent).toContain("Quedó guardado en el Historial");
  });

  it("says which files work when the dropped one is not audio or video", async () => {
    await show();
    await drop("drop", ["C:\\doc.pdf"]);
    expect(api.dictation.transcribeFile).not.toHaveBeenCalled();
    expect(host.querySelector('[role="alert"]')?.textContent).toContain("mp3, wav, m4a, mp4 o mov");
  });

  it("says why when it cannot transcribe", async () => {
    api.dictation.transcribeFile.mockRejectedValue({ message: "No hay conexión." });
    await show();
    await drop("drop", ["C:\\a.wav"]);
    expect(host.querySelector('[role="alert"]')?.textContent).toBe("No hay conexión.");
  });
});
