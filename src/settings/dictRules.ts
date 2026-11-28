// Dictionary rules: one rule per detected word, compared like the search.

import type { DictRule } from "../shared/types";
import { fold } from "./sections";

/** The rule that already corrects `from`, ignoring the one being edited. */
export function findDuplicate(rules: DictRule[], from: string, exceptId?: string): DictRule | undefined {
  const key = fold(from.trim());
  return rules.find((r) => r.id !== exceptId && fold(r.from.trim()) === key);
}
