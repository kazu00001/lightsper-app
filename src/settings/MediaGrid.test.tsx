// The captures and videos grid: what it asks for and what it says when a
// search finds nothing.

import { act } from "react";
import { createRoot, type Root } from "react-dom/client";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

const api = vi.hoisted(() => ({
  app: {},
  dictation: {},
  media: { list: vi.fn(), copy: vi.fn(), open: vi.fn(), reveal: vi.fn(), remove: vi.fn() },
}));
vi.mock("../shared/api", () => api);
vi.mock("../shared/rpc", () => ({ on: () => () => {} }));

let root: Root;
let host: HTMLDivElement;

beforeEach(() => {
  (globalThis as unknown as { IS_REACT_ACT_ENVIRONMENT: boolean }).IS_REACT_ACT_ENVIRONMENT = true;
  host = document.createElement("div");
  document.body.appendChild(host);
  root = createRoot(host);
  api.media.list.mockReset();
  api.media.list.mockResolvedValue([]);
});
afterEach(() => {
  act(() => root.unmount());
  host.remove();
});

async function render(props: { query?: string; onClearQuery?: () => void } = {}) {
  const { MediaGrid } = await import("./parts");
  await act(async () => root.render(<MediaGrid pageSize={24} pageable {...props} />));
}

describe("MediaGrid", () => {
  it("asks for the latest items when nothing is searched", async () => {
    await render();
    expect(api.media.list).toHaveBeenCalledWith(24, 0, "");
    expect(host.textContent).toContain("Todavía no hay capturas ni videos");
  });

  it("asks only for the items that hold the searched text", async () => {
    await render({ query: "factura" });
    expect(api.media.list).toHaveBeenCalledWith(24, 0, "factura");
  });

  it("says that nothing matches, and offers to clear the search", async () => {
    const clear = vi.fn();
    await render({ query: "factura", onClearQuery: clear });
    expect(host.textContent).toContain("Nada coincide con «factura»");
    expect(host.textContent).not.toContain("Todavía no hay capturas ni videos");
    const button = Array.from(host.querySelectorAll("button")).find((b) => b.textContent === "Limpiar búsqueda")!;
    await act(async () => button.click());
    expect(clear).toHaveBeenCalledTimes(1);
  });

  it("ignores a slow earlier search that arrives after a newer one", async () => {
    let first!: (v: unknown[]) => void;
    api.media.list.mockReset();
    api.media.list.mockImplementationOnce(() => new Promise((r) => (first = r))).mockResolvedValue([]);
    await render({ query: "a" });
    await render({ query: "b" });
    await act(async () => first([{ id: "x", kind: "image", path: "p", thumb: "", createdAt: 1, width: 1, height: 1, durationMs: 0, hasAudio: false, missing: false }]));
    expect(host.textContent).toContain("Nada coincide con «b»");
  });

  it("asks again when the searched text changes", async () => {
    await render({ query: "factura" });
    await render({ query: "recibo" });
    expect(api.media.list).toHaveBeenLastCalledWith(24, 0, "recibo");
  });
});
