// Short notices ("Copiado", "Elemento fijado", "Video copiado para pegar").
// toast.rs positions and shows the click-through window right after emitting
// `toast:show`, and hides it at durationMs + 260 ms; the exit fade
// (--dur-exit, 130 ms) fits inside that window with room to spare. Compositor-only animation (opacity/transform).

import { useEffect, useState } from "react";
import { listen } from "@tauri-apps/api/event";
import { CircleAlert } from "lucide-react";
import { app as appApi } from "../shared/api";
import { fontsLoaded } from "../shared/settle";

export interface ToastPayload {
  id: number;
  text: string;
  kind: "success" | "info" | "error";
  durationMs: number;
}

export function Toast() {
  const [toast, setToast] = useState<ToastPayload | null>(null);
  const [leaving, setLeaving] = useState(false);

  useEffect(() => {
    let un: (() => void) | null = null;
    let dead = false;
    void listen<ToastPayload>("toast:show", (e) => {
      // `durationMs: 0` ends a countdown (S9): drop the pill at once, the
      // window is hidden right after. Its steps share one id, so the text
      // changes inside the same pill.
      setToast(e.payload.durationMs > 0 ? e.payload : null);
      setLeaving(false);
    }).then(async (u) => {
      if (dead) {
        u();
        return;
      }
      un = u;
      // The page renders no text until the first toast, so its face would be
      // fetched while that toast animates in (fallback font, then a swap).
      // Load it now, while the window is still hidden.
      await fontsLoaded(500, '600 14.5px "Schibsted Grotesk Variable"');
      // Rust keeps toasts until now: an event sent before the listener exists is lost.
      void appApi.windowReady().catch(() => {});
    });
    return () => {
      dead = true;
      un?.();
    };
  }, []);

  useEffect(() => {
    if (!toast) return;
    const t = window.setTimeout(() => setLeaving(true), Math.max(400, toast.durationMs));
    return () => window.clearTimeout(t);
  }, [toast]);

  // The live region stays mounted (empty between toasts): screen readers often
  // skip text inserted together with its region, e.g. a countdown's first step.
  // It is the only live region: a role on the pill would open a nested, polite
  // one, so an error would no longer interrupt current speech.
  return (
    <div className="toast-stage" aria-live={toast?.kind === "error" ? "assertive" : "polite"}>
      {toast && (
        // No key: a new notice keeps the pill on screen (the entrance never
        // restarts), and one that is leaving turns back from where it is.
        <div className={`toast toast--${toast.kind} ${leaving ? "is-leaving" : ""}`}>
          {toast.kind === "error" && <CircleAlert className="toast__mark" size={17} strokeWidth={2} aria-hidden="true" />}
          <span key={toast.id} className="toast__text">{toast.text}</span>
        </div>
      )}
    </div>
  );
}
