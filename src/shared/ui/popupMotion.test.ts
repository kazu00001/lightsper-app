// @vitest-environment jsdom
// A prewarmed popup rests "closed" while hidden, opens on `popup:opened`,
// plays a short exit where the app closes it, and snaps closed on blur.

import { createRoot, type Root } from "react-dom/client";
import { act, createElement } from "react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { popupClass, usePopupMotion } from "./popupMotion";

(globalThis as unknown as { IS_REACT_ACT_ENVIRONMENT: boolean }).IS_REACT_ACT_ENVIRONMENT = true;

type Motion = ReturnType<typeof usePopupMotion>;
let roots: Root[] = [];
/** Minimal renderHook: the latest hook value lives in `result.current`. */
function renderHook(): { result: { current: Motion } } {
  const result = { current: undefined as unknown as Motion };
  function Probe() {
    result.current = usePopupMotion();
    return null;
  }
  const root = createRoot(document.createElement("div"));
  roots.push(root);
  act(() => root.render(createElement(Probe)));
  return { result };
}

let reduced = false;
beforeEach(() => {
  vi.useFakeTimers();
  reduced = false;
  window.matchMedia = ((q: string) => ({ matches: reduced && q.includes("reduce") })) as unknown as typeof window.matchMedia;
  document.documentElement.style.setProperty("--dur-exit", "130ms");
});
afterEach(() => {
  roots.forEach((r) => act(() => r.unmount()));
  roots = [];
  vi.useRealTimers();
});

const blur = () => act(() => void window.dispatchEvent(new Event("blur")));

describe("usePopupMotion", () => {
  it("rests closed, opens, and the class follows", () => {
    const { result } = renderHook();
    expect(result.current.phase).toBe("closed");
    expect(popupClass(result.current.phase)).toBe("is-closed");
    act(() => result.current.open());
    expect(result.current.phase).toBe("open");
    expect(popupClass(result.current.phase)).toBe("");
  });

  it("plays the exit for --dur-exit, then runs the hide", () => {
    const { result } = renderHook();
    act(() => result.current.open());
    const hide = vi.fn();
    act(() => result.current.leave(hide));
    expect(result.current.phase).toBe("leaving");
    expect(hide).not.toHaveBeenCalled();
    act(() => void vi.advanceTimersByTime(129));
    expect(hide).not.toHaveBeenCalled();
    act(() => void vi.advanceTimersByTime(1));
    expect(hide).toHaveBeenCalledOnce();
  });

  it("an open during the exit cancels the hide (interruptible)", () => {
    const { result } = renderHook();
    act(() => result.current.open());
    const hide = vi.fn();
    act(() => result.current.leave(hide));
    act(() => result.current.open());
    act(() => void vi.advanceTimersByTime(500));
    expect(hide).not.toHaveBeenCalled();
    expect(result.current.phase).toBe("open");
  });

  it("hides at once under reduced motion", () => {
    reduced = true;
    const { result } = renderHook();
    act(() => result.current.open());
    const hide = vi.fn();
    act(() => result.current.leave(hide));
    expect(hide).toHaveBeenCalledOnce();
    expect(result.current.phase).toBe("open");
  });

  it("a blur closes it, but not the shell taking focus right after opening", () => {
    const { result } = renderHook();
    act(() => result.current.open());
    blur();
    expect(result.current.phase).toBe("open");
    act(() => void vi.advanceTimersByTime(400));
    blur();
    expect(result.current.phase).toBe("closed");
  });

  it("shows itself if it gets focus but never heard the open event", () => {
    const { result } = renderHook();
    act(() => void window.dispatchEvent(new Event("focus")));
    expect(result.current.phase).toBe("closed");
    act(() => void vi.advanceTimersByTime(400));
    expect(result.current.phase).toBe("open");
  });
});
