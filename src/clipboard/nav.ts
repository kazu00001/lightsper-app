import type { Filter } from "./types";

export const FILTERS: { value: Filter; label: string; empty: string }[] = [
  { value: "all", label: "Todos", empty: "" },
  { value: "text", label: "Textos", empty: "No hay textos en el historial." },
  { value: "link", label: "Enlaces", empty: "No hay enlaces en el historial." },
  { value: "image", label: "Imágenes", empty: "No hay imágenes en el historial." },
  { value: "video", label: "Videos", empty: "No hay videos en el historial." },
  { value: "file", label: "Archivos", empty: "No hay archivos en el historial." },
];

/** Move the selection by `delta`, clamped to the list. */
export function moveSelection(current: number, delta: number, count: number): number {
  if (count <= 0) return 0;
  return Math.min(count - 1, Math.max(0, current + delta));
}

/** Tab / Shift+Tab cycle through the filters. */
export function nextFilter(current: Filter, dir: 1 | -1): Filter {
  const i = FILTERS.findIndex((f) => f.value === current);
  const n = FILTERS.length;
  return FILTERS[(((i < 0 ? 0 : i) + dir) % n + n) % n].value;
}
