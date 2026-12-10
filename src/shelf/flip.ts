// Shelf items slide to their new place when the list changes (an item
// leaves or a new one arrives on top) instead of jumping, like the
// clipboard rows do. FLIP: measure before and after, then play each moved
// item from its old offset back to zero.

/** Items present both times whose top moved, with the offset to start from
 *  (old top minus new top). New items have no old place and are left to
 *  their own entrance. */
export function flipShifts(prev: ReadonlyMap<string, number>, next: ReadonlyMap<string, number>): [string, number][] {
  const out: [string, number][] = [];
  for (const [id, top] of next) {
    const before = prev.get(id);
    if (before !== undefined && before !== top) out.push([id, before - top]);
  }
  return out;
}

/** Top of each `[data-id]` child of the list, by id. */
export function measureTops(list: HTMLElement | null): Map<string, number> {
  const tops = new Map<string, number>();
  if (!list) return tops;
  for (const el of Array.from(list.children) as HTMLElement[]) {
    const id = el.dataset.id;
    if (id) tops.set(id, el.offsetTop);
  }
  return tops;
}
