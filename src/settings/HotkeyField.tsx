// Hotkey recorder (S11): click the field and press the combination.
// While editing, the app's global hotkeys are released (hotkeys.suspend) so
// the current combination can be typed; they come back on exit (resume).
// Escape cancels (it is reserved). Locked while a recording is running.

import { Lock, RotateCcw, X } from "lucide-react";
import { useCallback, useEffect, useRef, useState } from "react";
import { hotkeys } from "../shared/api";
import { accelFromEvent, accelText, blocksTyping, keyLabel, loadLayout, loneCandidate } from "../shared/hotkeyFormat";
import type { RpcError } from "../shared/rpc";
import type { HotkeyAction } from "../shared/types";
import { Button, IconButton, Keycaps, Spinner } from "../shared/ui";
import { hotkeyErrorText } from "./hotkeyErrors";

const STRINGS = {
  es: {
    press: "Presioná una tecla o combinación…",
    blocks: (key: string, single: boolean) => `Mientras sea un atajo, ${single ? `la tecla ${key}` : key} deja de escribirse en todas las apps.`,
    useAnyway: "Usar igual",
    other: "Elegir otra",
    hint: "Esc para cancelar. Ctrl, Alt o Shift también sirven solos.",
    locked: "Terminá la grabación para cambiar los atajos.",
    reset: "Volver al atajo predeterminado",
    clear: "Quitar atajo",
    edit: "Cambiar atajo de",
    saved: "Atajo guardado",
  },
  en: {
    press: "Press a key or combination…",
    blocks: (key: string, single: boolean) => `While it is a shortcut, ${single ? `the ${key} key` : key} stops typing in every app.`,
    useAnyway: "Use it anyway",
    other: "Choose another",
    hint: "Esc to cancel. Ctrl, Alt or Shift work alone too.",
    locked: "Finish the recording to change shortcuts.",
    reset: "Restore the default shortcut",
    clear: "Remove shortcut",
    edit: "Change shortcut for",
    saved: "Shortcut saved",
  },
};

let layoutLoaded = false;

export function HotkeyField({
  action,
  label,
  value,
  defaultAccel,
  locked,
  track,
  lang = "es",
}: {
  action: HotkeyAction;
  label: string;
  value: string;
  defaultAccel?: string;
  locked?: boolean;
  track?: <T>(p: Promise<T>) => Promise<T | undefined>;
  lang?: "es" | "en";
}) {
  const t = STRINGS[lang];
  const [editing, setEditing] = useState(false);
  const [mods, setMods] = useState<string[]>([]);
  const [error, setError] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  // A key that types, waiting for "Usar igual" before it is saved.
  const [pending, setPending] = useState<string | null>(null);
  const editingRef = useRef(false);
  const fieldRef = useRef<HTMLDivElement>(null);
  // Ctrl, Alt or Shift pressed alone: saved when it is released. A ref, so a
  // re-render between the press and the release does not forget it.
  const loneRef = useRef<string | null>(null);
  const [, force] = useState(0);

  useEffect(() => {
    if (layoutLoaded) return;
    layoutLoaded = true;
    // Real key labels for the user's layout (ñ, ´, º…).
    void loadLayout().then(() => force((n) => n + 1));
  }, []);

  const stop = useCallback(async () => {
    if (!editingRef.current) return;
    editingRef.current = false;
    setEditing(false);
    setMods([]);
    try {
      const problems = await hotkeys.resume();
      const mine = problems.find((p) => p.action === action);
      if (mine) setError(hotkeyErrorText(mine.error, lang));
    } catch {
      /* resume failing leaves hotkeys as they were */
    }
  }, [action, lang]);

  const start = async () => {
    if (locked || editingRef.current) return;
    setError(null);
    setPending(null);
    try {
      await hotkeys.suspend();
    } catch (e) {
      setError(hotkeyErrorText({ code: (e as RpcError).code, message: (e as RpcError).message }, lang));
      return;
    }
    editingRef.current = true;
    setEditing(true);
    fieldRef.current?.focus();
  };

  const commit = useCallback(
    async (accel: string) => {
      setBusy(true);
      const op = hotkeys.set(action, accel);
      const res = await (track ? track(op) : op.catch(() => undefined));
      setBusy(false);
      if (!res) {
        setError(hotkeyErrorText({ code: "fallback", message: "" }, lang));
        return;
      }
      if (res.ok) {
        setError(null);
        void stop();
      } else {
        // Stay in edit mode so the next combination can be tried right away.
        setError(hotkeyErrorText(res.error, lang));
      }
    },
    [action, lang, stop, track],
  );

  // Capture keys at window level while editing so nothing else reacts.
  useEffect(() => {
    if (!editing) return;
    const down = (e: KeyboardEvent) => {
      e.preventDefault();
      e.stopPropagation();
      if (e.repeat || busy) return;
      loneRef.current = loneCandidate(e);
      if (e.code === "Escape") {
        if (!e.ctrlKey && !e.altKey && !e.shiftKey && !e.metaKey) {
          setError(null);
          void stop();
        } else {
          setError(hotkeyErrorText({ code: "reserved_escape" }, lang));
        }
        return;
      }
      const r = accelFromEvent(e);
      setMods(r.mods);
      if (!r.accel) return;
      if (blocksTyping(r.accel)) {
        setPending(r.accel);
        void stop();
      } else void commit(r.accel);
    };
    const up = (e: KeyboardEvent) => {
      e.preventDefault();
      if (loneRef.current && e.code === loneRef.current && !busy) {
        loneRef.current = null;
        void commit(e.code);
        return;
      }
      // Windows delivers PrintScreen as keyup only.
      if (e.code === "PrintScreen" && !busy) {
        const r = accelFromEvent(e);
        if (r.accel) void commit(r.accel);
        return;
      }
      setMods(accelFromEvent(e).mods);
    };
    const blur = () => void stop();
    window.addEventListener("keydown", down, true);
    window.addEventListener("keyup", up, true);
    window.addEventListener("blur", blur);
    return () => {
      window.removeEventListener("keydown", down, true);
      window.removeEventListener("keyup", up, true);
      window.removeEventListener("blur", blur);
    };
  }, [editing, busy, commit, stop, lang]);

  // Never leave global hotkeys suspended.
  useEffect(
    () => () => {
      if (editingRef.current) {
        editingRef.current = false;
        void hotkeys.resume().catch(() => {});
      }
    },
    [],
  );

  useEffect(() => {
    if (locked && editingRef.current) void stop();
  }, [locked, stop]);

  // Both buttons always hold their place, hidden when they don't apply, so
  // saving or clearing a shortcut never shifts the field sideways.
  const showReset = !!defaultAccel && value !== defaultAccel;
  const showClear = !!value;
  const hidden = { visibility: "hidden", opacity: 0 } as const;
  // Clearing, resetting or accepting a key hides or removes the button that
  // was pressed, so focus goes back to the field instead of the page body.
  const refocus = () => fieldRef.current?.focus({ preventScroll: true });

  return (
    <div className="hotkey">
      <div
        ref={fieldRef}
        role="button"
        tabIndex={locked ? -1 : 0}
        aria-label={value ? `${t.edit} ${label}: ${accelText(value)}` : `${t.edit} ${label}`}
        aria-disabled={locked || undefined}
        title={locked ? t.locked : undefined}
        className={`hotkey__field ${editing ? "is-editing" : ""} ${error ? "is-invalid" : ""} ${locked ? "is-locked" : ""}`}
        onClick={() => void start()}
        onKeyDown={(e) => {
          // Only a fresh press: an Enter held on one of this field's buttons keeps
          // repeating here once that button hands focus back.
          if (!editing && !e.repeat && (e.key === "Enter" || e.key === " ")) {
            e.preventDefault();
            void start();
          }
        }}
        onBlur={() => void stop()}
      >
        {editing ? (
          mods.length ? (
            <span className="ct-keycaps ct-keycaps--m">
              {mods.map((m) => (
                <kbd key={m}>{keyLabel(m)}</kbd>
              ))}
              <span className="hotkey__plus">+ …</span>
            </span>
          ) : (
            <span className="hotkey__prompt">{t.press}</span>
          )
        ) : (
          <Keycaps accel={value} />
        )}
        <span className="hotkey__end">
          {busy ? <Spinner size={14} /> : locked ? <Lock size={14} /> : null}
        </span>
      </div>
      {/* The field's accessible name is its shortcut, so its prompt and hint are announced from here. */}
      <span className="sr-only" role="status">
        {editing ? `${t.press} ${t.hint}` : ""}
      </span>
      {/* Hidden, not removed, while recording or when they don't apply. */}
      <IconButton
        size="s"
        label={t.reset}
        disabled={locked || !showReset}
        style={editing || !showReset ? hidden : undefined}
        onClick={() => {
          if (!defaultAccel) return;
          refocus();
          void commit(defaultAccel);
        }}
      >
        <RotateCcw size={16} />
      </IconButton>
      <IconButton
        size="s"
        label={t.clear}
        disabled={locked || !showClear}
        style={editing || !showClear ? hidden : undefined}
        onClick={() => {
          refocus();
          void commit("");
        }}
      >
        <X size={16} />
      </IconButton>
      {/* Its own line: next to the prompt it ran past the edge of the panel.
          Announced from the status above. */}
      {editing && (
        <span className="hotkey__under" aria-hidden="true">
          {t.hint}
        </span>
      )}
      {pending && (
        <div className="hotkey__warn" role="alert">
          <span>{t.blocks(accelText(pending), !pending.includes("+"))}</span>
          <span className="hotkey__warn-actions">
            <Button size="s" variant="ghost" onClick={() => void start()}>
              {t.other}
            </Button>
            <Button
              size="s"
              onClick={() => {
                const accel = pending;
                refocus();
                setPending(null);
                void commit(accel);
              }}
            >
              {t.useAnyway}
            </Button>
          </span>
        </div>
      )}
      {error && (
        <span className="field-error hotkey__error" role="alert">
          {error}
        </span>
      )}
    </div>
  );
}
