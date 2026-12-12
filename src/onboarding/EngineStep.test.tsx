// The local-model key shows it is busy from the click until the download
// reports in, and a second click does not start a second install.

import { act } from "react";
import { createRoot, type Root } from "react-dom/client";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import type { LocalModelStatus } from "../shared/types";
import { STRINGS } from "./i18n";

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
