// The custom background may live in any folder; the asset protocol only
// serves folders allowed at runtime, and that permission does not survive a
// restart. Pages that paint the background call this once per path.
// Kept dependency-light: the prewarmed tray page imports it.

import { useEffect } from "react";
import { app } from "../shared/api";
import { applyTheme } from "../shared/theme";
import type { Settings } from "../shared/types";

const allowed = new Set<string>();

export async function ensureBackground(s: Settings): Promise<void> {
  const path = s.appearance.customBackground;
  if (!path) return;
  const dir = path.replace(/[\\/][^\\/]+$/, "");
  if (allowed.has(dir)) return;
  allowed.add(dir);
  try {
    await app.allowAssetDir(dir);
    await applyTheme(s, { allowBackground: true });
  } catch {
    allowed.delete(dir);
  }
}

export function useBackgroundAccess(s: Settings): void {
  useEffect(() => {
    void ensureBackground(s);
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [s.appearance.customBackground]);
}
