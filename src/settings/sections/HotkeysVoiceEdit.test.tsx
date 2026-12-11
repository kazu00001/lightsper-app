// "Atajos": the optional "Editar con la voz" hotkey shows only while its
// switch is on, like "Dictar y enviar".

import { act } from "react";
import { createRoot, type Root } from "react-dom/client";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

const hook = vi.hoisted(() => ({ useSectionSave: vi.fn() }));
const api = vi.hoisted(() => ({ hotkeys: { status: vi.fn() }, settingsApi: { defaults: vi.fn() } }));
vi.mock("../useSectionSave", () => hook);
vi.mock("../../shared/api", () => api);
const nav = vi.hoisted(() => ({ goToSection: vi.fn() }));
vi.mock("../nav", () => nav);
vi.mock("../parts", () => ({ Notice: () => null, SectionHeader: () => null, isBusy: () => false, useAppStatus: () => null }));
vi.mock("../HotkeyField", () => ({
  HotkeyField: (p: { action: string; value: string; defaultAccel?: string }) => (
    <span data-action={p.action} data-default={p.defaultAccel ?? ""}>
      {p.value}
    </span>
  ),
}));

const HOTKEYS = {
  dictation: "Alt+Shift+Space",
  capture: "Alt+Shift+KeyS",
  record: "Alt+Shift+KeyR",
  clipboard: "Alt+Shift+KeyV",
  replay: "Alt+Shift+KeyB",
  dictateSend: "Alt+Shift+KeyE",
  voiceEdit: "F8",
  printScreenTakeover: false,
};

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

async function show(voiceEdit: boolean): Promise<void> {
  const settings = { hotkeys: HOTKEYS, transcription: { holdToTalk: false, dictateAndSend: false, voiceEdit } };
  hook.useSectionSave.mockReturnValue({ settings, state: "saved", error: null, save: vi.fn(), track: vi.fn() });
  api.hotkeys.status.mockResolvedValue({ paused: false });
  api.settingsApi.defaults.mockResolvedValue({ hotkeys: { ...HOTKEYS, voiceEdit: "Alt+Shift+KeyM" } });
  const { HotkeysSection } = await import("./Hotkeys");
  await act(async () => root.render(<HotkeysSection />));
}

const field = () => host.querySelector<HTMLElement>('[data-action="voiceEdit"]');

describe("HotkeysSection, the voice edit hotkey", () => {
  it("is not listed while the voice edit is off", async () => {
    await show(false);
    expect(field()).toBeNull();
    expect(host.textContent ?? "").not.toContain("Editar con la voz");
    // The base hotkeys are there as before.
    expect(host.querySelector('[data-action="dictation"]')?.textContent).toBe("Alt+Shift+Space");
  });

  it("is listed with its combination and its default while the voice edit is on", async () => {
    await show(true);
    expect(field()?.textContent).toBe("F8");
    expect(field()?.dataset.default).toBe("Alt+Shift+KeyM");
    expect(host.textContent ?? "").toContain("Editar con la voz");
    expect(host.textContent ?? "").toContain("Se activa en Funciones opcionales.");
    const link = Array.from(host.querySelectorAll<HTMLButtonElement>(".section-link")).find((b) => b.textContent === "Funciones opcionales")!;
    await act(async () => link.click());
    expect(nav.goToSection).toHaveBeenCalledWith("extras");
  });

  it("leads from the replay hotkey to Capturas y video, where the replay is turned on", async () => {
    await show(false);
    const link = Array.from(host.querySelectorAll<HTMLButtonElement>(".section-link")).find((b) => b.textContent === "Capturas y video")!;
    await act(async () => link.click());
    expect(nav.goToSection).toHaveBeenCalledWith("capture");
  });
});

describe("HotkeysSection, how to change a hotkey", () => {
  it("explains it above the hotkeys, as steps under the keyboard", async () => {
    await show(false);
    const guide = host.querySelector<HTMLElement>(".hk-guide")!;
    expect(guide).not.toBeNull();
    const steps = [...guide.querySelectorAll(".hk-guide__step")].map((s) => s.textContent);
    expect(steps).toEqual(["Hacé clic en un atajo", "Presioná la combinación nueva", "EscCancela"]);
    expect(guide.textContent).toContain("Cada atajo tiene que ser distinto");
    const firstRow = host.querySelector('[data-action="dictation"]')!;
    expect(guide.compareDocumentPosition(firstRow) & Node.DOCUMENT_POSITION_FOLLOWING).toBeTruthy();
  });
});
