import { act } from "react";
import { createRoot, type Root } from "react-dom/client";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import type { Card } from "./changelog";
import { WhatsNewCard } from "./WhatsNewCard";

(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;

const card: Card = {
  kind: "release",
  version: "0.1.9",
  items: [
    { title: "Primera", body: "Uno", art: "mic" },
    { title: "Segunda", body: "Dos" },
    { title: "Tercera", body: "Tres", art: "draw" },
  ],
};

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

const render = (c: Card, onClose = vi.fn()) => {
  act(() => root.render(<WhatsNewCard card={c} onClose={onClose} />));
  return onClose;
};
const title = () => host.querySelector("h2")?.textContent;
const button = (name: string) =>
  [...host.querySelectorAll("button")].find((b) => b.textContent === name || b.getAttribute("aria-label") === name)!;
const click = (el: Element) => act(() => el.dispatchEvent(new MouseEvent("click", { bubbles: true })));
const key = (k: string) => act(() => window.dispatchEvent(new KeyboardEvent("keydown", { key: k, bubbles: true })));

describe("WhatsNewCard", () => {
  it("steps through the items with Siguiente and closes on Listo", () => {
    const onClose = render(card);
    expect(title()).toBe("Primera");
    click(button("Siguiente"));
    expect(title()).toBe("Segunda");
    click(button("Siguiente"));
    expect(title()).toBe("Tercera");
    expect(button("Siguiente")).toBeUndefined();
    click(button("Listo"));
    expect(onClose).toHaveBeenCalledTimes(1);
  });

  it("puts the close button first, top-left, and closes with it or Ahora no", () => {
    const onClose = render(card);
    expect(host.querySelector("button")?.getAttribute("aria-label")).toBe("Cerrar");
    click(button("Cerrar"));
    click(button("Ahora no"));
    expect(onClose).toHaveBeenCalledTimes(2);
  });

  it("marks the current dot and jumps with a dot", () => {
    render(card);
    const dots = () => [...host.querySelectorAll<HTMLButtonElement>(".wn-dot")];
    expect(dots()).toHaveLength(3);
    expect(dots().map((d) => d.getAttribute("aria-current"))).toEqual(["step", null, null]);
    click(dots()[2]);
    expect(title()).toBe("Tercera");
  });

  it("answers the arrow keys and Escape", () => {
    const onClose = render(card);
    key("ArrowRight");
    expect(title()).toBe("Segunda");
    key("ArrowLeft");
    key("ArrowLeft");
    expect(title()).toBe("Primera");
    key("Escape");
    expect(onClose).toHaveBeenCalledTimes(1);
  });

  it("keeps Tab and Shift+Tab inside the card", () => {
    render(card);
    const tab = (shiftKey = false) =>
      act(() => window.dispatchEvent(new KeyboardEvent("keydown", { key: "Tab", shiftKey, bubbles: true, cancelable: true })));
    act(() => button("Siguiente").focus());
    tab();
    expect(document.activeElement).toBe(button("Cerrar"));
    tab(true);
    expect(document.activeElement).toBe(button("Siguiente"));
    // Focus that slipped out (to the page behind) comes back to the card.
    act(() => (document.activeElement as HTMLElement).blur());
    tab();
    expect(document.activeElement).toBe(button("Cerrar"));
  });

  it("names the version, or the welcome", () => {
    render(card);
    expect(host.textContent).toContain("Novedades de Lightsper 0.1.9");
    render({ kind: "welcome", items: [{ title: "Hola", body: "Todo" }] });
    expect(host.textContent).toContain("Bienvenida a Lightsper");
    expect(button("Listo")).toBeDefined();
    expect(host.querySelectorAll(".wn-dot")).toHaveLength(0);
  });
});
