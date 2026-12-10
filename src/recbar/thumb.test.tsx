// The sliding key thumb: where it sits, and that it follows the choice.

import { act, useRef } from "react";
import { createRoot, type Root } from "react-dom/client";
import { afterEach, beforeEach, describe, expect, it } from "vitest";
import { measureThumb, useKeyThumb, type Thumb } from "./thumb";

/** jsdom has no layout: give each key a fixed box (60 px wide, 4 px apart). */
function layOut(well: HTMLElement) {
  well.querySelectorAll<HTMLElement>("button").forEach((b, i) => {
    Object.defineProperties(b, {
      offsetLeft: { configurable: true, value: 3 + i * 64 },
      offsetTop: { configurable: true, value: 3 },
      offsetWidth: { configurable: true, value: 60 },
      offsetHeight: { configurable: true, value: 28 },
    });
  });
}

describe("measureThumb", () => {
  it("covers the chosen key", () => {
    const well = document.createElement("div");
    well.innerHTML = '<button></button><button class="is-on"></button>';
    layOut(well);
    expect(measureThumb(well, ".is-on")).toEqual({ x: 67, y: 3, w: 60, h: 28 });
  });

  it("is null without a chosen key or without layout", () => {
    const well = document.createElement("div");
    well.innerHTML = "<button></button>";
    layOut(well);
    expect(measureThumb(well, ".is-on")).toBeNull();
    well.innerHTML = '<button class="is-on"></button>';
    expect(measureThumb(well, ".is-on")).toBeNull();
  });
});

describe("useKeyThumb", () => {
  let root: Root;
  let host: HTMLDivElement;
  let seen: Thumb | null;

  function Well({ on }: { on: number }) {
    const ref = useRef<HTMLDivElement>(null);
    seen = useKeyThumb(ref, ".is-on", on);
    return (
      <div ref={ref}>
        {[0, 1, 2].map((i) => (
          <button key={i} className={i === on ? "is-on" : ""} />
        ))}
      </div>
    );
  }

  beforeEach(() => {
    (globalThis as unknown as { IS_REACT_ACT_ENVIRONMENT: boolean }).IS_REACT_ACT_ENVIRONMENT = true;
    seen = null;
    host = document.createElement("div");
    document.body.appendChild(host);
    root = createRoot(host);
  });

  afterEach(() => {
    act(() => root.unmount());
    host.remove();
  });

  it("stays null without layout, so the chosen key keeps its own face", () => {
    act(() => root.render(<Well on={0} />));
    expect(seen).toBeNull();
  });

  it("moves to the newly chosen key", () => {
    act(() => root.render(<Well on={0} />));
    layOut(host.firstElementChild as HTMLElement);
    act(() => root.render(<Well on={2} />));
    expect(seen).toEqual({ x: 131, y: 3, w: 60, h: 28 });
  });
});
