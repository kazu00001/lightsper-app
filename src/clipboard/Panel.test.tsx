// The clipboard panel keeps keyboard focus in its search field: pressing the
// header and incognito buttons must not take it away.

import { act } from "react";
import { createRoot, type Root } from "react-dom/client";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import type { ClipRow } from "./types";

vi.mock("@tauri-apps/api/webviewWindow", () => ({
  getCurrentWebviewWindow: () => ({ listen: () => Promise.resolve(() => {}) }),
}));

vi.mock("../shared/rpc", () => ({
  on: () => () => {},
  call: () => Promise.resolve(true),
}));

const state = vi.hoisted(() => ({ incognito: false, items: [] as unknown[], listError: null as Error | null }));

vi.mock("../shared/api", () => ({
  app: { openSettings: () => Promise.resolve(true) },
  clipboard: {
    list: () => (state.listError ? Promise.reject(state.listError) : Promise.resolve({ items: state.items, total: state.items.length })),
    shelfOpen: () => Promise.resolve(true),
    hidePanel: () => Promise.resolve(true),
  },
}));

vi.mock("../shared/bootstrap", () => ({
  useSettings: () => [{ clipboard: { incognito: state.incognito, panelColor: null } }, () => Promise.resolve()],
}));

function row(p: Partial<ClipRow>): ClipRow {
  return {
    id: "1",
    kind: "text",
    text: "hola",
    paths: [],
    thumbUrl: null,
    createdAt: 0,
    lastUsedAt: 0,
    pinned: false,
    sourceApp: null,
    sizeBytes: 0,
    width: null,
    height: null,
    transcript: null,
    textKind: "plain",
    truncated: false,
    sourceTitle: null,
    ...p,
  };
}

let root: Root;
let host: HTMLDivElement;

async function mount() {
  const { Panel } = await import("./Panel");
  host = document.createElement("div");
  document.body.appendChild(host);
  root = createRoot(host);
  await act(async () => root.render(<Panel />));
}

/** Presses the mouse on `el`; true when the browser's focus move was cancelled. */
function mouseDownKeepsFocus(el: Element): boolean {
  const ev = new MouseEvent("mousedown", { bubbles: true, cancelable: true });
  el.dispatchEvent(ev);
  return ev.defaultPrevented;
}

beforeEach(() => {
  state.incognito = false;
  state.items = [];
  state.listError = null;
  (globalThis as unknown as { IS_REACT_ACT_ENVIRONMENT: boolean }).IS_REACT_ACT_ENVIRONMENT = true;
  globalThis.ResizeObserver = class {
    observe() {}
    disconnect() {}
  } as unknown as typeof ResizeObserver;
});

afterEach(() => {
  act(() => root.unmount());
  host.remove();
});

describe("Panel focus", () => {
  it("the search clear button keeps focus in the search field and still clears it", async () => {
    await mount();
    const input = host.querySelector<HTMLInputElement>(".cb-search input")!;
    const setValue = Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, "value")!.set!;
    act(() => {
      setValue.call(input, "hola");
      input.dispatchEvent(new Event("input", { bubbles: true }));
    });
    const clear = host.querySelector<HTMLButtonElement>(".cb-search__clear")!;
    expect(clear).not.toBeNull();
    expect(mouseDownKeepsFocus(clear)).toBe(true);
    act(() => clear.click());
    expect(input.value).toBe("");
    expect(host.querySelector(".cb-search__clear")).toBeNull();
  });

  it("the incognito banner's Desactivar keeps focus in the search field", async () => {
    state.incognito = true;
    state.items = [row({})];
    await mount();
    const off = host.querySelector<HTMLButtonElement>(".cb-banner button")!;
    expect(off.textContent).toContain("Desactivar");
    expect(mouseDownKeepsFocus(off)).toBe(true);
  });

  it("the empty incognito state's Desactivar keeps focus in the search field", async () => {
    state.incognito = true;
    await mount();
    const off = host.querySelector<HTMLButtonElement>(".cb-empty button")!;
    expect(off.textContent).toContain("Desactivar incógnito");
    expect(mouseDownKeepsFocus(off)).toBe(true);
  });
});

describe("Panel footer error", () => {
  it("keeps the whole message available as a tooltip", async () => {
    const msg = "El archivo ya no existe. Eliminá el elemento del historial.";
    state.listError = new Error(msg);
    await mount();
    const err = host.querySelector<HTMLElement>(".cb-error")!;
    expect(err.textContent).toBe(msg);
    expect(err.getAttribute("title")).toBe(msg);
  });
});
