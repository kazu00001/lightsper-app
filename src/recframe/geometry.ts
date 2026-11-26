// Pure geometry for the recording frame: physical ↔ CSS px and border drags.

import type { Rect } from "../shared/types";

export type Handle = "move" | "n" | "s" | "e" | "w" | "ne" | "nw" | "se" | "sw";

/** Smallest area (physical px) — matches `MIN_AREA` in Rust. */
export const MIN_AREA = 64;

/** Physical virtual-desktop rect → CSS px inside the frame window. */
export function toCss(r: Rect, monitor: Rect, scale: number): Rect {
  return { x: (r.x - monitor.x) / scale, y: (r.y - monitor.y) / scale, w: r.w / scale, h: r.h / scale };
}

/** CSS px inside the frame window → physical virtual-desktop rect. */
export function toPhysical(r: Rect, monitor: Rect, scale: number): Rect {
  return {
    x: Math.round(r.x * scale + monitor.x),
    y: Math.round(r.y * scale + monitor.y),
    w: Math.round(r.w * scale),
    h: Math.round(r.h * scale),
  };
}

/** Apply a drag of (dx, dy) CSS px on `handle`, kept inside `bounds`. */
export function dragRect(start: Rect, handle: Handle, dx: number, dy: number, bounds: Rect, min: number): Rect {
  const right = bounds.x + bounds.w;
  const bottom = bounds.y + bounds.h;
  if (handle === "move") {
    return {
      x: Math.min(Math.max(start.x + dx, bounds.x), right - start.w),
      y: Math.min(Math.max(start.y + dy, bounds.y), bottom - start.h),
      w: start.w,
      h: start.h,
    };
  }
  let { x, y, w, h } = start;
  const sRight = start.x + start.w;
  const sBottom = start.y + start.h;
  if (handle.includes("w")) {
    x = Math.min(Math.max(start.x + dx, bounds.x), sRight - min);
    w = sRight - x;
  }
  if (handle.includes("e")) {
    w = Math.min(Math.max(start.w + dx, min), right - start.x);
  }
  if (handle.includes("n")) {
    y = Math.min(Math.max(start.y + dy, bounds.y), sBottom - min);
    h = sBottom - y;
  }
  if (handle.includes("s")) {
    h = Math.min(Math.max(start.h + dy, min), bottom - start.y);
  }
  return { x, y, w, h };
}
