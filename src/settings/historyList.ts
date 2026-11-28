// Paged history lists.

/** Merge a fetched page into the list. Rows can shift between pages when new
 *  items arrive, so a later page skips ids already shown. */
export function appendPage<T extends { id: string }>(prev: T[] | null, page: T[], offset: number): T[] {
  if (offset === 0 || !prev) return page;
  const seen = new Set(prev.map((t) => t.id));
  return [...prev, ...page.filter((t) => !seen.has(t.id))];
}
