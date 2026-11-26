// Fixed-height list virtualization: only the rows in view (plus a small
// overscan) are in the DOM, so a 5000-item history scrolls like 10 items.

export interface RangeInput {
  scrollTop: number;
  viewport: number;
  rowHeight: number;
  count: number;
  overscan: number;
}

export interface Range {
  /** First rendered index (inclusive). */
  start: number;
  /** Last rendered index (exclusive). */
  end: number;
  /** translateY of the first rendered row. */
  offset: number;
  /** Full scroll height. */
  total: number;
}

export function visibleRange({ scrollTop, viewport, rowHeight, count, overscan }: RangeInput): Range {
  if (count <= 0 || rowHeight <= 0) return { start: 0, end: 0, offset: 0, total: 0 };
  const top = Math.max(0, scrollTop);
  const first = Math.floor(top / rowHeight);
  const last = Math.ceil((top + Math.max(0, viewport)) / rowHeight);
  const start = Math.min(count, Math.max(0, first - overscan));
  const end = Math.min(count, last + overscan);
  return { start, end, offset: start * rowHeight, total: count * rowHeight };
}

/** scrollTop that keeps `index` fully visible, moving as little as possible. */
export function revealScrollTop({ index, scrollTop, viewport, rowHeight }: { index: number; scrollTop: number; viewport: number; rowHeight: number }): number {
  const top = index * rowHeight;
  const bottom = top + rowHeight;
  if (top < scrollTop) return top;
  if (bottom > scrollTop + viewport) return Math.max(0, bottom - viewport);
  return scrollTop;
}
