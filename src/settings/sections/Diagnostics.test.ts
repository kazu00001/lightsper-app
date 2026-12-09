// The log box only re-renders when the log actually changed.

import { describe, expect, it, vi } from "vitest";
import type { LogLine } from "../../shared/types";

vi.mock("../../shared/api", () => ({ app: {} }));

const line = (ts: number, message: string, level = "info"): LogLine => ({ ts, level, target: "lightsper", message });

describe("Diagnostics log helpers", () => {
  it("keeps the previous list when a poll brings the same log", async () => {
    const { nextLogs } = await import("./Diagnostics");
    const prev = [line(1, "a"), line(2, "b")];
    expect(nextLogs(prev, [line(1, "a"), line(2, "b")])).toBe(prev);
  });

  it("takes the new list when a line was added or the buffer rolled over", async () => {
    const { nextLogs } = await import("./Diagnostics");
    const prev = [line(1, "a"), line(2, "b")];
    const added = [line(1, "a"), line(2, "b"), line(3, "c")];
    const rolled = [line(2, "b"), line(3, "c")];
    expect(nextLogs(prev, added)).toBe(added);
    expect(nextLogs(prev, rolled)).toBe(rolled);
    expect(nextLogs(null, added)).toBe(added);
  });

  it("formats a line as time, padded level, target and message", async () => {
    const { lineText } = await import("./Diagnostics");
    expect(lineText(line(Date.UTC(2026, 0, 1, 12, 34, 56), "hola", "warn"))).toMatch(/^\d{2}:\d{2}:\d{2} WARN  lightsper: hola$/);
  });
});
