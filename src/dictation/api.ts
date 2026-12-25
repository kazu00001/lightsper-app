// Module-internal dictation calls and events (documented in
// src-tauri/src/dictation/mod.rs). Contract calls live in src/shared/api.ts.

import { call } from "../shared/rpc";
import type { DictationState } from "../shared/types";
import type { Pace } from "./flow";
import type { DeliveryOutcome, DeliveryReason } from "./logic";

export const EV = {
  state: "dictation:state",
  level: "dictation:level",
  delivery: "dictation:delivery",
  sound: "dictation:sound",
  recState: "dictation:recorder-state",
  recLevel: "dictation:recorder-level",
  recTab: "dictation:recorder-tab",
} as const;

export interface DeliveryEvent {
  outcome: DeliveryOutcome;
  /** Present only when the outcome needs explaining. */
  note?: DeliveryReason;
}

export type RecorderTab = "record" | "file" | "pending";

export const dictInternal = {
  /** Log how smooth the island ran in the dictation that just ended. */
  islandPace: (pace: Pace) => call<boolean>("dictation", "islandPace", { ...pace }),
  /** The recording state is on screen: Rust logs how long the hotkey took
   *  to be seen. */
  islandPainted: () => call<boolean>("dictation", "islandPainted"),
  /** Keep the bubble open while the pointer is over it. */
  hold: (held: boolean) => call<boolean>("dictation", "hold", { held }),
  /** Error bubble "Reintentar": transcribe the kept audio again and paste. */
  retryLast: () => call<boolean>("dictation", "retryLast"),
  recorderStatus: () => call<{ state: DictationState; active: boolean }>("dictation", "recorderStatus"),
  recorderTab: () => call<RecorderTab | null>("dictation", "recorderTab"),
  recorderStop: (transcribe: boolean) =>
    call<{ sessionId: string; text: string | null; historyId: string | null }>("dictation", "recorderStop", { transcribe }),
  retry: (sessionId: string) => call<{ text: string; historyId: string }>("dictation", "retry", { sessionId }),
  transcribeFile: (path: string) => call<{ text: string; historyId: string }>("dictation", "transcribeFile", { path }),
};
