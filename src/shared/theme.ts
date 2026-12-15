import { convertFileSrc } from "@tauri-apps/api/core";
import type { Settings } from "./types";

type Ink = "light" | "dark";

/** One measure per image and page, shared while it is still in flight. */
const inkCache = new Map<string, Promise<Ink>>();

function measureInk(url: string): Promise<Ink> {
  let p = inkCache.get(url);
  if (!p) {
    const measuring = sampleInk(url);
    measuring.catch(() => {
      if (inkCache.get(url) === measuring) inkCache.delete(url);
    });
    inkCache.set(url, measuring);
    p = measuring;
  }
  return p;
}

/** Average luminance of an image, sampled on a tiny canvas (fast). */
async function sampleInk(url: string): Promise<Ink> {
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
  return avg > 0.55 ? "dark" : "light";
}

// The last measured ink, shared by every window (same origin), so a window
// that opens later need not decode the whole image before its first render.
const STORE_KEY = "lightsper.backgroundInk";

function rememberedInk(path: string): Ink | null {
  try {
    const v = JSON.parse(localStorage.getItem(STORE_KEY) ?? "null") as { path?: string; ink?: string } | null;
    return v?.path === path && (v.ink === "light" || v.ink === "dark") ? v.ink : null;
  } catch {
    return null;
  }
}

function rememberInk(path: string, ink: Ink): void {
  try {
    localStorage.setItem(STORE_KEY, JSON.stringify({ path, ink }));
  } catch {
    /* storage is only a shortcut */
  }
}

function showBackground(url: string, ink: Ink): void {
  const root = document.documentElement;
  root.dataset.customBg = "true";
  root.dataset.ink = ink;
  root.style.setProperty("--bg-image", `url("${url}")`);
}

function clearBackground(): void {
  const root = document.documentElement;
  delete root.dataset.customBg;
  delete root.dataset.ink;
  root.style.removeProperty("--bg-image");
}

type Mode = Settings["appearance"]["mode"];

/**
 * Windows that keep their own look whatever the colour mode. The P4 tray is a
 * matte black slab in every mode, so it keeps the light ink on it; a custom
 * background still picks its own ink (data-ink).
 */
const FIXED_LOOK_PAGES = /(^|\/)(capture|recframe|tray)(\.html)?$/;

let currentMode: Mode = "dark";
let systemQuery: MediaQueryList | null = null;

function systemIsLight(): boolean {
  return typeof window.matchMedia === "function" && window.matchMedia("(prefers-color-scheme: light)").matches;
}

/** "dark" is the original look; "system" follows Windows. */
export function resolveMode(mode: Mode | undefined, systemLight: boolean): "dark" | "light" {
  if (mode === "light") return "light";
  if (mode === "system") return systemLight ? "light" : "dark";
  return "dark";
}

function paintMode(): void {
  const fixed = FIXED_LOOK_PAGES.test(window.location.pathname);
  document.documentElement.dataset.mode = fixed ? "dark" : resolveMode(currentMode, systemIsLight());
}

/** Set the colour mode on the page; "system" keeps following Windows live. */
function applyMode(mode: Mode | undefined): void {
  currentMode = mode ?? "dark";
  if (currentMode === "system" && !systemQuery && typeof window.matchMedia === "function") {
    systemQuery = window.matchMedia("(prefers-color-scheme: light)");
    systemQuery.addEventListener("change", () => {
      if (currentMode === "system") paintMode();
    });
  }
  paintMode();
}

/** Bumped by every call: a late measure of an older call changes nothing. */
let generation = 0;

export interface ThemeOptions {
  /** Windows that are transparent overlays never paint the custom background. */
  allowBackground?: boolean;
}

export interface AppliedTheme {
  /** Settles once the background image is decoded (at once when there is none). */
  decoded: Promise<void>;
}

/** Liviano ("saver" is the former Ultra ahorro): the pages' CSS and motion helpers read this root mark. */
function applyLowPower(power: string | undefined): void {
  if (power === "light" || power === "saver") document.documentElement.dataset.lite = "on";
  else delete document.documentElement.dataset.lite;
}

/** Apply the colour mode, low power and the custom background (the look itself is Estudio). */
export async function applyTheme(s: Settings, opts: ThemeOptions = {}): Promise<AppliedTheme> {
  const gen = ++generation;
  applyMode(s.appearance.mode);
  applyLowPower(s.appearance.power);
  const bg = opts.allowBackground ? s.appearance.customBackground : null;
  if (!bg) {
    clearBackground();
    return { decoded: Promise.resolve() };
  }
  const url = convertFileSrc(bg);
  const known = rememberedInk(bg);
  if (known) {
    // Apply now; measure again in the background in case the file changed.
    showBackground(url, known);
    const decoded = measureInk(url).then(
      (ink) => {
        rememberInk(bg, ink);
        if (gen === generation && ink !== known) document.documentElement.dataset.ink = ink;
      },
      () => {
        if (gen === generation) clearBackground();
      },
    );
    return { decoded };
  }
  try {
    const ink = await measureInk(url);
    rememberInk(bg, ink);
    if (gen === generation) showBackground(url, ink);
  } catch {
    if (gen === generation) clearBackground();
  }
  return { decoded: Promise.resolve() };
}
