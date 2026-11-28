// A hotkey can be turned off from its field.

import { act } from "react";
import { createRoot, type Root } from "react-dom/client";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

const api = vi.hoisted(() => ({
  hotkeys: {
    set: vi.fn(() => Promise.resolve({ ok: true, accel: "" })),
    suspend: vi.fn(() => Promise.resolve(true)),
    resume: vi.fn(() => Promise.resolve([])),
  },
}));
vi.mock("../shared/api", () => api);
vi.mock("../shared/hotkeyFormat", async (orig) => ({
  ...(await orig<typeof import("../shared/hotkeyFormat")>()),
  loadLayout: () => Promise.resolve(),
}));

let root: Root;
let host: HTMLDivElement;

beforeEach(() => {
  (globalThis as unknown as { IS_REACT_ACT_ENVIRONMENT: boolean }).IS_REACT_ACT_ENVIRONMENT = true;
  api.hotkeys.set.mockClear();
  host = document.createElement("div");
  document.body.appendChild(host);
  root = createRoot(host);
});

afterEach(() => {
  act(() => root.unmount());
  host.remove();
});

async function render(value: string) {
  const { HotkeyField } = await import("./HotkeyField");
  await act(async () => root.render(<HotkeyField action="replay" label="Grabación hacia atrás" value={value} defaultAccel="Alt+Shift+KeyB" />));
}

const clearButton = () => host.querySelector<HTMLButtonElement>('button[aria-label="Quitar atajo"]');

describe("HotkeyField", () => {
  it("clears the hotkey with an empty combination", async () => {
    await render("Alt+Shift+KeyB");
    await act(async () => clearButton()!.click());
    expect(api.hotkeys.set).toHaveBeenCalledWith("replay", "");
  });

  it("offers no clear button when there is no hotkey", async () => {
    await render("");
    expect(clearButton()).toBeNull();
    expect(host.textContent).toContain("Sin atajo");
  });
});
