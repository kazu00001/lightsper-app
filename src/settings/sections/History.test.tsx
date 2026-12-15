// Closing the transcript editor keeps what was typed.

import { act } from "react";
import { createRoot, type Root } from "react-dom/client";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

const api = vi.hoisted(() => ({
  dictation: {
    historyUpdate: vi.fn(() => Promise.resolve(true)),
    historyDelete: vi.fn(() => Promise.resolve(true)),
    history: vi.fn(() =>
      Promise.resolve({
        total: 3,
        items: ["a", "b", "c"].map((id) => ({ id, text: "texto " + id, createdAt: 0, durationMs: 1000, engine: "groq", sessionId: null, sourceName: null })),
      }),
    ),
  },
  app: { toast: vi.fn(() => Promise.resolve(true)) },
  media: {},
}));
const hook = vi.hoisted(() => ({ useSectionSave: vi.fn(), errorText: (_e: unknown, m: string) => m }));
vi.mock("../useSectionSave", () => hook);
vi.mock("../../shared/rpc", () => ({ on: () => () => {} }));
vi.mock("../PendingVideos", () => ({ PendingVideos: () => null }));
vi.mock("../parts", async (actual) => ({ ...(await actual<typeof import("../parts")>()), SectionHeader: () => null }));
vi.mock("../../shared/api", () => api);

let root: Root;
let host: HTMLDivElement;
const item = { id: "t1", text: "hola", createdAt: 0, durationMs: 1000, engine: "groq", sessionId: null, sourceName: null };

beforeEach(() => {
  (globalThis as unknown as { IS_REACT_ACT_ENVIRONMENT: boolean }).IS_REACT_ACT_ENVIRONMENT = true;
  api.dictation.historyUpdate.mockClear();
  api.app.toast.mockClear();
  host = document.createElement("div");
  document.body.appendChild(host);
  root = createRoot(host);
});

afterEach(() => {
  act(() => root.unmount());
  host.remove();
});

async function type(value: string) {
  const ta = host.querySelector("textarea")!;
  const setter = Object.getOwnPropertyDescriptor(HTMLTextAreaElement.prototype, "value")!.set!;
  await act(async () => {
    setter.call(ta, value);
    ta.dispatchEvent(new Event("input", { bubbles: true }));
  });
}

describe("TranscriptEditor", () => {
  it("saves unsaved text when it closes", async () => {
    const { TranscriptEditor } = await import("./History");
    const onSaved = vi.fn();
    const track = <T,>(p: Promise<T>) => p as Promise<T | undefined>;
    await act(async () => root.render(<TranscriptEditor item={item} track={track} onClose={() => {}} onSaved={onSaved} onDeleted={() => {}} />));
    await type("hola mundo");
    await act(async () => root.render(<></>));
    expect(api.dictation.historyUpdate).toHaveBeenCalledWith("t1", "hola mundo");
    expect(onSaved).toHaveBeenCalledWith("hola mundo");
  });

  it("saves nothing when the text did not change", async () => {
    const { TranscriptEditor } = await import("./History");
    const track = <T,>(p: Promise<T>) => p as Promise<T | undefined>;
    await act(async () => root.render(<TranscriptEditor item={item} track={track} onClose={() => {}} onSaved={() => {}} onDeleted={() => {}} />));
    await act(async () => root.render(<></>));
    expect(api.dictation.historyUpdate).not.toHaveBeenCalled();
  });

  it("says so when the text kept on close could not be saved", async () => {
    const { TranscriptEditor } = await import("./History");
    const track = <T,>(p: Promise<T>) => p.catch(() => undefined) as Promise<T | undefined>;
    api.dictation.historyUpdate.mockImplementationOnce(() => Promise.reject(new Error("disk")));
    await act(async () => root.render(<TranscriptEditor item={item} track={track} onClose={() => {}} onSaved={() => {}} onDeleted={() => {}} />));
    await type("hola mundo");
    await act(async () => root.render(<></>));
    await act(async () => new Promise((r) => setTimeout(r, 0)));
    expect(api.app.toast).toHaveBeenCalledWith("No se pudieron guardar los cambios de la transcripción.", "error");
  });
});

describe("Historial › Transcripciones", () => {
  it("puts focus on the next transcript after one is deleted", async () => {
    const settings = { transcription: { transcriptRetention: "48h" }, capture: { searchText: false } };
    const track = <T,>(p: Promise<T>) => p as Promise<T | undefined>;
    hook.useSectionSave.mockReturnValue({ settings, state: "saved", error: null, save: vi.fn(), track });
    const { HistorySection } = await import("./History");
    await act(async () => root.render(<HistorySection />));
    await act(async () => new Promise((r) => setTimeout(r, 10)));
    const row = host.querySelector<HTMLButtonElement>(".transcript-row[data-id='b']")!;
    await act(async () => row.click());
    const del = () => [...host.querySelectorAll<HTMLButtonElement>(".transcript-editor button")].find((b) => b.textContent === "Borrar" || b.textContent === "¿Borrar la transcripción?")!;
    await act(async () => del().click());
    await act(async () => del().click());
    expect(host.querySelector(".transcript-row[data-id='b']")).toBeNull();
    expect((document.activeElement as HTMLElement | null)?.dataset.id).toBe("c");
  });
});

describe("Historial › Transcripciones, a long history", () => {
  it("groups the transcripts by day and loads the next ones when you reach the end", async () => {
    let seen: ((e: { isIntersecting: boolean }[]) => void) | null = null;
    const IO = vi.fn(function (this: unknown, cb: (e: { isIntersecting: boolean }[]) => void) {
      seen = cb;
      return { observe: vi.fn(), disconnect: vi.fn() };
    });
    vi.stubGlobal("IntersectionObserver", IO);
    const now = Date.now();
    const page = (from: number, n: number) =>
      Array.from({ length: n }, (_, i) => ({ id: `t${from + i}`, text: `texto ${from + i}`, createdAt: now - (from + i) * 3_600_000, durationMs: 1000, engine: "groq", sessionId: null, sourceName: null }));
    api.dictation.history.mockImplementation(((_q: string, offset: number) => Promise.resolve({ total: 80, items: page(offset, offset === 0 ? 50 : 30) })) as never);
    const settings = { transcription: { transcriptRetention: "forever" }, capture: { searchText: false } };
    const track = <T,>(p: Promise<T>) => p as Promise<T | undefined>;
    hook.useSectionSave.mockReturnValue({ settings, state: "saved", error: null, save: vi.fn(), track });
    const { HistorySection } = await import("./History");
    await act(async () => root.render(<HistorySection />));
    await act(async () => new Promise((r) => setTimeout(r, 10)));

    expect(host.querySelector(".day-head")?.textContent).toBe("Hoy");
    expect(host.querySelectorAll(".transcript-row")).toHaveLength(50);
    expect([...host.querySelectorAll("button")].some((b) => b.textContent?.startsWith("Cargar"))).toBe(false);

    await act(async () => seen?.([{ isIntersecting: true }]));
    await act(async () => new Promise((r) => setTimeout(r, 10)));
    expect(api.dictation.history).toHaveBeenLastCalledWith("", 50, 50);
    expect(host.querySelectorAll(".transcript-row")).toHaveLength(80);
    expect(host.textContent).toContain("No hay más transcripciones");
    vi.unstubAllGlobals();
  });
});
