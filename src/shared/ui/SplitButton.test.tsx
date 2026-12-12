// The split key: the usual action on the left, its variants behind the
// arrow (a menu button), each with its shortcut beside it.

import { act } from "react";
import { createRoot, type Root } from "react-dom/client";
import { afterEach, beforeEach, describe, expect, it } from "vitest";
import { SplitButton } from "./index";

(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;

let host: HTMLDivElement;
let root: Root;
const ran: string[] = [];
const render = (disabled = false) =>
  act(() =>
    root.render(
      <>
        <SplitButton
          menuLabel="Más formas de terminar"
          disabled={disabled}
          actions={[
            { id: "stop", label: "Detener y transcribir", icon: <i />, onSelect: () => ran.push("stop") },
            { id: "save", label: "Guardar sin transcribir", accel: "Ctrl+S", onSelect: () => ran.push("save") },
            { id: "later", label: "Transcribir después", onSelect: () => ran.push("later") },
          ]}
        />
        <button type="button">afuera</button>
      </>,
    ),
  );

beforeEach(() => {
  ran.length = 0;
  host = document.createElement("div");
  document.body.appendChild(host);
  root = createRoot(host);
  render();
});
afterEach(() => {
  act(() => root.unmount());
  host.remove();
});

const main = () => host.querySelector<HTMLButtonElement>(".ct-split__main")!;
const arrow = () => host.querySelector<HTMLButtonElement>(".ct-split__more")!;
const menu = () => host.querySelector<HTMLElement>('[role="menu"]');
const items = () => [...host.querySelectorAll<HTMLButtonElement>('[role="menuitem"]')];
const key = (el: Element, k: string) => act(() => void el.dispatchEvent(new KeyboardEvent("keydown", { key: k, bubbles: true })));

describe("SplitButton", () => {
  it("runs the usual action from the left half, menu closed", () => {
    expect(main().textContent).toBe("Detener y transcribir");
    act(() => main().click());
    expect(ran).toEqual(["stop"]);
    expect(menu()).toBeNull();
    expect(arrow().getAttribute("aria-haspopup")).toBe("menu");
    expect(arrow().getAttribute("aria-expanded")).toBe("false");
    expect(arrow().getAttribute("aria-label")).toBe("Más formas de terminar");
  });

  it("opens every variant behind the arrow, the first one focused", () => {
    act(() => arrow().click());
    expect(arrow().getAttribute("aria-expanded")).toBe("true");
    expect(menu()!.getAttribute("aria-label")).toBe("Más formas de terminar");
    expect(arrow().getAttribute("aria-controls")).toBe(menu()!.id);
    expect(items().map((i) => i.textContent?.replace(/Ctrl|S/g, "").trim())).toEqual(["Detener y transcribir", "Guardar sin transcribir", "Transcribir después"]);
    expect(document.activeElement).toBe(items()[0]);
  });

  it("shows each variant's shortcut beside it", () => {
    act(() => arrow().click());
    expect(items()[1].querySelector(".ct-keycaps")).not.toBeNull();
    expect(items()[0].querySelector(".ct-keycaps")).toBeNull();
  });

  it("moves with the arrows, wrapping, and jumps with Home and End", () => {
    act(() => arrow().click());
    key(items()[0], "ArrowDown");
    expect(document.activeElement).toBe(items()[1]);
    key(items()[1], "ArrowUp");
    key(items()[0], "ArrowUp");
    expect(document.activeElement).toBe(items()[2]);
    key(items()[2], "ArrowDown");
    expect(document.activeElement).toBe(items()[0]);
    key(items()[0], "End");
    expect(document.activeElement).toBe(items()[2]);
    key(items()[2], "Home");
    expect(document.activeElement).toBe(items()[0]);
  });

  it("runs a variant, closes and gives the focus back to the arrow", () => {
    act(() => arrow().click());
    act(() => items()[1].click());
    expect(ran).toEqual(["save"]);
    expect(menu()).toBeNull();
    expect(document.activeElement).toBe(arrow());
  });

  it("closes on Escape without running anything", () => {
    act(() => arrow().click());
    key(items()[0], "Escape");
    expect(menu()).toBeNull();
    expect(ran).toEqual([]);
    expect(document.activeElement).toBe(arrow());
  });

  it("closes when you press anywhere else", () => {
    act(() => arrow().click());
    act(() => void document.body.dispatchEvent(new PointerEvent("pointerdown", { bubbles: true })));
    expect(menu()).toBeNull();
  });

  it("opens from the keyboard: down to the first variant, up to the last", () => {
    key(arrow(), "ArrowDown");
    expect(document.activeElement).toBe(items()[0]);
    key(items()[0], "Escape");
    key(arrow(), "ArrowUp");
    expect(document.activeElement).toBe(items()[2]);
  });

  it("closes when Tab moves the focus out", () => {
    act(() => arrow().click());
    key(items()[0], "Tab");
    expect(menu()).toBeNull();
  });

  it("disables both halves", () => {
    render(true);
    expect(main().disabled).toBe(true);
    expect(arrow().disabled).toBe(true);
  });

  it("closes on a second press of the arrow", () => {
    act(() => arrow().click());
    act(() => arrow().click());
    expect(menu()).toBeNull();
    expect(arrow().getAttribute("aria-expanded")).toBe("false");
  });
});
