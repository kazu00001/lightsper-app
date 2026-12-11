// Apariencia offers the dictation island first and previews it; the folder
// settings (colour, size, controls, papers) show only for the folder models.

import { act } from "react";
import { createRoot, type Root } from "react-dom/client";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

const hook = vi.hoisted(() => ({ useSectionSave: vi.fn() }));
vi.mock("../useSectionSave", () => hook);
vi.mock("../parts", () => ({ SectionHeader: () => null, ColorField: () => null }));
vi.mock("@tauri-apps/plugin-dialog", () => ({ open: vi.fn() }));

let root: Root;
let host: HTMLDivElement;
const save = vi.fn();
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

async function show(folderModel: string) {
  const settings = {
    appearance: { theme: "plum", customBackground: null, folderModel, folderColor: null, folderScale: 1, controlsPosition: "right", papersMotion: "wave", mode: "dark" },
    dev: { prototypes: false },
  };
  hook.useSectionSave.mockReturnValue({ settings, state: "saved", error: null, save, track: vi.fn() });
  const { AppearanceSection } = await import("./Appearance");
  await act(async () => root.render(<AppearanceSection />));
}
const radios = () => [...host.querySelectorAll<HTMLButtonElement>("[role='radio']")].filter((b) => b.closest("[aria-label='Indicador de dictado']"));

describe("Apariencia: indicador de dictado", () => {
  it("lists the island first and previews it", async () => {
    await show("island");
    expect(radios()[0].textContent).toContain("Isla");
    expect(radios()[0].getAttribute("aria-checked")).toBe("true");
    expect(host.querySelector(".isl")).not.toBeNull();
    expect(host.querySelector(".ctf")).toBeNull();
    expect(host.textContent).not.toContain("Movimiento de los papeles");
  });

  it("keeps the folder settings for the folder models", async () => {
    await show("metallic");
    expect(host.querySelector(".ctf")).not.toBeNull();
    expect(host.textContent).toContain("Movimiento de los papeles");
    await act(async () => radios()[0].click());
    expect(save).toHaveBeenCalledWith({ appearance: { folderModel: "island" } });
  });
});
