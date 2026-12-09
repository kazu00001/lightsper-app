// The shelf window: item tiles and the footer error.

import { act } from "react";
import { createRoot, type Root } from "react-dom/client";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

vi.mock("@tauri-apps/api/webview", () => ({
  getCurrentWebview: () => ({ onDragDropEvent: () => Promise.resolve(() => {}) }),
}));

vi.mock("../shared/rpc", () => ({
  on: () => () => {},
  call: () => Promise.resolve(true),
  ctUrl: (path: string) => `ct://localhost/${path}`,
}));

const state = vi.hoisted(() => ({ items: [] as unknown[], listError: null as Error | null }));

vi.mock("../shared/api", () => ({
  app: { hideWindow: () => Promise.resolve(true) },
  clipboard: {
    shelfList: () => (state.listError ? Promise.reject(state.listError) : Promise.resolve(state.items)),
  },
}));

let root: Root;
let host: HTMLDivElement;

async function mount() {
  const { Shelf } = await import("./Shelf");
  host = document.createElement("div");
  document.body.appendChild(host);
  root = createRoot(host);
  await act(async () => root.render(<Shelf />));
}

beforeEach(() => {
  state.items = [];
  state.listError = null;
  (globalThis as unknown as { IS_REACT_ACT_ENVIRONMENT: boolean }).IS_REACT_ACT_ENVIRONMENT = true;
});

afterEach(() => {
  act(() => root.unmount());
  host.remove();
});

describe("Shelf footer error", () => {
  it("keeps the whole message available as a tooltip", async () => {
    const msg = "El archivo ya no existe. Quitalo del estante.";
    state.listError = new Error(msg);
    await mount();
    const err = host.querySelector<HTMLElement>(".sh-error")!;
    expect(err.textContent).toBe(msg);
    expect(err.getAttribute("title")).toBe(msg);
  });
});
