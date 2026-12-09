// What to restore when Escape cancels a pointer drag half-way (C8).
import type { Rect } from "./geometry";
import type { Ann } from "./shapes";

export type DragState =
  | { kind: "new"; prevSel: Rect | null; prevEdit: boolean }
  | { kind: "move"; orig: Rect }
  | { kind: "resize"; orig: Rect }
  | { kind: "draw" }
  | { kind: "moveAnn"; orig: Ann; moved: boolean }
  | { kind: "bar" };

export interface CancelPlan {
  /** Selection to put back (undefined: leave as is). */
  sel?: Rect | null;
  /** Phase to put back. */
  phase?: "idle" | "edit";
  /** Annotation to put back in place of its dragged copy. */
  ann?: Ann;
}

export function cancelPlan(d: DragState): CancelPlan {
  switch (d.kind) {
    case "new":
      return { sel: d.prevSel, phase: d.prevEdit && d.prevSel ? "edit" : "idle" };
    case "move":
    case "resize":
      return { sel: d.orig, phase: "edit" };
    case "moveAnn":
      return d.moved ? { ann: d.orig } : {};
    default:
      return {};
  }
}
