// Focus return for lists whose rows swap with an inline editor: when the
// editor closes, focus goes back to the row instead of falling to the page.

/** Focus the element under `root` whose `data-<key>` equals `value`. Returns whether one was found. */
export function focusByData(root: HTMLElement | null, key: string, value: string): boolean {
  const el = Array.from(root?.querySelectorAll<HTMLElement>(`[data-${key}]`) ?? []).find((e) => e.dataset[key] === value);
  el?.focus();
  return !!el;
}
