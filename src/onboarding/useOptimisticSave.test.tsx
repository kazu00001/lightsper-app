// The guide's controls move on the click, not after the disk write returns.

import { act } from "react";
import { createRoot, type Root } from "react-dom/client";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import type { DeepPartial, Settings } from "../shared/types";
import { useOptimisticSave } from "./useOptimisticSave";

let root: Root;
let host: HTMLDivElement;
let save: (patch: DeepPartial<Settings>) => void;
let live: Settings;
let update: (patch: DeepPartial<Settings>) => Promise<Settings>;
const onError = vi.fn();

function Probe() {
  const [settings, s] = useOptimisticSave(live, update, onError);
  save = s;
  return <output>{`${settings.uiLanguage}|${settings.transcription.language}`}</output>;
}
const render = () => act(async () => root.render(<Probe />));
const shown = () => host.querySelector("output")?.textContent;

beforeEach(() => {
  (globalThis as unknown as { IS_REACT_ACT_ENVIRONMENT: boolean }).IS_REACT_ACT_ENVIRONMENT = true;
  live = { uiLanguage: "es", transcription: { language: "es" } } as unknown as Settings;
  onError.mockClear();
  host = document.createElement("div");
  document.body.appendChild(host);
  root = createRoot(host);
});

afterEach(() => {
  act(() => root.unmount());
  host.remove();
});

describe("useOptimisticSave", () => {
  it("shows the change right away, while the write is still in flight", async () => {
    update = () => new Promise<Settings>(() => {});
    await render();
    act(() => save({ uiLanguage: "en", transcription: { language: "en" } }));
    expect(shown()).toBe("en|en");
  });

  it("shows the live settings once the write has landed", async () => {
    update = async () => {
      live = { uiLanguage: "en", transcription: { language: "auto" } } as unknown as Settings;
      return live;
    };
    await render();
    await act(async () => save({ uiLanguage: "en", transcription: { language: "en" } }));
    await render();
    expect(shown()).toBe("en|auto");
  });

  it("goes back to the stored value and reports it when the write fails", async () => {
    update = () => Promise.reject(new Error("disco lleno"));
    await render();
    await act(async () => save({ uiLanguage: "en" }));
    expect(shown()).toBe("es|es");
    expect(onError).toHaveBeenCalledTimes(1);
  });
});
