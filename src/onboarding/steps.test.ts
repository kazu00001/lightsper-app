import { describe, expect, it } from "vitest";
import { buildSteps, canAdvance, initialFlow, flowReduce, progress } from "./steps";

const ready = { engine: "groq" as const, groqReady: false, localReady: false, groqSkipped: false };

describe("onboarding step machine", () => {
  it("has the 7 spec steps in order on Windows", () => {
    expect(buildSteps("windows")).toEqual(["engine", "voice", "hotkey", "paste", "autostart", "privacy", "done"]);
  });

  it("adds the permissions screen only on macOS, before the mic test", () => {
    expect(buildSteps("macos")).toEqual(["permissions", "engine", "voice", "hotkey", "paste", "autostart", "privacy", "done"]);
    expect(buildSteps("linux")).not.toContain("permissions");
  });

  it("starts on the language screen with no progress", () => {
    const f = initialFlow(buildSteps("windows"));
    expect(f.index).toBe(-1);
    expect(progress(f)).toBe(0);
  });

  it("with Groq, the engine step needs a validated key or an explicit skip", () => {
    expect(canAdvance("engine", ready)).toBe(false);
    expect(canAdvance("engine", { ...ready, groqReady: true })).toBe(true);
    expect(canAdvance("engine", { ...ready, groqSkipped: true })).toBe(true);
    expect(canAdvance("voice", ready)).toBe(true);
    expect(canAdvance("done", ready)).toBe(false);
  });

  it("the hotkey step needs a dictation hotkey", () => {
    expect(canAdvance("hotkey", { ...ready, dictationHotkeySet: false })).toBe(false);
    expect(canAdvance("hotkey", { ...ready, dictationHotkeySet: true })).toBe(true);
    expect(canAdvance("hotkey", ready)).toBe(true);
  });

  it("with the local engine, the step needs the model installed or downloading", () => {
    const local = { ...ready, engine: "local" as const };
    expect(canAdvance("engine", local)).toBe(false);
    expect(canAdvance("engine", { ...local, groqReady: true })).toBe(false);
    expect(canAdvance("engine", { ...local, localReady: true })).toBe(true);
    expect(canAdvance("engine", { ...local, groqSkipped: true })).toBe(true);
  });

  it("moves forward and back, blocked where the step is not complete", () => {
    let f = initialFlow(buildSteps("windows"));
    f = flowReduce(f, { type: "next" }, ready);
    expect(f.index).toBe(0);
    f = flowReduce(f, { type: "next" }, ready);
    expect(f.index).toBe(0); // engine not ready
    f = flowReduce(f, { type: "next" }, { ...ready, groqSkipped: true });
    expect(f.index).toBe(1);
    expect(progress(f)).toBeCloseTo(2 / 7);
    f = flowReduce(f, { type: "back" }, ready);
    f = flowReduce(f, { type: "back" }, ready);
    expect(f.index).toBe(-1);
    f = flowReduce(f, { type: "back" }, ready);
    expect(f.index).toBe(-1);
  });

  it("never runs past the last step, and records the direction for the transition", () => {
    const steps = buildSteps("windows");
    let f = { ...initialFlow(steps), index: steps.length - 1 };
    f = flowReduce(f, { type: "next" }, ready);
    expect(f.index).toBe(steps.length - 1);
    expect(progress(f)).toBe(1);
    f = flowReduce(f, { type: "back" }, ready);
    expect(f.dir).toBe(-1);
    f = flowReduce(f, { type: "next" }, ready);
    expect(f.dir).toBe(1);
  });

  it("goto only jumps back to visited steps", () => {
    let f = { ...initialFlow(buildSteps("windows")), index: 3, visited: 3 };
    f = flowReduce(f, { type: "goto", index: 1 }, ready);
    expect(f.index).toBe(1);
    f = flowReduce(f, { type: "goto", index: 5 }, ready);
    expect(f.index).toBe(1);
  });
});
