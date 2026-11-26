import type { ClipItem, ClipKind } from "../shared/types";

/** Sub-kind of `text` items, detected when copied. */
export type TextKind = "plain" | "color" | "code";

/** `ClipItem` plus the extras the clipboard module sends with each row. */
export interface ClipRow extends ClipItem {
  textKind: TextKind | null;
  /** `text` was cut for the list; the full text stays in the history. */
  truncated: boolean;
  /** Title of the window where it was copied. */
  sourceTitle: string | null;
}

export type Filter = ClipKind | "all";
