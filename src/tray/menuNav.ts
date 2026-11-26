// Pure keyboard model of the tray menu: arrows cycle through enabled items,
// Home/End jump to the edges, Enter/Space activate, Escape closes.

export type NavIntent = "next" | "prev" | "first" | "last";
export type KeyIntent = NavIntent | "activate" | "close";

/** New focused index (or -1 when nothing can take focus). */
export function moveFocus(active: number, intent: NavIntent, enabled: boolean[]): number {
  const n = enabled.length;
  if (!enabled.some(Boolean)) return -1;
  const scan = (start: number, step: 1 | -1) => {
    for (let k = 0; k < n; k++) {
      const i = (((start + step * k) % n) + n) % n;
      if (enabled[i]) return i;
    }
    return -1;
  };
  switch (intent) {
    case "first":
      return scan(0, 1);
    case "last":
      return scan(n - 1, -1);
    case "next":
      return active < 0 ? scan(0, 1) : scan(active + 1, 1);
    case "prev":
      return active < 0 ? scan(n - 1, -1) : scan(active - 1, -1);
  }
}

export function keyToNav(key: string, shift = false): KeyIntent | null {
  switch (key) {
    case "ArrowDown":
    case "ArrowRight":
      return "next";
    case "ArrowUp":
    case "ArrowLeft":
      return "prev";
    case "Home":
      return "first";
    case "End":
      return "last";
    case "Tab":
      return shift ? "prev" : "next";
    case "Enter":
    case " ":
      return "activate";
    case "Escape":
      return "close";
    default:
      return null;
  }
}
