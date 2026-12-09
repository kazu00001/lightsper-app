// The guide saves straight through `update` (no autosave queue). Unsaved
// changes are drawn on top of the live settings so a control moves on the
// click instead of after the disk write and broadcast. The overlay is dropped
// once every write has settled: the live settings then hold what was stored,
// or the old value when a write failed.

import { useMemo, useRef, useState } from "react";
import { mergePatch } from "../settings/autosave";
import type { DeepPartial, Settings } from "../shared/types";

export function useOptimisticSave(
  live: Settings,
  update: (patch: DeepPartial<Settings>) => Promise<Settings>,
  onError: () => void,
): [Settings, (patch: DeepPartial<Settings>) => void] {
  const [overlay, setOverlay] = useState<DeepPartial<Settings> | null>(null);
  const inFlight = useRef(0);
  const settings = useMemo(() => (overlay ? (mergePatch<DeepPartial<Settings>>(live, overlay) as Settings) : live), [live, overlay]);

  const save = (patch: DeepPartial<Settings>) => {
    setOverlay((o) => mergePatch(o ?? {}, patch));
    inFlight.current++;
    void update(patch)
      .catch(onError)
      .finally(() => {
        if (--inFlight.current === 0) setOverlay(null);
      });
  };
  return [settings, save];
}
