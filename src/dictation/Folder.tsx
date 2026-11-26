// CONTRACT STUB — owned by the dictation unit (writer B), which replaces the
// implementation. The settings window (Apariencia) imports this component for
// its live preview, so the props below must not change.

import type { ControlsPosition, FolderModel, PapersMotion } from "../shared/types";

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

export function Folder({ scale, state }: FolderProps) {
  return (
    <div style={{ width: 96 * scale, height: 80 * scale, borderRadius: 12, background: "var(--accent-soft)" }} data-state={state} />
  );
}

export interface FolderControlsLayout {
  position: ControlsPosition;
}
