// Pure helpers for the dictation UI (folder window and recorder).

import type { DictationPhase, DictationState, FolderModel, Settings } from "../shared/types";
import type { FolderVisualState } from "./Folder";

/** The model's original color (used when the user color is null). */
export const MODEL_COLORS: Record<FolderModel, string> = {
  island: "#54e0d0",
  animated: "#8b5cf6",
  metallic: "#a3abb6",
  realistic: "#d4a64a",
  pill: "#8b5cf6",
  edge: "#54e0d0",
  glass: "#54e0d0",
  line: "#54e0d0",
  bellows: "#54e0d0",
  grille: "#54e0d0",
};

export function folderColor(model: FolderModel, color: string | null): string {
  return color && /^#[0-9a-f]{6}$/i.test(color) ? color : MODEL_COLORS[model] ?? MODEL_COLORS.animated;
}

export function toVisual(phase: DictationPhase): FolderVisualState {
  return phase === "recording" ? "listening" : phase;
}

/** Elapsed ms to show now: the Rust value plus local time while recording. */
export function elapsedNow(s: Pick<DictationState, "phase" | "elapsedMs">, receivedAt: number, now: number): number {
  return s.phase === "recording" ? s.elapsedMs + Math.max(0, now - receivedAt) : s.elapsedMs;
}

/** Which sound a phase change plays. */
export function soundFor(prev: DictationPhase | null, next: DictationPhase): "start" | "stop" | null {
  const wasCapturing = prev === "recording" || prev === "paused";
  if (next === "recording" && !wasCapturing) return "start";
  if (next === "transcribing" && wasCapturing) return "stop";
  return null;
}

const RETRYABLE = new Set(["offline", "timeout", "groq_unavailable", "groq_rate_limit", "groq_error", "groq_bad_response", "groq_bad_request", "local_failed",
  // A refused key is fixed in Settings; the kept audio can then be sent
  // again. With no key at all nothing was recorded, so there is nothing to.
  "groq_key_invalid"]);
const NEEDS_SETTINGS = new Set(["groq_key_missing", "groq_key_invalid", "local_model_missing", "mic_unavailable", "mic_silent"]);

/** Buttons the error bubble offers for an error code. */
export function errorActions(code: string | undefined): { retry: boolean; settings: boolean } {
  return { retry: !!code && RETRYABLE.has(code), settings: !!code && NEEDS_SETTINGS.has(code) };
}

/** A long recording was discarded but its audio was kept: the bubble offers
 *  to bring it back instead of retrying a failure. */
export function isUndoDiscard(code: string | undefined): boolean {
  return code === "discarded";
}

/** What the folder shows. Discarding a long recording on purpose is not a
 *  failure: no red lamp, no shake (the bubble just offers "Deshacer").
 *  Nothing heard is not one either: the folder just closes, so it must not
 *  flash the red lamp or start shaking on its way out. */
export function folderVisual(phase: DictationPhase, code: string | undefined): FolderVisualState {
  return isUndoDiscard(code) || (phase === "error" && !showErrorBubble(code)) ? "idle" : toVisual(phase);
}

/** The pose the folder holds while the window fades out after a session
 *  (idle, before Rust hides it): the one it last had, so the flap, the papers
 *  and the lamp don't snap back to rest in the middle of the fade. */
export function exitPose(phase: DictationPhase, current: FolderVisualState, last: FolderVisualState, exiting: boolean): FolderVisualState {
  return phase === "idle" && exiting ? last : current;
}

/** Whether a state keeps the bubble up. Anything else (back to idle, a
 *  retry or "Deshacer" that starts transcribing, a new recording) lets the
 *  bubble on screen fade out instead of blinking away. */
export function keepsBubble(phase: DictationPhase, code: string | undefined): boolean {
  return phase === "done" || (phase === "error" && showErrorBubble(code));
}

export function retryLabel(code: string | undefined): string {
  return isUndoDiscard(code) ? "Deshacer" : "Reintentar";
}

export type DeliveryOutcome = "pasted" | "copied" | "none";

/** Why a delivery went the way it did, when the outcome alone does not say:
 * "admin" is a window of an administrator, where Windows drops the paste. */
export type DeliveryReason = "admin";

export function deliveryNote(o: DeliveryOutcome | null, note?: DeliveryReason | null): string {
  if (o === "pasted") return "Pegado donde estabas";
  if (o === "copied" && note === "admin") return "Esa ventana es de administrador. Copiado: pegalo con Ctrl+V";
  if (o === "copied") return "Copiado: pegalo con Ctrl+V";
  return "Listo";
}

/** The "done" bubble only appears when the text was not pasted for the user
 * (copied or not delivered), and never before the delivery result arrives. */
export function showDoneBubble(o: DeliveryOutcome | null): boolean {
  return o === "copied" || o === "none";
}

/** Errors explain themselves in a bubble, except "nothing was heard": the
 * folder simply closes. */
export function showErrorBubble(code: string | undefined): boolean {
  return code !== "no_speech";
}

/** One-line preview for bubbles. */
export function preview(text: string | null, max = 80): string {
  const t = (text ?? "").replace(/\s+/g, " ").trim();
  return t.length > max ? `${t.slice(0, max - 1).trimEnd()}…` : t;
}

/** What the timer pill shows. While it fades out after a session (done,
 *  error, idle) it keeps the face it last had, so a finished transcription
 *  doesn't flash the recorded seconds again on its way out. */
export function timerFace(phase: DictationPhase, lastVisible: DictationPhase): "clock" | "transcribing" {
  if (phase === "transcribing") return "transcribing";
  if (phase === "recording" || phase === "paused") return "clock";
  return lastVisible === "transcribing" ? "transcribing" : "clock";
}

export type TranscriptRetention = Settings["transcription"]["transcriptRetention"];

const KEPT_FOR: Partial<Record<TranscriptRetention, string>> = { "7d": "7 días", "30d": "30 días" };

/** Settings › Historial: what is deleted and when ("Guardar transcripciones").
 *  The default (48 h) keeps the original wording. */
export function retentionNotice(r: TranscriptRetention): string {
  if (r === "never") return "Las sesiones de audio se borran solas a las 48 horas; las transcripciones quedan hasta que las borres.";
  const kept = KEPT_FOR[r];
  if (kept) return `Las sesiones de audio se borran solas a las 48 horas; las transcripciones, a los ${kept}.`;
  return "Las sesiones de audio y las transcripciones se borran solas a las 48 horas.";
}

/** Settings › Historial with no transcripts yet. */
export function retentionEmptyHint(r: TranscriptRetention): string {
  if (r === "never") return "Lo que dictes queda guardado acá.";
  return `Lo que dictes aparece acá durante ${KEPT_FOR[r] ?? "48 horas"}.`;
}
