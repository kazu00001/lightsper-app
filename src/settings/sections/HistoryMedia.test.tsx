// Historial › Capturas y videos: the search box of "Buscar dentro de las
// capturas" is there only with the option on.

import { act } from "react";
import { createRoot, type Root } from "react-dom/client";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

const hook = vi.hoisted(() => ({ useSectionSave: vi.fn(), errorText: (e: unknown) => String(e) }));
vi.mock("../useSectionSave", () => hook);
vi.mock("../../shared/api", () => ({ dictation: {}, media: {}, app: {} }));
vi.mock("../../shared/rpc", () => ({ on: () => () => {} }));
vi.mock("../PendingVideos", () => ({ PendingVideos: () => null }));
vi.mock("../parts", async (actual) => ({
  ...(await actual<typeof import("../parts")>()),
  SectionHeader: () => null,
  MediaGrid: (p: { query?: string }) => <div data-testid="grid" data-query={p.query ?? ""} />,
}));

const BOX = 'input[aria-label="Buscar en capturas y videos"]';
let root: Root;
let host: HTMLDivElement;

beforeEach(() => {
  (globalThis as unknown as { IS_REACT_ACT_ENVIRONMENT: boolean }).IS_REACT_ACT_ENVIRONMENT = true;
  vi.useFakeTimers();
  host = document.createElement("div");
  document.body.appendChild(host);
  root = createRoot(host);
});
afterEach(() => {
  act(() => root.unmount());
  host.remove();
  vi.useRealTimers();
});

async function openMediaTab(searchText: boolean) {
  const settings = { transcription: { transcriptRetention: "48h" }, capture: { searchText } };
  hook.useSectionSave.mockReturnValue({ settings, state: "saved", error: null, save: vi.fn(), track: vi.fn() });
  const { HistorySection } = await import("./History");
  await act(async () => root.render(<HistorySection />));
  const tab = Array.from(host.querySelectorAll("button")).find((b) => b.textContent === "Capturas y videos")!;
  await act(async () => tab.click());
}
const grid = () => host.querySelector<HTMLElement>('[data-testid="grid"]')!;

async function type(value: string) {
  const input = host.querySelector<HTMLInputElement>(BOX)!;
  const setter = Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, "value")!.set!;
  await act(async () => {
    setter.call(input, value);
    input.dispatchEvent(new Event("input", { bubbles: true }));
  });
}

describe("Historial › Capturas y videos", () => {
  it("has no search box while the option is off", async () => {
    await openMediaTab(false);
    expect(host.querySelector(BOX)).toBeNull();
    expect(grid().dataset.query).toBe("");
  });

  it("searches what is typed, after a short wait", async () => {
    await openMediaTab(true);
    expect(host.querySelector(BOX)).not.toBeNull();
    await type("  factura ");
    expect(grid().dataset.query).toBe("");
    await act(async () => vi.advanceTimersByTime(250));
    expect(grid().dataset.query).toBe("factura");
  });

  it("clears the search with its button", async () => {
    await openMediaTab(true);
    await type("factura");
    await act(async () => vi.advanceTimersByTime(250));
    const clear = host.querySelector<HTMLButtonElement>('button[aria-label="Limpiar búsqueda"]')!;
    await act(async () => clear.click());
    // At once, without the wait of the typing.
    expect(grid().dataset.query).toBe("");
    expect(host.querySelector<HTMLInputElement>(BOX)!.value).toBe("");
  });
});
