// The log box only re-renders when the log actually changed.

import { describe, expect, it, vi } from "vitest";
import type { LogLine, Settings } from "../../shared/types";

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

describe("supportText", () => {
  const info = { name: "Lightsper", version: "0.2.1", platform: "windows", debug: false, buildDate: "2026-12-10", windowsBuild: "Windows 11 (10.0.26300)" };
  const settings = {
    transcription: { engine: "local", groqModel: "whisper-large-v3-turbo", localModel: "large-v3-turbo", language: "es", autoPaste: true },
    appearance: { theme: "plum", mode: "dark" },
    hotkeys: { dictation: "Alt+Shift+Space", capture: "Alt+Shift+KeyS", record: "Alt+Shift+KeyR", clipboard: "Alt+Shift+KeyV" },
    app: { autostart: true },
    // Not part of the real type: proves the summary only reads what it names.
    groqApiKey: "gsk_SECRETSECRETSECRET",
  } as unknown as Settings;

  it("lists version, build date, Windows build, engine and the settings summary", async () => {
    const { supportText } = await import("./Diagnostics");
    const t = supportText(info, settings, []);
    expect(t).toContain("Lightsper 0.2.1");
    expect(t).toContain("2026-12-10");
    expect(t).toContain("Windows 11 (10.0.26300)");
    expect(t).toContain("Motor de transcripción: Local (Lightsper Model)");
    expect(t).toContain("Alt+Shift+Space");
    expect(t).toContain("Idioma: es");
  });

  it("never carries the API key, even if one sits in the settings object or a log line", async () => {
    const { supportText } = await import("./Diagnostics");
    const t = supportText(info, settings, [line(1, "groq key gsk_AbCdEf123456789 rejected", "warn")]);
    expect(t).not.toContain("gsk_SECRETSECRETSECRET");
    expect(t).not.toContain("gsk_AbCdEf123456789");
    expect(t).toContain("rejected");
  });

  it("appends only the last 30 log lines, oldest first", async () => {
    const { supportText } = await import("./Diagnostics");
    const logs = Array.from({ length: 40 }, (_, i) => line(i, `evento-${i}`));
    const t = supportText(info, settings, logs);
    expect(t).not.toContain("evento-9\n");
    expect(t).toContain("evento-10");
    expect(t.indexOf("evento-10")).toBeLessThan(t.indexOf("evento-39"));
    expect((t.match(/evento-/g) ?? []).length).toBe(30);
  });

  it("says so when the app info or the log is not available", async () => {
    const { supportText } = await import("./Diagnostics");
    const t = supportText(null, settings, null);
    expect(t).toContain("no disponible");
  });
});
