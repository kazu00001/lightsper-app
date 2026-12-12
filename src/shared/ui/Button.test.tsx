import { act } from "react";
import { createRoot, type Root } from "react-dom/client";
import { afterEach, beforeEach, describe, expect, it } from "vitest";
import { Button } from "./index";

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
});

const btn = () => host.querySelector("button")!;

describe("Button", () => {
  it("offers the light-leak key for important actions that must not shout", () => {
    act(() => root.render(<Button variant="leak">Probar</Button>));
    expect(btn().classList.contains("ct-btn--leak")).toBe(true);
    expect(btn().textContent).toBe("Probar");
  });

  it("swaps its icon for the spinner while busy", () => {
    act(() =>
      root.render(
        <Button icon={<svg className="icon" />} loading>
          Buscar
        </Button>,
      ),
    );
    expect(btn().querySelector(".icon")).toBeNull();
    expect(btn().querySelector(":scope > .ct-btn__sock > .ct-spinner")).not.toBeNull();
    expect(btn().classList.contains("is-busy-over")).toBe(false);
    expect(btn().getAttribute("aria-busy")).toBe("true");
    expect(btn().disabled).toBe(true);
  });

  it("spins over its kept label when it has no icon, so its width holds", () => {
    act(() => root.render(<Button loading>Guardar</Button>));
    expect(btn().classList.contains("is-busy-over")).toBe(true);
    expect(btn().querySelector(".ct-btn__label")?.textContent).toBe("Guardar");
    expect(btn().querySelector(".ct-btn__spin .ct-spinner")).not.toBeNull();
    expect(btn().textContent).toBe("Guardar");
  });

  it("draws as before when idle", () => {
    act(() => root.render(<Button icon={<svg className="icon" />}>Ver</Button>));
    expect(btn().querySelector(".icon")).not.toBeNull();
    expect(btn().querySelector(".ct-spinner")).toBeNull();
    expect(btn().hasAttribute("aria-busy")).toBe(false);
    expect(btn().disabled).toBe(false);
    expect(btn().className).toBe("ct-btn ct-btn--secondary ct-btn--m ");
  });
});
