// "Funciones opcionales": the row that lets a dictation end by itself.

import { act } from "react";
import { createRoot, type Root } from "react-dom/client";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

const hook = vi.hoisted(() => ({ useSectionSave: vi.fn() }));
vi.mock("../useSectionSave", () => hook);
vi.mock("../parts", () => ({ SectionHeader: () => null }));

const LABEL = "Cortar solo al dejar de hablar";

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

async function render(autoStopSecs: number): Promise<HTMLSelectElement> {
  const settings = {
    transcription: { autoStopSecs },
    capture: { delayedCapture: false, delaySecs: 3 },
    clipboard: { quickPasteNumbers: false },
    app: { pauseHotkeysMenu: false },
  };
  hook.useSectionSave.mockReturnValue({ settings, state: "saved", error: null, save, track: vi.fn() });
  const { ExtrasSection } = await import("./Extras");
  await act(async () => root.render(<ExtrasSection />));
  return host.querySelector<HTMLSelectElement>(`select[aria-label="${LABEL}"]`)!;
}

describe("ExtrasSection", () => {
  it("opens with the dictation group, and the automatic end turned off", async () => {
    const select = await render(0);
    const text = host.textContent ?? "";
    expect(text.indexOf("Dictado")).toBeGreaterThanOrEqual(0);
    expect(text.indexOf("Dictado")).toBeLessThan(text.indexOf("Capturas"));
    expect(text).toContain("Termina el dictado y pega cuando dejás de hablar. Con música u otras voces de fondo puede no cortar.");
    expect(select.selectedOptions[0].textContent).toBe("No");
    expect(Array.from(select.options).map((o) => o.textContent)).toEqual(["No", "1,5 segundos", "2 segundos", "3 segundos", "5 segundos"]);
  });

  it("shows the stored silence", async () => {
    const select = await render(2);
    expect(select.selectedOptions[0].textContent).toBe("2 segundos");
  });

  it("saves the chosen silence as a number of seconds", async () => {
    const select = await render(0);
    await act(async () => {
      select.value = "1.5";
      select.dispatchEvent(new Event("change", { bubbles: true }));
    });
    expect(save).toHaveBeenCalledTimes(1);
    expect(save).toHaveBeenCalledWith({ transcription: { autoStopSecs: 1.5 } });
  });
});
