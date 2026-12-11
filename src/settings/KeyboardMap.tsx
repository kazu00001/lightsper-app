// The Atajos keyboard map (approved design, "Atajos: mapa de teclado"): every
// shortcut on a Spanish keyboard. The selected shortcut's keys light up one
// after another in its colour; keys that shortcuts already use carry a lit
// bottom edge. Keys outside this block (F keys, Impr Pant) simply stay dark.

import type { CSSProperties } from "react";
import { accelText } from "../shared/hotkeyFormat";

export type KeyTone = "light" | "capture" | "record";

export interface MapShortcut {
  id: string;
  accel: string;
  tone: KeyTone;
}

type Key = [label: string, width: number, code: string];
const row = (chars: string): Key[] => [...chars].map((c) => [c, 1, /\d/.test(c) ? `Digit${c}` : `Key${c}`]);

const ROWS: Key[][] = [
  [["º", 1, "Backquote"], ...row("1234567890"), ["'", 1, "Minus"], ["¡", 1, "Equal"], ["Borrar", 1.8, "Backspace"]],
  [["Tab", 1.4, "Tab"], ...row("QWERTYUIOP"), ["`", 1, "BracketLeft"], ["+", 1, "BracketRight"], ["Intro", 1.4, "Enter"]],
  [["Mayús", 1.7, "CapsLock"], ...row("ASDFGHJKL"), ["Ñ", 1, "Semicolon"], ["´", 1, "Quote"], ["Ç", 1, "Backslash"], ["", 1.1, "Enter"]],
  [["Shift", 1.3, "ShiftLeft"], ["<", 1, "IntlBackslash"], ...row("ZXCVBNM"), [",", 1, "Comma"], [".", 1, "Period"], ["-", 1, "Slash"], ["Shift", 2.5, "ShiftRight"]],
  [["Ctrl", 1.3, "ControlLeft"], ["Win", 1.1, "MetaLeft"], ["Alt", 1.2, "AltLeft"], ["Espacio", 7.6, "Space"], ["AltGr", 1.2, "AltRight"], ["Menú", 1.1, "ContextMenu"], ["Ctrl", 1.3, "ControlRight"]],
];

const MODS: Record<string, string> = { Ctrl: "ControlLeft", Control: "ControlLeft", Alt: "AltLeft", Shift: "ShiftLeft", Super: "MetaLeft", Meta: "MetaLeft", Win: "MetaLeft" };

/** "Alt+Shift+Space" → ["AltLeft", "ShiftLeft", "Space"]: the keys to light. */
export function accelCodes(accel: string | null | undefined): string[] {
  if (!accel) return [];
  return accel
    .split("+")
    .filter(Boolean)
    .map((p) => MODS[p] ?? p);
}

export function KeyboardMap({ shortcuts, active }: { shortcuts: MapShortcut[]; active: string | null }) {
  const sel = shortcuts.find((s) => s.id === active) ?? null;
  const lit = sel ? accelCodes(sel.accel) : [];
  // The main key of each shortcut (the last one) is the one it takes.
  const taken = new Set(shortcuts.map((s) => accelCodes(s.accel).at(-1)).filter(Boolean) as string[]);
  return (
    <div className="kbmap" role="img" aria-label={`Teclado: ${sel ? accelText(sel.accel) : "ningún atajo elegido"}`} key={sel ? `${sel.id}:${sel.accel}` : "none"}>
      {ROWS.map((r, i) => (
        <div className="kbmap__row" key={i}>
          {r.map(([label, w, code], j) => {
            const at = lit.indexOf(code);
            return (
              <span
                key={j}
                className="kbmap__key"
                data-code={code}
                data-lit={at >= 0 ? sel!.tone : undefined}
                data-taken={taken.has(code) || undefined}
                style={{ flexGrow: w, "--d": `${Math.max(0, at) * 110}ms` } as CSSProperties}
              >
                {label}
              </span>
            );
          })}
        </div>
      ))}
    </div>
  );
}
