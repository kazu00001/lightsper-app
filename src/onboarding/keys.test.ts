// Enter runs the enabled primary action, Esc goes back; inputs keep their keys.

import { describe, expect, it } from "vitest";
import { onboardingKeyAction, type OnboardingKeyState } from "./keys";

const base: OnboardingKeyState = { step: "voice", last: false, allowed: true, busy: false, welcomeReady: true, target: "body", capturing: false, overlay: false };
const key = (k: string, extra: Partial<KeyboardEvent> = {}) => ({ key: k, ctrlKey: false, metaKey: false, altKey: false, shiftKey: false, defaultPrevented: false, ...extra });

describe("onboardingKeyAction", () => {
  it("Enter goes next when the primary action is enabled", () => {
    expect(onboardingKeyAction(key("Enter"), base)).toBe("next");
  });

  it("Enter does nothing when Next is not allowed yet", () => {
    expect(onboardingKeyAction(key("Enter"), { ...base, allowed: false })).toBeNull();
  });

  it("Enter finishes on the last step, unless it is already finishing", () => {
    expect(onboardingKeyAction(key("Enter"), { ...base, step: "done", last: true })).toBe("finish");
    expect(onboardingKeyAction(key("Enter"), { ...base, step: "done", last: true, busy: true })).toBeNull();
  });

  it("Enter starts the guide from the welcome screen once it is ready", () => {
    expect(onboardingKeyAction(key("Enter"), { ...base, step: null })).toBe("next");
    expect(onboardingKeyAction(key("Enter"), { ...base, step: null, welcomeReady: false })).toBeNull();
  });

  it("Esc goes back on a step and does nothing on the welcome screen", () => {
    expect(onboardingKeyAction(key("Escape"), base)).toBe("back");
    expect(onboardingKeyAction(key("Escape"), { ...base, step: null })).toBeNull();
  });

  it("does not steal Enter from inputs, buttons and links, nor Esc from inputs", () => {
    for (const target of ["input", "button"] as const) {
      expect(onboardingKeyAction(key("Enter"), { ...base, target })).toBeNull();
    }
    expect(onboardingKeyAction(key("Escape"), { ...base, target: "input" })).toBeNull();
    // Esc on a focused button still goes back.
    expect(onboardingKeyAction(key("Escape"), { ...base, target: "button" })).toBe("back");
  });

  it("stays out while a hotkey is being captured or a dialog is open", () => {
    expect(onboardingKeyAction(key("Enter"), { ...base, capturing: true })).toBeNull();
    expect(onboardingKeyAction(key("Escape"), { ...base, capturing: true })).toBeNull();
    expect(onboardingKeyAction(key("Escape"), { ...base, overlay: true })).toBeNull();
  });

  it("ignores handled keys and modified keys", () => {
    expect(onboardingKeyAction(key("Enter", { defaultPrevented: true }), base)).toBeNull();
    expect(onboardingKeyAction(key("Enter", { ctrlKey: true }), base)).toBeNull();
    expect(onboardingKeyAction(key("Escape", { altKey: true }), base)).toBeNull();
  });
});
