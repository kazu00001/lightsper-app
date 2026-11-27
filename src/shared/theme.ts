import { convertFileSrc } from "@tauri-apps/api/core";
import type { Settings } from "./types";

const inkCache = new Map<string, "light" | "dark">();

/** Average luminance of an image, sampled on a tiny canvas (fast). */
async function measureInk(url: string): Promise<"light" | "dark"> {
  const cached = inkCache.get(url);
  if (cached) return cached;
  const img = new Image();
  img.crossOrigin = "anonymous";
  img.src = url;
  await img.decode();
  const c = document.createElement("canvas");
  c.width = 24;
  c.height = 24;
  const g = c.getContext("2d", { willReadFrequently: true });
  if (!g) return "light";
  g.drawImage(img, 0, 0, 24, 24);
  const d = g.getImageData(0, 0, 24, 24).data;
  let sum = 0;
  for (let i = 0; i < d.length; i += 4) {
    // Relative luminance (sRGB approximation).
    sum += 0.2126 * d[i] + 0.7152 * d[i + 1] + 0.0722 * d[i + 2];
  }
  const avg = sum / (d.length / 4) / 255;
  const ink = avg > 0.55 ? "dark" : "light";
  inkCache.set(url, ink);
  return ink;
}

export interface ThemeOptions {
  /** Windows that are transparent overlays never paint the custom background. */
  allowBackground?: boolean;
}

/** Apply the custom background (the look itself is fixed: Estudio). */
export async function applyTheme(s: Settings, opts: ThemeOptions = {}): Promise<void> {
  const root = document.documentElement;
  const bg = opts.allowBackground ? s.appearance.customBackground : null;
  if (!bg) {
    delete root.dataset.customBg;
    delete root.dataset.ink;
    root.style.removeProperty("--bg-image");
    return;
  }
  const url = convertFileSrc(bg);
  try {
    const ink = await measureInk(url);
    root.dataset.customBg = "true";
    root.dataset.ink = ink;
    root.style.setProperty("--bg-image", `url("${url}")`);
  } catch {
    delete root.dataset.customBg;
    root.style.removeProperty("--bg-image");
  }
}
