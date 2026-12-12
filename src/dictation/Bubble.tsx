import { Check, Copy, RotateCcw, Settings, X } from "lucide-react";
import { useEffect, useRef, useState } from "react";
import type { AppError } from "../shared/types";
import { deliveryNote, errorActions, isUndoDiscard, preview, retryLabel, type DeliveryOutcome, type DeliveryReason } from "./logic";

export type BubblePhase = "done" | "error";

/** How long "Copiar transcripción" confirms with "Copiado". */
export const COPIED_MS = 1600;

interface Props {
  phase: BubblePhase;
  /** Fading out with the folder: the session went back to idle. */
  leaving?: boolean;
  text: string | null;
  delivery: DeliveryOutcome | null;
  /** Why the text was only copied, when it needs saying. */
  deliveryReason?: DeliveryReason | null;
  error: AppError | null;
  /** The error's details are open. */
  details: boolean;
  onToggleDetails: () => void;
  /** The pointer is over the bubble: keep it up while it is. */
  onHold: (on: boolean) => void;
  onCopy: () => void;
  onRetry: () => void;
  onSettings: () => void;
  onDismiss: () => void;
}

/** The bubble above the folder: the transcript when it was not pasted, or
 *  what went wrong. */
export function Bubble({ phase, leaving = false, text, delivery, deliveryReason, error, details, onToggleDetails, onHold, onCopy, onRetry, onSettings, onDismiss }: Props) {
  const actions = errorActions(error?.code);
  // A discard on purpose reads as a notice (no red), with "Deshacer".
  const tone = isUndoDiscard(error?.code) ? "notice" : phase;
  const alert = phase === "error" && tone !== "notice";
  // Copying gives no other sign: the chip confirms it for a moment.
  const [copied, setCopied] = useState(false);
  const copiedTimer = useRef(0);
  useEffect(() => () => window.clearTimeout(copiedTimer.current), []);
  const copy = () => {
    onCopy();
    setCopied(true);
    window.clearTimeout(copiedTimer.current);
    copiedTimer.current = window.setTimeout(() => setCopied(false), COPIED_MS);
  };
  return (
    <div
      className={`dw-bubble dw-bubble--${tone}`}
      data-leaving={leaving ? "" : undefined}
      // The window never takes focus: the bubble is announced instead.
      role={alert ? "alert" : "status"}
      aria-live={alert ? "assertive" : "polite"}
      // A fading bubble stops taking the pointer, so the pointer that just
      // pressed "Reintentar" or "Deshacer" leaves it: letting go then would
      // close the next result early. Rust drops the hold itself on a retry
      // and at every new session, so a fading bubble never reports.
      onPointerEnter={leaving ? undefined : () => onHold(true)}
      onPointerLeave={leaving ? undefined : () => onHold(false)}
    >
      {phase === "done" ? (
        <>
          <div className="dw-bubble__text">
            <strong>{preview(text) || "Listo"}</strong>
            <span>{deliveryNote(delivery, deliveryReason)}</span>
          </div>
          <div className="dw-bubble__actions">
            {/* Both labels share one cell, so the chip keeps its width when it
                confirms; only the visible one is read out. */}
            <button type="button" className="dw-chip dw-chip--primary dw-chip--swap" data-copied={copied} onClick={copy}>
              <span className="dw-chip__face" aria-hidden={copied}>
                <Copy size={14} /> Copiar transcripción
              </span>
              <span className="dw-chip__face" aria-hidden={!copied}>
                <Check size={14} /> Copiado
              </span>
            </button>
            <button type="button" className="dw-x" aria-label="Cerrar" title="Cerrar" onClick={onDismiss}>
              <X size={14} />
            </button>
          </div>
        </>
      ) : (
        <>
          {/* Only an error with details is a button; the open details sit
              next to it, so selecting or scrolling them doesn't close them. */}
          {error?.detail ? (
            <div className="dw-bubble__text">
              <button
                type="button"
                className="dw-bubble__text dw-bubble__text--btn"
                onClick={onToggleDetails}
                aria-expanded={details}
                title={details ? "Ocultar detalles" : "Ver detalles"}
              >
                <strong>{error.message}</strong>
                <span>{details ? "Tocá para ocultar detalles" : "Tocá para ver detalles"}</span>
              </button>
              {details && <span className="dw-detail">{error.detail}</span>}
            </div>
          ) : (
            <div className="dw-bubble__text">
              <strong>{error?.message ?? "Algo salió mal"}</strong>
            </div>
          )}
          <div className="dw-bubble__actions">
            {(actions.retry || isUndoDiscard(error?.code)) && (
              <button type="button" className="dw-chip dw-chip--primary" onClick={onRetry}>
                <RotateCcw size={14} /> {retryLabel(error?.code)}
              </button>
            )}
            {actions.settings && (
              <button type="button" className="dw-chip" onClick={onSettings}>
                <Settings size={14} /> Configuración
              </button>
            )}
            <button type="button" className="dw-x" aria-label="Cerrar" title="Cerrar" onClick={onDismiss}>
              <X size={14} />
            </button>
          </div>
        </>
      )}
    </div>
  );
}
