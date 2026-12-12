// "Agregar" is busy while the rule is being stored, so a second Enter or
// click does not add it twice; leaving the rule editor returns focus to the row.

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
});
