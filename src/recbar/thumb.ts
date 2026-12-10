// A lit key that slides between the keys of a well (the recorder tabs, the
// drawing tools), like the kit's Segmented thumb. Keys are gradients, which
// cannot cross-fade, so instead of the chosen key popping its face in, one
// thumb travels to it on transform. It is measured before paint, so it
// appears in place on mount and only moves when the choice changes or the
// layout reflows. Without layout (tests, a hidden window) it stays null and
// the chosen key draws its own face as before. Kept with the recording
// windows, like ./Digits and ./icons.

import { useLayoutEffect, useState, type RefObject } from "react";

export interface Thumb {
  x: number;
  y: number;
  w: number;
  h: number;
}

/** Where the thumb sits: over the first `selector` match inside `well`. */
export function measureThumb(well: HTMLElement, selector: string): Thumb | null {
  const on = well.querySelector<HTMLElement>(selector);
  if (!on || !on.offsetWidth) return null;
  return { x: on.offsetLeft, y: on.offsetTop, w: on.offsetWidth, h: on.offsetHeight };
}

function same(a: Thumb | null, b: Thumb | null): boolean {
  return a === b || (!!a && !!b && a.x === b.x && a.y === b.y && a.w === b.w && a.h === b.h);
}

/** The thumb for `well`, re-measured whenever `choice` changes. */
export function useKeyThumb(well: RefObject<HTMLElement | null>, selector: string, choice: unknown): Thumb | null {
  const [thumb, setThumb] = useState<Thumb | null>(null);
  useLayoutEffect(() => {
    const el = well.current;
    if (!el) {
      setThumb(null);
      return;
    }
    const measure = () => {
      const next = measureThumb(el, selector);
      setThumb((t) => (same(t, next) ? t : next));
    };
    measure();
    if (typeof ResizeObserver === "undefined") return;
    const ro = new ResizeObserver(measure);
    ro.observe(el);
    el.querySelectorAll("button").forEach((b) => ro.observe(b));
    return () => ro.disconnect();
  }, [well, selector, choice]);
  return thumb;
}
