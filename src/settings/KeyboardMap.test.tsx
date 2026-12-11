// Atajos shows every shortcut on a keyboard (approved design): the keys of
// the selected shortcut light up in its colour, and the keys other shortcuts
// already use carry a lit bottom edge. No coloured dots.

import { act } from "react";
import { createRoot, type Root } from "react-dom/client";
import { afterEach, beforeEach, describe, expect, it } from "vitest";
import { KeyboardMap, accelCodes } from "./KeyboardMap";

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

describe("accelCodes", () => {
  it("maps an accelerator to the keys to light", () => {
    expect(accelCodes("Alt+Shift+Space")).toEqual(["AltLeft", "ShiftLeft", "Space"]);
    expect(accelCodes("Ctrl+Super+KeyD")).toEqual(["ControlLeft", "MetaLeft", "KeyD"]);
    expect(accelCodes("")).toEqual([]);
  });
});

describe("KeyboardMap", () => {
  const shortcuts = [
    { id: "dictation", accel: "Alt+Shift+Space", tone: "light" as const },
    { id: "capture", accel: "Alt+Shift+KeyS", tone: "capture" as const },
    { id: "record", accel: "Alt+Shift+KeyR", tone: "record" as const },
  ];
  const key = (code: string) => host.querySelector<HTMLElement>(`[data-code='${code}']`)!;

  it("lights the keys of the selected shortcut in its colour", async () => {
    await act(async () => root.render(<KeyboardMap shortcuts={shortcuts} active="capture" />));
    expect(key("KeyS").dataset.lit).toBe("capture");
    expect(key("AltLeft").dataset.lit).toBe("capture");
    expect(key("Space").dataset.lit).toBeUndefined();
    await act(async () => root.render(<KeyboardMap shortcuts={shortcuts} active="record" />));
    expect(key("KeyR").dataset.lit).toBe("record");
    expect(key("KeyS").dataset.lit).toBeUndefined();
  });

  it("marks the keys that shortcuts already use", async () => {
    await act(async () => root.render(<KeyboardMap shortcuts={shortcuts} active={null} />));
    expect(key("KeyS").dataset.taken).toBe("true");
    expect(key("Space").dataset.taken).toBe("true");
    expect(key("KeyQ").dataset.taken).toBeUndefined();
  });

  it("is a picture with a readable summary", async () => {
    await act(async () => root.render(<KeyboardMap shortcuts={shortcuts} active="dictation" />));
    const map = host.querySelector("[role='img']")!;
    expect(map.getAttribute("aria-label")).toBe("Teclado: Alt + Shift + Espacio");
  });
});
