// The dictation folder (S6, S13). Owned by the dictation unit; the settings
// window (Apariencia) imports it for its live preview, so the exported props
// are a contract and must not change.
//
// Performance contract (S13): every animation is transform/opacity only,
// runs on the compositor (CSS keyframes, no JS per frame), no filters, and
// nothing animates in the "idle" state. The level is a CSS variable updated
// at most 20 times per second. "pill" is the minimal model and the fallback.
// "edge", "glass" and "line" are the light folders: a matte folder with a lit
// lip, a tinted see-through folder that draws the voice wave on its paper,
// and a folder drawn only as a line of light. "bellows" and "grille" are the
// studio folders: a filing folder whose pleats open with the voice, and a
// microphone grille with the light rising behind its holes.

import type { CSSProperties, ReactNode } from "react";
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
  if (model === "bellows") {
    return (
      <MatteFolder model={model} state={state} surface={surface} style={style} label={label}>
        <span className="ctf-bellows__pleats" aria-hidden>
          <i className="ctf-bellows__pleat" />
          <i className="ctf-bellows__pleat" />
          <i className="ctf-bellows__pleat" />
          <i className="ctf-bellows__pleat" />
        </span>
        <div className="ctf-bellows__front">
          <i className="ctf-bellows__slot" />
        </div>
      </MatteFolder>
    );
  }
  if (model === "grille") {
    return (
      <MatteFolder model={model} state={state} surface={surface} style={style} label={label}>
        <div className="ctf-grille__front">
          <i className="ctf-grille__light" />
          <i className="ctf-grille__sweep" />
          <i className="ctf-grille__mesh" />
        </div>
      </MatteFolder>
    );
  }
  if (model === "line") {
    return (
      <div className="ctf ctf--line" data-state={state} data-motion={motion} data-surface={surface} style={style} role="img" aria-label={label}>
        <i className="ctf__shadow" />
        <div className="ctf__body">
          <svg className="ctf-line__svg" viewBox="0 0 96 84" aria-hidden>
            <path className="ctf-line__glow" d={LINE_PATH} />
            <path className="ctf-line__stroke" d={LINE_PATH} />
          </svg>
          <span className="ctf-line__lines" aria-hidden>
            <i className="ctf-line__row" />
            <i className="ctf-line__row" />
            <i className="ctf-line__row" />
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
          <i className="ctf__paper ctf__paper--3">
            {model === "glass" && (
              <span className="ctf__wave" aria-hidden>
                {WAVE.map((k, i) => (
                  <i key={i} className="ctf__wave-bar" style={{ "--k": k } as CSSProperties} />
                ))}
              </span>
            )}
          </i>
        </div>
        <div className="ctf__front">
          <i className="ctf__shine" />
          {model === "realistic" && <i className="ctf__clasp" />}
          {model === "edge" && <i className="ctf__lip" />}
        </div>
        <Badge state={state} />
      </div>
    </div>
  );
}

/** The matte black folder the studio models share: shadow, back and tab,
 *  a front of their own (children) and the status badge. */
function MatteFolder({ model, state, surface, style, label, children }: {
  model: FolderModel;
  state: FolderVisualState;
  surface: FolderProps["surface"];
  style: CSSProperties;
  label: string;
  children: ReactNode;
}) {
  return (
    <div className={`ctf ctf--${model}`} data-state={state} data-surface={surface} style={style} role="img" aria-label={label}>
      <i className="ctf__shadow" />
      <div className="ctf__body">
        <div className="ctf__back">
          <i className="ctf__tab" />
        </div>
        {children}
        <Badge state={state} />
      </div>
    </div>
  );
}

/** The light stroke's outline, in the folder's 96 x 84 box. */
const LINE_PATH = "M4 16a6 6 0 0 1 6-6h24l7 7h45a6 6 0 0 1 6 6v51a6 6 0 0 1-6 6H10a6 6 0 0 1-6-6z";

/** Resting heights of the glass folder's voice wave (0..1). */
const WAVE = [0.4, 0.7, 1, 0.8, 0.55, 0.9, 0.6, 0.35];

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
