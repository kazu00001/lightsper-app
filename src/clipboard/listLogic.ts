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

/** The list after a refresh of its first `requested` rows. Rows loaded beyond
 *  that window stay below it (pages the user scrolled through); inside the
 *  window the refresh is the truth, so deleted rows cannot come back. */
export function mergeFirstPage<T extends { id: string }>(loaded: T[], firstPage: T[], total: number, requested: number): T[] {
  if (loaded.length <= requested || firstPage.length >= total) return firstPage;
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
  // Expired and capped items leave from the end of the list: never keep
  // more rows than the history now has.
  return [...firstPage, ...loaded.slice(anchor + 1).filter((r) => !seen.has(r.id))].slice(0, total);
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

/** Rows reachable with Ctrl+1..Ctrl+9 (optional "quick paste with numbers"). */
export const QUICK_PASTE_ROWS = 9;

/** Ctrl+1..Ctrl+9 (top row, or numpad with NumLock on) → row index 0..8 of the shown list,
 *  only while the optional quick paste is on. Matched by physical key so it
 *  works on any layout; AltGr (Ctrl+Alt) is left alone because it types
 *  symbols such as "@" and "#" on Spanish keyboards. Auto-repeat is ignored
 *  so holding the keys pastes once. */
export function quickPasteSlot(
  e: { code: string; key?: string; ctrlKey: boolean; metaKey?: boolean; altKey?: boolean; shiftKey: boolean; repeat?: boolean },
  enabled: boolean,
): number | null {
  if (!enabled || !(e.ctrlKey || e.metaKey) || e.altKey || e.shiftKey || e.repeat) return null;
  const m = /^(?:Digit|Numpad)([1-9])$/.exec(e.code);
  if (!m) return null;
  // With NumLock off the numpad sends End, ArrowDown, PageDown...: those keep
  // moving the selection instead of pasting.
  if (e.code.startsWith("Numpad") && e.key !== undefined && e.key !== m[1]) return null;
  return Number(m[1]) - 1;
}

/** Delay before a search runs: typing waits briefly, clearing does not. */
export const SEARCH_DEBOUNCE_MS = 80;
