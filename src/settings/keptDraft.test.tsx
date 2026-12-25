// Text that is only saved when you leave its editor is also saved when the
// window closes (which destroys the page, so nothing unmounts).

import { act } from "react";
import { createRoot, type Root } from "react-dom/client";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

const win = vi.hoisted(() => ({ handler: null as null | (() => Promise<unknown>) }));
vi.mock("@tauri-apps/api/window", () => ({
  getCurrentWindow: () => ({
    onCloseRequested: (h: () => Promise<unknown>) => {
      win.handler = h;
      return Promise.resolve(() => (win.handler = null));
    },
  }),
}));

import { CLOSE_WAIT_MS, useKeptDraft } from "./keptDraft";

let root: Root;
let host: HTMLDivElement;
beforeEach(() => {
  (globalThis as unknown as { IS_REACT_ACT_ENVIRONMENT: boolean }).IS_REACT_ACT_ENVIRONMENT = true;
  host = document.createElement("div");
  root = createRoot(host);
});
afterEach(async () => {
  await act(async () => root.unmount());
  vi.useRealTimers();
});

const lost = vi.fn();
function Editor({ draft, save }: { draft: string; save: (v: string) => Promise<boolean> }) {
  useKeptDraft(draft, "hola", save, lost);
  return null;
}
const show = (draft: string, save: (v: string) => Promise<boolean>) => act(async () => root.render(<Editor draft={draft} save={save} />));

describe("closing with unsaved text", () => {
  it("saves it before the window goes", async () => {
    const save = vi.fn(() => Promise.resolve(true));
    await show("hola mundo", save);
    await act(async () => void (await win.handler!()));
    expect(save).toHaveBeenCalledWith("hola mundo");
  });

  it("does not take part in the close when nothing is unsaved", async () => {
    await show("hola", vi.fn(() => Promise.resolve(true)));
    expect(win.handler).toBeNull();
    await show("cambio", vi.fn(() => Promise.resolve(true)));
    expect(win.handler).not.toBeNull();
    await show("hola", vi.fn(() => Promise.resolve(true)));
    expect(win.handler).toBeNull();
  });

  it("closes anyway when the save never answers", async () => {
    vi.useFakeTimers();
    const closed = vi.fn();
    await show("hola mundo", () => new Promise<boolean>(() => {}));
    void win.handler!().then(closed);
    await vi.advanceTimersByTimeAsync(CLOSE_WAIT_MS - 1);
    expect(closed).not.toHaveBeenCalled();
    await vi.advanceTimersByTimeAsync(1);
    expect(closed).toHaveBeenCalled();
  });

  it("saves once when closed twice, or left while the close is saving", async () => {
    const save = vi.fn(() => new Promise<boolean>(() => {}));
    await show("hola mundo", save);
    void win.handler!();
    void win.handler!();
    await act(async () => root.render(<></>));
    expect(save).toHaveBeenCalledTimes(1);
  });

  it("saves on leaving, and says so if it fails", async () => {
    lost.mockClear();
    await show("hola mundo", () => Promise.resolve(false));
    await act(async () => root.render(<></>));
    expect(lost).toHaveBeenCalled();
  });
});
