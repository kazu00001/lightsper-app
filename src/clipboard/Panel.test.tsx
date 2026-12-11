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

const state = vi.hoisted(() => ({
  incognito: false,
  quickPaste: false,
  items: [] as unknown[],
  listError: null as Error | null,
  pasted: [] as string[],
}));

vi.mock("../shared/api", () => ({
  app: { openSettings: () => Promise.resolve(true) },
  clipboard: {
    list: (_filter: string, query: string) => {
      if (state.listError) return Promise.reject(state.listError);
      const items = (state.items as { text: string }[]).filter((i) => !query || i.text.includes(query));
      return Promise.resolve({ items, total: items.length });
    },
    paste: (id: string) => {
      state.pasted.push(id);
      return Promise.resolve(true);
    },
    shelfOpen: () => Promise.resolve(true),
    hidePanel: () => Promise.resolve(true),
  },
}));

vi.mock("../shared/bootstrap", () => ({
  useSettings: () => [{ clipboard: { incognito: state.incognito, panelColor: null, quickPasteNumbers: state.quickPaste } }, () => Promise.resolve()],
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
  state.quickPaste = false;
  state.items = [];
  state.listError = null;
  state.pasted = [];
  (globalThis as unknown as { IS_REACT_ACT_ENVIRONMENT: boolean }).IS_REACT_ACT_ENVIRONMENT = true;
  globalThis.ResizeObserver = class {
    observe() {}
    disconnect() {}
  } as unknown as typeof ResizeObserver;
});

afterEach(() => {
  act(() => root.unmount());
  host.remove();
  vi.restoreAllMocks();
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

describe("Panel quick paste with numbers", () => {
  const twelve = () => Array.from({ length: 12 }, (_, i) => row({ id: `id${i + 1}`, text: `texto ${i + 1}` }));

  /** Presses Ctrl+<n> on the top digit row; true when the panel consumed it. */
  function pressCtrl(n: number, mods: KeyboardEventInit = {}): boolean {
    const ev = new KeyboardEvent("keydown", { key: String(n), code: `Digit${n}`, ctrlKey: true, bubbles: true, cancelable: true, ...mods });
    act(() => void window.dispatchEvent(ev));
    return ev.defaultPrevented;
  }

  beforeEach(() => {
    // jsdom has no layout: give the list a real height so 12 rows render.
    vi.spyOn(Element.prototype, "clientHeight", "get").mockReturnValue(700);
  });

  it("off (default): Ctrl+1..9 do nothing and rows show no number, as before", async () => {
    state.items = twelve();
    await mount();
    expect(host.querySelectorAll(".cb-row").length).toBe(12);
    for (let n = 1; n <= 9; n++) expect(pressCtrl(n)).toBe(false);
    expect(state.pasted).toEqual([]);
    expect(host.querySelector(".cb-row__key")).toBeNull();
    expect(host.querySelector("[aria-keyshortcuts]")).toBeNull();
  });

  it("on: Ctrl+1..Ctrl+9 paste row 1..9 of the list", async () => {
    state.quickPaste = true;
    state.items = twelve();
    await mount();
    expect(pressCtrl(3)).toBe(true);
    expect(pressCtrl(9)).toBe(true);
    expect(pressCtrl(1)).toBe(true);
    expect(state.pasted).toEqual(["id3", "id9", "id1"]);
  });

  it("on: a number past the end of a short list pastes nothing", async () => {
    state.quickPaste = true;
    state.items = twelve().slice(0, 2);
    await mount();
    pressCtrl(5);
    expect(state.pasted).toEqual([]);
  });

  it("on: AltGr+digit (Ctrl+Alt) still types a symbol instead of pasting", async () => {
    state.quickPaste = true;
    state.items = twelve();
    await mount();
    expect(pressCtrl(2, { altKey: true, key: "@" })).toBe(false);
    expect(state.pasted).toEqual([]);
  });

  it("on: the first nine rows show their number, the rest do not", async () => {
    state.quickPaste = true;
    state.items = twelve();
    await mount();
    const rows = Array.from(host.querySelectorAll<HTMLElement>(".cb-row"));
    expect(rows.length).toBe(12);
    const keys = rows.map((r) => r.querySelector(".cb-row__key kbd")?.textContent ?? null);
    expect(keys).toEqual(["1", "2", "3", "4", "5", "6", "7", "8", "9", null, null, null]);
    // Rows past the ninth keep an empty slot so the right column stays put.
    expect(rows.every((r) => r.querySelector(".cb-row__key") !== null)).toBe(true);
  });

  it("names the paste key in words, like the other keys in the footer", async () => {
    state.items = twelve();
    await mount();
    expect(host.querySelector(".cb-hints")!.textContent).toContain("Enter pegar");
  });

  it("on: the footer says the numbers need Ctrl; off: the hint is not there", async () => {
    state.items = twelve();
    await mount();
    expect(host.querySelector(".cb-hints")!.textContent).not.toContain("Ctrl 1–9");
    state.quickPaste = true;
    const { Panel } = await import("./Panel");
    await act(async () => root.render(<Panel />));
    expect(host.querySelector(".cb-hints")!.textContent).toContain("Ctrl 1–9 pegar");
  });

  it("on: Ctrl+numpad arrows with NumLock off do not paste", async () => {
    state.quickPaste = true;
    state.items = twelve();
    await mount();
    pressCtrl(2, { code: "Numpad2", key: "ArrowDown" });
    expect(state.pasted).toEqual([]);
  });

  it("on: numbers follow the visible list after a search", async () => {
    state.quickPaste = true;
    state.items = twelve();
    await mount();
    const input = host.querySelector<HTMLInputElement>(".cb-search input")!;
    const setValue = Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, "value")!.set!;
    act(() => {
      setValue.call(input, "texto 1");
      input.dispatchEvent(new Event("input", { bubbles: true }));
    });
    // Past the search debounce.
    await act(async () => {
      await new Promise((r) => setTimeout(r, 150));
    });
    const rows = Array.from(host.querySelectorAll<HTMLElement>(".cb-row"));
    // "texto 1", "texto 10", "texto 11", "texto 12"
    expect(rows.map((r) => r.querySelector(".cb-row__key")?.textContent)).toEqual(["1", "2", "3", "4"]);
    pressCtrl(2);
    expect(state.pasted).toEqual(["id10"]);
  });

  it("turning the setting on applies at once, without reopening the panel", async () => {
    state.items = twelve();
    await mount();
    expect(host.querySelector(".cb-row__key")).toBeNull();
    state.quickPaste = true;
    const { Panel } = await import("./Panel");
    await act(async () => root.render(<Panel />));
    expect(host.querySelectorAll(".cb-row__key kbd").length).toBe(9);
    pressCtrl(2);
    expect(state.pasted).toEqual(["id2"]);
  });
});
