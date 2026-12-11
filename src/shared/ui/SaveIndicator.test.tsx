import { act } from "react";
import { createRoot, type Root } from "react-dom/client";
import { afterEach, beforeEach, describe, expect, it } from "vitest";
import { SaveIndicator, type SaveState } from "./index";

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

const show = (state: SaveState) => {
  act(() => root.render(<SaveIndicator state={state} />));
  return host.querySelector<HTMLElement>(".ct-save")!;
};

describe("SaveIndicator", () => {
  it("keeps one chip in the page in every state, so changes ease instead of popping", () => {
    expect(show("idle").classList.contains("ct-save--idle")).toBe(true);
    expect(show("idle").textContent).toBe("");
    expect(show("saving").querySelector(".ct-save__ring")).not.toBeNull();
    expect(show("saving").textContent).toBe("Guardando…");
  });

  it("says it saved with a check that explains autosave on hover", () => {
    const chip = show("saved");
    expect(chip.textContent).toBe("Guardado");
    expect(chip.querySelector(".ct-save__check")).not.toBeNull();
    expect(chip.getAttribute("title")).toBe("Los cambios se guardan solos");
    expect(chip.getAttribute("aria-live")).toBe("polite");
  });

  it("says when it could not save", () => {
    const chip = show("error");
    expect(chip.classList.contains("ct-save--error")).toBe(true);
    expect(chip.textContent).toBe("No se pudo guardar");
  });
});
