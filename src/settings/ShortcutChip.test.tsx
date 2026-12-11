// Sections say which shortcut opens what they configure, with the user's real
// keys, and link to the section where a thing is turned on or changed.

import { act } from "react";
import { createRoot, type Root } from "react-dom/client";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

const nav = vi.hoisted(() => ({ goToSection: vi.fn() }));
vi.mock("./nav", () => nav);

import { SectionLink, ShortcutChip } from "./ShortcutChip";

let root: Root;
let host: HTMLDivElement;
beforeEach(() => {
  (globalThis as unknown as { IS_REACT_ACT_ENVIRONMENT: boolean }).IS_REACT_ACT_ENVIRONMENT = true;
  host = document.createElement("div");
  document.body.appendChild(host);
  root = createRoot(host);
  vi.resetAllMocks();
});
afterEach(() => {
  act(() => root.unmount());
  host.remove();
});

describe("ShortcutChip", () => {
  it("shows what the shortcut does with the user's keys and leads to Atajos to change it", async () => {
    await act(async () => root.render(<ShortcutChip label="Dictar" accel="Alt+Shift+Space" />));
    const chip = host.querySelector("button")!;
    expect(chip.textContent).toContain("Dictar");
    expect(chip.querySelector("[aria-label='Alt + Shift + Espacio']")).not.toBeNull();
    expect(chip.getAttribute("aria-label")).toBe("Dictar: Alt + Shift + Espacio. Cambialo en Atajos");
    await act(async () => chip.click());
    expect(nav.goToSection).toHaveBeenCalledWith("hotkeys");
  });

  it("says so when the shortcut is empty", async () => {
    await act(async () => root.render(<ShortcutChip label="Capturar" accel="" />));
    expect(host.querySelector("button")!.getAttribute("aria-label")).toBe("Capturar: sin atajo. Cambialo en Atajos");
  });
});

describe("SectionLink", () => {
  it("opens the section it names", async () => {
    await act(async () => root.render(<SectionLink to="extras">Funciones opcionales</SectionLink>));
    const link = host.querySelector("button")!;
    expect(link.textContent).toBe("Funciones opcionales");
    await act(async () => link.click());
    expect(nav.goToSection).toHaveBeenCalledWith("extras");
  });
});
