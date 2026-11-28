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
