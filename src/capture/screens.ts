// The screens offered by "Grabar una pantalla completa", as seen from the one
// whose overlay shows the panel.

export interface Screen {
  index: number;
  name: string;
  primary: boolean;
  /** Place and size on the desktop, physical px. */
  x: number;
  y: number;
  width: number;
  height: number;
}

export type Side = "left" | "right" | "up" | "down";

export interface ScreenChoice extends Screen {
  label: string;
  /** Where it is from here; null for the screen you are on. */
  side: Side | null;
}

export const SIDE_TEXT: Record<Side, string> = { left: "a la izquierda", right: "a la derecha", up: "arriba", down: "abajo" };

function sideOf(s: Screen, here: Screen): Side {
  if (s.x + s.width <= here.x) return "left";
  if (s.x >= here.x + here.width) return "right";
  return s.y < here.y ? "up" : "down";
}

/** The screen you are on first, then the others as they stand on the desk. */
export function screenChoices(screens: Screen[], here: number): ScreenChoice[] {
  const own = screens.find((s) => s.index === here);
  const others = screens.filter((s) => s !== own).sort((a, b) => a.x - b.x || a.y - b.y);
  const list: ScreenChoice[] = own ? [{ ...own, label: others.length ? "Esta pantalla" : "Toda la pantalla", side: null }] : [];
  for (const s of others) list.push({ ...s, label: others.length === 1 ? "La otra pantalla" : s.name, side: own ? sideOf(s, own) : null });
  return list;
}
