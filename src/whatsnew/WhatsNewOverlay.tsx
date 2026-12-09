// A "what's new" card centered over Settings. Used by the Novedades list
// ("Ver") and by WhatsNewHost (the card the app opens by itself).

import { useMemo } from "react";
import { createPortal } from "react-dom";
import { cardFor } from "./changelog";
import { WhatsNewCard } from "./WhatsNewCard";

/** `target`: a version ("0.1.9") or "welcome". Unknown versions show nothing. */
export function WhatsNewOverlay({ target, onClose }: { target: string; onClose: () => void }) {
  // Memoized: the card resets to its first item when its identity changes.
  const card = useMemo(() => cardFor(target), [target]);
  if (!card) return null;
  return createPortal(
    <div className="wn-overlay" onMouseDown={(e) => e.target === e.currentTarget && onClose()}>
      <WhatsNewCard card={card} onClose={onClose} />
    </div>,
    document.body,
  );
}
