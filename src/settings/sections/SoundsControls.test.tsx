// Sonidos: listening to the chosen pair and setting the volume.

import { act } from "react";
import { createRoot, type Root } from "react-dom/client";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

const hook = vi.hoisted(() => ({ useSectionSave: vi.fn(), save: vi.fn() }));
const sounds = vi.hoisted(() => ({ playSound: vi.fn(), warmUpSounds: vi.fn(), resolvePair: (id: string) => id }));
vi.mock("../useSectionSave", () => ({ useSectionSave: hook.useSectionSave }));
vi.mock("../parts", () => ({ SectionHeader: () => null }));
vi.mock("../../shared/sounds", () => ({
  ...sounds,
  SOUND_PAIRS: [{ id: "original", name: "Lightsper original", description: "El de siempre." }],
}));

let root: Root;
let host: HTMLDivElement;
beforeEach(() => {
  (globalThis as unknown as { IS_REACT_ACT_ENVIRONMENT: boolean }).IS_REACT_ACT_ENVIRONMENT = true;
  vi.useFakeTimers();
  hook.save.mockReset();
  sounds.playSound.mockReset();
  hook.useSectionSave.mockReturnValue({
    settings: { sounds: { enabled: true, pair: "original", volume: 0.6 } },
    state: "saved",
    error: null,
    save: hook.save,
    track: vi.fn(),
  });
  host = document.createElement("div");
  document.body.appendChild(host);
  root = createRoot(host);
});
afterEach(() => {
  act(() => root.unmount());
  host.remove();
  vi.useRealTimers();
});

async function show() {
  const { SoundsSection } = await import("./Sounds");
  await act(async () => root.render(<SoundsSection />));
}
const button = (name: string) => [...host.querySelectorAll("button")].find((b) => b.getAttribute("aria-label") === name || b.textContent === name);

describe("Sonidos: escuchar el par elegido", () => {
  it("plays the start or the end and lights the one playing for a moment", async () => {
    await show();
    const start = button("Escuchar el inicio")!;
    await act(async () => start.click());
    expect(sounds.playSound).toHaveBeenCalledWith("original", true, 0.6);
    expect(start.classList.contains("is-playing")).toBe(true);
    await act(async () => vi.advanceTimersByTime(700));
    expect(start.classList.contains("is-playing")).toBe(false);
    await act(async () => button("Escuchar el fin")!.click());
    expect(sounds.playSound).toHaveBeenLastCalledWith("original", false, 0.6);
  });
});

describe("Sonidos: volumen", () => {
  it("shows the level as lit bars and a value", async () => {
    await show();
    const meter = host.querySelector<HTMLElement>('[role="slider"][aria-label="Volumen"]')!;
    expect(meter.getAttribute("aria-valuenow")).toBe("60");
    expect(meter.getAttribute("aria-valuetext")).toBe("60 %");
    expect(meter.querySelectorAll(".vol-bar")).toHaveLength(10);
    expect(meter.querySelectorAll(".vol-bar.is-lit")).toHaveLength(6);
  });

  it("sets the level from a bar, saves it and plays the start at that level", async () => {
    await show();
    const bars = host.querySelectorAll<HTMLElement>(".vol-bar");
    await act(async () => bars[2].dispatchEvent(new MouseEvent("pointerdown", { bubbles: true })));
    await act(async () => window.dispatchEvent(new MouseEvent("pointerup", { bubbles: true })));
    expect(hook.save).toHaveBeenCalledWith({ sounds: { volume: 0.3 } });
    expect(sounds.playSound).toHaveBeenLastCalledWith("original", true, 0.3);
  });

  it("moves 10 % per arrow and saves it", async () => {
    await show();
    const meter = host.querySelector<HTMLElement>('[role="slider"]')!;
    await act(async () => meter.dispatchEvent(new KeyboardEvent("keydown", { key: "ArrowRight", bubbles: true })));
    expect(meter.getAttribute("aria-valuenow")).toBe("70");
    expect(hook.save).toHaveBeenLastCalledWith({ sounds: { volume: 0.7 } });
    await act(async () => meter.dispatchEvent(new KeyboardEvent("keydown", { key: "Home", bubbles: true })));
    expect(meter.getAttribute("aria-valuenow")).toBe("0");
    expect(meter.getAttribute("aria-valuetext")).toBe("Sin sonido");
  });
});
