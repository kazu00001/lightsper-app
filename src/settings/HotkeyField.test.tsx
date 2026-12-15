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

const press = (code: string, mods: KeyboardEventInit = {}) =>
  act(async () => {
    window.dispatchEvent(new KeyboardEvent("keydown", { code, key: code, bubbles: true, cancelable: true, ...mods }));
  });
const button = (name: string) => [...host.querySelectorAll("button")].find((b) => b.textContent === name);

describe("HotkeyField: a single key", () => {
  it("asks before saving a key that types, and saves it when you confirm", async () => {
    await render("Alt+Shift+KeyB");
    await act(async () => host.querySelector<HTMLElement>(".hotkey__field")!.click());
    await press("KeyA");
    expect(api.hotkeys.set).not.toHaveBeenCalled();
    expect(host.textContent).toContain("deja de escribirse en todas las apps");
    await act(async () => button("Usar igual")!.click());
    expect(api.hotkeys.set).toHaveBeenCalledWith("replay", "KeyA");
  });

  it("keeps the current shortcut when you choose another key", async () => {
    await render("Alt+Shift+KeyB");
    await act(async () => host.querySelector<HTMLElement>(".hotkey__field")!.click());
    await press("Space", { shiftKey: true });
    await act(async () => button("Elegir otra")!.click());
    expect(api.hotkeys.set).not.toHaveBeenCalled();
    expect(host.querySelector(".hotkey__field")!.classList).toContain("is-editing");
    expect(host.textContent).not.toContain("deja de escribirse");
  });

  it("saves a key that does not type, or a combination with Ctrl, right away", async () => {
    await render("Alt+Shift+KeyB");
    await act(async () => host.querySelector<HTMLElement>(".hotkey__field")!.click());
    await press("F9");
    expect(api.hotkeys.set).toHaveBeenLastCalledWith("replay", "F9");
    await act(async () => host.querySelector<HTMLElement>(".hotkey__field")!.click());
    await press("KeyA", { ctrlKey: true });
    expect(api.hotkeys.set).toHaveBeenLastCalledWith("replay", "Ctrl+KeyA");
  });
});

const release = (code: string, mods: KeyboardEventInit = {}) =>
  act(async () => {
    window.dispatchEvent(new KeyboardEvent("keyup", { code, key: code, bubbles: true, cancelable: true, ...mods }));
  });
const edit = () => act(async () => host.querySelector<HTMLElement>(".hotkey__field")!.click());

describe("HotkeyField: Ctrl, Alt or Shift alone", () => {
  it("saves a modifier tapped alone, left and right apart", async () => {
    await render("Alt+Shift+KeyB");
    await edit();
    await press("ControlRight", { ctrlKey: true });
    expect(api.hotkeys.set).not.toHaveBeenCalled();
    await release("ControlRight");
    expect(api.hotkeys.set).toHaveBeenLastCalledWith("replay", "ControlRight");
    await edit();
    await press("ShiftLeft", { shiftKey: true });
    await release("ShiftLeft");
    expect(api.hotkeys.set).toHaveBeenLastCalledWith("replay", "ShiftLeft");
  });

  it("does not save a modifier that was part of a combination", async () => {
    await render("Alt+Shift+KeyB");
    await edit();
    await press("ShiftLeft", { shiftKey: true });
    await press("ControlLeft", { shiftKey: true, ctrlKey: true });
    await release("ControlLeft", { shiftKey: true });
    await release("ShiftLeft");
    expect(api.hotkeys.set).not.toHaveBeenCalled();
  });

  it("takes AltGr as right Alt alone", async () => {
    // Windows reports AltGr as left Ctrl, then right Alt.
    await render("Alt+Shift+KeyB");
    await edit();
    await press("ControlLeft", { ctrlKey: true });
    await press("AltRight", { ctrlKey: true, altKey: true });
    await release("AltRight", { ctrlKey: true });
    expect(api.hotkeys.set).toHaveBeenLastCalledWith("replay", "AltRight");
  });

  it("names the side on the keycap", async () => {
    const { keyLabel } = await import("../shared/hotkeyFormat");
    expect(["ControlLeft", "ControlRight", "AltLeft", "AltRight", "ShiftLeft", "ShiftRight"].map(keyLabel)).toEqual([
      "Ctrl izq.", "Ctrl der.", "Alt izq.", "Alt der.", "Shift izq.", "Shift der.",
    ]);
  });
});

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

const field = () => host.querySelector<HTMLElement>(".hotkey__field")!;

describe("HotkeyField: keyboard focus", () => {
  it("keeps focus on the field after clearing the shortcut", async () => {
    await render("Alt+Shift+KeyS");
    clearButton()!.focus();
    await act(async () => clearButton()!.click());
    expect(api.hotkeys.set).toHaveBeenCalledWith("replay", "");
    // The parent passes the new value back, which hides the clear button.
    await render("");
    expect(document.activeElement).toBe(field());
    expect(field().classList).not.toContain("is-editing");
  });

  it("keeps focus on the field after restoring the default shortcut", async () => {
    await render("Alt+Shift+KeyS");
    resetButton()!.focus();
    await act(async () => resetButton()!.click());
    expect(api.hotkeys.set).toHaveBeenCalledWith("replay", "Alt+Shift+KeyB");
    await render("Alt+Shift+KeyB");
    expect(document.activeElement).toBe(field());
    expect(field().classList).not.toContain("is-editing");
  });

  it("keeps focus on the field after accepting a key that types", async () => {
    await render("Alt+Shift+KeyB");
    await edit();
    await press("KeyA");
    button("Usar igual")!.focus();
    await act(async () => button("Usar igual")!.click());
    expect(api.hotkeys.set).toHaveBeenCalledWith("replay", "KeyA");
    expect(document.activeElement).toBe(field());
    expect(field().classList).not.toContain("is-editing");
  });

  it("does not start recording from an Enter held on one of its buttons", async () => {
    const enter = (target: Element, repeat: boolean) =>
      act(async () => {
        target.dispatchEvent(new KeyboardEvent("keydown", { key: "Enter", code: "Enter", repeat, bubbles: true, cancelable: true }));
      });
    await render("Alt+Shift+KeyS");
    clearButton()!.focus();
    await act(async () => clearButton()!.click());
    // The held key keeps repeating on whatever has focus now.
    await enter(document.activeElement!, true);
    expect(field().classList).not.toContain("is-editing");
    // A fresh press on the field still starts recording.
    await enter(field(), false);
    expect(field().classList).toContain("is-editing");
  });
});

describe("HotkeyField: screen readers", () => {
  const status = () => host.querySelector('.hotkey [role="status"]');

  it("says it is waiting for keys, and how to cancel, while recording", async () => {
    await render("Alt+Shift+KeyB");
    // Present and silent before recording, so the change is announced.
    expect(status()).not.toBeNull();
    expect(status()!.textContent).toBe("");
    await edit();
    expect(status()!.textContent).toContain("Presioná una tecla o combinación…");
    expect(status()!.textContent).toContain("Esc para cancelar. Ctrl, Alt o Shift también sirven solos.");
    await press("Escape");
    expect(field().classList).not.toContain("is-editing");
    expect(status()!.textContent).toBe("");
  });
});

describe("HotkeyField: the recording hint", () => {
  // The prompt and the hint together are wider than the field: the hint goes
  // on its own line under it, so nothing runs past the edge of the panel.
  it("sits under the field, not inside it, while recording", async () => {
    await render("Alt+Shift+KeyB");
    await edit();
    expect(field().querySelector(".hotkey__hint")).toBeNull();
    const under = host.querySelector(".hotkey > .hotkey__under");
    expect(under?.textContent).toBe("Esc para cancelar. Ctrl, Alt o Shift también sirven solos.");
    await press("Escape");
    expect(host.querySelector(".hotkey__under")).toBeNull();
  });
});
