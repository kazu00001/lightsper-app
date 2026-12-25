import { readFileSync } from "node:fs";
import { resolve } from "node:path";
import { describe, expect, it } from "vitest";
import { defaultSettings, merge } from "../src/verify/fixtures.ts";
import { SCENES } from "../src/verify/scenes.ts";

const root = resolve(import.meta.dirname, "..");
const read = (path) => readFileSync(resolve(root, path), "utf8");

describe("browser preview", () => {
  it("has a scene for every window page", () => {
    const pages = JSON.parse(/const pages = (\[[^\]]*\])/.exec(read("vite.config.ts"))?.[1] ?? "[]");
    expect(pages.length).toBeGreaterThanOrEqual(12);
    expect(pages.filter((p) => !SCENES.some((s) => s.page === p))).toEqual([]);
  });

  it("gives every scene its own id", () => {
    expect(new Set(SCENES.map((s) => s.id)).size).toBe(SCENES.length);
  });

  it("stays out of the app build", () => {
    expect(read("vite.config.ts")).not.toContain("verify");
  });

  it("merges a settings patch without losing the other values", () => {
    const next = merge(defaultSettings, { appearance: { mode: "light" }, clipboard: { excludedApps: [] } });
    expect(next.appearance).toEqual({ ...defaultSettings.appearance, mode: "light" });
    expect(next.clipboard.excludedApps).toEqual([]);
    expect(next.hotkeys).toEqual(defaultSettings.hotkeys);
  });
});
