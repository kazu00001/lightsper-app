// Transcripción: the slower Groq model says how much more it spends.

import { act } from "react";
import { createRoot, type Root } from "react-dom/client";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

const hook = vi.hoisted(() => ({ useSectionSave: vi.fn() }));
vi.mock("../useSectionSave", () => ({ ...hook, errorText: (_e: unknown, f: string) => f }));
vi.mock("../parts", () => ({
  SectionHeader: ({ aside }: { aside?: unknown }) => <header>{aside as never}</header>,
  DeviceSelect: () => null,
  ExternalLinkButton: () => null,
  Notice: () => null,
  ProgressBar: () => null,
  useEvent: () => {},
}));
vi.mock("../GroqKeyField", () => ({ GroqKeyField: () => null }));
vi.mock("../MicTest", () => ({ MicTest: () => null }));
vi.mock("../../shared/api", () => ({ dictation: { localModelStatus: () => new Promise(() => {}) } }));

let root: Root;
let host: HTMLDivElement;
beforeEach(() => {
  (globalThis as unknown as { IS_REACT_ACT_ENVIRONMENT: boolean }).IS_REACT_ACT_ENVIRONMENT = true;
  host = document.createElement("div");
  document.body.appendChild(host);
  root = createRoot(host);
});
afterEach(() => {
  act(() => root.unmount());
  host.remove();
});

async function show(groqModel: string) {
  const transcription = {
    engine: "groq",
    groqModel,
    localModel: "base",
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

describe("Transcripción: Groq cost notes", () => {
  it("says Whisper Large v3 spends about 3 times more than Turbo", async () => {
    await show("whisper-large-v3");
    expect(host.querySelector(".cost-note")?.textContent).toBe("Gasta unas 3 veces más que Turbo por cada minuto de audio.");
  });

  it("shows no cost note for Turbo", async () => {
    await show("whisper-large-v3-turbo");
    expect(host.querySelector(".cost-note")).toBeNull();
  });
});

describe("Transcripción: header", () => {
  it("shows no shortcut reminder next to the title", async () => {
    await show("whisper-large-v3-turbo");
    expect(host.querySelector(".shortcut-chip")).toBeNull();
  });
});
