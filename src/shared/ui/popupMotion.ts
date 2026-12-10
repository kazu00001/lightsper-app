import { useCallback, useEffect, useRef, useState } from "react";

/** Where a prewarmed popup (tray menu, clipboard panel) is in its life:
 *  "closed" is the resting state while the window is hidden (so the first
 *  frame Windows paints never shows the final state), "open" is shown, and
 *  "leaving" is the short exit the app plays before it hides the window. */
export type PopupPhase = "closed" | "open" | "leaving";

/** Rust refocuses a popup that blurs this soon after opening (winmgr.rs
 *  EARLY_BLUR_MS): such a blur is not a close, so the page ignores it too. */
const EARLY_BLUR_MS = 350;
/** If a window gets focus yet never heard `popup:opened`, show it anyway. */
const REVEAL_FALLBACK_MS = 400;

/** The exit length: the shared --dur-exit token, none under reduced motion. */
export function popupExitMs(): number {
  if (window.matchMedia?.("(prefers-reduced-motion: reduce)").matches) return 0;
  const v = parseFloat(getComputedStyle(document.documentElement).getPropertyValue("--dur-exit"));
  return Number.isFinite(v) ? v : 130;
}

/** Drives a popup's enter and exit. Put `popupClass(phase)` on the element
 *  that moves; CSS owns the look (opacity + a few px, shared tokens).
 *  `open()` on `popup:opened`; `leave(then)` where the app closes the popup
 *  itself: it plays the exit, then calls `then` (which hides the window).
 *  A blur (the window is being hidden) snaps back to "closed" at once. */
export function usePopupMotion(): { phase: PopupPhase; open: () => void; leave: (then: () => void) => void } {
  const [phase, setPhase] = useState<PopupPhase>("closed");
  const phaseRef = useRef<PopupPhase>("closed");
  const openedAt = useRef(0);
  const timer = useRef(0);

  const set = useCallback((p: PopupPhase) => {
    phaseRef.current = p;
    setPhase(p);
  }, []);

  const open = useCallback(() => {
    window.clearTimeout(timer.current);
    openedAt.current = performance.now();
    set("open");
  }, [set]);

  const leave = useCallback(
    (then: () => void) => {
      window.clearTimeout(timer.current);
      const ms = popupExitMs();
      if (ms <= 0) return then();
      set("leaving");
      timer.current = window.setTimeout(then, ms);
    },
    [set],
  );

  useEffect(() => {
    const onBlur = () => {
      if (performance.now() - openedAt.current < EARLY_BLUR_MS) return;
      window.clearTimeout(timer.current);
      set("closed");
    };
    const onFocus = () => {
      if (phaseRef.current !== "closed") return;
      window.clearTimeout(timer.current);
      timer.current = window.setTimeout(() => phaseRef.current === "closed" && open(), REVEAL_FALLBACK_MS);
    };
    window.addEventListener("blur", onBlur);
    window.addEventListener("focus", onFocus);
    return () => {
      window.removeEventListener("blur", onBlur);
      window.removeEventListener("focus", onFocus);
      window.clearTimeout(timer.current);
    };
  }, [open, set]);

  return { phase, open, leave };
}

/** Class names for a popup phase (see tray.css and panel.css). */
export function popupClass(phase: PopupPhase): string {
  return phase === "open" ? "" : `is-${phase}`;
}
