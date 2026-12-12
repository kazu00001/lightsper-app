// The sidebar's hover/focus bubble belongs to the layout it was measured in:
// expanding or collapsing the rail (Ctrl+B) drops it instead of leaving it
// over the wrong spot. Clearing the search with × keeps typing in the box.

import { act, createRef } from "react";
import { createRoot, type Root } from "react-dom/client";
import { afterEach, beforeEach, describe, expect, it } from "vitest";

import { Sidebar } from "./Sidebar";

let root: Root;
let host: HTMLDivElement;

async function show(collapsed: boolean) {
  await act(async () =>
    root.render(
      <Sidebar
        active="transcription"
        collapsed={collapsed}
        update={null}
        onSelect={() => {}}
        onToggle={() => {}}
        bgRef={createRef<HTMLDivElement>()}
        searchRef={createRef<HTMLInputElement>()}
      />,
    ),
  );
}
const tip = () => document.querySelector<HTMLElement>(".side-tip");
const searchBox = () => host.querySelector<HTMLInputElement>('input[aria-label="Buscar ajustes"]')!;
async function focus(el: HTMLElement) {
  await act(async () => el.focus());
}
async function type(input: HTMLInputElement, value: string) {
  const setter = Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, "value")!.set!;
  await act(async () => {
    setter.call(input, value);
    input.dispatchEvent(new Event("input", { bubbles: true }));
  });
}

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

describe("Sidebar tooltip", () => {
  it("drops the rail item's bubble when the sidebar expands", async () => {
    await show(true);
    await focus(host.querySelector<HTMLButtonElement>('button[data-section="hotkeys"]')!);
    expect(tip()?.textContent).toBe("Atajos");

    await show(false);
    expect(tip()).toBeNull();
  });

  it("drops the collapse button's bubble when the sidebar collapses", async () => {
    await show(false);
    await focus(host.querySelector<HTMLButtonElement>(".collapse-btn")!);
    expect(tip()?.textContent).toBe("Contraer (Ctrl+B)");

    await show(true);
    expect(tip()).toBeNull();
  });
});

describe("Sidebar search", () => {
  it("keeps focus in the search box after clearing it with ×", async () => {
    await show(false);
    await type(searchBox(), "atajo");
    const clear = host.querySelector<HTMLButtonElement>('button[aria-label="Limpiar búsqueda"]')!;
    expect(clear).not.toBeNull();

    await act(async () => {
      clear.focus();
      clear.click();
    });

    expect(searchBox().value).toBe("");
    expect(host.querySelector('button[aria-label="Limpiar búsqueda"]')).toBeNull();
    expect(document.activeElement).toBe(searchBox());
  });
});
