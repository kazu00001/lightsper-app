// How the sidebar's active plate moves between items. A short hop slides; a
// long jump would sweep the plate across the whole list, so it fades out where
// it was and fades in at the new item instead.

export type MarkerMove = "none" | "slide" | "fade" | "appear" | "hide";

/** Rows the plate may slide across before it fades instead. */
const MAX_SLIDE_ROWS = 3;

export function markerMove(from: number | null, to: number | null, rowHeight: number): MarkerMove {
  if (to === null) return "hide";
  if (from === null) return "appear";
  const d = Math.abs(to - from);
  if (d < 1) return "none";
  return d <= rowHeight * MAX_SLIDE_ROWS ? "slide" : "fade";
}

/** Share of the collapse animation the sheet needs to reach its new edge. */
const SHEET_LANDS_AT = 0.6;

/**
 * Opacity frames for the active tab while the sidebar collapses or expands.
 * The rail takes its new width at once while the sheet slides over, so the
 * tab would float apart from the sheet (collapse) or cover it (expand). It
 * stays hidden until the sheet lands, then fades in joined to it.
 */
export function markerToggleFrames(): Keyframe[] {
  return [{ opacity: 0 }, { opacity: 0, offset: SHEET_LANDS_AT, easing: "ease-out" }, { opacity: 1 }];
}

/** Longest the light grows along the rail while it travels. */
const MAX_STRETCH = 1.45;
/** Extra length per row travelled. */
const STRETCH_PER_ROW = 0.14;

/**
 * Frames for a hop along the rail. The light stretches as it moves, a streak
 * that is longer for a longer hop, and lands at its own size. Position stays
 * proportional to progress, so the stretch never makes it stall or jump.
 */
export function markerSlideFrames(from: number, to: number, rowHeight: number): Keyframe[] {
  const rows = Math.abs(to - from) / rowHeight;
  const stretch = Math.min(MAX_STRETCH, 1 + STRETCH_PER_ROW * rows);
  const PEAK = 0.4;
  const mid = from + (to - from) * PEAK;
  return [
    { transform: `translateY(${from}px) scaleY(1)` },
    { transform: `translateY(${mid}px) scaleY(${stretch.toFixed(3)})`, offset: PEAK },
    { transform: `translateY(${to}px) scaleY(1)` },
  ];
}

type Box = { left: number; top: number; width: number; height: number };

const px = (v: number) => `${Math.round(v * 100) / 100}px`;

/**
 * Where an element should start gliding from after the rail changed width
 * (FLIP): its old place relative to the new one, on both axes. Null when it
 * was not on screen before (nowhere to come from) or moved too little to see.
 */
export function glideFrom(was: Box, now: Box): string | null {
  if (!was.width || !was.height) return null;
  const dx = was.left - now.left;
  const dy = was.top - now.top;
  if (Math.abs(dx) < 0.5 && Math.abs(dy) < 0.5) return null;
  return `translate(${px(dx)}, ${px(dy)})`;
}
