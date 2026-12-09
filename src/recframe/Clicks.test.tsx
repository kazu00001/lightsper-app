// Optional click rings (S12): each press shows a ring that grows and fades,
// then goes away.

import { act } from "react";
import { createRoot, type Root } from "react-dom/client";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

const ev = vi.hoisted(() => ({ handlers: new Map<string, (p: unknown) => void>() }));

vi.mock("../shared/rpc", () => ({
  onSelf: (event: string, cb: (p: unknown) => void) => {
    ev.handlers.set(event, cb);
    return () => ev.handlers.delete(event);
  },
  on: () => () => {},
  call: vi.fn(() => Promise.resolve(null)),
}));

let root: Root;
let host: HTMLDivElement;

const press = (p: { x: number; y: number } | null) => act(() => ev.handlers.get("recording:click")!(p));
const rings = () => [...host.querySelectorAll<HTMLElement>(".rf-click")];

beforeEach(async () => {
  (globalThis as unknown as { IS_REACT_ACT_ENVIRONMENT: boolean }).IS_REACT_ACT_ENVIRONMENT = true;
  Object.defineProperty(window, "devicePixelRatio", { value: 1.25, configurable: true });
  const { ClickRings } = await import("./Clicks");
  host = document.createElement("div");
  document.body.appendChild(host);
  root = createRoot(host);
  await act(async () => root.render(<ClickRings />));
});

afterEach(() => {
  act(() => root.unmount());
  host.remove();
});

describe("ClickRings", () => {
  it("shows a ring centred on each press", () => {
    press({ x: 250, y: 125 });
    press({ x: 500, y: 50 });
    expect(rings().map((r) => [r.style.left, r.style.top])).toEqual([
      ["200px", "100px"],
      ["400px", "40px"],
    ]);
  });

  it("removes the ring once it has grown and faded", () => {
    press({ x: 250, y: 125 });
    act(() => {
      rings()[0].dispatchEvent(new Event("animationend", { bubbles: true }));
    });
    expect(rings()).toHaveLength(0);
  });

  it("clears every ring when the recording ends", () => {
    press({ x: 250, y: 125 });
    press({ x: 10, y: 10 });
    press(null);
    expect(rings()).toHaveLength(0);
  });
});
