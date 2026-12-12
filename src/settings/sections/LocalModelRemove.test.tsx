// Transcripción › Modelo local: removing the model shows it happening (the
// download bar, emptying) and then says it is gone and how much it freed.

import { act } from "react";
import { createRoot, type Root } from "react-dom/client";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

const SIZE = 601_882_624; // 574.0 MB
const hook = vi.hoisted(() => ({ useSectionSave: vi.fn() }));
const api = vi.hoisted(() => ({
  dictation: {
    localModelStatus: vi.fn(),
    localModelRemove: vi.fn(),
    localModelInstall: vi.fn(() => Promise.resolve(true)),
  },
}));
vi.mock("../useSectionSave", () => ({ ...hook, errorText: (_e: unknown, f = "No se pudo quitar el modelo.") => f }));
vi.mock("../parts", () => ({
  SectionHeader: () => null,
  DeviceSelect: () => null,
  ExternalLinkButton: () => null,
  Notice: ({ children }: { children: unknown }) => <p className="notice">{children as never}</p>,
  ProgressBar: () => null,
  useEvent: () => {},
}));
vi.mock("../GroqKeyField", () => ({ GroqKeyField: () => null }));
vi.mock("../MicTest", () => ({ MicTest: () => null }));
vi.mock("../../shared/api", () => api);

let root: Root;
let host: HTMLDivElement;
beforeEach(() => {
  (globalThis as unknown as { IS_REACT_ACT_ENVIRONMENT: boolean }).IS_REACT_ACT_ENVIRONMENT = true;
  vi.useFakeTimers();
  api.dictation.localModelStatus.mockResolvedValue({
    installed: true,
    legacy: false,
    model: "lightsper",
    version: "v1",
    sizeBytes: SIZE,
    installing: false,
    progress: null,
    error: null,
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
  const transcription = {
    engine: "local",
    groqModel: "whisper-large-v3-turbo",
    localModel: "lightsper",
    language: "es",
    micDevice: null,
    keepMicReady: false,
    autoCopy: true,
    autoPaste: true,
    streamChunks: false,
    trimSilence: true,
  };
  hook.useSectionSave.mockReturnValue({ settings: { transcription, hotkeys: { dictation: "Alt+Space" } }, state: "saved", error: null, save: vi.fn(), track: vi.fn() });
  const { TranscriptionSection } = await import("./Transcription");
  await act(async () => root.render(<TranscriptionSection />));
}

const button = (name: string) => [...host.querySelectorAll("button")].find((b) => b.textContent === name);
async function confirmRemove() {
  await act(async () => button("Quitar")!.click());
  await act(async () => button("¿Quitar el modelo?")!.click());
}

describe("Modelo local: tamaño y memoria", () => {
  it("says the real download size and the memory it keeps while in use", async () => {
    await show();
    expect(host.textContent).toContain("Se descarga una sola vez (unos 680 MB)");
    expect(host.textContent).toContain("Mientras dictás queda cargado y usa unos 1 GB de memoria");
    expect(host.textContent).toContain("se libera solo al rato de no usarlo");
    expect(host.textContent).not.toContain("1,6 GB");
  });
});

describe("Lightsper Model", () => {
  it("is the one local model: named, explained, nothing to choose", async () => {
    await show();
    expect(host.textContent).toContain("Lightsper Model");
    expect(host.textContent).toContain("Lightsper Model v1");
    expect(host.textContent).toContain("Basado en Parakeet TDT v3 de NVIDIA (CC BY 4.0)");
    expect(host.textContent).not.toContain("Whisper");
    expect(host.querySelector('[aria-label="Modelo local"]')).toBeNull();
  });

  it("keeps dictating with an older model and offers Lightsper Model", async () => {
    api.dictation.localModelStatus.mockResolvedValue({ installed: false, legacy: true, model: "lightsper", version: "v1", sizeBytes: SIZE, installing: false, progress: null, error: null });
    await show();
    expect(host.textContent).toContain("Estás dictando con un modelo anterior");
    expect(host.textContent).not.toContain("Sin un modelo instalado");
    expect(button("Instalar Lightsper Model")).toBeDefined();
  });
});

describe("Modelo local: quitar", () => {
  it("shows the model being removed, then that it is gone and what it freed", async () => {
    api.dictation.localModelRemove.mockResolvedValue(true);
    await show();
    expect(host.textContent).toContain("Instalado");
    await confirmRemove();
    expect(api.dictation.localModelRemove).toHaveBeenCalledTimes(1);
    expect(host.textContent).toContain("Quitando «Lightsper Model»");
    expect(host.querySelector('[role="progressbar"][aria-label="Quitando el modelo local"]')).not.toBeNull();

    await act(async () => vi.advanceTimersByTime(1000));
    expect(host.querySelector('[role="progressbar"]')).toBeNull();
    expect(host.textContent).toContain("Modelo quitado · 574.0 MB liberados");
    expect(button("Instalar Lightsper Model")).toBeDefined();
    // The "nothing installed" warning waits until the confirmation has gone.
    expect(host.textContent).not.toContain("Sin un modelo instalado");

    await act(async () => vi.advanceTimersByTime(5000));
    expect(host.textContent).not.toContain("Modelo quitado");
    expect(button("Instalar Lightsper Model")).toBeDefined();
  });

  it("says why when it cannot remove it, and the model stays", async () => {
    api.dictation.localModelRemove.mockRejectedValue(new Error("in use"));
    await show();
    await confirmRemove();
    await act(async () => vi.advanceTimersByTime(1000));
    expect(host.textContent).toContain("No se pudo quitar el modelo.");
    expect(host.textContent).not.toContain("Modelo quitado");
    expect(host.textContent).toContain("Instalado");
  });
});
