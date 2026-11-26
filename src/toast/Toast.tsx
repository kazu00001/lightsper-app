// Short notices ("Copiado", "Elemento fijado", "Video copiado para pegar").
// toast.rs positions and shows the click-through window right after emitting
// `toast:show`, and hides it at durationMs + 260 ms; the exit fade (200 ms)
// fits inside that window. Compositor-only animation (opacity/transform).

import { Check, CircleAlert, Info } from "lucide-react";
import { useEffect, useState } from "react";
import { on } from "../shared/rpc";

export interface ToastPayload {
  id: number;
  text: string;
  kind: "success" | "info" | "error";
  durationMs: number;
}

const ICON = {
  success: <Check size={17} strokeWidth={2.6} />,
  info: <Info size={17} />,
  error: <CircleAlert size={17} />,
};

export function Toast() {
  const [toast, setToast] = useState<ToastPayload | null>(null);
  const [leaving, setLeaving] = useState(false);

  useEffect(
    () =>
      on<ToastPayload>("toast:show", (p) => {
        setToast(p);
        setLeaving(false);
      }),
    [],
  );

  useEffect(() => {
    if (!toast) return;
    const t = window.setTimeout(() => setLeaving(true), Math.max(400, toast.durationMs));
    return () => window.clearTimeout(t);
  }, [toast]);

  if (!toast) return null;
  return (
    <div className="toast-stage" aria-live={toast.kind === "error" ? "assertive" : "polite"}>
      <div key={toast.id} className={`toast toast--${toast.kind} ${leaving ? "is-leaving" : ""}`} role="status">
        <span className="toast__icon">{ICON[toast.kind] ?? ICON.info}</span>
        <span className="toast__text" title={toast.text}>
          {toast.text}
        </span>
      </div>
    </div>
  );
}
