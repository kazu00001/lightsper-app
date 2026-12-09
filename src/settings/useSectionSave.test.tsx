// A section control moves on the click, not after the disk write returns.

import { act } from "react";
import { createRoot, type Root } from "react-dom/client";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import type { DeepPartial, Settings } from "../shared/types";

const live = vi.hoisted(() => ({
  settings: null as unknown as Settings,
  update: null as unknown as (patch: DeepPartial<Settings>) => Promise<Settings>,
}));
vi.mock("../shared/bootstrap", () => ({ useSettings: () => [live.settings, live.update] }));

let root: Root;
let host: HTMLDivElement;
let sv: import("./useSectionSave").SectionSave;

const base = () => ({ transcription: { language: "es", autoCopy: false } }) as unknown as Settings;

async function render() {
  const { useSectionSave } = await import("./useSectionSave");
  function Probe() {
    sv = useSectionSave();
    return <output>{`${sv.settings.transcription.language}|${sv.state}`}</output>;
  }
  await act(async () => root.render(<Probe />));
}
const shown = () => host.querySelector("output")?.textContent;

beforeEach(() => {
  (globalThis as unknown as { IS_REACT_ACT_ENVIRONMENT: boolean }).IS_REACT_ACT_ENVIRONMENT = true;
  vi.useFakeTimers();
  live.settings = base();
  host = document.createElement("div");
  document.body.appendChild(host);
  root = createRoot(host);
});

afterEach(() => {
  act(() => root.unmount());
  host.remove();
  vi.useRealTimers();
});

describe("useSectionSave", () => {
  it("shows the saved value right away, while the write is still in flight", async () => {
    live.update = () => new Promise<Settings>(() => {});
    await render();
    act(() => sv.save({ transcription: { language: "pt" } }));
    expect(shown()).toBe("pt|saving");
    expect(sv.settings.transcription.autoCopy).toBe(false);
  });

  it("falls back to the live settings once the write has landed", async () => {
    live.update = async () => {
      // The backend may normalise what it stores; the live value wins.
      live.settings = { ...live.settings, transcription: { ...live.settings.transcription, language: "en" } };
      return live.settings;
    };
    await render();
    await act(async () => sv.save({ transcription: { language: "pt" } }));
    await act(async () => vi.advanceTimersByTime(400));
    expect(shown()).toBe("en|saved");
  });

  it("keeps the change on screen when the write fails", async () => {
    live.update = () => Promise.reject(new Error("disco lleno"));
    await render();
    await act(async () => sv.save({ transcription: { language: "pt" } }));
    expect(shown()).toBe("pt|error");
    expect(sv.error).toBe("disco lleno");
  });
});
