// Module-internal recording API (recbar, recframe, trimmer). The public
// methods live in src/shared/api.ts (`recording`); these are extra calls the
// recording windows use and the Rust module implements.

import { call } from "../shared/rpc";
import type { RecordingState, Rect } from "../shared/types";
import type { Tool } from "../recframe/draw";

/** `RecordingState` plus the fields the Rust module adds for its own windows. */
export interface RecState extends RecordingState {
  /** The clock is running (a segment is producing frames). */
  ticking?: boolean;
  fullScreen?: boolean;
}

export interface FrameInfo {
  visible: boolean;
  /** Recorded area, physical virtual-desktop px. */
  rect: Rect;
  /** Monitor covered by the frame window. */
  monitor: Rect;
  scale: number;
  fullScreen: boolean;
  drawMode: boolean;
}

export const recInternal = {
  frameInfo: () => call<FrameInfo | null>("recording", "frameInfo"),
  /** Keep the frame interactive while a border drag is in progress. */
  frameInteract: (active: boolean) => call<boolean>("recording", "frameInteract", { active }),
  /** Bar content size in logical px (Rust fits the window to it). */
  barSize: (width: number, height: number) => call<boolean>("recording", "barSize", { width, height }),
  /** Drag the bar by its body: Rust follows the real cursor (any monitor). */
  barDrag: (phase: "start" | "move" | "end") => call<boolean>("recording", "barDrag", { phase }),
  /** Microphone level 0..1 for the bar's meter (0 when the video has no mic). */
  micLevel: () => call<number>("recording", "micLevel"),
};

export const EVENT_STATE = "recording:state";
export const EVENT_FRAME = "recording:frame";
/** recbar → recframe: selected tool and color, plus one-shot actions. */
export const EVENT_PEN = "recording:pen";

export interface PenEvent {
  tool: Tool;
  color: string;
  action?: "clear" | "undo";
}

/** Elapsed ms to show now, from a state received at `receivedAt`. */
export function elapsedNow(s: Pick<RecState, "phase" | "elapsedMs" | "ticking">, receivedAt: number, now: number): number {
  const running = s.phase === "recording" && s.ticking !== false;
  return running ? s.elapsedMs + Math.max(0, now - receivedAt) : s.elapsedMs;
}
