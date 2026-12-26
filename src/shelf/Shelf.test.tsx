// The shelf window: item tiles, the footer error and drags in and out.

import { act } from "react";
import { createRoot, type Root } from "react-dom/client";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { renderToStaticMarkup } from "react-dom/server";
import { IconImage } from "../clipboard/icons";
import type { ShelfItem } from "../shared/types";

vi.mock("@tauri-apps/api/webview", () => ({
  // Kept for older imports; drops now go through the page itself.
  getCurrentWebview: () => ({ onDragDropEvent: () => Promise.resolve(() => {}) }),
}));

vi.mock("../shared/rpc", () => ({
  on: () => () => {},
  call: () => Promise.resolve(true),
  ctUrl: (path: string) => `ct://localhost/${path}`,
}));

const state = vi.hoisted(() => ({
  items: [] as unknown[],
  listError: null as Error | null,
  removed: [] as string[],
  removeError: null as Error | null,
  added: [] as string[],
  dragged: [] as string[],
  dragError: null as Error | null,
  dragStarted: true,
}));

vi.mock("../shared/api", () => ({
  app: { hideWindow: () => Promise.resolve(true) },
  clipboard: {
    shelfList: () => (state.listError ? Promise.reject(state.listError) : Promise.resolve(state.items)),
    shelfAddText: (text: string) => {
      state.added.push(text);
      return Promise.resolve(true);
    },
    shelfRemove: (id: string) => {
      state.removed.push(id);
      return state.removeError ? Promise.reject(state.removeError) : Promise.resolve(true);
    },
    shelfDrag: (id: string) => {
      state.dragged.push(id);
      return state.dragError ? Promise.reject(state.dragError) : Promise.resolve(state.dragStarted);
    },
  },
}));

function item(p: Partial<ShelfItem>): ShelfItem {
  return { id: "a", kind: "file", text: null, path: "C:/x/a.txt", name: "a.txt", addedAt: 0, ...p };
}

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
  state.removed = [];
  state.removeError = null;
  state.added = [];
  state.dragged = [];
  state.dragError = null;
  state.dragStarted = true;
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

describe("Shelf image tiles", () => {
  it("shows the image while it loads and keeps it when it is fine", async () => {
    state.items = [item({ id: "img1", kind: "image", path: "C:/x/foto.png", name: "foto.png" })];
    await mount();
    const img = host.querySelector<HTMLImageElement>(".sh-tile img")!;
    expect(img.getAttribute("src")).toBe("ct://localhost/clipboard/shelf/img1");
    act(() => void img.dispatchEvent(new Event("load")));
    expect(host.querySelector(".sh-tile img")).not.toBeNull();
  });

  it("falls back to the image icon when the file cannot be shown", async () => {
    state.items = [
      item({ id: "img1", kind: "image", path: "C:/x/scan.tif", name: "scan.tif" }),
      item({ id: "img2", kind: "image", path: "C:/x/foto.png", name: "foto.png" }),
    ];
    await mount();
    const tiles = host.querySelectorAll<HTMLElement>(".sh-tile");
    act(() => void tiles[0].querySelector("img")!.dispatchEvent(new Event("error")));
    expect(tiles[0].querySelector("img")).toBeNull();
    expect(tiles[0].innerHTML).toBe(renderToStaticMarkup(<IconImage />));
    // Only the broken item changes.
    expect(tiles[1].querySelector("img")).not.toBeNull();
  });
});

describe("Shelf item removal", () => {
  it("plays the whole leave before removing the item", async () => {
    vi.useFakeTimers();
    try {
      state.items = [item({ id: "f1" })];
      await mount();
      const { LEAVE_MS } = await import("./Shelf");
      const remove = host.querySelector<HTMLButtonElement>('[aria-label="Quitar del estante"]')!;
      act(() => remove.click());
      expect(host.querySelector(".sh-item")!.classList.contains("is-leaving")).toBe(true);
      expect(state.removed).toEqual([]);
      act(() => void vi.advanceTimersByTime(LEAVE_MS));
      expect(state.removed).toEqual(["f1"]);
    } finally {
      vi.useRealTimers();
    }
  });

  it("brings the item back when removing fails", async () => {
    vi.useFakeTimers();
    try {
      state.items = [item({ id: "f1" })];
      state.removeError = new Error("No se pudo quitar.");
      await mount();
      const { LEAVE_MS } = await import("./Shelf");
      act(() => host.querySelector<HTMLButtonElement>('[aria-label="Quitar del estante"]')!.click());
      await act(async () => void (await vi.advanceTimersByTimeAsync(LEAVE_MS)));
      expect(host.querySelector(".sh-item")!.classList.contains("is-leaving")).toBe(false);
      expect(host.querySelector(".sh-error")!.textContent).toBe("No se pudo quitar.");
    } finally {
      vi.useRealTimers();
    }
  });
});

describe("Shelf drops from anywhere", () => {
  function drop(entries: Record<string, string>, files: unknown[] = []) {
    const ev = new Event("drop", { bubbles: true, cancelable: true }) as Event & { dataTransfer: unknown };
    ev.dataTransfer = { files, types: Object.keys(entries), getData: (t: string) => entries[t] ?? "" };
    act(() => void host.querySelector(".sh")!.dispatchEvent(ev));
    return ev;
  }

  it("keeps dragged text and links, wherever they come from", async () => {
    await mount();
    const ev = drop({ "text/plain": "una nota" });
    expect(ev.defaultPrevented).toBe(true);
    drop({ "text/uri-list": "https://example.com/a", "text/plain": "A" });
    expect(state.added).toEqual(["una nota", "https://example.com/a"]);
  });

  it("hands dropped files to the app with their paths", async () => {
    const posted: unknown[] = [];
    (window as unknown as { chrome: unknown }).chrome = {
      webview: { postMessageWithAdditionalObjects: (m: string, o: unknown) => posted.push([m, o]) },
    };
    await mount();
    const files = [{ name: "clip.mp4" }];
    drop({ "text/uri-list": "https://x.test/clip.mp4" }, files);
    expect(posted).toEqual([["lightsper:shelf-drop", files]]);
    expect(state.added).toEqual([]);
    delete (window as unknown as { chrome?: unknown }).chrome;
  });

  it("accepts the drag instead of showing the no-drop cursor", async () => {
    await mount();
    const ev = new Event("dragover", { bubbles: true, cancelable: true }) as Event & { dataTransfer: { dropEffect: string } };
    ev.dataTransfer = { dropEffect: "none" };
    act(() => void host.querySelector(".sh")!.dispatchEvent(ev));
    expect(ev.defaultPrevented).toBe(true);
    expect(ev.dataTransfer.dropEffect).toBe("copy");
    expect(host.querySelector(".sh")!.classList.contains("is-over")).toBe(true);
  });
});

describe("Shelf drags of its own items", () => {
  /** A drag event at `el`. `to` is where a leaving drag goes (null: out of the window). */
  function drag(el: Element, type: string, opts: { to?: Element | null; text?: string } = {}) {
    const ev = new MouseEvent(type, { bubbles: true, cancelable: true, relatedTarget: opts.to ?? null }) as MouseEvent & { dataTransfer: unknown };
    const text = opts.text ?? "";
    ev.dataTransfer = {
      dropEffect: "none",
      effectAllowed: "uninitialized",
      files: [],
      types: text ? ["text/plain"] : [],
      setData: () => {},
      getData: (t: string) => (t === "text/plain" ? text : ""),
    };
    act(() => void el.dispatchEvent(ev));
    return ev;
  }
  const shelf = () => host.querySelector<HTMLElement>(".sh")!;
  const lit = () => shelf().classList.contains("is-over");
  /** Press on `el` and move past the drag threshold: the app starts an OS drag. */
  async function pullOut(el: Element) {
    await act(async () => {
      el.dispatchEvent(new PointerEvent("pointerdown", { bubbles: true, clientX: 10, clientY: 10, button: 0, buttons: 1, pointerId: 1 }));
      el.dispatchEvent(new PointerEvent("pointermove", { bubbles: true, clientX: 30, clientY: 10, button: -1, buttons: 1, pointerId: 1 }));
    });
  }
  const note = () => item({ id: "t1", kind: "text", text: "una nota", path: null, name: "una nota" });

  it("is no drop target for its own text while it is dragged out", async () => {
    state.items = [note()];
    await mount();
    const li = host.querySelector(".sh-item")!;
    drag(li, "dragstart");
    expect(drag(li, "dragenter").defaultPrevented).toBe(false);
    expect(drag(li, "dragover").defaultPrevented).toBe(false);
    expect(lit()).toBe(false);
    // Once that drag ends, drags from other apps are welcome again.
    drag(li, "dragend");
    expect(drag(shelf(), "dragover").defaultPrevented).toBe(true);
    expect(lit()).toBe(true);
  });

  it("is no drop target for its own file while the app drags it out", async () => {
    state.items = [item({ id: "f1" })];
    await mount();
    const li = host.querySelector(".sh-item")!;
    const foot = host.querySelector(".sh-foot")!;
    await pullOut(li);
    expect(state.dragged).toEqual(["f1"]);
    // The OS drag crosses the shelf on its way out, from one part to another.
    expect(drag(li, "dragenter").defaultPrevented).toBe(false);
    drag(li, "dragleave", { to: foot });
    expect(drag(foot, "dragenter").defaultPrevented).toBe(false);
    expect(drag(foot, "dragover").defaultPrevented).toBe(false);
    expect(lit()).toBe(false);
    // Once it leaves the window, the next drag is someone else's.
    drag(shelf(), "dragleave", { to: null });
    expect(drag(shelf(), "dragover").defaultPrevented).toBe(true);
    expect(lit()).toBe(true);
  });

  it("takes drags again when its own drag fails to start", async () => {
    const msg = "El archivo ya no existe. Quitalo del estante.";
    state.items = [item({ id: "f1" })];
    state.dragError = new Error(msg);
    await mount();
    await pullOut(host.querySelector(".sh-item")!);
    expect(host.querySelector(".sh-error")!.textContent).toBe(msg);
    expect(drag(shelf(), "dragover").defaultPrevented).toBe(true);
    expect(lit()).toBe(true);
  });

  it("takes drags again when the app starts no drag", async () => {
    state.items = [item({ id: "f1" })];
    state.dragStarted = false;
    await mount();
    await pullOut(host.querySelector(".sh-item")!);
    expect(state.dragged).toEqual(["f1"]);
    expect(drag(shelf(), "dragover").defaultPrevented).toBe(true);
    expect(lit()).toBe(true);
  });

  it("does not keep its own text again when it lands on the shelf", async () => {
    state.items = [note()];
    await mount();
    drag(host.querySelector(".sh-item")!, "dragstart");
    drag(shelf(), "drop", { text: "una nota" });
    expect(state.added).toEqual([]);
    // That drop ended the drag: a drop from another app is kept.
    drag(shelf(), "drop", { text: "otra nota" });
    expect(state.added).toEqual(["otra nota"]);
  });
});

describe("Shelf failed first load", () => {
  const retry = () => Array.from(host.querySelectorAll("button")).find((b) => b.textContent === "Reintentar");

  it("says so and loads again with Reintentar", async () => {
    state.listError = new Error("boom");
    await mount();
    expect(host.querySelector(".sh-empty")?.textContent).toContain("No se pudo cargar. Probá de nuevo.");
    state.listError = null;
    state.items = [item({})];
    await act(async () => retry()!.click());
    expect(host.querySelectorAll(".sh-item").length).toBe(1);
  });

  it("loads again when the window opens again", async () => {
    state.listError = new Error("boom");
    await mount();
    state.listError = null;
    state.items = [item({})];
    await act(async () => void window.dispatchEvent(new Event("focus")));
    expect(host.querySelectorAll(".sh-item").length).toBe(1);
  });
});
