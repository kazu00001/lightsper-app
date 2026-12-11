import { act } from "react";
import { createRoot, type Root } from "react-dom/client";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { Button, Segmented, Toggle } from "./index";

(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;

let host: HTMLDivElement;
let root: Root;
beforeEach(() => {
  host = document.createElement("div");
  document.body.appendChild(host);
  root = createRoot(host);
});
afterEach(() => {
  act(() => root.unmount());
  host.remove();
  vi.restoreAllMocks();
});

describe("Button socket", () => {
  it("seats its icon in a round socket", () => {
    act(() => root.render(<Button icon={<svg className="icon" />}>Abrir la guía</Button>));
    const sock = host.querySelector("button > .ct-btn__sock");
    expect(sock).not.toBeNull();
    expect(sock!.querySelector(".icon")).not.toBeNull();
  });

  it("keeps the spinner in the socket while busy", () => {
    act(() => root.render(<Button icon={<svg className="icon" />} loading>Buscar</Button>));
    expect(host.querySelector(".ct-btn__sock > .ct-spinner")).not.toBeNull();
  });

  it("has no socket without an icon", () => {
    act(() => root.render(<Button>Guardar</Button>));
    expect(host.querySelector(".ct-btn__sock")).toBeNull();
  });
});

describe("Toggle light tube", () => {
  it("is a tube that fills with light, with no knob", () => {
    act(() => root.render(<Toggle checked label="Sonidos" onChange={() => {}} />));
    const sw = host.querySelector('[role="switch"]')!;
    expect(sw.querySelector(".ct-toggle__fill")).not.toBeNull();
    expect(sw.querySelector(".ct-toggle__knob")).toBeNull();
    // The drawing is 18 px tall; this layer makes the switch easy to hit.
    expect(sw.querySelector(".ct-toggle__hit")).not.toBeNull();
    expect(sw.getAttribute("aria-checked")).toBe("true");
  });

  it("still switches on click", () => {
    const onChange = vi.fn();
    act(() => root.render(<Toggle checked={false} label="Sonidos" onChange={onChange} />));
    act(() => (host.querySelector('[role="switch"]') as HTMLButtonElement).click());
    expect(onChange).toHaveBeenCalledWith(true);
  });
});

describe("Segmented light rail", () => {
  it("slides a light along the rail under the chosen word", () => {
    vi.spyOn(HTMLElement.prototype, "offsetWidth", "get").mockReturnValue(60);
    vi.spyOn(HTMLElement.prototype, "offsetHeight", "get").mockReturnValue(28);
    vi.spyOn(HTMLElement.prototype, "offsetLeft", "get").mockImplementation(function (this: HTMLElement) {
      return this.textContent === "Claro" ? 84 : 0;
    });
    const opts = [
      { value: "dark", label: "Oscuro" },
      { value: "light", label: "Claro" },
    ];
    act(() => root.render(<Segmented label="Tema" value="light" options={opts} onChange={() => {}} />));
    const thumb = host.querySelector<HTMLElement>(".ct-seg__thumb")!;
    expect(thumb).not.toBeNull();
    expect(thumb.style.transform).toBe("translateX(84px)");
    expect(thumb.style.width).toBe("60px");
    expect(thumb.style.height).toBe("");
  });
});
