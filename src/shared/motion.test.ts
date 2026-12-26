// @vitest-environment jsdom
// Liviano (appearance.power) and the system "reduce motion" both
// ask the pages for less motion; the pages ask one helper.

import { afterEach, describe, expect, it } from "vitest";
import { isLowPower, lessMotion } from "./motion";

const root = document.documentElement;
const reduce = (on: boolean) => {
  window.matchMedia = ((q: string) => ({ matches: on && q.includes("reduce"), media: q })) as unknown as typeof window.matchMedia;
};

afterEach(() => {
  delete root.dataset.lite;
  reduce(false);
});

describe("motion preferences", () => {
  it("asks for full motion by default", () => {
    reduce(false);
    expect(isLowPower()).toBe(false);
    expect(lessMotion()).toBe(false);
  });

  it("asks for less motion in low power", () => {
    reduce(false);
    root.dataset.lite = "on";
    expect(isLowPower()).toBe(true);
    expect(lessMotion()).toBe(true);
  });

  it("asks for less motion when Windows reduces motion, without being low power", () => {
    reduce(true);
    expect(lessMotion()).toBe(true);
    expect(isLowPower()).toBe(false);
  });
});
