// Autosave state machine behind "Guardando…" / "Guardado automáticamente".
// - instant changes (toggles, selects) save right away;
// - typed changes are debounced and merged into one write;
// - writes are serialized, so a later change never lands before an earlier one;
// - "Guardando…" stays visible a minimum time so it reads as feedback, not flicker.

export type AutosaveState = "saving" | "saved" | "error";

export interface AutosaveOptions<P> {
  save: (patch: P) => Promise<unknown>;
  onState: (state: AutosaveState, error: string | null) => void;
  minSavingMs?: number;
}

export interface Autosave<P> {
  schedule(patch: P, debounceMs?: number): void;
  flush(): void;
  state(): AutosaveState;
  error(): string | null;
  dispose(): void;
}

const isObj = (v: unknown): v is Record<string, unknown> => !!v && typeof v === "object" && !Array.isArray(v);

/** Deep merge for settings patches: nested objects merge, everything else is replaced. */
export function mergePatch<P>(a: P, b: P): P {
  if (!isObj(a) || !isObj(b)) return b;
  const out: Record<string, unknown> = { ...a };
  for (const [k, v] of Object.entries(b)) out[k] = isObj(out[k]) && isObj(v) ? mergePatch(out[k], v) : v;
  return out as P;
}

export function createAutosave<P>({ save, onState, minSavingMs = 350 }: AutosaveOptions<P>): Autosave<P> {
  let state: AutosaveState = "saved";
  let err: string | null = null;
  let pending: P | null = null;
  let debounce: ReturnType<typeof setTimeout> | null = null;
  let settle: ReturnType<typeof setTimeout> | null = null;
  let inFlight = false;
  let savingSince = 0;
  let dead = false;

  const set = (s: AutosaveState, e: string | null = null) => {
    if (dead) return;
    const changed = s !== state || e !== err;
    state = s;
    err = e;
    if (changed) onState(s, e);
  };

  const finish = (failure: string | null) => {
    if (failure !== null) {
      set("error", failure);
      return;
    }
    const left = Math.max(0, minSavingMs - (Date.now() - savingSince));
    if (settle) clearTimeout(settle);
    settle = setTimeout(() => {
      settle = null;
      if (!inFlight && pending === null) set("saved");
    }, left);
  };

  const run = async () => {
    if (inFlight || pending === null || debounce) return;
    const patch = pending;
    pending = null;
    inFlight = true;
    let failure: string | null = null;
    try {
      await save(patch);
    } catch (e) {
      failure = e instanceof Error ? e.message : String(e);
    }
    inFlight = false;
    if (pending !== null && !debounce) {
      void run();
      return;
    }
    if (pending === null) finish(failure);
    else if (failure !== null) set("error", failure);
  };

  return {
    schedule(patch, debounceMs = 0) {
      pending = pending === null ? patch : mergePatch(pending, patch);
      if (settle) {
        clearTimeout(settle);
        settle = null;
      }
      if (state !== "saving") savingSince = Date.now();
      set("saving");
      if (debounce) clearTimeout(debounce);
      debounce = null;
      if (debounceMs > 0) {
        debounce = setTimeout(() => {
          debounce = null;
          void run();
        }, debounceMs);
      } else {
        void run();
      }
    },
    flush() {
      if (debounce) {
        clearTimeout(debounce);
        debounce = null;
      }
      void run();
    },
    state: () => state,
    error: () => err,
    dispose() {
      this.flush();
      dead = true;
      if (settle) clearTimeout(settle);
    },
  };
}
