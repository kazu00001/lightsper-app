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
