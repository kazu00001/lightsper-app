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
const resetButton = () => host.querySelector<HTMLButtonElement>('button[aria-label="Volver al atajo predeterminado"]');

describe("HotkeyField", () => {
  it("clears the hotkey with an empty combination", async () => {
    await render("Alt+Shift+KeyB");
    await act(async () => clearButton()!.click());
    expect(api.hotkeys.set).toHaveBeenCalledWith("replay", "");
  });

  it("exposes the current shortcut in the accessible name", async () => {
    await render("Alt+Shift+KeyB");
    const field = host.querySelector<HTMLElement>(".hotkey__field")!;
    expect(field.getAttribute("aria-label")).toMatch(/^Cambiar atajo de Grabación hacia atrás: .+/);
    expect(field.getAttribute("aria-label")).toContain("B");
  });

  it("keeps its buttons in place, hidden, while recording a shortcut", async () => {
    await render("Alt+Shift+KeyB");
    await act(async () => host.querySelector<HTMLElement>(".hotkey__field")!.click());
    expect(host.querySelector(".hotkey__field")!.classList).toContain("is-editing");
    expect(clearButton()).not.toBeNull();
    expect(clearButton()!.style.visibility).toBe("hidden");
  });

  it("offers no clear button when there is no hotkey, but keeps its place", async () => {
    await render("");
    expect(clearButton()!.disabled).toBe(true);
    expect(clearButton()!.style.visibility).toBe("hidden");
    expect(host.textContent).toContain("Sin atajo");
  });

  it("keeps the reset button in place, hidden and inert, on the default shortcut", async () => {
    await render("Alt+Shift+KeyB");
    expect(resetButton()!.disabled).toBe(true);
    expect(resetButton()!.style.visibility).toBe("hidden");
    await act(async () => resetButton()!.click());
    expect(api.hotkeys.set).not.toHaveBeenCalled();
  });

  it("shows the reset button once the shortcut differs from the default", async () => {
    await render("Alt+KeyR");
    expect(resetButton()!.disabled).toBe(false);
    expect(resetButton()!.style.visibility).toBe("");
    expect(clearButton()!.style.visibility).toBe("");
  });
});
