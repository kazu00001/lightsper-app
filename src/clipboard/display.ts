import { formatWhen } from "../shared/ui";
import type { ClipRow } from "./types";

const HEX = /^#(?:[0-9a-f]{3,4}|[0-9a-f]{6}|[0-9a-f]{8})$/i;
const FN = /^(?:rgba?|hsla?)\([\d\s.,%/a-z-]+\)$/i;

/** The copied text as a safe CSS color for the swatch, or null. */
export function cssColor(text: string | null | undefined): string | null {
  const t = (text ?? "").trim();
  if (HEX.test(t)) return t;
  if (FN.test(t) && !/url|expression|;/i.test(t)) return t;
  return null;
}

function hexRgb(hex: string): [number, number, number] | null {
  const m = /^#?([0-9a-f]{3}|[0-9a-f]{6})$/i.exec(hex.trim());
  if (!m) return null;
  const h = m[1].length === 3 ? m[1].split("").map((c) => c + c).join("") : m[1];
  return [0, 2, 4].map((i) => parseInt(h.slice(i, i + 2), 16)) as [number, number, number];
}

/** Text ink that stays readable on a custom panel color (HEX). */
export function inkFor(hex: string): "light" | "dark" | null {
  const rgb = hexRgb(hex);
  if (!rgb) return null;
  const [r, g, b] = rgb.map((v) => {
    const c = v / 255;
    return c <= 0.03928 ? c / 12.92 : ((c + 0.055) / 1.055) ** 2.4;
  });
  const lum = 0.2126 * r + 0.7152 * g + 0.0722 * b;
  // Above ~0.18, black text has more contrast than white text.
  return lum > 0.18 ? "dark" : "light";
}

export function kindLabel(item: ClipRow): string {
  switch (item.kind) {
    case "link":
      return "Enlace";
    case "image":
      return item.width && item.height ? `Imagen · ${item.width}×${item.height}` : "Imagen";
    case "video":
      return "Video";
    case "file":
      return item.paths.length > 1 ? `${item.paths.length} archivos` : "Archivo";
    default:
      return item.textKind === "code" ? "Código" : item.textKind === "color" ? "Color" : "Texto";
  }
}

/** One- or two-line preview text for a row. */
export function previewText(item: ClipRow): string {
  const t = item.text ?? "";
  if (item.kind === "file" || item.kind === "video") return t.split("\n").filter(Boolean).join(", ");
  if (item.kind === "text" && item.textKind === "code") return t.replace(/^\s*\n/, "").replace(/\s+$/, "");
  return t.replace(/\s+/g, " ").trim();
}

export function linkParts(url: string): { host: string; rest: string } {
  try {
    const u = new URL(/^www\./i.test(url) ? `https://${url}` : url);
    const host = u.host.replace(/^www\./i, "");
    const rest = `${u.pathname === "/" ? "" : u.pathname}${u.search}${u.hash}`;
    return { host: host || url, rest };
  } catch {
    return { host: url, rest: "" };
  }
}

/** "Chrome · hace 3 min" */
export function metaLine(item: ClipRow, now = Date.now()): string {
  const when = formatWhen(item.lastUsedAt, now);
  return item.sourceApp ? `${item.sourceApp} · ${when}` : when;
}
