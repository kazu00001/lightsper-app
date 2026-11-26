// Module-internal clipboard calls (the shared contract lives in src/shared/api.ts).
import { clipboard } from "../shared/api";
import { call } from "../shared/rpc";
import type { ClipRow, Filter } from "./types";

export const clipInternal = {
  /** The panel painted its first frame after `popup:opened` (latency log). */
  panelPainted: () => call<boolean>("clipboard", "panelPainted"),
  /** One item with its full (untruncated) text. */
  get: (id: string) => call<ClipRow>("clipboard", "get", { id }),
  /** Open a file with its app, or a link in the browser. */
  open: (id: string) => call<boolean>("clipboard", "open", { id }),
  /** Shelf: add whatever is on the clipboard now. */
  shelfPaste: () => call<boolean>("clipboard", "shelfPaste"),
};

export function listRows(filter: Filter, query: string, offset: number, limit: number) {
  return clipboard.list(filter, query, offset, limit) as Promise<{ items: ClipRow[]; total: number }>;
}

/** Module-internal events. */
export const EV_CHANGED = "clipboard:changed";
export const EV_SHELF_CHANGED = "clipboard:shelf-changed";
