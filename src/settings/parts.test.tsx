// The device picker shows the chosen device before the device list arrives,
// and the color field saves only a color the user actually changed.

import { act, useState } from "react";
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

describe("ColorField", () => {
  // Like the settings sections: a saved color comes straight back as the value.
  async function renderColor(initial: string | null, onCommit: (hex: string | null) => void) {
    const { ColorField } = await import("./parts");
    function Saving() {
      const [value, setValue] = useState(initial);
      return <ColorField value={value} original="#141416" palette={[]} onCommit={(hex) => (onCommit(hex), setValue(hex))} />;
    }
    await act(async () => root.render(<Saving />));
  }
  const hexInput = () => host.querySelector<HTMLInputElement>('input[aria-label="Código HEX"]')!;
  const resetButton = () => [...host.querySelectorAll("button")].find((b) => b.textContent === "Volver al original")!;
  const focusAndLeave = () =>
    act(async () => {
      hexInput().focus();
      hexInput().blur();
    });
  async function type(value: string) {
    const setter = Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, "value")!.set!;
    await act(async () => {
      hexInput().focus();
      setter.call(hexInput(), value);
      hexInput().dispatchEvent(new Event("input", { bubbles: true }));
    });
  }

  it("keeps following the original color when the HEX field is only focused and left", async () => {
    const onCommit = vi.fn();
    await renderColor(null, onCommit);
    await focusAndLeave();
    expect(onCommit).not.toHaveBeenCalled();
    expect(resetButton().disabled).toBe(true);
    expect(hexInput().value).toBe("#141416");
  });

  it("does not save an unchanged custom color again when the HEX field is left", async () => {
    const onCommit = vi.fn();
    await renderColor("#8e55f0", onCommit);
    await focusAndLeave();
    expect(onCommit).not.toHaveBeenCalled();
    expect(hexInput().value).toBe("#8e55f0");
  });

  it("saves a typed color once when the HEX field is left", async () => {
    const onCommit = vi.fn();
    await renderColor(null, onCommit);
    await type("#8E55F0");
    await act(async () => hexInput().blur());
    expect(onCommit).toHaveBeenCalledTimes(1);
    expect(onCommit).toHaveBeenCalledWith("#8e55f0");
    expect(resetButton().disabled).toBe(false);
  });

  it("saves a typed color once when Enter is followed by leaving the field", async () => {
    const onCommit = vi.fn();
    await renderColor(null, onCommit);
    await type("#8e55f0");
    await act(async () => hexInput().dispatchEvent(new KeyboardEvent("keydown", { key: "Enter", bubbles: true })));
    expect(onCommit).toHaveBeenCalledTimes(1);
    await act(async () => hexInput().blur());
    expect(onCommit).toHaveBeenCalledTimes(1);
    expect(onCommit).toHaveBeenCalledWith("#8e55f0");
  });
});
