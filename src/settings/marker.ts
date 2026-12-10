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
