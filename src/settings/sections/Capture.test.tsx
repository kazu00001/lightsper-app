// Capturas y video: three tool tabs (Captura, Video, Hacia atrás), each with
// its own panel; choices drawn as pictures save the same settings as before.

import { act } from "react";
import { createRoot, type Root } from "react-dom/client";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

const hook = vi.hoisted(() => ({ useSectionSave: vi.fn() }));
vi.mock("../useSectionSave", () => ({ ...hook, errorText: (_e: unknown, f: string) => f }));
vi.mock("../parts", () => ({
  SectionHeader: ({ aside }: { aside?: unknown }) => <header>{aside as never}</header>,
  ColorField: () => null,
  DeviceSelect: ({ label }: { label: string }) => <span data-device={label} />,
  Notice: ({ children }: { children: unknown }) => <p>{children as string}</p>,
  ProgressBar: () => null,
  useEvent: () => {},
}));
vi.mock("@tauri-apps/plugin-dialog", () => ({ open: vi.fn() }));
vi.mock("../../shared/api", () => ({
  app: { dataDirs: () => Promise.resolve({ videos: "C:\\Videos" }), openPath: vi.fn() },
  recording: {
    toolStatus: () => new Promise(() => {}),
    installTools: vi.fn(),
    replayState: () => Promise.resolve({ running: true, bufferedSecs: 12, error: null }),
  },
}));

let root: Root;
let host: HTMLDivElement;
const save = vi.fn();
beforeEach(() => {
  (globalThis as unknown as { IS_REACT_ACT_ENVIRONMENT: boolean }).IS_REACT_ACT_ENVIRONMENT = true;
  host = document.createElement("div");
  document.body.appendChild(host);
  root = createRoot(host);
  vi.clearAllMocks();
});
afterEach(() => {
  act(() => root.unmount());
  host.remove();
});

async function show(over: { replay?: object; capture?: object; clipboard?: object; engine?: string } = {}) {
  const settings = {
    capture: {
      copyOnRelease: true,
      selectionColor: "#ffffff",
      videoAudio: "mic",
      videoMicDevice: null,
      videoSystemDevice: null,
      videoFps: 30,
      videoShowCursor: true,
      keepCopiedCaptures: false,
      copiedCapturesDays: 7,
      ...over.capture,
    },
    replay: { enabled: false, folder: null, durationSecs: 30, audio: "both", ...over.replay },
    hotkeys: { capture: "Alt+Shift+S", record: "Alt+Shift+R", replay: "Alt+Shift+B" },
    clipboard: { transcribeVideoVoice: false, includeTranscriptOnCopy: false, ...over.clipboard },
    transcription: { engine: over.engine ?? "groq" },
  };
  hook.useSectionSave.mockReturnValue({ settings, state: "saved", error: null, save, track: vi.fn() });
  const { CaptureSection } = await import("./Capture");
  await act(async () => root.render(<CaptureSection />));
}
const tabs = () => [...host.querySelectorAll<HTMLButtonElement>("[role='tab']")];
const picks = (label: string) => [...host.querySelectorAll<HTMLButtonElement>(`[aria-label='${label}'] [role='radio']`)];
const byText = (list: HTMLButtonElement[], t: string) => list.find((b) => b.textContent?.includes(t))!;

describe("Capturas y video: tool tabs", () => {
  it("shows the three tools with Captura open", async () => {
    await show();
    expect(tabs().map((t) => t.querySelector("b")?.textContent)).toEqual(["Captura", "Video", "Hacia atrás"]);
    expect(tabs()[0].getAttribute("aria-selected")).toBe("true");
    expect(host.textContent).toContain("Al soltar el recuadro");
    expect(host.textContent).not.toContain("Qué se escucha");
  });

  it("opens the Video panel when its tab is touched", async () => {
    await show();
    await act(async () => tabs()[1].click());
    expect(tabs()[1].getAttribute("aria-selected")).toBe("true");
    expect(host.textContent).toContain("Qué se escucha");
    expect(host.textContent).not.toContain("Al soltar el recuadro");
  });
});

describe("Capturas y video: Captura", () => {
  it("saves «Abrir el editor» as copy-on-release off", async () => {
    await show();
    const after = picks("Al soltar el recuadro");
    expect(after.map((b) => b.querySelector("b")?.textContent)).toEqual(["Copiar al instante", "Abrir el editor"]);
    expect(after[0].getAttribute("aria-checked")).toBe("true");
    await act(async () => after[1].click());
    expect(save).toHaveBeenCalledWith({ capture: { copyOnRelease: false } });
  });

  it("asks when to delete old copies only while the history is on", async () => {
    await show();
    expect(host.querySelector("[aria-label='Borrar copias viejas']")).toBeNull();
    await show({ capture: { keepCopiedCaptures: true } });
    expect(host.querySelector("[aria-label='Borrar copias viejas']")).not.toBeNull();
  });
});

describe("Capturas y video: Video", () => {
  it("chooses what is heard by picture and shows the matching devices", async () => {
    await show();
    await act(async () => tabs()[1].click());
    const hear = picks("Qué se escucha en el video");
    expect(hear.map((b) => b.querySelector("b")?.textContent)).toEqual(["Sin sonido", "Tu voz", "La computadora", "Las dos"]);
    expect(byText(hear, "Tu voz").getAttribute("aria-checked")).toBe("true");
    expect(host.querySelector("[data-device='Micrófono del video']")).not.toBeNull();
    expect(host.querySelector("[data-device='Salida de sonido']")).toBeNull();
    await act(async () => byText(hear, "Las dos").click());
    expect(save).toHaveBeenCalledWith({ capture: { videoAudio: "both" } });
  });

  it("offers pasting the transcript only once transcription is on", async () => {
    await show();
    await act(async () => tabs()[1].click());
    expect(host.querySelector("[aria-label='Pegar la transcripción junto al video']")).toBeNull();
  });
});

describe("Capturas y video: Hacia atrás", () => {
  it("says it is off and hides its settings", async () => {
    await show();
    expect(tabs()[2].textContent).toContain("Apagada");
    await act(async () => tabs()[2].click());
    expect(host.textContent).toContain("Está apagada: no se graba nada en segundo plano.");
    expect(host.textContent).not.toContain("Cuánto guarda");
  });

  it("saves how much it keeps from the time presets", async () => {
    await show({ replay: { enabled: true } });
    expect(tabs()[2].textContent).toContain("Prendida");
    await act(async () => tabs()[2].click());
    const keep = picks("Cuánto guarda");
    expect(keep.map((b) => b.textContent)).toEqual(["15 s", "30 s", "1 min", "2 min", "5 min", "10 min"]);
    expect(byText(keep, "30 s").getAttribute("aria-checked")).toBe("true");
    await act(async () => byText(keep, "1 min").click());
    expect(save).toHaveBeenCalledWith({ replay: { durationSecs: 60 } });
  });
});

describe("Capturas y video: Groq cost note", () => {
  const NOTE = "Con Groq, cada minuto de video gasta lo mismo que un minuto de dictado: los videos largos suman más.";
  it("says video transcription spends like dictation when the engine is Groq", async () => {
    await show({ clipboard: { transcribeVideoVoice: true } });
    await act(async () => tabs()[1].click());
    expect(host.querySelector(".cost-note")?.textContent).toBe(NOTE);
  });

  it("shows no cost note with the local engine or with the switch off", async () => {
    await show({ clipboard: { transcribeVideoVoice: true }, engine: "local" });
    await act(async () => tabs()[1].click());
    expect(host.querySelector(".cost-note")).toBeNull();
    await show();
    await act(async () => tabs()[1].click());
    expect(host.querySelector(".cost-note")).toBeNull();
  });
});

describe("Capturas y video: header", () => {
  it("shows no shortcut reminder next to the title", async () => {
    await show();
    expect(host.querySelector(".shortcut-chip")).toBeNull();
  });
});
