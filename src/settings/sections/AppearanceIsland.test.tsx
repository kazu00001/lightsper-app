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

async function show(folderModel: string, power = "normal") {
  const settings = {
    appearance: { theme: "plum", customBackground: null, folderModel, folderColor: null, folderScale: 1, islandScale: 1, controlsPosition: "right", papersMotion: "wave", power, mode: "dark" },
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

  it("offers the island, the realistic 3D folder and the three light folders", async () => {
    await show("island");
    expect(radios().map((r) => r.querySelector("b")!.textContent)).toEqual(["Isla", "Realista 3D", "Filo de luz", "Vidrio", "Trazo de luz"]);
  });

  it("previews and adjusts the light folders like the other folders", async () => {
    for (const m of ["edge", "glass"]) {
      await show(m);
      expect(host.querySelector(`.ap-stage .ctf--${m}`)).not.toBeNull();
      expect(host.textContent).toContain("Posición de los controles");
      expect(host.textContent).toContain("Movimiento de los papeles");
    }
    await act(async () => radios()[4].click());
    expect(save).toHaveBeenCalledWith({ appearance: { folderModel: "line" } });
  });

  it("the light stroke has no papers, so it has no papers motion", async () => {
    await show("line");
    expect(host.querySelector(".ap-stage .ctf--line")).not.toBeNull();
    expect(host.textContent).toContain("Posición de los controles");
    expect(host.textContent).not.toContain("Movimiento de los papeles");
  });

  it("keeps the folder settings for the folder models", async () => {
    await show("realistic");
    expect(host.querySelector(".ctf")).not.toBeNull();
    expect(host.textContent).toContain("Movimiento de los papeles");
    await act(async () => radios()[0].click());
    expect(save).toHaveBeenCalledWith({ appearance: { folderModel: "island" } });
  });
});

const group = (label: string) => [...host.querySelectorAll<HTMLButtonElement>(`[aria-label='${label}'] [role='radio']`)];

describe("Apariencia: the new layout", () => {
  it("opens on a live preview of the chosen indicator", async () => {
    await show("island");
    const stage = host.querySelector(".ap-stage")!;
    expect(stage).not.toBeNull();
    expect(stage.querySelector(".isl")).not.toBeNull();
  });

  it("chooses the colour mode by picture and saves it", async () => {
    await show("island");
    const modes = group("Modo de color");
    expect(modes.map((b) => b.textContent)).toEqual(["Oscuro", "Claro", "Como Windows"]);
    expect(modes[0].getAttribute("aria-checked")).toBe("true");
    await act(async () => modes[1].click());
    expect(save).toHaveBeenCalledWith({ appearance: { mode: "light" } });
  });

  it("sizes the island with its own slider, apart from the folders", async () => {
    await show("island");
    const slider = host.querySelector<HTMLInputElement>("input[aria-label='Tamaño de la isla']")!;
    expect(slider).not.toBeNull();
    expect([slider.min, slider.max, slider.value]).toEqual(["85", "130", "100"]);
    expect(host.textContent).toContain("De 85 % a 130 %.");
    expect(host.querySelector("input[aria-label='Tamaño de la carpeta']")).toBeNull();
    expect(host.textContent).not.toContain("La isla no tiene nada que ajustar");
    await act(async () => {
      slider.value = "115";
      slider.dispatchEvent(new Event("change"));
    });
    expect(save).toHaveBeenCalledWith({ appearance: { islandScale: 1.15 } });
    await show("realistic");
    expect(host.querySelector("input[aria-label='Tamaño de la isla']")).toBeNull();
  });

  it("previews the island at its size", async () => {
    await show("island");
    expect(host.querySelector<HTMLElement>(".ap-stage .isl")!.style.getPropertyValue("--isl-zoom")).toBe("1");
  });

  it("shows the app background as a row with its image or none", async () => {
    await show("island");
    const row = host.querySelector(".ap-bg")!;
    expect(row.textContent).toContain("Sin imagen");
    expect(row.textContent).toContain("Elegir imagen");
  });
});

describe("Apariencia: Consumo", () => {
  const levels = () => [...host.querySelectorAll<HTMLButtonElement>("[role='radio']")].filter((b) => b.closest("[aria-label='Consumo']"));

  it("offers three levels, Completo chosen by default, and says what each keeps", async () => {
    await show("island");
    expect(levels().map((b) => b.textContent)).toEqual(["Completo", "Liviano", "Ultra ahorro"]);
    expect(levels()[0].getAttribute("aria-checked")).toBe("true");
    expect(host.textContent).toContain("Todo cargado y animado");
  });

  it("saves the chosen level and explains it", async () => {
    await show("island");
    await act(async () => levels()[2].click());
    expect(save).toHaveBeenCalledWith({ appearance: { power: "saver" } });
    await show("island", "saver");
    expect(levels()[2].getAttribute("aria-checked")).toBe("true");
    expect(host.textContent).toContain("si no los usaste hace rato");
    await show("island", "light");
    expect(host.textContent).toContain("animaciones");
    await act(async () => levels()[0].click());
    expect(save).toHaveBeenCalledWith({ appearance: { power: "normal" } });
  });
});
