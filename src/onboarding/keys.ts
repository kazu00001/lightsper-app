// Keyboard basics of the onboarding (S14): Enter runs the enabled primary
// action, Esc goes back. Keys that belong to a control stay with it.

import type { StepId } from "./steps";

export interface OnboardingKeyState {
  /** null = the welcome screen. */
  step: StepId | null;
  last: boolean;
  /** "Siguiente" is enabled on this step. */
  allowed: boolean;
  /** Finishing is already running. */
  busy: boolean;
  /** The welcome screen's start button is enabled. */
  welcomeReady: boolean;
  /** Where the key landed: a text field, a button or link, or nothing special. */
  target: "input" | "button" | "body";
  /** A hotkey field is capturing keys. */
  capturing: boolean;
  /** A dialog or popup is open. */
  overlay: boolean;
}

export interface KeyLike {
  key: string;
  ctrlKey: boolean;
  metaKey: boolean;
  altKey: boolean;
  shiftKey: boolean;
  defaultPrevented: boolean;
}

export function onboardingKeyAction(e: KeyLike, st: OnboardingKeyState): "next" | "finish" | "back" | null {
  if (e.defaultPrevented || e.ctrlKey || e.metaKey || e.altKey || e.shiftKey || st.capturing || st.overlay) return null;
  if (e.key === "Enter") {
    // A focused field or button already handles Enter itself.
    if (st.target !== "body") return null;
    if (st.step === null) return st.welcomeReady ? "next" : null;
    if (st.last) return st.busy ? null : "finish";
    return st.allowed ? "next" : null;
  }
  if (e.key === "Escape") return st.step !== null && st.target !== "input" ? "back" : null;
  return null;
}

const OVERLAY = '[role="dialog"], [aria-modal="true"], [role="menu"], [role="listbox"]';

export function readOnboardingTarget(root: ParentNode, target: Element | null): Pick<OnboardingKeyState, "target" | "capturing" | "overlay"> {
  const t = target as HTMLElement | null;
  const input = !!t && (t instanceof HTMLInputElement || t instanceof HTMLTextAreaElement || t instanceof HTMLSelectElement || !!t.isContentEditable);
  const button = !!t && !input && !!t.closest("button, a, [role='button'], summary");
  return {
    target: input ? "input" : button ? "button" : "body",
    capturing: !!root.querySelector(".hotkey__field.is-editing"),
    overlay: !!root.querySelector(OVERLAY),
  };
}
