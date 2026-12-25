// Module-internal RPCs between the overlay pages and src-tauri/src/capture.
import { call, callBin } from "../shared/rpc";
import type { Rect } from "./geometry";
import type { Screen } from "./screens";

export type SessionMode = "image" | "video" | "editor";
export type OutputAction = "copy" | "save" | "print";

/** Payload of `capture:begin` (see capture/mod.rs `Begin`). */
export interface Begin {
  gen: number;
  mode: SessionMode;
  monitor: number;
  monitorName: string;
  monitorCount: number;
  monitors: Screen[];
  primary: boolean;
  scale: number;
  /** Physical size of the frozen image (null in video mode). */
  image: [number, number] | null;
  framePath: string | null;
  focused: boolean;
  cursor: [number, number];
  sourceName: string | null;
  /** Window detection (optional, S4): windows on this monitor in image px,
   *  front to back. Absent while the setting is off. */
  windows?: Rect[];
}

export interface OutputResult {
  status: "done" | "cancelled" | "failed";
}

export const EV_BEGIN = "capture:begin";
export const EV_END = "capture:end";
export const EV_CLAIM = "capture:claim";
export const EV_AIM = "capture:aim";

export const captureApi = {
  /** Session that began before this page listened (or null). */
  current: (monitor: number) => call<Begin | null>("capture", "current", { gen: 0, monitor }),
  overlayReady: (gen: number, monitor: number) => call<boolean>("capture", "overlayReady", { gen, monitor }),
  overlayCleared: (gen: number, monitor: number) => call<boolean>("capture", "overlayCleared", { gen, monitor }),
  /** This monitor took the selection: the others reset theirs. */
  claim: (gen: number, monitor: number) => call<boolean>("capture", "claim", { gen, monitor }),
  /** The whole-screen panel points at `monitor` (null: at none). */
  aim: (gen: number, monitor: number | null) => call<boolean>("capture", "aim", { gen, monitor }),
  cancel: (gen: number) => call<boolean>("capture", "cancel", { gen }),
  /** Take every overlay off screen at once (state kept). */
  dismiss: (gen: number, keyMs: number, restoreFocus: boolean) => call<boolean>("capture", "dismiss", { gen, keyMs, restoreFocus }),
  /** Page-side failure, written to the Rust log. */
  pageError: (context: string, message: string) => call<boolean>("capture", "pageError", { context, message }),
  restore: (gen: number) => call<boolean>("capture", "restore", { gen }),
  /** Rect-only fast path: Rust crops the frozen frame. `rect` in image px. */
  output: (gen: number, monitor: number, action: OutputAction, rect: Rect, keyMs: number) =>
    call<OutputResult>("capture", "output", { gen, monitor, action, rect, keyMs }),
  /** Flattened RGBA (w × h × 4) of an annotated capture. */
  outputPixels: (body: Uint8Array, gen: number, action: OutputAction, w: number, h: number, keyMs: number) =>
    callBin<OutputResult>("capture", "outputPixels", body, { gen, action, w, h, keyMs }),
  /** Optional "Copiar texto" (S5): read the selection's text offline and copy
   *  it; "done" closes the capture, "empty" leaves it open. `rect` in image px;
   *  `masks` (same space) are areas hidden with Difuminar, left out of the read. */
  ocr: (gen: number, monitor: number, rect: Rect, masks: Rect[] = []) =>
    call<{ status: "done" | "empty" }>("capture", "ocr", { gen, monitor, rect, masks }),
  /** Video picker result. `rect` in physical px relative to the monitor. */
  pickVideo: (gen: number, monitor: number, rect: Rect | null, fullScreen: boolean) =>
    call<boolean>("capture", "pickVideo", { gen, monitor, rect, fullScreen }),
};
