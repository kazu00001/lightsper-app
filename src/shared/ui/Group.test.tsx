// Settings groups carry a slot of light beside their rows: the light slides
// to the row under the pointer (or holding focus) and the group's title
// lights up while you are anywhere in it.

import { act } from "react";
import { createRoot, type Root } from "react-dom/client";
import { afterEach, beforeEach, describe, expect, it } from "vitest";
import { Field, Group } from "./index";

(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;

let host: HTMLDivElement;
let root: Root;
beforeEach(() => {
  host = document.createElement("div");
  document.body.appendChild(host);
  root = createRoot(host);
  act(() =>
    root.render(
      <Group title="Guardado">
        <Field label="Modo incógnito">
          <button type="button">A</button>
        </Field>
        <Field label="Capacidad máxima" hint="Cuántos elementos guarda.">
          <button type="button">B</button>
        </Field>
      </Group>,
    ),
  );
  // jsdom has no layout: give the body and its rows real boxes.
  const box = (el: Element, top: number, height: number) =>
    (el.getBoundingClientRect = () => ({ top, height, bottom: top + height, left: 0, right: 600, width: 600, x: 0, y: top, toJSON() {} }) as DOMRect);
  box(body(), 100, 161);
  Object.defineProperty(body(), "clientTop", { value: 1 });
  box(rows()[0], 101, 56);
  box(rows()[1], 157, 104);
});
afterEach(() => {
  act(() => root.unmount());
  host.remove();
});

const group = () => host.querySelector<HTMLElement>(".ct-group")!;
const body = () => host.querySelector<HTMLElement>(".ct-group__body")!;
const rows = () => [...host.querySelectorAll<HTMLElement>(".ct-row")];
const light = () => host.querySelector<HTMLElement>(".ct-group__light")!;
const over = (el: Element) => act(() => void el.dispatchEvent(new PointerEvent("pointerover", { bubbles: true })));

describe("Group light slot", () => {
  it("has a light beside its rows, off until you reach the group", () => {
    expect(light()).not.toBeNull();
    expect(light().getAttribute("aria-hidden")).toBe("true");
    expect(group().hasAttribute("data-lit")).toBe(false);
  });

  it("lights the group and slides the light to the row under the pointer", () => {
    over(rows()[1].querySelector(".ct-row__label")!);
    expect(group().hasAttribute("data-lit")).toBe(true);
    // Row 2 starts 57 px into the body (1 px of border); the light covers it
    // inset by 12 px top and bottom: 80 px tall over a 100 px base.
    expect(light().style.transform).toBe("translateY(68px) scaleY(0.8)");
    over(rows()[0]);
    expect(light().style.transform).toBe("translateY(12px) scaleY(0.32)");
  });

  it("goes out when the pointer leaves the group", () => {
    over(rows()[0]);
    act(() => void body().dispatchEvent(new PointerEvent("pointerout", { bubbles: true, relatedTarget: document.body })));
    expect(group().hasAttribute("data-lit")).toBe(false);
  });

  it("stays lit while the pointer moves between its own rows", () => {
    over(rows()[0]);
    act(() => void rows()[0].dispatchEvent(new PointerEvent("pointerout", { bubbles: true, relatedTarget: rows()[1] })));
    expect(group().hasAttribute("data-lit")).toBe(true);
  });

  it("follows the keyboard: focus in a row lights it, leaving the group puts it out", () => {
    act(() => rows()[1].querySelector("button")!.focus());
    expect(group().hasAttribute("data-lit")).toBe(true);
    expect(light().style.transform).toBe("translateY(68px) scaleY(0.8)");
    act(() => rows()[1].querySelector("button")!.blur());
    expect(group().hasAttribute("data-lit")).toBe(false);
  });
});
