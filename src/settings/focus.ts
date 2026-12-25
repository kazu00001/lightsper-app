// Focus return for lists whose rows swap with an inline editor: when the
// editor closes, focus goes back to the row instead of falling to the page.

import { useLayoutEffect, useRef } from "react";

/** When the control holding focus is removed with its row, focus the one that
 *  took its place. Call the result with the row's index before removing it;
 *  `selector` matches that control in every row, `count` is the number of rows. */
export function useFocusNeighbour(selector: string, count: number): (index: number) => void {
  const at = useRef<number | null>(null);
  useLayoutEffect(() => {
    const index = at.current;
    const holder = document.activeElement;
    if (index === null) return;
    at.current = null;
    if (holder && holder !== document.body && holder.isConnected) return;
    const all = document.querySelectorAll<HTMLElement>(selector);
    all[Math.min(index, all.length - 1)]?.focus();
  }, [selector, count]);
  return (index) => void (at.current = index);
}

/** Focus the element under `root` whose `data-<key>` equals `value`. Returns whether one was found. */
export function focusByData(root: HTMLElement | null, key: string, value: string): boolean {
  const el = Array.from(root?.querySelectorAll<HTMLElement>(`[data-${key}]`) ?? []).find((e) => e.dataset[key] === value);
  el?.focus();
  return !!el;
}
