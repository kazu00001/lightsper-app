// Pure list logic of the panel: selection that follows an item, merging a
// refreshed first page into already-loaded rows, a bounded text cache and
// the hover gate. Kept apart from React so it can be unit-tested.

import type { ClipRow } from "./types";

/** Index to select after the list changed: the same item if it is still
 *  there (a pin moves it), else the old index clamped to the new list. */
export function selectionAfterRefresh(selectedId: string | null, prevIndex: number, next: { id: string }[]): number {
  if (next.length === 0) return 0;
  if (selectedId !== null) {
    const i = next.findIndex((r) => r.id === selectedId);
    if (i >= 0) return i;
  }
  return Math.min(Math.max(0, prevIndex), next.length - 1);
}

/** Put a refreshed first page in front of the rows already loaded, keeping
 *  the loaded rows below it (pages the user scrolled through) instead of
 *  cutting the list down to the refreshed page. */
export function mergeFirstPage<T extends { id: string }>(loaded: T[], firstPage: T[]): T[] {
  if (loaded.length <= firstPage.length) return firstPage;
  const pos = new Map(loaded.map((r, i) => [r.id, i]));
  // Anchor: the last refreshed row that was already loaded; what follows it
  // in the old list is the part the refresh did not cover.
  let anchor = -1;
  for (let i = firstPage.length - 1; i >= 0; i--) {
    const p = pos.get(firstPage[i].id);
    if (p !== undefined) {
      anchor = p;
      break;
    }
  }
  if (anchor < 0) return firstPage;
  const seen = new Set(firstPage.map((r) => r.id));
  return [...firstPage, ...loaded.slice(anchor + 1).filter((r) => !seen.has(r.id))];
}

/** Insert into a cache keeping only the newest `max` entries. */
export function boundedPut<V>(cache: Record<string, V>, key: string, value: V, max: number): Record<string, V> {
  const entries = Object.entries(cache).filter(([k]) => k !== key);
  entries.push([key, value]);
  return Object.fromEntries(entries.slice(-max));
}

/** Hover selects a row only after the pointer really moved: a panel that
 *  opens under a resting mouse (or rows sliding in) fires mousemove with no
 *  user movement. The first position seen is the origin. */
export function createHoverGate(threshold = 4) {
  let origin: { x: number; y: number } | null = null;
  let moved = false;
  return {
    reset() {
      origin = null;
      moved = false;
    },
    accept(x: number, y: number): boolean {
      if (moved) return true;
      if (!origin) {
        origin = { x, y };
        return false;
      }
      if (Math.hypot(x - origin.x, y - origin.y) >= threshold) moved = true;
      return moved;
    },
  };
}

export type RowShortcut = "paste" | "copy" | "pin" | "delete" | "edit" | "trim" | "reveal" | "open";

/** Keyboard shortcut → row action, for actions that otherwise need the mouse. */
export function rowShortcut(e: { key: string; ctrlKey: boolean; metaKey?: boolean; shiftKey: boolean; altKey?: boolean }, item: Pick<ClipRow, "kind"> | undefined): RowShortcut | null {
  if (!item || !(e.ctrlKey || e.metaKey) || e.altKey) return null;
  const k = e.key.toLowerCase();
  if (k === "e" && !e.shiftKey && item.kind === "image") return "edit";
  if (k === "t" && !e.shiftKey && item.kind === "video") return "trim";
  if (k === "o" && !e.shiftKey && (item.kind === "link" || item.kind === "file" || item.kind === "video" || item.kind === "image")) return "open";
  if (k === "o" && e.shiftKey && (item.kind === "file" || item.kind === "video" || item.kind === "image")) return "reveal";
  return null;
}

/** Delay before a search runs: typing waits briefly, clearing does not. */
export const SEARCH_DEBOUNCE_MS = 80;
