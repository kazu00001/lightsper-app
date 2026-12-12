// Capturas y video › Recuadro: the border colour is picked on a light wheel
// (white in the centre, full colour on the rim) instead of a square pad.

import { act } from "react";
import { createRoot, type Root } from "react-dom/client";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { hsvToHex } from "./color";

vi.mock("../shared/api", () => ({ app: {}, media: {}, dictation: {} }));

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

async function show(value: string | null, onCommit = vi.fn()) {
  const { ColorField } = await import("./parts");
  await act(async () => root.render(<ColorField picker="wheel" value={value} original="#ffffff" palette={["#ffffff", "#3ee0c0"]} onCommit={onCommit} />));
  return onCommit;
}
const key = (el: Element, k: string) => act(async () => el.dispatchEvent(new KeyboardEvent("keydown", { key: k, bubbles: true })));

describe("ColorField, wheel", () => {
  it("shows a wheel, not the square pad, and says the colour in words", async () => {
    await show(null);
    expect(host.querySelector(".sv-pad")).toBeNull();
    const wheel = host.querySelector('[role="slider"][aria-label="Color del borde"]')!;
    expect(wheel.classList.contains("color-wheel")).toBe(true);
    expect(wheel.getAttribute("aria-valuetext")).toBe("Blanco");
  });

  it("turns the hue with the side arrows and adds colour with the up arrow", async () => {
    const onCommit = await show(hsvToHex(120, 0.5, 1));
    const wheel = host.querySelector(".color-wheel")!;
    await key(wheel, "ArrowRight");
    expect(onCommit).toHaveBeenLastCalledWith(hsvToHex(125, 0.5, 1));
    await key(wheel, "ArrowUp");
    expect(onCommit).toHaveBeenLastCalledWith(hsvToHex(125, 0.55, 1));
    expect(wheel.getAttribute("aria-valuetext")).toBe("Tono 125°, intensidad 55 %");
  });

  it("keeps the quick colours and the colour code", async () => {
    await show(null);
    expect(host.querySelectorAll(".swatch")).toHaveLength(2);
    expect(host.querySelector('input[aria-label="Código HEX"]')).not.toBeNull();
  });
});
