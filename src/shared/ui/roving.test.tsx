// Every group of choices moves with the arrow keys and has one Tab stop.

import { act, useState } from "react";
import { createRoot, type Root } from "react-dom/client";
import { afterEach, beforeEach, describe, expect, it } from "vitest";
import { Segmented } from "./index";
import { useRovingChoice } from "./roving";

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

const items = () => [...host.querySelectorAll<HTMLButtonElement>("button")];
const key = (k: string, on = document.activeElement!) => act(async () => void on.dispatchEvent(new KeyboardEvent("keydown", { key: k, bubbles: true, cancelable: true })));
const stops = () => items().map((b) => b.tabIndex);

function Group({ role }: { role: "radio" | "tab" }) {
  const [v, set] = useState("");
  const roving = useRovingChoice();
  return (
    <div {...roving}>
      {["a", "b", "c"].map((x) => (
        <button key={x} type="button" role={role} {...(role === "tab" ? { "aria-selected": v === x } : { "aria-checked": v === x })} disabled={x === "b"} onClick={() => set(x)}>
          {x}
        </button>
      ))}
    </div>
  );
}

describe("a group of choices", () => {
  it("has one Tab stop, the first while nothing is chosen, and arrows move and choose, skipping the disabled", async () => {
    await act(async () => root.render(<Group role="radio" />));
    expect([items()[0].tabIndex, items()[2].tabIndex]).toEqual([0, -1]);
    items()[0].focus();
    await key("ArrowRight");
    expect(document.activeElement).toBe(items()[2]);
    expect(items()[2].getAttribute("aria-checked")).toBe("true");
    expect([items()[0].tabIndex, items()[2].tabIndex]).toEqual([-1, 0]);
    await key("ArrowDown");
    expect(document.activeElement).toBe(items()[0]);
    await key("ArrowUp");
    expect(document.activeElement).toBe(items()[2]);
  });

  it("leaves up and down to the page on a row of tabs", async () => {
    await act(async () => root.render(<Group role="tab" />));
    items()[0].focus();
    await key("ArrowDown");
    expect(document.activeElement).toBe(items()[0]);
    await key("ArrowRight");
    expect(items()[2].getAttribute("aria-selected")).toBe("true");
  });

  it("is how the shared Segmented works too", async () => {
    let value = "a";
    const draw = () => root.render(<Segmented label="x" value={value} onChange={(v) => ((value = v), draw())} options={[{ value: "a", label: "A" }, { value: "b", label: "B" }]} />);
    await act(async () => draw());
    expect(stops()).toEqual([0, -1]);
    items()[0].focus();
    await key("ArrowLeft");
    expect(value).toBe("b");
    expect(document.activeElement).toBe(items()[1]);
  });
});
