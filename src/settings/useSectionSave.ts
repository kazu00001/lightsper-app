// Per-section autosave: settings patches go through the autosave machine;
// other persisted operations (dictionary rules, hotkeys, autostart…) are
// tracked so the same "Guardando…" / "Guardado automáticamente" shows.

import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import { useSettings } from "../shared/bootstrap";
import type { RpcError } from "../shared/rpc";
import type { DeepPartial, Settings } from "../shared/types";
import type { SaveState } from "../shared/ui";
import { createAutosave, mergePatch, type Autosave, type AutosaveState } from "./autosave";

export interface SectionSave {
  settings: Settings;
  state: SaveState;
  error: string | null;
  /** Persist a settings patch. */
  save: (patch: DeepPartial<Settings>) => void;
  /** Show the save indicator for any other persisted operation. Resolves undefined on failure. */
  track: <T>(op: Promise<T>) => Promise<T | undefined>;
}

const MIN_SAVING_MS = 350;

export function errorText(e: unknown, fallback = "Algo salió mal. Probá de nuevo."): string {
  return (e as RpcError)?.message || fallback;
}

export function useSectionSave(): SectionSave {
  const [live, update] = useSettings();
  // Unsaved changes drawn on top of the live settings, so a control moves on
  // the click instead of after the write and broadcast. Dropped once every
  // write has landed; kept on error, like the autosave keeps the patch.
  const [overlay, setOverlay] = useState<DeepPartial<Settings> | null>(null);
  const settings = useMemo(() => (overlay ? (mergePatch<DeepPartial<Settings>>(live, overlay) as Settings) : live), [live, overlay]);
  const [auto, setAuto] = useState<{ s: AutosaveState; e: string | null }>({ s: "saved", e: null });
  const [op, setOp] = useState<{ s: AutosaveState; e: string | null }>({ s: "saved", e: null });
  const ref = useRef<Autosave<DeepPartial<Settings>> | null>(null);
  const ops = useRef({ count: 0, since: 0, error: null as string | null, timer: 0 });

  useEffect(() => {
    const a = createAutosave<DeepPartial<Settings>>({
      save: (p) => update(p).catch((e) => Promise.reject(new Error(errorText(e, "No se pudo guardar. Probá de nuevo.")))),
      onState: (s, e) => {
        setAuto({ s, e });
        if (s === "saved") setOverlay(null);
      },
      minSavingMs: MIN_SAVING_MS,
    });
    ref.current = a;
    const o = ops.current;
    return () => {
      a.dispose();
      window.clearTimeout(o.timer);
    };
  }, [update]);

  const save = useCallback((patch: DeepPartial<Settings>) => {
    setOverlay((o) => mergePatch(o ?? {}, patch));
    ref.current?.schedule(patch);
  }, []);

  const track = useCallback(async <T,>(p: Promise<T>): Promise<T | undefined> => {
    const o = ops.current;
    if (o.count++ === 0) {
      o.since = Date.now();
      o.error = null;
    }
    window.clearTimeout(o.timer);
    setOp({ s: "saving", e: null });
    try {
      return await p;
    } catch (e) {
      o.error = errorText(e);
      return undefined;
    } finally {
      if (--o.count === 0) {
        const left = o.error ? 0 : Math.max(0, MIN_SAVING_MS - (Date.now() - o.since));
        o.timer = window.setTimeout(() => setOp(o.error ? { s: "error", e: o.error } : { s: "saved", e: null }), left);
      }
    }
  }, []);

  const state: SaveState = auto.s === "saving" || op.s === "saving" ? "saving" : auto.s === "error" || op.s === "error" ? "error" : "saved";
  const error = auto.s === "error" ? auto.e : op.s === "error" ? op.e : null;
  return { settings, state, error, save, track };
}
