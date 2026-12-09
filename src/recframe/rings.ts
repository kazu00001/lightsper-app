// Optional "Resaltar los clics": the recframe page in `?clicks` mode is a
// click-through, recorded overlay; Rust sends each press inside the recorded
// area (monitor-relative physical px) and a ring grows and fades there.

/** Rust → overlay: `{x, y}` for a press, `null` to clear (recording ended). */
export const EVENT_CLICK = "recording:click";
/** Ring animation length (keep in sync with `rf-click` in frame.css). */
export const RING_MS = 560;
/** A burst of clicks never piles up more rings than this. */
export const MAX_RINGS = 12;

export interface ClickEvent {
  x: number;
  y: number;
}

export interface Ring {
  id: number;
  /** CSS px, relative to the overlay (it covers the recorded monitor). */
  x: number;
  y: number;
  /** `performance.now()` when it appeared. */
  at: number;
}

/** Which view `recframe.html` renders: the frame, or the click rings. */
export function pageView(search: string): "frame" | "clicks" {
  return new URLSearchParams(search).has("clicks") ? "clicks" : "frame";
}

/** A ring for a press, in CSS px (`dpr` includes the Windows text size). */
export function ringAt(c: ClickEvent, dpr: number, id: number, now: number): Ring {
  const px = dpr > 0 ? dpr : 1;
  return { id, x: c.x / px, y: c.y / px, at: now };
}

/** Add a ring, dropping finished ones (a hidden page may never end them). */
export function addRing(list: Ring[], ring: Ring): Ring[] {
  return [...list.filter((r) => ring.at - r.at < RING_MS), ring].slice(-MAX_RINGS);
}
