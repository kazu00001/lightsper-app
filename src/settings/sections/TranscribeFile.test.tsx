// Tu espacio › Transcribir un archivo: drop an audio or a video in the box
// (or pick one) and get its text, inside Settings.

import { act } from "react";
import { createRoot, type Root } from "react-dom/client";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

type Drop = { payload: { type: string; paths?: string[] } };
const web = vi.hoisted(() => ({ handler: null as null | ((e: Drop) => void) }));
const api = vi.hoisted(() => ({
  dictation: { transcribeFile: vi.fn(), recentFiles: vi.fn(), historyUpdate: vi.fn(), copyText: vi.fn(() => Promise.resolve(true)) },
  app: { toast: vi.fn(() => Promise.resolve(true)) },
}));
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
vi.mock("../parts", () => ({ SectionHeader: ({ aside }: { aside?: unknown }) => <header>{aside as never}</header> }));
vi.mock("../ShortcutChip", () => ({ SectionLink: ({ children }: { children: unknown }) => <a>{children as never}</a> }));

let root: Root;
let host: HTMLDivElement;
beforeEach(() => {
  (globalThis as unknown as { IS_REACT_ACT_ENVIRONMENT: boolean }).IS_REACT_ACT_ENVIRONMENT = true;
  api.dictation.transcribeFile.mockReset();
  api.dictation.recentFiles.mockReset().mockResolvedValue([]);
  api.dictation.historyUpdate.mockReset().mockResolvedValue(true);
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

const NOW = Date.now();
const file = (id: string, sourceName: string, durationMs: number, text: string, createdAt = NOW) => ({
  id,
  text,
  createdAt,
  durationMs,
  engine: "groq",
  sessionId: null,
  sourceName,
});
const tape = () => host.querySelector<HTMLElement>(".tf-tape")!;
const rows = () => [...host.querySelectorAll(".tf-row")].map((r) => r.textContent);

describe("Transcribir un archivo", () => {
  it("puts the picker on the title line and the drop label on the tape", async () => {
    await show();
    const pick = [...host.querySelectorAll("header button")].find((b) => b.textContent === "Elegir archivo");
    expect(pick).toBeTruthy();
    expect(tape().textContent).toContain("Soltá un audio o un video");
    expect(host.querySelector(".tf-drop")).toBeNull();
  });

  it("lights the tape while a file is over it", async () => {
    await show();
    await drop("over");
    expect(tape().dataset.state).toBe("drag");
    expect(tape().textContent).toContain("Soltalo para transcribir");
    await drop("leave");
    expect(tape().dataset.state).toBe("idle");
  });

  it("lists the last files with their day and length, and says what goes there when none", async () => {
    await show();
    expect(host.textContent).toContain("Acá aparecen los archivos que transcribas");
    api.dictation.recentFiles.mockResolvedValue([file("a", "entrevista.m4a", 61_000, "hola"), file("b", "clase.mov", 3_700_000, "chau")]);
    act(() => root.unmount());
    root = createRoot(host);
    await show();
    expect(rows()).toEqual(["entrevista.m4aHoy · 1:01", "clase.movHoy · 1:01:40"]);
  });

  it("shows the new file in the list while it works, then turns the panel into its text", async () => {
    let finish: (v: { text: string; historyId: string; durationMs: number; name: string }) => void = () => {};
    api.dictation.transcribeFile.mockReturnValue(new Promise((r) => (finish = r)));
    await show();
    await drop("drop", ["C:\\Users\\a\\Música\\reunión.mp3"]);
    expect(api.dictation.transcribeFile).toHaveBeenCalledWith("C:\\Users\\a\\Música\\reunión.mp3");
    expect(tape().dataset.state).toBe("work");
    expect(rows()[0]).toBe("reunión.mp3Transcribiendo…");
    api.dictation.recentFiles.mockResolvedValue([file("h1", "reunión.mp3", 90_000, "Hola a todos")]);
    await act(async () => finish({ text: "Hola a todos", historyId: "h1", durationMs: 90_000, name: "reunión.mp3" }));
    expect(tape().dataset.state).toBe("done");
    expect(host.textContent).toContain("Texto de reunión.mp3");
    expect(host.querySelector<HTMLTextAreaElement>("textarea")?.value).toBe("Hola a todos");
    expect(host.textContent).toContain("Quedó guardado en el Historial");
    const copy = [...host.querySelectorAll("button")].find((b) => b.textContent === "Copiar texto")!;
    await act(async () => copy.click());
    expect(api.dictation.copyText).toHaveBeenCalledWith("Hola a todos");
    const back = [...host.querySelectorAll("button")].find((b) => b.textContent?.includes("Últimos archivos"))!;
    await act(async () => back.click());
    expect(rows()).toEqual(["reunión.mp3Hoy · 1:30"]);
  });

  it("names a file saved without a name instead of leaving its row blank", async () => {
    api.dictation.recentFiles.mockResolvedValue([file("a", "", 0, "hola")]);
    await show();
    expect(rows()).toEqual(["ArchivoHoy"]);
  });

  it("opens the text of an earlier file from the list", async () => {
    api.dictation.recentFiles.mockResolvedValue([file("a", "entrevista.m4a", 61_000, "Lo que se dijo")]);
    await show();
    await act(async () => host.querySelector<HTMLButtonElement>(".tf-row")!.click());
    expect(host.textContent).toContain("Texto de entrevista.m4a");
    expect(host.querySelector<HTMLTextAreaElement>("textarea")?.value).toBe("Lo que se dijo");
  });

  it("says which files work when the dropped one is not audio or video", async () => {
    await show();
    await drop("drop", ["C:\\doc.pdf"]);
    expect(api.dictation.transcribeFile).not.toHaveBeenCalled();
    expect(host.querySelector('[role="alert"]')?.textContent).toContain("mp3, wav, m4a, mp4 o mov");
  });

  it("says why when it cannot transcribe, and goes back to waiting for a file", async () => {
    api.dictation.transcribeFile.mockRejectedValue({ message: "No hay conexión." });
    await show();
    await drop("drop", ["C:\\a.wav"]);
    expect(host.querySelector('[role="alert"]')?.textContent).toBe("No hay conexión.");
    expect(tape().dataset.state).toBe("idle");
    expect(rows()).toEqual([]);
  });
});

/** Another section, then back: the page is keyed, so this one unmounts. */
async function leaveAndReturn() {
  await act(async () => root.render(<></>));
  await show();
}
async function edit(value: string) {
  const ta = host.querySelector("textarea")!;
  const setter = Object.getOwnPropertyDescriptor(HTMLTextAreaElement.prototype, "value")!.set!;
  await act(async () => {
    ta.focus();
    setter.call(ta, value);
    ta.dispatchEvent(new Event("input", { bubbles: true }));
  });
  return ta;
}

describe("Transcribir un archivo, leaving the section", () => {
  it("keeps a running transcription, refuses a second one, and shows the result on return", async () => {
    let finish: (v: unknown) => void = () => {};
    api.dictation.transcribeFile.mockReturnValue(new Promise((r) => (finish = r)));
    await show();
    await drop("drop", ["C:\\a.wav"]);
    await leaveAndReturn();
    expect(tape().dataset.state).toBe("work");
    await drop("drop", ["C:\\a.wav"]);
    expect(api.dictation.transcribeFile).toHaveBeenCalledTimes(1);
    await act(async () => root.render(<></>));
    await act(async () => finish({ text: "Lo dicho", historyId: "h1", durationMs: 1000, name: "a.wav" }));
    await show();
    expect(host.querySelector<HTMLTextAreaElement>("textarea")?.value).toBe("Lo dicho");
  });

  it("tells a failure that happened while away", async () => {
    let fail: (e: unknown) => void = () => {};
    api.dictation.transcribeFile.mockReturnValue(new Promise((_r, j) => (fail = j)));
    await show();
    await drop("drop", ["C:\\a.wav"]);
    await act(async () => root.render(<></>));
    await act(async () => fail({ message: "No hay conexión." }));
    await show();
    expect(host.querySelector('[role="alert"]')?.textContent).toBe("No hay conexión.");
  });

  it("saves the edited text on leaving the box, once, and keeps it in the list", async () => {
    api.dictation.recentFiles.mockResolvedValue([file("a", "x.m4a", 1000, "antes")]);
    await show();
    await act(async () => host.querySelector<HTMLButtonElement>(".tf-row")!.click());
    const ta = await edit("después");
    expect(api.dictation.historyUpdate).not.toHaveBeenCalled();
    await act(async () => ta.blur());
    const back = [...host.querySelectorAll("button")].find((b) => b.textContent?.includes("Últimos archivos"))!;
    await act(async () => back.click());
    expect(api.dictation.historyUpdate.mock.calls).toEqual([["a", "después"]]);
    await act(async () => host.querySelector<HTMLButtonElement>(".tf-row")!.click());
    expect(host.querySelector<HTMLTextAreaElement>("textarea")?.value).toBe("después");
  });

  it("saves the edited text on a section change", async () => {
    api.dictation.recentFiles.mockResolvedValue([file("a", "x.m4a", 1000, "antes")]);
    await show();
    await act(async () => host.querySelector<HTMLButtonElement>(".tf-row")!.click());
    await edit("después");
    await act(async () => root.render(<></>));
    expect(api.dictation.historyUpdate.mock.calls).toEqual([["a", "después"]]);
  });
});
