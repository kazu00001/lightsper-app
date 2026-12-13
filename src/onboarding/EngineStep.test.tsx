// The engine cards work as one radio group from the keyboard. The local-model
// key shows it is busy from the click until the download reports in, and a
// second click does not start a second install.

import { act, useState } from "react";
import { createRoot, type Root } from "react-dom/client";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import type { LocalModelStatus, Settings } from "../shared/types";
import { STRINGS } from "./i18n";

type Engine = Settings["transcription"]["engine"];

const status: LocalModelStatus = { model: "lightsper", version: "v1", installed: false, legacy: false, installing: false, progress: null, sizeBytes: 0, error: null };

const api = vi.hoisted(() => ({
  app: {},
  dictation: { localModelStatus: vi.fn(), localModelInstall: vi.fn() },
  media: {},
}));
vi.mock("../shared/api", () => api);

const rpc = vi.hoisted(() => ({ listeners: new Map<string, (p: unknown) => void>() }));
vi.mock("../shared/rpc", () => ({
  on: (event: string, cb: (p: unknown) => void) => {
    rpc.listeners.set(event, cb);
    return () => rpc.listeners.delete(event);
  },
}));

let root: Root;
let host: HTMLDivElement;

const installKey = () => Array.from(host.querySelectorAll("button")).find((b) => b.textContent?.includes("Descargar"))!;

async function render() {
  const { LocalSetup } = await import("./EngineStep");
  await act(async () => root.render(<LocalSetup t={STRINGS.es} model="lightsper" onReady={() => {}} />));
}

const card = (name: string) => Array.from(host.querySelectorAll<HTMLButtonElement>('[role="radio"]')).find((b) => b.textContent?.includes(name))!;
const groqCard = () => card(STRINGS.es.engineGroq);
const localCard = () => card(STRINGS.es.engineLocal);

/** The engine cards under a guide that keeps the choice, as the first-run guide does. */
async function renderChoice(start: Engine) {
  const { EngineChoice } = await import("./EngineStep");
  const chosen = vi.fn();
  function Guide() {
    const [engine, setEngine] = useState(start);
    return (
      <EngineChoice
        t={STRINGS.es}
        engine={engine}
        onEngine={(e) => {
          chosen(e);
          setEngine(e);
        }}
      />
    );
  }
  await act(async () => root.render(<Guide />));
  return chosen;
}

async function press(el: Element | null, key: string) {
  const ev = new KeyboardEvent("keydown", { key, bubbles: true, cancelable: true });
  await act(async () => {
    el?.dispatchEvent(ev);
  });
  return ev;
}

beforeEach(() => {
  (globalThis as unknown as { IS_REACT_ACT_ENVIRONMENT: boolean }).IS_REACT_ACT_ENVIRONMENT = true;
  api.dictation.localModelStatus.mockReset().mockResolvedValue(status);
  api.dictation.localModelInstall.mockReset();
  rpc.listeners.clear();
  host = document.createElement("div");
  document.body.appendChild(host);
  root = createRoot(host);
});

afterEach(() => {
  act(() => root.unmount());
  host.remove();
});

describe("EngineChoice keyboard", () => {
  it("is one Tab stop, on the chosen card", async () => {
    await renderChoice("groq");
    expect(groqCard().tabIndex).toBe(0);
    expect(localCard().tabIndex).toBe(-1);
  });

  it("moves the choice and the focus with the arrows, wrapping at both ends", async () => {
    const chosen = await renderChoice("groq");
    groqCard().focus();
    const steps: [string, Engine][] = [
      ["ArrowRight", "local"],
      ["ArrowRight", "groq"], // from the last card back to the first
      ["ArrowLeft", "local"], // from the first card round to the last
      ["ArrowUp", "groq"],
      ["ArrowDown", "local"],
    ];
    for (const [key, next] of steps) {
      const ev = await press(document.activeElement, key);
      expect(chosen).toHaveBeenLastCalledWith(next);
      expect(ev.defaultPrevented).toBe(true);
      const [on, off] = next === "groq" ? [groqCard(), localCard()] : [localCard(), groqCard()];
      expect(document.activeElement).toBe(on);
      expect(on.getAttribute("aria-checked")).toBe("true");
      expect(on.tabIndex).toBe(0);
      expect(off.getAttribute("aria-checked")).toBe("false");
      expect(off.tabIndex).toBe(-1);
    }
    expect(chosen).toHaveBeenCalledTimes(steps.length);
  });

  it("leaves Enter and Esc to the guide", async () => {
    const chosen = await renderChoice("groq");
    const guide: string[] = [];
    const listen = (e: KeyboardEvent) => {
      if (!e.defaultPrevented) guide.push(e.key);
    };
    window.addEventListener("keydown", listen);
    try {
      groqCard().focus();
      await press(groqCard(), "Enter");
      await press(groqCard(), "Escape");
    } finally {
      window.removeEventListener("keydown", listen);
    }
    expect(guide).toEqual(["Enter", "Escape"]);
    expect(chosen).not.toHaveBeenCalled();
    expect(document.activeElement).toBe(groqCard());
  });
});

describe("LocalSetup model", () => {
  it("downloads Lightsper Model, with nothing to choose", async () => {
    await render();
    expect(host.textContent).toContain("Lightsper Model");
    expect(installKey().textContent).toBe("Descargar Lightsper Model (unos 680 MB)");
    expect(host.querySelector("select, [role=combobox]")).toBeNull();
  });
});

describe("LocalSetup install key", () => {
  it("is busy from the click until the download reports, and installs once", async () => {
    api.dictation.localModelInstall.mockReturnValue(new Promise(() => {}));
    await render();
    expect(installKey().getAttribute("aria-busy")).toBeNull();

    await act(async () => installKey().click());
    expect(installKey().getAttribute("aria-busy")).toBe("true");
    expect(installKey().disabled).toBe(true);
    await act(async () => installKey().click());
    expect(api.dictation.localModelInstall).toHaveBeenCalledTimes(1);

    await act(async () => rpc.listeners.get("dictation:local-model")!({ ...status, installing: true, progress: 0 }));
    expect(host.querySelector('[role="progressbar"]')).not.toBeNull();
  });

  it("comes back usable, with the error, when the install cannot start", async () => {
    api.dictation.localModelInstall.mockRejectedValue(new Error("offline"));
    await render();
    await act(async () => installKey().click());
    expect(installKey().getAttribute("aria-busy")).toBeNull();
    expect(installKey().disabled).toBe(false);
    expect(host.querySelector(".field-error")?.textContent).toBe(STRINGS.es.localError);
  });
});
