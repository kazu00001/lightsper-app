// The toast page reports ready (Rust then sends queued toasts) only once its
// listener exists and its face is loaded, so the first toast never swaps font.

import { act } from "react";
import { createRoot, type Root } from "react-dom/client";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

const handlers = new Map<string, (e: { payload: unknown }) => void>();
vi.mock("@tauri-apps/api/event", () => ({
  listen: (event: string, cb: (e: { payload: unknown }) => void) => {
    handlers.set(event, cb);
    return Promise.resolve(() => handlers.delete(event));
  },
}));

const api = vi.hoisted(() => ({ app: { windowReady: vi.fn(() => Promise.resolve(true)) } }));
vi.mock("../shared/api", () => api);

(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;

let host: HTMLDivElement;
let root: Root;
let resolveFace: () => void;
const load = vi.fn(() => new Promise<void>((r) => (resolveFace = r)));

beforeEach(() => {
  handlers.clear();
  api.app.windowReady.mockClear();
  Object.defineProperty(document, "fonts", { configurable: true, value: { ready: Promise.resolve(), load } });
  host = document.createElement("div");
  document.body.appendChild(host);
  root = createRoot(host);
});
afterEach(() => {
  act(() => root.unmount());
  host.remove();
  Reflect.deleteProperty(document, "fonts");
});

describe("toast page", () => {
  it("reports ready only after the toast face has loaded", async () => {
    const { Toast } = await import("./Toast");
    await act(async () => root.render(<Toast />));
    expect(load).toHaveBeenCalledWith('600 14.5px "Schibsted Grotesk Variable"');
    expect(api.app.windowReady).not.toHaveBeenCalled();
    await act(async () => resolveFace());
    expect(api.app.windowReady).toHaveBeenCalledTimes(1);
  });

  it("shows the whole message, with no tooltip", async () => {
    const { Toast } = await import("./Toast");
    await act(async () => root.render(<Toast />));
    const text = "Un atajo no se activó porque otra aplicación ya lo usa. Cambialo en Configuración.";
    await act(async () => handlers.get("toast:show")!({ payload: { id: 1, text, kind: "error", durationMs: 3200 } }));
    const span = host.querySelector(".toast__text")!;
    expect(span.textContent).toBe(text);
    expect(span.hasAttribute("title")).toBe(false);
  });

  // An error is told apart at a glance by a mark, not only by its edge.
  it("marks an error, and only an error", async () => {
    const { Toast } = await import("./Toast");
    await act(async () => root.render(<Toast />));
    const show = (payload: unknown) => act(async () => handlers.get("toast:show")!({ payload }));
    await show({ id: 1, text: "No se pudo abrir la carpeta.", kind: "error", durationMs: 3200 });
    const mark = host.querySelector(".toast__mark");
    expect(mark).not.toBeNull();
    expect(mark!.getAttribute("aria-hidden")).toBe("true");
    await show({ id: 2, text: "Copiado", kind: "success", durationMs: 1200 });
    expect(host.querySelector(".toast__mark")).toBeNull();
  });

  // S9: the delayed capture counts down in one pill (one id, the text changes
  // each second), then clears it at once so it is gone before the capture.
  it("updates a countdown in place and clears it at once at the end", async () => {
    const { Toast } = await import("./Toast");
    await act(async () => root.render(<Toast />));
    const show = (payload: unknown) => act(async () => handlers.get("toast:show")!({ payload }));
    await show({ id: 7, text: "Captura en 2…", kind: "info", durationMs: 1600 });
    const pill = host.querySelector(".toast")!;
    await show({ id: 7, text: "Captura en 1…", kind: "info", durationMs: 1600 });
    expect(host.querySelector(".toast")).toBe(pill);
    expect(pill.textContent).toBe("Captura en 1…");
    await show({ id: 7, text: "", kind: "info", durationMs: 0 });
    expect(host.querySelector(".toast")).toBeNull();
  });

  // A live region mounted together with its first text is often not read, so
  // the next countdown's first step would be silent.
  it("keeps the live region mounted between toasts", async () => {
    const { Toast } = await import("./Toast");
    await act(async () => root.render(<Toast />));
    const stage = host.querySelector(".toast-stage")!;
    expect(stage.getAttribute("aria-live")).toBe("polite");
    expect(stage.textContent).toBe("");
    const show = (payload: unknown) => act(async () => handlers.get("toast:show")!({ payload }));
    await show({ id: 3, text: "Captura en 3…", kind: "info", durationMs: 1600 });
    expect(host.querySelector(".toast-stage")).toBe(stage);
    await show({ id: 3, text: "", kind: "info", durationMs: 0 });
    expect(host.querySelector(".toast-stage")).toBe(stage);
    await show({ id: 4, text: "Error", kind: "error", durationMs: 1600 });
    expect(stage.getAttribute("aria-live")).toBe("assertive");
  });

  // A screen reader takes a message's politeness from its nearest live region.
  // The pill must not open one of its own (role="status" is polite), or an
  // error would wait behind current speech instead of interrupting it.
  it("announces an error assertively and other notices politely", async () => {
    const { Toast } = await import("./Toast");
    await act(async () => root.render(<Toast />));
    const stage = host.querySelector(".toast-stage")!;
    const show = (payload: unknown) => act(async () => handlers.get("toast:show")!({ payload }));
    const nearestLiveRegion = () =>
      host.querySelector(".toast__text")!.closest('[aria-live], [role="status"], [role="alert"], [role="log"], [role="timer"], [role="marquee"]');
    await show({ id: 5, text: "No se pudo guardar la configuración.", kind: "error", durationMs: 3200 });
    expect(nearestLiveRegion()).toBe(stage);
    expect(stage.getAttribute("aria-live")).toBe("assertive");
    await show({ id: 6, text: "Copiado", kind: "success", durationMs: 1200 });
    expect(nearestLiveRegion()).toBe(stage);
    expect(stage.getAttribute("aria-live")).toBe("polite");
  });

  // A notice that replaces another must not restart the entrance: the pill
  // stays and only its words change.
  it("swaps the words inside the pill already on screen", async () => {
    const { Toast } = await import("./Toast");
    await act(async () => root.render(<Toast />));
    const show = (payload: unknown) => act(async () => handlers.get("toast:show")!({ payload }));
    await show({ id: 8, text: "Copiado", kind: "success", durationMs: 1600 });
    const pill = host.querySelector(".toast")!;
    const words = host.querySelector(".toast__text")!;
    await show({ id: 9, text: "Copiado", kind: "success", durationMs: 1600 });
    expect(host.querySelector(".toast")).toBe(pill);
    // A new node for the words, so the same text twice is still announced.
    expect(host.querySelector(".toast__text")).not.toBe(words);
  });

  // Interrupting the exit turns the same pill back from where it is.
  it("brings a leaving pill back instead of building another", async () => {
    const { Toast } = await import("./Toast");
    await act(async () => root.render(<Toast />));
    const show = (payload: unknown) => act(async () => handlers.get("toast:show")!({ payload }));
    vi.useFakeTimers();
    try {
      await show({ id: 10, text: "Copiado", kind: "success", durationMs: 1600 });
      const pill = host.querySelector(".toast")!;
      await act(async () => vi.advanceTimersByTime(1600));
      expect(pill.classList.contains("is-leaving")).toBe(true);
      await show({ id: 11, text: "Elemento fijado", kind: "success", durationMs: 1600 });
      expect(host.querySelector(".toast")).toBe(pill);
      expect(pill.classList.contains("is-leaving")).toBe(false);
    } finally {
      vi.useRealTimers();
    }
  });
});
