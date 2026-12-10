// "Funciones opcionales": the dictation rows (the automatic end and the AI
// polish).

import { act } from "react";
import { createRoot, type Root } from "react-dom/client";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

const hook = vi.hoisted(() => ({ useSectionSave: vi.fn() }));
const api = vi.hoisted(() => ({ secrets: { groqStatus: vi.fn() } }));
vi.mock("../useSectionSave", () => hook);
vi.mock("../parts", () => ({ SectionHeader: () => null }));
vi.mock("../../shared/api", () => api);

const LABEL = "Cortar solo al dejar de hablar";
const POLISH = "Pulido con IA";
const POLISH_HINT = "Saca muletillas y arranques en falso antes de pegar. Manda el texto dictado a Groq.";
const NO_KEY_HINT = "Necesita una clave de Groq. Guardala en Transcripción.";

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

type Dictation = { autoStopSecs?: number; aiPolish?: boolean; aiPolishStyle?: string; voiceEdit?: boolean };
const EDIT = "Editar con la voz";
const EDIT_HINT = "Seleccioná un texto, apretá el atajo y decí el cambio, como «hacelo más corto». Manda el texto seleccionado y lo que dictás a Groq. El atajo se elige en Atajos.";
const SEARCH = "Buscar dentro de las capturas";

async function show(t: Dictation = {}, hasKey: boolean | "unknown" = true, searchText = false): Promise<void> {
  const settings = {
    transcription: { autoStopSecs: 0, aiPolish: false, aiPolishStyle: "clean", voiceEdit: false, ...t },
    capture: { delayedCapture: false, delaySecs: 3, searchText },
    clipboard: { quickPasteNumbers: false },
    app: { pauseHotkeysMenu: false },
  };
  hook.useSectionSave.mockReturnValue({ settings, state: "saved", error: null, save, track: vi.fn() });
  if (hasKey === "unknown") api.secrets.groqStatus.mockRejectedValue(new Error("no backend"));
  else api.secrets.groqStatus.mockResolvedValue({ present: hasKey, masked: hasKey ? "gsk_…abcd" : null });
  const { ExtrasSection } = await import("./Extras");
  await act(async () => root.render(<ExtrasSection />));
}

async function render(autoStopSecs: number): Promise<HTMLSelectElement> {
  await show({ autoStopSecs });
  return host.querySelector<HTMLSelectElement>(`select[aria-label="${LABEL}"]`)!;
}

const polishSwitch = () => host.querySelector<HTMLButtonElement>(`button[role="switch"][aria-label="${POLISH}"]`)!;
const editSwitch = () => host.querySelector<HTMLButtonElement>(`button[role="switch"][aria-label="${EDIT}"]`)!;
const styleSelect = () => host.querySelector<HTMLSelectElement>('select[aria-label="Estilo"]');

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

  it("offers the AI polish turned off, saying that the text goes to Groq", async () => {
    await show();
    const text = host.textContent ?? "";
    expect(text.indexOf(LABEL)).toBeLessThan(text.indexOf(POLISH));
    expect(text.indexOf(POLISH)).toBeLessThan(text.indexOf("Capturas"));
    expect(text).toContain(POLISH_HINT);
    expect(text).not.toContain(NO_KEY_HINT);
    expect(polishSwitch().getAttribute("aria-checked")).toBe("false");
    expect(polishSwitch().disabled).toBe(false);
    expect(styleSelect()).toBeNull();
  });

  it("turns the AI polish on", async () => {
    await show();
    await act(async () => polishSwitch().click());
    expect(save).toHaveBeenCalledTimes(1);
    expect(save).toHaveBeenCalledWith({ transcription: { aiPolish: true } });
  });

  it("shows the style only with the AI polish on, and saves the chosen one", async () => {
    await show({ aiPolish: true, aiPolishStyle: "message" });
    const select = styleSelect()!;
    expect(Array.from(select.options).map((o) => o.textContent)).toEqual(["Limpio", "Mensaje", "Mail"]);
    expect(select.selectedOptions[0].textContent).toBe("Mensaje");
    await act(async () => {
      select.value = "mail";
      select.dispatchEvent(new Event("change", { bubbles: true }));
    });
    expect(save).toHaveBeenCalledTimes(1);
    expect(save).toHaveBeenCalledWith({ transcription: { aiPolishStyle: "mail" } });
  });

  it("shows a stored style it does not know as the plain one", async () => {
    await show({ aiPolish: true, aiPolishStyle: "formal" });
    expect(styleSelect()!.selectedOptions[0].textContent).toBe("Limpio");
  });

  it("cannot turn the AI polish on without a Groq key, and says why", async () => {
    await show({}, false);
    expect(polishSwitch().disabled).toBe(true);
    const text = host.textContent ?? "";
    expect(text).toContain(NO_KEY_HINT);
    expect(text).not.toContain(POLISH_HINT);
  });

  it("can still turn the AI polish off when the key is gone", async () => {
    await show({ aiPolish: true }, false);
    expect(polishSwitch().disabled).toBe(false);
    expect(host.textContent ?? "").toContain(NO_KEY_HINT);
    await act(async () => polishSwitch().click());
    expect(save).toHaveBeenCalledWith({ transcription: { aiPolish: false } });
  });

  it("offers the voice edit turned off, saying that the selected text goes to Groq", async () => {
    await show();
    expect(editSwitch().getAttribute("aria-checked")).toBe("false");
    expect(editSwitch().disabled).toBe(false);
    expect(host.textContent ?? "").toContain(EDIT_HINT);
  });

  it("turns the voice edit on", async () => {
    await show();
    await act(async () => editSwitch().click());
    expect(save).toHaveBeenCalledTimes(1);
    expect(save).toHaveBeenCalledWith({ transcription: { voiceEdit: true } });
  });

  it("cannot turn the voice edit on without a Groq key, and says why", async () => {
    await show({}, false);
    expect(editSwitch().disabled).toBe(true);
    expect(host.textContent ?? "").not.toContain(EDIT_HINT);
    expect((host.textContent ?? "").split(NO_KEY_HINT).length - 1).toBe(2);
  });

  it("can still turn the voice edit off when the key is gone", async () => {
    await show({ voiceEdit: true }, false);
    expect(editSwitch().disabled).toBe(false);
    await act(async () => editSwitch().click());
    expect(save).toHaveBeenCalledWith({ transcription: { voiceEdit: false } });
  });

  it("offers the search inside captures turned off, saying that the text stays on this PC", async () => {
    await show();
    const sw = host.querySelector<HTMLButtonElement>(`button[role="switch"][aria-label="${SEARCH}"]`)!;
    expect(sw.getAttribute("aria-checked")).toBe("false");
    const text = host.textContent ?? "";
    expect(text).toContain("Lee el texto de tus capturas para encontrarlas en Historial. Un video se encuentra solo por lo que se dijo, si tiene transcripción. Todo queda en esta PC.");
    expect(text.indexOf("Capturas")).toBeLessThan(text.indexOf(SEARCH));
    expect(text.indexOf(SEARCH)).toBeLessThan(text.indexOf("Portapapeles"));
    await act(async () => sw.click());
    expect(save).toHaveBeenCalledWith({ capture: { searchText: true } });
  });

  it("shows the search inside captures turned on, and turns it off", async () => {
    await show({}, true, true);
    const sw = host.querySelector<HTMLButtonElement>(`button[role="switch"][aria-label="${SEARCH}"]`)!;
    expect(sw.getAttribute("aria-checked")).toBe("true");
    await act(async () => sw.click());
    expect(save).toHaveBeenCalledWith({ capture: { searchText: false } });
  });

  it("leaves the AI polish usable when the key cannot be checked", async () => {
    await show({}, "unknown");
    expect(polishSwitch().disabled).toBe(false);
    expect(host.textContent ?? "").toContain(POLISH_HINT);
  });
});
