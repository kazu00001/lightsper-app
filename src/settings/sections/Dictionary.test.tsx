// "Agregar" is busy while the rule is being stored, so a second Enter or
// click does not add it twice, and a suggestion never adds a second rule for
// a word. Focus never falls to the page: leaving the editor, deleting a rule
// or settling a suggestion moves it to the next row, or to the add field.
// Each rule's keys are named after the rule, and a refused add is announced.

import { act } from "react";
import { createRoot, type Root } from "react-dom/client";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import type { DictRule } from "../../shared/types";

const api = vi.hoisted(() => ({
  dictation: { dictList: vi.fn(), dictAdd: vi.fn(), dictUpdate: vi.fn(), dictDelete: vi.fn(), learnSuggestions: vi.fn(), learnDismiss: vi.fn() },
}));
vi.mock("../../shared/api", () => api);
vi.mock("../useSectionSave", () => ({
  errorText: (_e: unknown, fallback = "error") => fallback,
  useSectionSave: () => ({ state: "saved", error: null, save: () => {}, track: <T,>(p: Promise<T>) => p.catch(() => undefined) }),
}));
vi.mock("../parts", async () => {
  const { Notice, EmptyState, LoadingRow, ConfirmIconButton } = await vi.importActual<typeof import("../parts")>("../parts");
  return { Notice, EmptyState, LoadingRow, ConfirmIconButton, SectionHeader: () => null };
});

const rule: DictRule = { id: "r1", from: "lait esper", to: "Lightsper", enabled: true };

let root: Root;
let host: HTMLDivElement;

async function render() {
  const { DictionarySection } = await import("./Dictionary");
  await act(async () => root.render(<DictionarySection />));
}
async function type(input: HTMLInputElement, value: string) {
  const setter = Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, "value")!.set!;
  await act(async () => {
    setter.call(input, value);
    input.dispatchEvent(new Event("input", { bubbles: true }));
  });
}
const addKey = () => host.querySelector<HTMLButtonElement>('form.dict-add button[type="submit"]')!;

beforeEach(() => {
  (globalThis as unknown as { IS_REACT_ACT_ENVIRONMENT: boolean }).IS_REACT_ACT_ENVIRONMENT = true;
  for (const f of Object.values(api.dictation)) f.mockReset();
  api.dictation.dictList.mockResolvedValue([rule]);
  api.dictation.learnSuggestions.mockResolvedValue({ corrections: [], words: [] });
  host = document.createElement("div");
  document.body.appendChild(host);
  root = createRoot(host);
});

afterEach(() => {
  act(() => root.unmount());
  host.remove();
});

const byLabel = (label: string) => host.querySelector<HTMLButtonElement>(`[aria-label="${label}"]`);

describe("DictionarySection suggestions", () => {
  beforeEach(() => {
    api.dictation.learnSuggestions.mockResolvedValue({
      corrections: [{ from: "light super", to: "Lightsper", seen: 2 }],
      words: [{ word: "Kubernetes", seen: 4 }],
    });
  });

  it("offers fixes you repeat and words you keep saying", async () => {
    await render();
    expect(host.textContent).toContain("Sugerencias");
    expect(host.textContent).toContain("light super");
    expect(host.textContent).toContain("La corregiste 2 veces");
    expect(host.textContent).toContain("Kubernetes");
    expect(host.textContent).toContain("La dijiste 4 veces");
  });

  it("adds an accepted fix as a rule and stops offering it", async () => {
    api.dictation.dictAdd.mockResolvedValue({ id: "r2", from: "light super", to: "Lightsper", enabled: true });
    await render();
    await act(async () => byLabel("Agregar «light super → Lightsper»")!.click());
    expect(api.dictation.dictAdd).toHaveBeenCalledWith("light super", "Lightsper");
    expect(byLabel("Agregar «light super → Lightsper»")).toBeNull();
    expect(host.textContent).toContain("Tus reglas (2)");
  });

  it("adds an accepted word as itself, so the model spells it right", async () => {
    api.dictation.dictAdd.mockResolvedValue({ id: "r3", from: "Kubernetes", to: "Kubernetes", enabled: true });
    await render();
    await act(async () => byLabel("Agregar «Kubernetes»")!.click());
    expect(api.dictation.dictAdd).toHaveBeenCalledWith("Kubernetes", "Kubernetes");
  });

  it("ignores a suggestion for good", async () => {
    api.dictation.learnDismiss.mockResolvedValue(true);
    await render();
    await act(async () => byLabel("Ignorar «Kubernetes»")!.click());
    expect(api.dictation.learnDismiss).toHaveBeenCalledWith("Kubernetes", "");
    expect(host.textContent).not.toContain("Kubernetes");
  });

  it("shows nothing when there is nothing to suggest", async () => {
    api.dictation.learnSuggestions.mockResolvedValue({ corrections: [], words: [] });
    await render();
    expect(host.textContent).not.toContain("Sugerencias");
  });

  it("adds an accepted fix once while the first add is still saving", async () => {
    api.dictation.dictAdd.mockReturnValue(new Promise<DictRule>(() => {}));
    await render();
    const add = byLabel("Agregar «light super → Lightsper»")!;
    await act(async () => add.click());
    await act(async () => add.click());
    expect(api.dictation.dictAdd).toHaveBeenCalledTimes(1);
  });

  it("adds no second rule for a word you already added by hand", async () => {
    api.dictation.dictAdd.mockResolvedValue({ id: "r2", from: "Light Super", to: "Lightsper", enabled: true });
    await render();
    const [from, to] = Array.from(host.querySelectorAll<HTMLInputElement>("form.dict-add input"));
    await type(from, "Light Super");
    await type(to, "Lightsper");
    await act(async () => addKey().click());
    expect(host.textContent).toContain("Tus reglas (2)");

    await act(async () => byLabel("Agregar «light super → Lightsper»")!.click());
    expect(api.dictation.dictAdd).toHaveBeenCalledTimes(1);
    expect(byLabel("Agregar «light super → Lightsper»")).toBeNull();
    expect(host.textContent).toContain("Tus reglas (2)");
  });

  it("moves focus to the next suggestion once one is settled, then to the add field", async () => {
    api.dictation.dictAdd.mockResolvedValue({ id: "r2", from: "light super", to: "Lightsper", enabled: true });
    api.dictation.learnDismiss.mockResolvedValue(true);
    await render();
    const add = byLabel("Agregar «light super → Lightsper»")!;
    add.focus();
    await act(async () => add.click());
    expect(document.activeElement).toBe(byLabel("Agregar «Kubernetes»"));

    const ignore = byLabel("Ignorar «Kubernetes»")!;
    ignore.focus();
    await act(async () => ignore.click());
    expect(host.textContent).not.toContain("Sugerencias");
    expect(document.activeElement).toBe(host.querySelector("#dict-from"));
  });
});

describe("DictionarySection", () => {
  it("adds a rule once while the first add is still saving", async () => {
    let resolve!: (r: DictRule) => void;
    api.dictation.dictAdd.mockReturnValue(new Promise<DictRule>((r) => (resolve = r)));
    await render();
    const [from, to] = Array.from(host.querySelectorAll<HTMLInputElement>("form.dict-add input"));
    await type(from, "jitjab");
    await type(to, "GitHub");

    await act(async () => addKey().click());
    expect(addKey().getAttribute("aria-busy")).toBe("true");
    await act(async () => host.querySelector<HTMLFormElement>("form.dict-add")!.requestSubmit());
    expect(api.dictation.dictAdd).toHaveBeenCalledTimes(1);

    await act(async () => resolve({ id: "r2", from: "jitjab", to: "GitHub", enabled: true }));
    expect(addKey().getAttribute("aria-busy")).toBeNull();
    expect(host.textContent).toContain("GitHub");
  });

  it("returns focus to the rule's edit key when its editor is cancelled", async () => {
    await render();
    const edit = () => host.querySelector<HTMLButtonElement>('[data-edit="r1"]')!;
    await act(async () => edit().click());
    expect(edit()).toBeNull();
    const cancel = Array.from(host.querySelectorAll("button")).find((b) => b.textContent === "Cancelar")!;
    await act(async () => cancel.click());
    expect(document.activeElement).toBe(edit());
  });

  it("announces why a rule cannot be added", async () => {
    await render();
    const form = host.querySelector<HTMLFormElement>("form.dict-add")!;
    await act(async () => form.requestSubmit());
    expect(host.querySelector('[role="alert"]')?.textContent).toBe("Completá la palabra detectada y la corrección.");

    const [from, to] = Array.from(form.querySelectorAll("input"));
    await type(from, "lait esper");
    await type(to, "Light Sper");
    await act(async () => form.requestSubmit());
    expect(host.querySelector('[role="alert"]')?.textContent).toBe("Ya hay una regla para «lait esper». Editala en la lista.");
  });

  it("names each rule's switch, edit and delete keys after the rule", async () => {
    api.dictation.dictList.mockResolvedValue([rule, { id: "r2", from: "Kubernetes", to: "Kubernetes", enabled: false }]);
    api.dictation.dictUpdate.mockResolvedValue(true);
    await render();
    const switches = () => Array.from(host.querySelectorAll<HTMLButtonElement>('[role="switch"]'));
    expect(switches().map((s) => s.getAttribute("aria-label"))).toEqual(["Regla «lait esper → Lightsper»", "Regla «Kubernetes»"]);
    expect(byLabel("Editar «lait esper → Lightsper»")).toBe(host.querySelector('[data-edit="r1"]'));
    expect(byLabel("Borrar «Kubernetes»")).not.toBeNull();

    // The name stays put when the switch flips; the state is aria-checked's job.
    await act(async () => switches()[0].click());
    expect(switches()[0].getAttribute("aria-checked")).toBe("false");
    expect(switches()[0].getAttribute("aria-label")).toBe("Regla «lait esper → Lightsper»");
  });

  it("moves focus to the next rule once one is deleted, then the one above, then the add field", async () => {
    api.dictation.dictList.mockResolvedValue([
      rule,
      { id: "r2", from: "jitjab", to: "GitHub", enabled: true },
      { id: "r3", from: "Kubernetes", to: "Kubernetes", enabled: true },
    ]);
    api.dictation.dictDelete.mockResolvedValue(true);
    await render();
    const remove = async (name: string) => {
      const key = byLabel(`Borrar ${name}`)!;
      key.focus();
      await act(async () => key.click());
      await act(async () => byLabel(`Confirmar: borrar ${name}`)!.click());
    };
    const edit = (id: string) => host.querySelector(`[data-edit="${id}"]`);

    await remove("«jitjab → GitHub»");
    expect(document.activeElement).toBe(edit("r3"));
    await remove("«Kubernetes»");
    expect(document.activeElement).toBe(edit("r1"));
    await remove("«lait esper → Lightsper»");
    expect(host.textContent).toContain("Todavía no hay reglas");
    expect(document.activeElement).toBe(host.querySelector("#dict-from"));
    expect(api.dictation.dictDelete).toHaveBeenCalledTimes(3);
  });
});
