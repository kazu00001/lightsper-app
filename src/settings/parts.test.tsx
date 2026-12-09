// The device picker shows the chosen device before the device list arrives.

import { act } from "react";
import { createRoot, type Root } from "react-dom/client";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import type { AudioDevice } from "../shared/types";

const api = vi.hoisted(() => ({
  app: { audioInputs: vi.fn<() => Promise<AudioDevice[]>>(), audioOutputs: vi.fn<() => Promise<AudioDevice[]>>() },
  dictation: {},
  media: {},
}));
vi.mock("../shared/api", () => api);

let root: Root;
let host: HTMLDivElement;

async function render(value: string | null) {
  const { DeviceSelect } = await import("./parts");
  await act(async () => root.render(<DeviceSelect kind="input" value={value} onChange={() => {}} label="Micrófono" />));
}
const selected = () => {
  const select = host.querySelector("select")!;
  return select.options[select.selectedIndex]?.textContent;
};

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

describe("DeviceSelect", () => {
  it("shows the stored device while the list is still loading", async () => {
    api.app.audioInputs.mockReturnValue(new Promise(() => {}));
    await render("Micrófono USB");
    expect(selected()).toBe("Micrófono USB");
  });

  it("marks a stored device that is no longer connected", async () => {
    api.app.audioInputs.mockResolvedValue([{ id: "Otro", name: "Otro", isDefault: true }] as AudioDevice[]);
    await render("Micrófono USB");
    expect(selected()).toBe("Micrófono USB (no conectado)");
  });

  it("shows the system default when no device is stored", async () => {
    api.app.audioInputs.mockReturnValue(new Promise(() => {}));
    await render(null);
    expect(selected()).toBe("Predeterminado del sistema");
  });
});
