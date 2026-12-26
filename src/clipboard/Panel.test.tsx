// The clipboard panel keeps keyboard focus in its search field: pressing the
// header and incognito buttons must not take it away.

import { act } from "react";
import { createRoot, type Root } from "react-dom/client";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import type { ClipRow } from "./types";

/** Handlers the panel registers, so a test can fire window and backend events. */
const bus = vi.hoisted(() => ({
  window: new Map<string, () => void>(),
  rpc: new Map<string, () => void>(),
}));

vi.mock("@tauri-apps/api/webviewWindow", () => ({
  getCurrentWebviewWindow: () => ({
    listen: (name: string, fn: () => void) => {
      bus.window.set(name, fn);
      return Promise.resolve(() => bus.window.delete(name));
    },
  }),
}));

vi.mock("../shared/rpc", () => ({
  on: (name: string, fn: () => void) => {
    bus.rpc.set(name, fn);
    return () => bus.rpc.delete(name);
  },
  call: (_module: string, method: string, args?: { id: string }) => {
    if (method !== "get") return Promise.resolve(true);
    state.gets.push(args!.id);
    return Promise.resolve({ text: "texto completo" });
  },
}));

const state = vi.hoisted(() => ({
  incognito: false,
  quickPaste: false,
  items: [] as unknown[],
  listError: null as Error | null,
  /** Per-test override of the list call; returning undefined falls back to `items`. */
  listHook: null as null | ((filter: string, query: string, offset: number, limit: number) => Promise<unknown> | undefined),
  pasted: [] as string[],
  copied: [] as string[],
  pinned: [] as [string, boolean][],
  removed: [] as string[],
  /** `limit` of every list call, in order. */
  limits: [] as number[],
  /** Ids whose full text was asked for. */
  gets: [] as string[],
}));

vi.mock("../shared/api", () => ({
  app: { openSettings: () => Promise.resolve(true) },
  clipboard: {
    list: (filter: string, query: string, offset = 0, limit = 60) => {
      state.limits.push(limit);
      const hooked = state.listHook?.(filter, query, offset, limit);
      if (hooked) return hooked;
      if (state.listError) return Promise.reject(state.listError);
      const items = (state.items as { text: string }[]).filter((i) => !query || i.text.includes(query));
      return Promise.resolve({ items, total: items.length });
    },
    paste: (id: string) => {
      state.pasted.push(id);
      return Promise.resolve(true);
    },
    copy: (id: string) => {
      state.copied.push(id);
      return Promise.resolve(true);
    },
    pin: (id: string, pinned: boolean) => {
      state.pinned.push([id, pinned]);
      return Promise.resolve(true);
    },
    remove: (id: string) => {
      state.removed.push(id);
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

/** Presses `key` (the panel listens on the window); true when the panel consumed it. */
function press(key: string, init: KeyboardEventInit = {}): boolean {
  const ev = new KeyboardEvent("keydown", { key, bubbles: true, cancelable: true, ...init });
  act(() => void window.dispatchEvent(ev));
  return ev.defaultPrevented;
}

/** Types `text` into the search field in one go. */
function typeSearch(text: string) {
  const input = host.querySelector<HTMLInputElement>(".cb-search input")!;
  const setValue = Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, "value")!.set!;
  act(() => {
    setValue.call(input, text);
    input.dispatchEvent(new Event("input", { bubbles: true }));
  });
}

/** Lets pending calls settle, without waiting for the search debounce. */
async function settle() {
  await act(async () => {
    await new Promise((r) => setTimeout(r, 0));
  });
}

/** Waits past the search debounce, so the typed search has run. */
async function pastDebounce() {
  await act(async () => {
    await new Promise((r) => setTimeout(r, 150));
  });
}

beforeEach(() => {
  state.incognito = false;
  state.quickPaste = false;
  state.items = [];
  state.listError = null;
  state.listHook = null;
  state.pasted = [];
  state.copied = [];
  state.pinned = [];
  state.removed = [];
  state.limits = [];
  state.gets = [];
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

describe("Panel held keys", () => {
  const three = () => [row({ id: "id1", text: "uno" }), row({ id: "id2", text: "dos" }), row({ id: "id3", text: "tres" })];

  it("holding Supr arms the selected row once and deletes nothing until a fresh press", async () => {
    state.items = three();
    await mount();
    expect(press("Delete")).toBe(true);
    // Windows auto-repeats a held key after about half a second.
    for (let i = 0; i < 3; i++) expect(press("Delete", { repeat: true })).toBe(true);
    expect(state.removed).toEqual([]);
    expect(host.querySelectorAll(".cb-row").length).toBe(3);
    expect(host.querySelector(".cb-confirm")?.textContent).toBe("¿Eliminar?");
    press("Delete");
    expect(state.removed).toEqual(["id1"]);
    expect(host.querySelectorAll(".cb-row").length).toBe(2);
  });

  it("holding Ctrl+P pins the selected row once and still keeps the key from the browser", async () => {
    state.items = three();
    await mount();
    expect(press("p", { ctrlKey: true })).toBe(true);
    for (let i = 0; i < 3; i++) expect(press("p", { ctrlKey: true, repeat: true })).toBe(true);
    expect(state.pinned).toEqual([["id1", true]]);
    expect(host.querySelector(".cb-row")!.classList.contains("is-pinned")).toBe(true);
  });

  it("a held arrow still moves the selection on every repeat", async () => {
    state.items = three();
    await mount();
    press("ArrowDown");
    press("ArrowDown", { repeat: true });
    expect(host.querySelector('[role="option"][aria-selected="true"]')?.id).toBe("cb-row-id3");
  });
});

describe("Panel Enter right after typing", () => {
  const two = () => [row({ id: "a", text: "alfa" }), row({ id: "b", text: "beta" })];

  it("pastes the first match of what was typed, not a row of the list still on screen", async () => {
    state.items = two();
    await mount();
    typeSearch("beta");
    press("Enter");
    await settle();
    expect(state.pasted).toEqual(["b"]);
  });

  it("Shift+Enter copies the first match of what was typed", async () => {
    state.items = two();
    await mount();
    typeSearch("beta");
    press("Enter", { shiftKey: true });
    await settle();
    expect(state.copied).toEqual(["b"]);
    expect(state.pasted).toEqual([]);
  });

  it("shows why when the first match cannot be fetched, and pastes nothing", async () => {
    state.items = two();
    await mount();
    state.listError = new Error("No se pudo buscar.");
    typeSearch("beta");
    press("Enter");
    await settle();
    expect(state.pasted).toEqual([]);
    expect(host.querySelector(".cb-error")?.textContent).toBe("No se pudo buscar.");
  });

  it("once the search has run, Enter pastes the selected row, as before", async () => {
    state.items = two();
    await mount();
    typeSearch("a");
    await pastDebounce();
    press("ArrowDown");
    press("Enter");
    await settle();
    expect(state.pasted).toEqual(["b"]);
  });
});

describe("Panel back to Todos", () => {
  const text = row({ id: "t", text: "un texto" });
  const image = row({ id: "i", kind: "image", text: "" });
  const tab = (label: string) => Array.from(host.querySelectorAll<HTMLElement>('[role="tab"]')).find((t) => t.textContent === label)!;

  it("a Textos load that lands after Shift+Tab back to Todos leaves Todos alone", async () => {
    state.items = [text, image];
    let land: (res: unknown) => void = () => {};
    state.listHook = (filter) => (filter === "text" ? new Promise((r) => (land = r)) : undefined);
    await mount();
    press("Tab");
    press("Tab", { shiftKey: true });
    await act(async () => land({ items: [text], total: 1 }));
    await settle();
    expect(tab("Todos").getAttribute("aria-selected")).toBe("true");
    expect(host.querySelectorAll(".cb-row").length).toBe(2);
  });

  it("a search that lands after Esc cleared it leaves the full history alone", async () => {
    state.items = [text, image];
    let land: (res: unknown) => void = () => {};
    state.listHook = (_filter, query) => (query === "zzz" ? new Promise((r) => (land = r)) : undefined);
    await mount();
    typeSearch("zzz");
    await pastDebounce();
    press("Escape");
    await act(async () => land({ items: [], total: 0 }));
    await settle();
    expect(host.querySelector<HTMLInputElement>(".cb-search input")!.value).toBe("");
    expect(host.querySelectorAll(".cb-row").length).toBe(2);
    expect(host.querySelector(".cb-empty")).toBeNull();
  });
});

describe("Panel opening after copies made while it was hidden", () => {
  it("shows the newest copy at the top, not scrolled down to the row that was selected before", async () => {
    vi.spyOn(Element.prototype, "clientHeight", "get").mockReturnValue(300);
    // A hidden window runs no animation frames: they wait until it shows.
    const frames: FrameRequestCallback[] = [];
    vi.spyOn(window, "requestAnimationFrame").mockImplementation((cb) => frames.push(cb));
    const old = Array.from({ length: 30 }, (_, i) => row({ id: `old${i}`, text: `viejo ${i}` }));
    state.items = old;
    await mount();

    // Ten copies while the panel is hidden push the old first row to row 11.
    state.items = [...Array.from({ length: 10 }, (_, i) => row({ id: `new${9 - i}`, text: `nuevo ${9 - i}` })), ...old];
    const { EV_CHANGED } = await import("./api");
    await act(async () => bus.rpc.get(EV_CHANGED)!());

    await act(async () => bus.window.get("popup:opened")!());
    await act(async () => {
      while (frames.length) frames.shift()!(0);
    });

    const list = host.querySelector<HTMLElement>(".cb-list")!;
    expect(list.scrollTop).toBe(0);
    expect(host.querySelector('[role="option"][aria-selected="true"] .cb-row__text')?.textContent).toBe("nuevo 9");
  });
});

describe("Panel clearing the search", () => {
  const twelve = () => Array.from({ length: 12 }, (_, i) => row({ id: `id${i + 1}`, text: `texto ${i + 1}` }));
  const selectedText = () => host.querySelector('[role="option"][aria-selected="true"] .cb-row__text')?.textContent;

  beforeEach(() => {
    // jsdom has no layout: give the list a real height so 12 rows render.
    vi.spyOn(Element.prototype, "clientHeight", "get").mockReturnValue(700);
  });

  /** Searches "texto 1", moves to its third result and scrolls the results. */
  async function moveDownTheResults(): Promise<HTMLElement> {
    state.items = twelve();
    await mount();
    typeSearch("texto 1");
    await pastDebounce();
    press("ArrowDown");
    press("ArrowDown");
    expect(selectedText()).toBe("texto 11");
    const list = host.querySelector<HTMLElement>(".cb-list")!;
    list.scrollTop = 240;
    return list;
  }

  it("Esc shows the full history from its first row, scrolled to the top", async () => {
    const list = await moveDownTheResults();
    press("Escape");
    expect(host.querySelector<HTMLInputElement>(".cb-search input")!.value).toBe("");
    expect(selectedText()).toBe("texto 1");
    expect(list.scrollTop).toBe(0);
  });

  it("the ✕ button shows the full history from its first row, scrolled to the top", async () => {
    const list = await moveDownTheResults();
    act(() => host.querySelector<HTMLButtonElement>(".cb-search__clear")!.click());
    expect(host.querySelector<HTMLInputElement>(".cb-search input")!.value).toBe("");
    expect(selectedText()).toBe("texto 1");
    expect(list.scrollTop).toBe(0);
  });
});

/** A backend over `db()`: pages it like the real list, so deletes and clears show. */
function paged(db: () => ClipRow[]) {
  state.listHook = (_filter, _query, offset, limit) => Promise.resolve({ items: db().slice(offset, offset + limit), total: db().length });
}

async function fire(name: "changed" | "opened") {
  const { EV_CHANGED } = await import("./api");
  await act(async () => (name === "changed" ? bus.rpc.get(EV_CHANGED)! : bus.window.get("popup:opened")!)());
  await settle();
}

async function scrollList(top: number) {
  const list = host.querySelector<HTMLElement>(".cb-list")!;
  await act(async () => {
    list.scrollTop = top;
    list.dispatchEvent(new Event("scroll", { bubbles: true }));
  });
  await settle();
}

const rowIds = () => Array.from(host.querySelectorAll(".cb-row")).map((r) => r.id.slice("cb-row-".length));
const many = (n: number) => Array.from({ length: n }, (_, i) => row({ id: `r${i}`, text: `fila ${i}` }));

describe("Panel rows that are gone", () => {
  it("clearing the history with a pinned item left shows only that item", async () => {
    let db = [row({ id: "pin", pinned: true }), row({ id: "u1" }), row({ id: "u2" })];
    paged(() => db);
    await mount();
    db = db.slice(0, 1);
    await fire("changed");
    expect(rowIds()).toEqual(["pin"]);
    await fire("opened");
    expect(rowIds()).toEqual(["pin"]);
  });

  it("deleting the oldest loaded row does not bring it back", async () => {
    let db = [row({ id: "a" }), row({ id: "b" }), row({ id: "c" })];
    paged(() => db);
    await mount();
    press("ArrowDown");
    press("ArrowDown");
    press("Delete");
    press("Delete");
    db = db.slice(0, 2);
    await fire("changed");
    expect(rowIds()).toEqual(["a", "b"]);
    await fire("opened");
    expect(rowIds()).toEqual(["a", "b"]);
  });

  it("takes a deleted row out of the kept default view at once", async () => {
    const db = [row({ id: "a" }), row({ id: "b" })];
    paged(() => db);
    await mount();
    press("Delete");
    press("Delete");
    await fire("opened");
    expect(rowIds()).toEqual(["b"]);
  });

  it("a page asked for before a clear does not bring the cleared rows back", async () => {
    vi.spyOn(Element.prototype, "clientHeight", "get").mockReturnValue(300);
    let db = many(300);
    let land: () => void = () => {};
    state.listHook = (_filter, _query, offset, limit) => {
      const res = { items: db.slice(offset, offset + limit), total: db.length };
      return offset === 0 ? Promise.resolve(res) : new Promise((r) => (land = () => r(res)));
    };
    await mount();
    await scrollList(115 * 56);
    db = db.slice(0, 1);
    await fire("changed");
    await act(async () => land());
    await settle();
    await scrollList(0);
    expect(rowIds()).toEqual(["r0"]);
  });

  it("opening again keeps only one page of the default view", async () => {
    vi.spyOn(Element.prototype, "clientHeight", "get").mockReturnValue(300);
    const db = many(300);
    paged(() => db);
    await mount();
    await scrollList(115 * 56);
    state.limits = [];
    await fire("changed");
    expect(state.limits).toEqual([240]);
    await fire("opened");
    state.limits = [];
    await fire("changed");
    expect(state.limits).toEqual([120]);
  });
});

describe("Panel full text of long rows", () => {
  const long = () => Array.from({ length: 20 }, (_, i) => row({ id: `l${i}`, text: "x".repeat(600), truncated: true }));
  const wait = () => act(async () => void (await new Promise((r) => setTimeout(r, 220))));

  it("arrowing over long rows fetches only the one the selection rests on", async () => {
    vi.spyOn(Element.prototype, "clientHeight", "get").mockReturnValue(700);
    state.items = long();
    await mount();
    for (let i = 0; i < 10; i++) press("ArrowDown");
    await wait();
    expect(state.gets).toEqual(["l10"]);
  });

  it("closing before the delay fetches nothing", async () => {
    state.items = long();
    await mount();
    act(() => root.unmount());
    await wait();
    expect(state.gets).toEqual([]);
    root = createRoot(host);
  });
});

describe("Panel failed first load", () => {
  const retry = () => Array.from(host.querySelectorAll("button")).find((b) => b.textContent === "Reintentar");

  it("says so and loads again with Reintentar", async () => {
    state.listError = new Error("boom");
    await mount();
    expect(host.querySelector(".cb-empty")?.textContent).toContain("No se pudo cargar. Probá de nuevo.");
    expect(mouseDownKeepsFocus(retry()!)).toBe(true);
    state.listError = null;
    state.items = [row({ id: "a" })];
    await act(async () => retry()!.click());
    await settle();
    expect(rowIds()).toEqual(["a"]);
    expect(host.querySelector(".cb-empty")).toBeNull();
  });

  it("loads again when the panel opens", async () => {
    state.listError = new Error("boom");
    await mount();
    state.listError = null;
    state.items = [row({ id: "a" })];
    await fire("opened");
    expect(rowIds()).toEqual(["a"]);
  });

  it("a panel that loaded fetches nothing on open, as before", async () => {
    state.items = [row({ id: "a" })];
    await mount();
    state.limits = [];
    await fire("opened");
    expect(state.limits).toEqual([]);
  });
});

describe("Panel list for screen readers", () => {
  it("gives every row its place in the whole history", async () => {
    vi.spyOn(Element.prototype, "clientHeight", "get").mockReturnValue(300);
    paged(() => many(300));
    await mount();
    const first = host.querySelector(".cb-row")!;
    expect([first.getAttribute("aria-posinset"), first.getAttribute("aria-setsize")]).toEqual(["1", "300"]);
  });

  it("points at no row while the selected one is scrolled out of the list", async () => {
    vi.spyOn(Element.prototype, "clientHeight", "get").mockReturnValue(300);
    state.items = many(100);
    await mount();
    const input = host.querySelector(".cb-search input")!;
    expect(input.getAttribute("aria-activedescendant")).toBe("cb-row-r0");
    await scrollList(50 * 56);
    expect(input.hasAttribute("aria-activedescendant")).toBe(false);
  });
});
