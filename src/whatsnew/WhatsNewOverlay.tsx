// A "what's new" card centered over Settings. Used by the Novedades list
// ("Ver") and by WhatsNewHost (the card the app opens by itself).

import { useEffect, useMemo, useRef, useState } from "react";
import { createPortal } from "react-dom";
import { cardFor } from "./changelog";
import { WhatsNewCard } from "./WhatsNewCard";

/** The exit lasts --dur-exit (theme.css). */
export const EXIT_MS = 130;

/** Whether closing plays the exit. Reduced motion (or no matchMedia) closes at once. */
function animatesExit(): boolean {
  return typeof window.matchMedia === "function" && !window.matchMedia("(prefers-reduced-motion: reduce)").matches;
}

/** `target`: a version ("0.1.9") or "welcome". Unknown versions show nothing. */
export function WhatsNewOverlay({ target, onClose }: { target: string; onClose: () => void }) {
  // Memoized: the card resets to its first item when its identity changes.
  const card = useMemo(() => cardFor(target), [target]);
  const [leaving, setLeaving] = useState(false);
  const closing = useRef(false);
  const timer = useRef(0);
  // Read while rendering, before the card moves focus to its own button.
  const [opener] = useState(() => document.activeElement);

  useEffect(
    () => () => {
      window.clearTimeout(timer.current);
      // Back to what opened the card (the "Ver" button), not to the page top.
      if (opener instanceof HTMLElement && opener.isConnected) opener.focus({ preventScroll: true });
    },
    [opener],
  );

  if (!card) return null;

  const close = () => {
    if (closing.current) return;
    closing.current = true;
    if (!animatesExit()) {
      onClose();
      return;
    }
    setLeaving(true);
    timer.current = window.setTimeout(onClose, EXIT_MS);
  };

  return createPortal(
    <div className={`wn-overlay${leaving ? " is-leaving" : ""}`} onMouseDown={(e) => e.target === e.currentTarget && close()}>
      <WhatsNewCard card={card} onClose={close} />
    </div>,
    document.body,
  );
}
