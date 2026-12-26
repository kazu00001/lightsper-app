// "Funciones opcionales": one row per optional feature, with its switch, the
// facts that say where it lives and what leaves the PC, the user's real
// shortcuts, and a "Cómo se usa" panel with the steps.

import { act } from "react";
import { createRoot, type Root } from "react-dom/client";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

const hook = vi.hoisted(() => ({ useSectionSave: vi.fn() }));
const api = vi.hoisted(() => ({ secrets: { groqStatus: vi.fn() } }));
const nav = vi.hoisted(() => ({ goToSection: vi.fn() }));
vi.mock("../useSectionSave", () => hook);
vi.mock("../parts", () => ({ SectionHeader: ({ aside }: { aside?: unknown }) => aside ?? null }));
vi.mock("../../shared/api", () => api);
vi.mock("../nav", () => nav);

const AUTO = "Cortar solo al dejar de hablar";
const HOLD = "Mantener apretado para hablar";
const SEND = "Dictar y enviar";
const SOUND = "Sonidos en el dictado";
const POLISH = "Pulido con IA";
const EDIT = "Editar con la voz";
const DELAY = "Captura con espera";
const SEARCH = "Buscar dentro de las capturas";
const CLICKS = "Resaltar los clics";
const QUICK = "Pegado rápido con números";
const PAUSE = "Pausar atajos";
const NO_KEY = "Necesita tu clave de Groq. Es gratis y se guarda en esta PC.";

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

type Dictation = { autoStopSecs?: number; aiPolish?: boolean; aiPolishStyle?: string; voiceEdit?: boolean; holdToTalk?: boolean; dictateAndSend?: boolean; soundEffects?: boolean };
type Capture = { delayedCapture?: boolean; delaySecs?: number; searchText?: boolean; videoClickHighlight?: boolean };

async function show(t: Dictation = {}, hasKey: boolean | "unknown" = true, c: Capture = {}, more: { quick?: boolean; pause?: boolean } = {}): Promise<void> {
  const settings = {
    transcription: { autoStopSecs: 0, aiPolish: false, aiPolishStyle: "clean", voiceEdit: false, holdToTalk: false, dictateAndSend: false, soundEffects: false, ...t },
    capture: { delayedCapture: false, delaySecs: 3, searchText: false, videoClickHighlight: false, ...c },
    clipboard: { quickPasteNumbers: more.quick ?? false },
    app: { pauseHotkeysMenu: more.pause ?? false },
    hotkeys: { dictation: "Alt+Shift+Space", capture: "Alt+Shift+KeyS", record: "Alt+Shift+KeyR", clipboard: "Alt+Shift+KeyV", voiceEdit: "Alt+Shift+KeyM", dictateSend: "Alt+Shift+KeyE", soundEffect: "F9" },
  };
  hook.useSectionSave.mockReturnValue({ settings, state: "saved", error: null, save, track: vi.fn() });
  if (hasKey === "unknown") api.secrets.groqStatus.mockRejectedValue(new Error("no backend"));
  else api.secrets.groqStatus.mockResolvedValue({ present: hasKey, masked: hasKey ? "gsk_…abcd" : null });
  const { ExtrasSection } = await import("./Extras");
  await act(async () => root.render(<ExtrasSection />));
}

const sw = (title: string) => host.querySelector<HTMLButtonElement>(`button[role="switch"][aria-label="${title}"]`)!;
const row = (title: string) => sw(title).closest<HTMLElement>(".feat")!;
const choices = (label: string) => host.querySelector<HTMLElement>(`[role="radiogroup"][aria-label="${label}"]`);
const choice = (label: string, text: string) => Array.from(choices(label)?.querySelectorAll<HTMLButtonElement>('[role="radio"]') ?? []).find((b) => b.textContent === text)!;
const checkedChoice = (label: string) => choices(label)?.querySelector('[role="radio"][aria-checked="true"]')?.textContent;
const button = (scope: ParentNode, text: string) => Array.from(scope.querySelectorAll<HTMLButtonElement>("button")).find((b) => b.textContent?.trim() === text)!;
const click = (el: HTMLElement) => act(async () => el.click());

describe("ExtrasSection", () => {
  it("has an index with one entry per group that jumps to it", async () => {
    await show({ holdToTalk: true });
    const nav = host.querySelector<HTMLElement>('nav[aria-label="Grupos de funciones"]')!;
    const entries = [...nav.querySelectorAll<HTMLButtonElement>("button")];
    expect(entries.map((b) => b.textContent)).toEqual(["Dictado1 de 6", "Capturas0 de 2", "Grabación0 de 1", "Portapapeles0 de 1", "Bandeja0 de 1"]);
    const scrolled: Element[] = [];
    Element.prototype.scrollIntoView = function (this: Element) {
      scrolled.push(this);
    };
    await click(entries[2]);
    expect(scrolled).toHaveLength(1);
    expect(scrolled[0].querySelector("h2")?.textContent).toBe("Grabación");
    expect(entries[2].getAttribute("aria-current")).toBe("true");
  });

  it("turns the click rings for recordings on and off", async () => {
    await show();
    expect(row(CLICKS).textContent).toContain("Se ve en tus grabaciones de video");
    await click(sw(CLICKS));
    expect(save).toHaveBeenLastCalledWith({ capture: { videoClickHighlight: true } });
    await show({}, true, { videoClickHighlight: true });
    await click(sw(CLICKS));
    expect(save).toHaveBeenLastCalledWith({ capture: { videoClickHighlight: false } });
  });

  it("lists the eleven features in their groups, every one off, and counts the ones on", async () => {
    await show();
    const text = host.textContent ?? "";
    const order = ["Dictado", AUTO, HOLD, SEND, POLISH, EDIT, SOUND, "Capturas", DELAY, SEARCH, "Grabación", CLICKS, "Portapapeles", QUICK, "Bandeja", PAUSE];
    order.reduce((at, s) => {
      const i = text.indexOf(s, at);
      expect(i, s).toBeGreaterThanOrEqual(at);
      return i;
    }, 0);
    for (const t of [AUTO, HOLD, SEND, POLISH, EDIT, SOUND, DELAY, SEARCH, CLICKS, QUICK, PAUSE]) expect(sw(t).getAttribute("aria-checked"), t).toBe("false");
    expect(host.querySelector(".tally")?.textContent).toBe("0 de 11 prendidas");
  });

  it("counts the features that are on", async () => {
    await show({ aiPolish: true, autoStopSecs: 2, holdToTalk: true }, true, { searchText: true });
    expect(host.querySelector(".tally")?.textContent).toBe("4 de 11 prendidas");
    // One segment per feature; the ones that are on are lit.
    const segs = [...host.querySelectorAll(".tally__meter i")];
    expect(segs).toHaveLength(11);
    expect(segs.filter((i) => i.classList.contains("is-on"))).toHaveLength(4);
    expect(host.querySelector(".tally")?.getAttribute("aria-label")).toBe("4 de 11 prendidas");
  });

  it("turns holding the dictation shortcut on and off, and shows that shortcut", async () => {
    await show();
    expect(row(HOLD).querySelector(".facts [aria-label='Alt + Shift + Espacio']")).not.toBeNull();
    await click(sw(HOLD));
    expect(save).toHaveBeenLastCalledWith({ transcription: { holdToTalk: true } });
    await show({ holdToTalk: true });
    await click(sw(HOLD));
    expect(save).toHaveBeenLastCalledWith({ transcription: { holdToTalk: false } });
  });

  it("turns the dictate and send on and off, shows its own shortcut and, while on, leads to Atajos", async () => {
    await show();
    expect(row(SEND).querySelector(".facts [aria-label='Alt + Shift + E']")).not.toBeNull();
    await click(sw(SEND));
    expect(save).toHaveBeenLastCalledWith({ transcription: { dictateAndSend: true } });
    await show({ dictateAndSend: true });
    await click(button(row(SEND), "Cambiar el atajo"));
    expect(nav.goToSection).toHaveBeenCalledWith("hotkeys");
    await click(sw(SEND));
    expect(save).toHaveBeenLastCalledWith({ transcription: { dictateAndSend: false } });
  });

  it("turns sound effects on and off, shows their shortcut and, while on, leads to Atajos", async () => {
    await show();
    expect(row(SOUND).querySelector(".facts [aria-label='F9']")).not.toBeNull();
    await click(sw(SOUND));
    expect(save).toHaveBeenLastCalledWith({ transcription: { soundEffects: true } });
    await show({ soundEffects: true });
    await click(button(row(SOUND), "Cambiar el atajo"));
    expect(nav.goToSection).toHaveBeenCalledWith("hotkeys");
    await click(sw(SOUND));
    expect(save).toHaveBeenLastCalledWith({ transcription: { soundEffects: false } });
  });

  it("explains sound effects so nobody has to guess what they do or where the audio goes", async () => {
    await show();
    const text = row(SOUND).textContent ?? "";
    expect(text).toContain("no se escribe: se guarda como un audio aparte");
    expect(text).toContain("Soltalo y seguí hablando.");
    expect(text).toContain("con [sonido 1] en el lugar del sonido");
    expect(text).toContain("El audio se pega solo en apps que aceptan archivos, como WhatsApp, Discord o el correo");
    expect(text).toContain("«Pegarlo en el campo exacto donde estabas»");
    expect(text).toContain("Cada sonido dura hasta 30 segundos.");
  });

  it("shows the user's real shortcuts as keys", async () => {
    await show();
    expect(row(AUTO).querySelector(".facts [aria-label='Alt + Shift + Espacio']")).not.toBeNull();
    expect(row(EDIT).querySelector(".facts [aria-label='Alt + Shift + M']")).not.toBeNull();
    expect(row(QUICK).querySelector(".facts [aria-label='Alt + Shift + V']")).not.toBeNull();
  });

  it("says what goes to Groq, what stays on this PC and where each thing appears", async () => {
    await show();
    expect(row(POLISH).textContent).toContain("Manda el texto dictado a Groq");
    expect(row(EDIT).textContent).toContain("Manda el texto seleccionado y lo que decís a Groq");
    expect(row(SEARCH).textContent).toContain("Lo lee Windows: nada sale de tu PC");
    expect(row(SEARCH).textContent).toContain("Se usa en Historial, arriba");
    expect(row(DELAY).textContent).toContain("Aparece en el menú de la bandeja");
    expect(row(PAUSE).textContent).toContain("Aparece en el menú de la bandeja");
  });

  it("turns the automatic end on with 2 seconds and off with 0", async () => {
    await show();
    expect(choices("Cortar después de")).toBeNull();
    await click(sw(AUTO));
    expect(save).toHaveBeenLastCalledWith({ transcription: { autoStopSecs: 2 } });
    await show({ autoStopSecs: 3 });
    expect(sw(AUTO).getAttribute("aria-checked")).toBe("true");
    await click(sw(AUTO));
    expect(save).toHaveBeenLastCalledWith({ transcription: { autoStopSecs: 0 } });
  });

  it("offers the silence as 1,5, 2, 3 or 5 seconds and saves the chosen one", async () => {
    await show({ autoStopSecs: 3 });
    expect(Array.from(choices("Cortar después de")!.querySelectorAll('[role="radio"]')).map((b) => b.textContent)).toEqual(["1,5 s", "2 s", "3 s", "5 s"]);
    expect(checkedChoice("Cortar después de")).toBe("3 s");
    await click(choice("Cortar después de", "1,5 s"));
    expect(save).toHaveBeenLastCalledWith({ transcription: { autoStopSecs: 1.5 } });
  });

  it("shows a stored silence it does not offer as off", async () => {
    await show({ autoStopSecs: 4 });
    expect(sw(AUTO).getAttribute("aria-checked")).toBe("false");
  });

  it("turns the AI polish on and offers its style only while it is on", async () => {
    await show();
    expect(choices("Estilo")).toBeNull();
    await click(sw(POLISH));
    expect(save).toHaveBeenLastCalledWith({ transcription: { aiPolish: true } });
    await show({ aiPolish: true, aiPolishStyle: "message" });
    expect(Array.from(choices("Estilo")!.querySelectorAll('[role="radio"]')).map((b) => b.textContent)).toEqual(["Limpio", "Mensaje", "Mail"]);
    expect(checkedChoice("Estilo")).toBe("Mensaje");
    await click(choice("Estilo", "Mail"));
    expect(save).toHaveBeenLastCalledWith({ transcription: { aiPolishStyle: "mail" } });
  });

  it("shows a stored style it does not know as the plain one", async () => {
    await show({ aiPolish: true, aiPolishStyle: "formal" });
    expect(checkedChoice("Estilo")).toBe("Limpio");
  });

  it("cannot turn the Groq features on without a key, says why and leads to Transcripción", async () => {
    await show({}, false);
    expect(sw(POLISH).disabled).toBe(true);
    expect(sw(EDIT).disabled).toBe(true);
    expect((host.textContent ?? "").split(NO_KEY).length - 1).toBe(2);
    await click(button(row(POLISH), "Ir a Transcripción"));
    expect(nav.goToSection).toHaveBeenCalledWith("transcription");
  });

  it("can still turn a Groq feature off when the key is gone", async () => {
    await show({ aiPolish: true, voiceEdit: true }, false);
    expect(sw(POLISH).disabled).toBe(false);
    await click(sw(POLISH));
    expect(save).toHaveBeenLastCalledWith({ transcription: { aiPolish: false } });
    await click(sw(EDIT));
    expect(save).toHaveBeenLastCalledWith({ transcription: { voiceEdit: false } });
  });

  it("leaves the Groq features usable when the key cannot be checked", async () => {
    await show({}, "unknown");
    expect(sw(POLISH).disabled).toBe(false);
    expect(host.textContent ?? "").not.toContain(NO_KEY);
  });

  it("turns the voice edit on and, while it is on, leads to Atajos to change its shortcut", async () => {
    await show();
    await click(sw(EDIT));
    expect(save).toHaveBeenLastCalledWith({ transcription: { voiceEdit: true } });
    await show({ voiceEdit: true });
    await click(button(row(EDIT), "Cambiar el atajo"));
    expect(nav.goToSection).toHaveBeenCalledWith("hotkeys");
  });

  it("opens «Cómo se usa» with the steps, using the real shortcut", async () => {
    await show();
    const more = button(row(EDIT), "Cómo se usa");
    expect(more.getAttribute("aria-expanded")).toBe("false");
    await click(more);
    expect(more.getAttribute("aria-expanded")).toBe("true");
    const steps = Array.from(row(EDIT).querySelectorAll(".steps li")).map((li) => li.textContent);
    expect(steps[0]).toBe("Seleccioná el texto en cualquier app.");
    expect(row(EDIT).querySelector(".steps [aria-label='Alt + Shift + M']")).not.toBeNull();
    await click(more);
    expect(more.getAttribute("aria-expanded")).toBe("false");
  });

  it("opens «Cómo se usa» the first time a feature is turned on", async () => {
    await show();
    await click(sw(SEARCH));
    expect(save).toHaveBeenLastCalledWith({ capture: { searchText: true } });
    expect(button(row(SEARCH), "Cómo se usa").getAttribute("aria-expanded")).toBe("true");
  });

  it("turns the delayed capture on and saves the chosen wait, the stored one included", async () => {
    await show();
    await click(sw(DELAY));
    expect(save).toHaveBeenLastCalledWith({ capture: { delayedCapture: true } });
    await show({}, true, { delayedCapture: true, delaySecs: 7 });
    expect(Array.from(choices("Esperar")!.querySelectorAll('[role="radio"]')).map((b) => b.textContent)).toEqual(["3 s", "5 s", "7 s", "10 s"]);
    expect(checkedChoice("Esperar")).toBe("7 s");
    await click(choice("Esperar", "5 s"));
    expect(save).toHaveBeenLastCalledWith({ capture: { delaySecs: 5 } });
  });

  it("turns the search inside captures, the quick paste and the hotkey pause on and off", async () => {
    await show();
    await click(sw(SEARCH));
    expect(save).toHaveBeenLastCalledWith({ capture: { searchText: true } });
    await click(sw(QUICK));
    expect(save).toHaveBeenLastCalledWith({ clipboard: { quickPasteNumbers: true } });
    await click(sw(PAUSE));
    expect(save).toHaveBeenLastCalledWith({ app: { pauseHotkeysMenu: true } });
    await show({}, true, { searchText: true }, { quick: true, pause: true });
    await click(sw(SEARCH));
    expect(save).toHaveBeenLastCalledWith({ capture: { searchText: false } });
    await click(sw(QUICK));
    expect(save).toHaveBeenLastCalledWith({ clipboard: { quickPasteNumbers: false } });
    await click(sw(PAUSE));
    expect(save).toHaveBeenLastCalledWith({ app: { pauseHotkeysMenu: false } });
  });
});

describe("Funciones opcionales: Groq cost notes", () => {
  it("says AI polish can up to double what each dictation spends", async () => {
    await show();
    expect(row(POLISH).querySelector(".cost-note")?.textContent).toBe("Usa más tokens de Groq: cada dictado pasa también por un modelo de texto y puede gastar hasta el doble. Con la clave gratis llegás antes al límite diario.");
  });

  it("says voice edit spends by the length of the selected text", async () => {
    await show();
    expect(row(EDIT).querySelector(".cost-note")?.textContent).toBe("Usa tokens de Groq en cada edición. Cuanto más largo el texto seleccionado, más gasta: un párrafo, más o menos lo mismo que un dictado.");
  });

  it("local features carry no cost note", async () => {
    await show();
    expect(row(SEND).querySelector(".cost-note")).toBeNull();
  });
});
