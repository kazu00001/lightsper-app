// Pure geometry for the capture overlay: selection math, handles and the
// Lightshot-style docking of the two toolbars. Everything is in CSS px of the
// overlay window unless a name says otherwise. No DOM access here.

export interface Point {
  x: number;
  y: number;
}
export interface Size {
  w: number;
  h: number;
}
export interface Rect {
  x: number;
  y: number;
  w: number;
  h: number;
}

export type Handle = "nw" | "n" | "ne" | "e" | "se" | "s" | "sw" | "w";
export const HANDLES: Handle[] = ["nw", "n", "ne", "e", "se", "s", "sw", "w"];

export function normRect(a: Point, b: Point): Rect {
  return { x: Math.min(a.x, b.x), y: Math.min(a.y, b.y), w: Math.abs(a.x - b.x), h: Math.abs(a.y - b.y) };
}

export function rectContains(r: Rect, p: Point): boolean {
  return p.x >= r.x && p.y >= r.y && p.x <= r.x + r.w && p.y <= r.y + r.h;
}

export function rectsOverlap(a: Rect, b: Rect): boolean {
  return a.x < b.x + b.w && b.x < a.x + a.w && a.y < b.y + b.h && b.y < a.y + a.h;
}

const clamp = (v: number, lo: number, hi: number) => Math.min(Math.max(v, lo), Math.max(lo, hi));

/** Move `r` inside `b`, shrinking it when it is larger than `b`. */
export function clampRect(r: Rect, b: Rect): Rect {
  const w = Math.min(r.w, b.w);
  const h = Math.min(r.h, b.h);
  return { x: clamp(r.x, b.x, b.x + b.w - w), y: clamp(r.y, b.y, b.y + b.h - h), w, h };
}

export function moveRect(r: Rect, dx: number, dy: number, b: Rect): Rect {
  return clampRect({ ...r, x: r.x + dx, y: r.y + dy }, b);
}

export function handlePoints(r: Rect): Record<Handle, Point> {
  const cx = r.x + r.w / 2;
  const cy = r.y + r.h / 2;
  const R = r.x + r.w;
  const B = r.y + r.h;
  return {
    nw: { x: r.x, y: r.y },
    n: { x: cx, y: r.y },
    ne: { x: R, y: r.y },
    e: { x: R, y: cy },
    se: { x: R, y: B },
    s: { x: cx, y: B },
    sw: { x: r.x, y: B },
    w: { x: r.x, y: cy },
  };
}

/** Handle within `radius` of `p` (corners win over edges). */
export function hitHandle(r: Rect, p: Point, radius: number): Handle | null {
  const pts = handlePoints(r);
  let best: Handle | null = null;
  let bestD = radius * radius;
  for (const h of ["nw", "ne", "se", "sw", "n", "e", "s", "w"] as Handle[]) {
    const dx = pts[h].x - p.x;
    const dy = pts[h].y - p.y;
    const d = dx * dx + dy * dy;
    if (d <= bestD) {
      best = h;
      bestD = d;
    }
  }
  return best;
}

/** Resize `r` by dragging `handle` to `p`; crossing the opposite side flips. */
export function resizeRect(r: Rect, handle: Handle, p: Point, b: Rect): Rect {
  const q = { x: clamp(p.x, b.x, b.x + b.w), y: clamp(p.y, b.y, b.y + b.h) };
  let x0 = r.x;
  let y0 = r.y;
  let x1 = r.x + r.w;
  let y1 = r.y + r.h;
  if (handle.includes("w")) x0 = q.x;
  if (handle.includes("e")) x1 = q.x;
  if (handle.includes("n")) y0 = q.y;
  if (handle.includes("s")) y1 = q.y;
  return normRect({ x: x0, y: y0 }, { x: x1, y: y1 });
}

/** Selection in CSS px → integer image pixels. `frame` is where the image is drawn. */
export function toImagePx(sel: Rect, frame: Rect, scale: number): Rect {
  const x0 = Math.round((sel.x - frame.x) * scale);
  const y0 = Math.round((sel.y - frame.y) * scale);
  const x1 = Math.round((sel.x + sel.w - frame.x) * scale);
  const y1 = Math.round((sel.y + sel.h - frame.y) * scale);
  return { x: x0, y: y0, w: Math.max(0, x1 - x0), h: Math.max(0, y1 - y0) };
}

/** "W × H" label: above the selection's top-left corner, inside when it does not fit. */
/** Inverse of toImagePx: image px of the view → CSS px of the overlay. */
export function fromImagePx(r: Rect, frame: Rect, scale: number): Rect {
  return { x: frame.x + r.x / scale, y: frame.y + r.y / scale, w: r.w / scale, h: r.h / scale };
}

/** The first (frontmost) window that contains `p`, or null. */
export function windowAt(wins: readonly Rect[], p: Point): Rect | null {
  return wins.find((w) => rectContains(w, p)) ?? null;
}

export function sizeLabelPos(sel: Rect, label: Size, screen: Size, gap = 6): Point {
  const above = sel.y - gap - label.h;
  const y = above >= 0 ? above : sel.y + gap;
  const x = clamp(above >= 0 ? sel.x : sel.x + gap, gap, screen.w - label.w - gap);
  return { x, y: clamp(y, gap, screen.h - label.h - gap) };
}

/**
 * Where the frozen screen goes in the overlay. The window's CSS size is
 * rounded to whole px, so stretching the image over it resamples every pixel
 * when the zoom is fractional (e.g. Windows text size 110 %): blurry. Sized
 * at image px / dpr instead, each image pixel lands on one screen pixel.
 * Falls back to the window size when the image is not this monitor's size.
 */
export function screenFrame(image: Size, viewport: Size, dpr: number): { frame: Rect; scale: number } {
  const w = image.w / dpr;
  const h = image.h / dpr;
  if (Math.abs(w - viewport.w) <= 2 && Math.abs(h - viewport.h) <= 2) {
    return { frame: { x: 0, y: 0, w, h }, scale: dpr };
  }
  return { frame: { x: 0, y: 0, w: viewport.w, h: viewport.h }, scale: image.w / Math.max(1, viewport.w) };
}

/**
 * Editor layout: draw `image` (physical px) centered in the free area of the
 * viewport, never larger than one image pixel per device pixel.
 */
export function fitImage(
  image: Size,
  viewport: Size,
  dpr: number,
  pad: { x: number; top: number; bottom: number },
): { frame: Rect; scale: number } {
  const cssW = image.w / dpr;
  const cssH = image.h / dpr;
  const availW = Math.max(1, viewport.w - 2 * pad.x);
  const availH = Math.max(1, viewport.h - pad.top - pad.bottom);
  const fit = Math.min(1, availW / cssW, availH / cssH);
  // Snap to device pixels, not CSS px: at a fractional scale a whole-CSS-px
  // size can land one device px off the image and resample all of it.
  const snap = (v: number) => Math.round(v * dpr) / dpr;
  const w = fit === 1 ? cssW : Math.max(1, snap(cssW * fit));
  const h = fit === 1 ? cssH : Math.max(1, snap(cssH * fit));
  const x = snap(pad.x + (availW - w) / 2);
  const y = snap(pad.top + (availH - h) / 2);
  return { frame: { x, y, w, h }, scale: image.w / w };
}

export function intersectRect(a: Rect, b: Rect): Rect | null {
  const x = Math.max(a.x, b.x);
  const y = Math.max(a.y, b.y);
  const r = Math.min(a.x + a.w, b.x + b.w);
  const btm = Math.min(a.y + a.h, b.y + b.h);
  return r > x && btm > y ? { x, y, w: r - x, h: btm - y } : null;
}

// ------------------------------------------------------------- docking ----

export type Side = "right" | "left" | "above" | "below" | "inside";
export interface Docked {
  x: number;
  y: number;
  side: Side;
}
export interface DockOptions {
  gap?: number;
  margin?: number;
  toolsOrientation?: "vertical" | "horizontal";
}

/**
 * Lightshot frame: a vertical tools bar to the right of the selection
 * (bottom aligned) and a horizontal actions bar below it (right aligned),
 * forming an "L" at the bottom-right corner. Each bar flips to the other side
 * when it does not fit, then inside the selection. Bars never leave the screen
 * and never overlap each other.
 */
export function dockToolbars(
  sel: Rect,
  screen: Size,
  bars: { tools: Size; actions: Size },
  opts: DockOptions = {},
): { tools: Docked; actions: Docked } {
  const gap = opts.gap ?? 8;
  const m = opts.margin ?? 8;
  const T = bars.tools;
  const A = bars.actions;
  const R = sel.x + sel.w;
  const B = sel.y + sel.h;
  const fitsX = (x: number, w: number) => x >= m && x + w <= screen.w - m;
  const fitsY = (y: number, h: number) => y >= m && y + h <= screen.h - m;
  const cx = (x: number, w: number) => clamp(x, m, screen.w - m - w);
  const cy = (y: number, h: number) => clamp(y, m, screen.h - m - h);

  // Actions: below → above → inside bottom; right aligned with the selection.
  let actions: Docked;
  if (fitsY(B + gap, A.h)) actions = { x: cx(R - A.w, A.w), y: B + gap, side: "below" };
  else if (fitsY(sel.y - gap - A.h, A.h)) actions = { x: cx(R - A.w, A.w), y: sel.y - gap - A.h, side: "above" };
  else actions = { x: cx(R - gap - A.w, A.w), y: cy(B - gap - A.h, A.h), side: "inside" };

  let tools: Docked;
  if (opts.toolsOrientation === "horizontal") {
    // Horizontal tools: above → inside top; right aligned.
    const above = sel.y - gap - T.h;
    if (fitsY(above, T.h) && actions.side !== "above") tools = { x: cx(R - T.w, T.w), y: above, side: "above" };
    else tools = { x: cx(R - gap - T.w, T.w), y: cy(sel.y + gap, T.h), side: "inside" };
  } else if (fitsX(R + gap, T.w)) tools = { x: R + gap, y: cy(B - T.h, T.h), side: "right" };
  else if (fitsX(sel.x - gap - T.w, T.w)) tools = { x: sel.x - gap - T.w, y: cy(B - T.h, T.h), side: "left" };
  else tools = { x: cx(R - gap - T.w, T.w), y: cy(B - gap - T.h, T.h), side: "inside" };

  const box = (d: Docked, s: Size): Rect => ({ x: d.x, y: d.y, w: s.w, h: s.h });
  if (rectsOverlap(box(tools, T), box(actions, A))) {
    // 1) Stack the tools bar above or below the actions bar (closest wins).
    const ys = [actions.y - gap - T.h, actions.y + A.h + gap].filter((y) => fitsY(y, T.h));
    ys.sort((a, b) => Math.abs(a - tools.y) - Math.abs(b - tools.y));
    if (ys.length) tools = { ...tools, y: ys[0] };
    else {
      // 2) Put the actions bar beside the tools bar.
      const xs = [tools.x - gap - A.w, tools.x + T.w + gap].filter((x) => fitsX(x, A.w));
      if (xs.length) actions = { ...actions, x: xs[0] };
    }
  }
  return { tools, actions };
}

export type TipAlign = "start" | "end";

/**
 * A horizontal bar within `edge` px of a screen side: its outer keys anchor
 * their tooltips to that side instead of centering them on the key, so the
 * overlay's edge does not cut them off.
 */
export function tipAlign(pos: Point | undefined, size: Size, screen: Size, edge = 120): TipAlign | undefined {
  if (!pos) return undefined;
  if (pos.x + size.w > screen.w - edge) return "end";
  if (pos.x < edge) return "start";
  return undefined;
}

/** Clamp a free (dragged) bar inside the screen. */
export function clampBar(p: Point, size: Size, screen: Size, margin = 8): Point {
  return { x: clamp(p.x, margin, screen.w - margin - size.w), y: clamp(p.y, margin, screen.h - margin - size.h) };
}
