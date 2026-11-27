// The dictation folder (S6, S13). Owned by the dictation unit; the settings
// window (Apariencia) imports it for its live preview, so the exported props
// are a contract and must not change.
//
// Performance contract (S13): every animation is transform/opacity only,
// runs on the compositor (CSS keyframes, no JS per frame), no filters, and
// nothing animates in the "idle" state. The level is a CSS variable updated
// at most 20 times per second. "pill" is the minimal model and the fallback.

import type { CSSProperties } from "react";
import type { ControlsPosition, FolderModel, PapersMotion } from "../shared/types";
import { folderColor } from "./logic";
import "./folder.css";

export type FolderVisualState = "idle" | "listening" | "paused" | "transcribing" | "done" | "error";

export interface FolderProps {
  model: FolderModel;
  /** HEX tint; null = the model's original color. */
  color: string | null;
  /** 0.6 – 1.25 */
  scale: number;
  motion: PapersMotion;
  state: FolderVisualState;
  /** 0..1 microphone level (drives the papers). Ignored when not listening. */
  level?: number;
  /** Background the preview simulates (prototypes mode). */
  surface?: "light" | "dark" | "black";
}

export function Folder({ model, color, scale, motion, state, level = 0, surface }: FolderProps) {
  const s = Math.min(1.25, Math.max(0.6, scale || 1));
  const lvl = state === "listening" ? Math.min(1, Math.max(0, level)) : 0;
  const style = { "--s": s, "--fc": folderColor(model, color), "--lvl": lvl.toFixed(3) } as CSSProperties;
  const label = LABELS[state];
  if (model === "pill") {
    return (
      <div className="ctf ctf--pill" data-state={state} data-surface={surface} style={style} role="img" aria-label={label}>
        <div className="ctf-pill">
          <i className="ctf-pill__dot">
            {/* Estudio lamp disc: a mic glyph, lit in the state color. */}
            <svg viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="2.2" strokeLinecap="round" strokeLinejoin="round" aria-hidden>
              <rect x="9" y="3" width="6" height="11" rx="3" />
              <path d="M5 11a7 7 0 0 0 14 0M12 18v3" />
            </svg>
          </i>
          <span className="ctf-pill__bars" aria-hidden>
            <i style={{ "--k": 0.5 } as CSSProperties} />
            <i style={{ "--k": 0.85 } as CSSProperties} />
            <i style={{ "--k": 1 } as CSSProperties} />
            <i style={{ "--k": 0.75 } as CSSProperties} />
            <i style={{ "--k": 0.45 } as CSSProperties} />
          </span>
          <Badge state={state} />
        </div>
      </div>
    );
  }
  return (
    <div className={`ctf ctf--${model}`} data-state={state} data-motion={motion} data-surface={surface} style={style} role="img" aria-label={label}>
      <i className="ctf__shadow" />
      <div className="ctf__body">
        <div className="ctf__back">
          <i className="ctf__tab" />
        </div>
        <div className="ctf__papers">
          <i className="ctf__paper ctf__paper--1" />
          <i className="ctf__paper ctf__paper--2" />
          <i className="ctf__paper ctf__paper--3" />
        </div>
        <div className="ctf__front">
          <i className="ctf__shine" />
          {model === "realistic" && <i className="ctf__clasp" />}
        </div>
        <Badge state={state} />
      </div>
    </div>
  );
}

const LABELS: Record<FolderVisualState, string> = {
  idle: "Dictado en espera",
  listening: "Escuchando",
  paused: "En pausa",
  transcribing: "Transcribiendo",
  done: "Transcripción lista",
  error: "Error en el dictado",
};

function Badge({ state }: { state: FolderVisualState }) {
  if (state !== "done" && state !== "error") return null;
  return (
    <span className={`ctf__badge ctf__badge--${state}`} aria-hidden>
      {state === "done" ? (
        <svg viewBox="0 0 16 16" width="100%" height="100%">
          <path d="M4 8.4 6.8 11 12 5.4" fill="none" stroke="currentColor" strokeWidth="2.2" strokeLinecap="round" strokeLinejoin="round" />
        </svg>
      ) : (
        <svg viewBox="0 0 16 16" width="100%" height="100%">
          <path d="M8 4.2v4.6" stroke="currentColor" strokeWidth="2.2" strokeLinecap="round" />
          <circle cx="8" cy="11.6" r="1.25" fill="currentColor" />
        </svg>
      )}
    </span>
  );
}

export interface FolderControlsLayout {
  position: ControlsPosition;
}
