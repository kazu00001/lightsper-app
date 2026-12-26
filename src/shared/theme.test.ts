// @vitest-environment jsdom
// Custom background: the measured ink is remembered across windows, so a
// window that already knows it renders at once instead of decoding first.

import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import type { Settings } from "./types";

vi.mock("@tauri-apps/api/core", () => ({ convertFileSrc: (p: string) => `asset://localhost/${encodeURIComponent(p)}` }));

const KEY = "lightsper.backgroundInk";
const PATH = "C:\\Fondos\\playa.jpg";
const URL = `url("asset://localhost/${encodeURIComponent(PATH)}")`;
const withBg = (p: string | null) => ({ appearance: { customBackground: p } }) as unknown as Settings;

let brightness = 0;
let decodes: Array<{ resolve: () => void; reject: (e: unknown) => void }> = [];
const root = document.documentElement;

beforeEach(() => {
  vi.resetModules();
  localStorage.clear();
  delete root.dataset.customBg;
  delete root.dataset.ink;
  root.style.removeProperty("--bg-image");
  decodes = [];
  HTMLImageElement.prototype.decode = function () {
    return new Promise<void>((resolve, reject) => decodes.push({ resolve, reject }));
  };
  HTMLCanvasElement.prototype.getContext = (() => ({
    drawImage() {},
    getImageData: (_x: number, _y: number, w: number, h: number) => ({ data: new Uint8ClampedArray(w * h * 4).fill(brightness) }),
  })) as unknown as HTMLCanvasElement["getContext"];
});
afterEach(() => localStorage.clear());

/** Whether `p` settled once pending microtasks ran. */
async function settled(p: Promise<unknown>): Promise<boolean> {
  let done = false;
  void p.then(() => (done = true));
  await new Promise((r) => setTimeout(r, 0));
  return done;
}

const stored = () => JSON.parse(localStorage.getItem(KEY) ?? "null");

describe("applyTheme with a custom background", () => {
  it("applies a remembered ink at once, before the image is decoded", async () => {
    localStorage.setItem(KEY, JSON.stringify({ path: PATH, ink: "dark" }));
    const { applyTheme } = await import("./theme");
    const applying = applyTheme(withBg(PATH), { allowBackground: true });
    expect(await settled(applying)).toBe(true);
    expect(root.dataset.customBg).toBe("true");
    expect(root.dataset.ink).toBe("dark");
    expect(root.style.getPropertyValue("--bg-image")).toBe(URL);

    const { decoded } = await applying;
    expect(await settled(decoded)).toBe(false);
    brightness = 240;
    decodes[0].resolve();
    expect(await settled(decoded)).toBe(true);
    expect(root.dataset.ink).toBe("dark");
  });

  it("measures a new background before applying it, and remembers the ink", async () => {
    const { applyTheme } = await import("./theme");
    brightness = 20;
    const applying = applyTheme(withBg(PATH), { allowBackground: true });
    expect(await settled(applying)).toBe(false);
    expect(root.dataset.customBg).toBeUndefined();
    decodes[0].resolve();
    await applying;
    expect(root.dataset.customBg).toBe("true");
    expect(root.dataset.ink).toBe("light");
    expect(stored()).toEqual({ path: PATH, ink: "light" });
  });

  it("corrects the ink when the file at that path changed", async () => {
    localStorage.setItem(KEY, JSON.stringify({ path: PATH, ink: "dark" }));
    const { applyTheme } = await import("./theme");
    const { decoded } = await applyTheme(withBg(PATH), { allowBackground: true });
    brightness = 20;
    decodes[0].resolve();
    await decoded;
    expect(root.dataset.ink).toBe("light");
    expect(stored()).toEqual({ path: PATH, ink: "light" });
  });

  it("drops the background when its remembered image no longer loads", async () => {
    localStorage.setItem(KEY, JSON.stringify({ path: PATH, ink: "dark" }));
    const { applyTheme } = await import("./theme");
    const { decoded } = await applyTheme(withBg(PATH), { allowBackground: true });
    decodes[0].reject(new Error("not found"));
    await decoded;
    expect(root.dataset.customBg).toBeUndefined();
    expect(root.style.getPropertyValue("--bg-image")).toBe("");
  });

  it("a late measure never overrides a newer choice", async () => {
    localStorage.setItem(KEY, JSON.stringify({ path: PATH, ink: "dark" }));
    const { applyTheme } = await import("./theme");
    const first = await applyTheme(withBg(PATH), { allowBackground: true });
    await applyTheme(withBg(null), { allowBackground: true });
    brightness = 20;
    decodes[0].resolve();
    await first.decoded;
    expect(root.dataset.customBg).toBeUndefined();
    expect(root.dataset.ink).toBeUndefined();
  });

  it("decodes the image once when a window applies it again while measuring", async () => {
    localStorage.setItem(KEY, JSON.stringify({ path: PATH, ink: "dark" }));
    const { applyTheme } = await import("./theme");
    const first = await applyTheme(withBg(PATH), { allowBackground: true });
    const second = await applyTheme(withBg(PATH), { allowBackground: true });
    expect(decodes).toHaveLength(1);
    brightness = 240;
    decodes[0].resolve();
    await Promise.all([first.decoded, second.decoded]);
    expect(root.dataset.ink).toBe("dark");
  });

  it("ignores the ink remembered for another image", async () => {
    localStorage.setItem(KEY, JSON.stringify({ path: "C:\\Fondos\\otro.jpg", ink: "dark" }));
    const { applyTheme } = await import("./theme");
    const applying = applyTheme(withBg(PATH), { allowBackground: true });
    expect(await settled(applying)).toBe(false);
    brightness = 20;
    decodes[0].resolve();
    await applying;
    expect(root.dataset.ink).toBe("light");
  });
});

describe("applyTheme low power", () => {
  const withLite = (power?: string) => ({ appearance: { customBackground: null, power } }) as unknown as Settings;
  afterEach(() => delete root.dataset.lite);

  it("marks the page in Liviano, also when saved as the former Ultra ahorro, and clears it in Completo", async () => {
    window.matchMedia = ((q: string) => ({ matches: false, media: q, addEventListener() {}, removeEventListener() {} })) as unknown as typeof window.matchMedia;
    const { applyTheme } = await import("./theme");
    await applyTheme(withLite("light"));
    expect(root.dataset.lite).toBe("on");
    await applyTheme(withLite("normal"));
    expect(root.dataset.lite).toBeUndefined();
    await applyTheme(withLite("saver"));
    expect(root.dataset.lite).toBe("on");
    await applyTheme(withLite("normal"));
    expect(root.dataset.lite).toBeUndefined();
    await applyTheme(withLite(undefined));
    expect(root.dataset.lite).toBeUndefined();
  });
});

// Colour mode: "dark" is the original look; "light" and "system" only set a
// root attribute that theme.css turns into the light token set.
describe("applyTheme colour mode", () => {
  type Listener = (e: { matches: boolean }) => void;
  let systemLight = false;
  let listeners: Listener[] = [];
  const withMode = (mode?: string) => ({ appearance: { customBackground: null, mode } }) as unknown as Settings;

  beforeEach(() => {
    systemLight = false;
    listeners = [];
    delete root.dataset.mode;
    window.matchMedia = ((q: string) => ({
      get matches() {
        return q.includes("light") && systemLight;
      },
      media: q,
      addEventListener: (_: string, l: Listener) => listeners.push(l),
      removeEventListener: (_: string, l: Listener) => (listeners = listeners.filter((x) => x !== l)),
    })) as unknown as typeof window.matchMedia;
  });
  const flipSystem = (light: boolean) => {
    systemLight = light;
    listeners.forEach((l) => l({ matches: light }));
  };

  it("keeps dark by default and when the setting is missing", async () => {
    const { applyTheme } = await import("./theme");
    await applyTheme(withMode("dark"));
    expect(root.dataset.mode).toBe("dark");
    await applyTheme(withMode(undefined));
    expect(root.dataset.mode).toBe("dark");
  });

  it("applies light", async () => {
    const { applyTheme } = await import("./theme");
    await applyTheme(withMode("light"));
    expect(root.dataset.mode).toBe("light");
  });

  it("follows Windows live while the mode is system, and stops when it is not", async () => {
    const { applyTheme } = await import("./theme");
    await applyTheme(withMode("system"));
    expect(root.dataset.mode).toBe("dark");
    flipSystem(true);
    expect(root.dataset.mode).toBe("light");
    flipSystem(false);
    expect(root.dataset.mode).toBe("dark");
    await applyTheme(withMode("dark"));
    flipSystem(true);
    expect(root.dataset.mode).toBe("dark");
  });

  it("registers one system listener however often it is applied", async () => {
    const { applyTheme } = await import("./theme");
    await applyTheme(withMode("system"));
    await applyTheme(withMode("system"));
    expect(listeners).toHaveLength(1);
  });

  it("leaves the capture overlay and recording frame in their dark look", async () => {
    const { applyTheme } = await import("./theme");
    const real = window.location;
    Object.defineProperty(window, "location", { value: { ...real, pathname: "/capture.html" }, configurable: true });
    try {
      await applyTheme(withMode("light"));
      expect(root.dataset.mode).toBe("dark");
    } finally {
      Object.defineProperty(window, "location", { value: real, configurable: true });
    }
  });

  // The tray is a matte black slab in every mode: light ink there would be
  // near-black text on black.
  it("leaves the tray in its dark look in light mode and on a light Windows", async () => {
    const { applyTheme } = await import("./theme");
    const real = window.location;
    Object.defineProperty(window, "location", { value: { ...real, pathname: "/tray.html" }, configurable: true });
    try {
      await applyTheme(withMode("light"));
      expect(root.dataset.mode).toBe("dark");
      systemLight = true;
      await applyTheme(withMode("system"));
      expect(root.dataset.mode).toBe("dark");
      flipSystem(false);
      flipSystem(true);
      expect(root.dataset.mode).toBe("dark");
    } finally {
      Object.defineProperty(window, "location", { value: real, configurable: true });
    }
  });
});
