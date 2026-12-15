// Consumo: its own section, two levels, and under each one what it takes
// away, so nobody picks a level blind.

import { act } from "react";
import { createRoot, type Root } from "react-dom/client";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

const hook = vi.hoisted(() => ({ useSectionSave: vi.fn() }));
vi.mock("../useSectionSave", () => hook);
vi.mock("../parts", () => ({ SectionHeader: () => null }));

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

async function show(power?: string) {
  const settings = { appearance: { power } };
  hook.useSectionSave.mockReturnValue({ settings, state: "saved", error: null, save, track: vi.fn() });
  const { PowerSection } = await import("./Power");
  await act(async () => root.render(<PowerSection />));
}
const levels = () => [...host.querySelectorAll<HTMLButtonElement>("[role='radiogroup'][aria-label='Nivel de consumo'] [role='radio']")];
const card = (i: number) => levels()[i].closest(".power-card")!;

describe("Consumo", () => {
  it("offers Completo and Liviano, Completo by default", async () => {
    await show(undefined);
    expect(levels().map((b) => b.querySelector("strong")!.textContent)).toEqual(["Completo", "Liviano"]);
    expect(levels().map((b) => b.getAttribute("aria-checked"))).toEqual(["true", "false"]);
    expect(host.textContent).toContain("Todas las funciones andan en los dos niveles");
    expect(host.textContent).not.toContain("Ultra ahorro");
  });

  it("shows a level saved as Ultra ahorro, now merged, as Liviano", async () => {
    await show("saver");
    expect(levels().map((b) => b.getAttribute("aria-checked"))).toEqual(["false", "true"]);
  });

  it("says under each level what it takes away", async () => {
    await show("normal");
    expect(card(0).textContent).toContain("No quita nada");
    expect(card(1).textContent).toContain("Quita");
    expect(card(1).textContent).toContain("animaciones");
    expect(card(1).textContent).toContain("medidor de voz en vivo");
    expect(card(1).textContent).toContain("el modelo para dictar sin internet");
    expect(card(1).textContent).toContain("Todas las ventanas se siguen abriendo al instante");
  });

  it("saves the chosen level and marks it", async () => {
    await show("normal");
    await act(async () => levels()[1].click());
    expect(save).toHaveBeenCalledWith({ appearance: { power: "light" } });
    await show("light");
    expect(levels()[1].getAttribute("aria-checked")).toBe("true");
    expect(card(1).classList.contains("is-on")).toBe(true);
    await act(async () => levels()[0].click());
    expect(save).toHaveBeenCalledWith({ appearance: { power: "normal" } });
  });

  it("moves the choice with the arrow keys", async () => {
    await show("normal");
    await act(async () => levels()[0].dispatchEvent(new KeyboardEvent("keydown", { key: "ArrowDown", bubbles: true })));
    expect(save).toHaveBeenCalledWith({ appearance: { power: "light" } });
    await show("light");
    await act(async () => levels()[1].dispatchEvent(new KeyboardEvent("keydown", { key: "ArrowUp", bubbles: true })));
    expect(save).toHaveBeenCalledWith({ appearance: { power: "normal" } });
  });
});
