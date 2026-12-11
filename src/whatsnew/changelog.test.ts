import { describe, expect, it } from "vitest";
import { ART_IDS, RELEASES, WELCOME, cardFor, compareVersions } from "./changelog";

const allItems = [...RELEASES.flatMap((r) => r.items), ...WELCOME];

describe("changelog data", () => {
  it("has well-formed releases, newest first, each version once", () => {
    expect(RELEASES.length).toBeGreaterThan(0);
    for (const r of RELEASES) {
      expect(r.version).toMatch(/^\d+\.\d+\.\d+$/);
      expect(r.date).toMatch(/^\d{4}-\d{2}-\d{2}$/);
      expect(Number.isNaN(Date.parse(r.date))).toBe(false);
      expect(r.items.length).toBeGreaterThan(0);
    }
    for (let i = 1; i < RELEASES.length; i++) {
      expect(compareVersions(RELEASES[i - 1].version, RELEASES[i].version)).toBeGreaterThan(0);
    }
  });

  it("keeps every card short and its art known", () => {
    expect(WELCOME.length).toBeGreaterThan(0);
    for (const it of allItems) {
      expect(it.title.trim().length).toBeGreaterThan(0);
      expect(it.title.length).toBeLessThanOrEqual(40);
      expect(it.body.trim().length).toBeGreaterThan(0);
      expect(it.body.length).toBeLessThanOrEqual(240);
      if (it.art !== undefined) expect(ART_IDS).toContain(it.art);
    }
  });

  it("gives every listed version at least one card (a version with only fixes is not listed)", () => {
    for (const r of RELEASES) expect(r.items.length, r.version).toBeGreaterThan(0);
  });
});

describe("compareVersions", () => {
  it("orders by number, not by text", () => {
    expect(compareVersions("0.1.10", "0.1.9")).toBeGreaterThan(0);
    expect(compareVersions("0.2.0", "0.1.99")).toBeGreaterThan(0);
    expect(compareVersions("1.0.0", "1.0.0")).toBe(0);
    expect(compareVersions("0.1.8", "0.1.9")).toBeLessThan(0);
  });
});

describe("cardFor", () => {
  it("returns the release items with its version label", () => {
    const r = RELEASES[0];
    expect(cardFor(r.version)).toEqual({ kind: "release", version: r.version, items: r.items });
  });

  it("returns the welcome card", () => {
    expect(cardFor("welcome")).toEqual({ kind: "welcome", items: WELCOME });
  });

  it("returns null for an unknown version", () => {
    expect(cardFor("9.9.9")).toBeNull();
    expect(cardFor("")).toBeNull();
  });
});
