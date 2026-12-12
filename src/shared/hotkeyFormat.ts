// Accelerator strings use KeyboardEvent.code names with modifiers first:
// "Alt+Shift+Space", "Ctrl+Alt+KeyD", "F9". Same format as Rust (global-hotkey).

const MODIFIER_CODES = new Set([
  "ControlLeft",
  "ControlRight",
  "AltLeft",
  "AltRight",
  "ShiftLeft",
  "ShiftRight",
  "MetaLeft",
  "MetaRight",
  "OSLeft",
  "OSRight",
]);

export interface AccelFromEvent {
  /** Complete accelerator, or null while only modifiers are held. */
  accel: string | null;
  /** Modifiers currently held (to preview while typing). */
  mods: string[];
}

export function accelFromEvent(e: KeyboardEvent): AccelFromEvent {
  const mods: string[] = [];
  if (e.ctrlKey) mods.push("Ctrl");
  if (e.altKey) mods.push("Alt");
  if (e.shiftKey) mods.push("Shift");
  if (e.metaKey) mods.push("Super");
  if (MODIFIER_CODES.has(e.code) || !e.code) return { accel: null, mods };
  return { accel: [...mods, e.code].join("+"), mods };
}

/** Ctrl, Alt or Shift alone can be a shortcut, left and right apart. */
const LONE_LABEL: Record<string, string> = {
  ControlLeft: "Ctrl izq.",
  ControlRight: "Ctrl der.",
  AltLeft: "Alt izq.",
  AltRight: "Alt der.",
  ShiftLeft: "Shift izq.",
  ShiftRight: "Shift der.",
};

/** A modifier going down that may become a shortcut by itself: no other
 *  modifier is held. AltGr arrives as left Ctrl, then right Alt, so right Alt
 *  ignores Ctrl. Its release, with nothing pressed in between, saves it. */
export function loneCandidate(e: KeyboardEvent): string | null {
  if (!LONE_LABEL[e.code]) return null;
  const fam = e.code.replace(/(Left|Right)$/, "");
  const held = { Control: e.ctrlKey, Alt: e.altKey, Shift: e.shiftKey, Meta: e.metaKey };
  const others = Object.entries(held).some(([k, on]) => on && k !== fam && !(e.code === "AltRight" && k === "Control"));
  return others ? null : e.code;
}

let layoutMap: Map<string, string> | null = null;

/** Load the keyboard layout so keys show the user's real labels (ñ, ´, º…). */
const TEXT_KEYS = new Set([
  "Space", "Enter", "Tab", "Backspace", "Backquote", "Minus", "Equal", "BracketLeft", "BracketRight",
  "Backslash", "Semicolon", "Quote", "Comma", "Period", "Slash", "IntlBackslash",
]);

/** A shortcut that takes a key used for typing (no Ctrl, Alt or Win): while
 *  it is set, that key no longer types in any app. Shift alone still types. */
export function blocksTyping(accel: string): boolean {
  const parts = accel.split("+");
  const key = parts[parts.length - 1];
  if (parts.some((p) => p === "Ctrl" || p === "Alt" || p === "Super")) return false;
  return /^(Key|Digit|Numpad\d)/.test(key) || TEXT_KEYS.has(key);
}

export async function loadLayout(): Promise<void> {
  try {
    const kb = (navigator as unknown as { keyboard?: { getLayoutMap(): Promise<Map<string, string>> } }).keyboard;
    if (kb) layoutMap = await kb.getLayoutMap();
  } catch {
    layoutMap = null;
  }
}

const NAMED: Record<string, string> = {
  Space: "Espacio",
  Enter: "Enter",
  Tab: "Tab",
  Backspace: "Retroceso",
  Delete: "Supr",
  Insert: "Insert",
  Home: "Inicio",
  End: "Fin",
  PageUp: "Re Pág",
  PageDown: "Av Pág",
  ArrowUp: "↑",
  ArrowDown: "↓",
  ArrowLeft: "←",
  ArrowRight: "→",
  PrintScreen: "Impr Pant",
  ScrollLock: "Bloq Despl",
  Pause: "Pausa",
  Escape: "Esc",
  NumpadAdd: "Num +",
  NumpadSubtract: "Num −",
  NumpadMultiply: "Num ×",
  NumpadDivide: "Num ÷",
  NumpadDecimal: "Num .",
  NumpadEnter: "Num Enter",
};

const MOD_LABEL: Record<string, string> = { Ctrl: "Ctrl", Alt: "Alt", Shift: "Shift", Super: "Win" };

export function keyLabel(code: string): string {
  if (MOD_LABEL[code]) return MOD_LABEL[code];
  if (LONE_LABEL[code]) return LONE_LABEL[code];
  if (NAMED[code]) return NAMED[code];
  if (code.startsWith("Key") && code.length === 4) return code.slice(3);
  if (code.startsWith("Digit")) return code.slice(5);
  if (code.startsWith("Numpad")) return `Num ${code.slice(6)}`;
  if (/^F\d{1,2}$/.test(code)) return code;
  const fromLayout = layoutMap?.get(code);
  if (fromLayout) return fromLayout.toUpperCase();
  return code;
}

/** "Alt+Shift+KeyS" → ["Alt", "Shift", "S"] */
export function accelKeys(accel: string | null | undefined): string[] {
  if (!accel) return [];
  return accel.split("+").filter(Boolean).map(keyLabel);
}

/** "Alt+Shift+KeyS" → "Alt + Shift + S" */
export function accelText(accel: string | null | undefined): string {
  return accelKeys(accel).join(" + ");
}
