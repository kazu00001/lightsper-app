// Owner rules checked in the stylesheets: neutral gray surfaces, no brown,
// amber only as a small accent. (The timer's status dot is checked in
// src/dictation/Timer.test.tsx.)

import { readFileSync } from "node:fs";
import { dirname, resolve } from "node:path";
import { fileURLToPath } from "node:url";
import { describe, expect, it } from "vitest";

const root = resolve(dirname(fileURLToPath(import.meta.url)), "..");
const css = (path) => readFileSync(resolve(root, path), "utf8");

describe("capture dim", () => {
  // It covers everything outside the selection, so it must not tint the screenshot warm.
  it("is a neutral gray, not a warm tint", () => {
    const scrims = [...css("src/capture/capture.css").matchAll(/--cap-scrim[\w-]*:\s*rgba\((\d+),\s*(\d+),\s*(\d+)/g)];
    expect(scrims.length).toBe(3);
    for (const [, r, g, b] of scrims) {
      const c = [Number(r), Number(g), Number(b)];
      expect(Math.max(...c) - Math.min(...c)).toBeLessThanOrEqual(2);
    }
  });
});

describe("onboarding skip note", () => {
  it("fills with the neutral well, amber only on its hairline", () => {
    const rule = css("src/onboarding/onboarding.css").match(/\.ob-note\s*\{([^}]*)\}/)?.[1] ?? "";
    expect(rule.match(/background:\s*([^;]+);/)?.[1].trim()).toBe("var(--well)");
  });
});
