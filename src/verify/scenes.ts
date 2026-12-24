// What the preview gallery shows: every window, in the states worth looking at.
// scripts/verify-preview.test.mjs fails when a page in vite.config.ts has no scene here.

import type { DictationState, RecordingState } from "../shared/types";
import { SECTIONS } from "../settings/sections";

export type Emit = (event: string, payload?: unknown) => void;

export interface Scene {
  /** Also the `?scene=` of the page. Ending in `-empty` = no data yet. */
  id: string;
  /** `<page>.html` at the repo root. */
  page: string;
  /** Tauri window label. */
  label: string;
  /** Logical size of the real window (from its WinOpts in src-tauri). */
  size: [number, number];
  query?: Record<string, string>;
  /** The window shows nothing at rest: an empty page is fine. */
  restsEmpty?: boolean;
  /** Events Rust would send once the window reports ready. */
  play?: (emit: Emit) => void;
}

const dictating = (over: Partial<DictationState>) => (emit: Emit) => {
  const state: DictationState = { phase: "recording", elapsedMs: 7_400, muted: false, text: null, error: null, sessionId: "s1", ...over };
  emit("dictation:state", state);
  if (state.phase === "done") emit("dictation:delivery", { outcome: "copied" });
  if (state.phase === "recording") emit("dictation:level", 0.6);
};

const filming = (over: Partial<RecordingState>) => (emit: Emit) => {
  const state: RecordingState = { phase: "recording", elapsedMs: 65_000, drawMode: false, rect: { x: 100, y: 90, w: 520, h: 280 }, monitorId: "m1", escArmed: false, ...over };
  emit("recording:state", state);
};

const toast = (kind: "success" | "error", text: string) => (emit: Emit) => emit("toast:show", { id: 1, text, kind, durationMs: 600_000 });

const dictation = (state: string, over: Partial<DictationState>): Scene => ({
  id: `dictation-${state}`,
  page: "dictation",
  label: "dictation",
  size: [460, 240],
  play: dictating(over),
});

export const SCENES: Scene[] = [
  { id: "tray", page: "tray", label: "tray", size: [340, 560], play: (emit) => emit("popup:opened") },
  ...SECTIONS.map((s): Scene => ({ id: `settings-${s.id}`, page: "settings", label: "settings", size: [1080, 720], query: { section: s.id } })),
  { id: "settings-history-empty", page: "settings", label: "settings", size: [1080, 720], query: { section: "history" } },
  { id: "onboarding", page: "onboarding", label: "onboarding", size: [760, 560] },
  { id: "toast-success", page: "toast", label: "toast", size: [420, 84], play: toast("success", "Copiado") },
  { id: "toast-error", page: "toast", label: "toast", size: [420, 84], play: toast("error", "No se pudo guardar el video. Probá de nuevo.") },
  { id: "capture-image", page: "capture", label: "capture-0", size: [1280, 720] },
  { id: "capture-video", page: "capture", label: "capture-0", size: [1280, 720] },
  dictation("recording", {}),
  dictation("paused", { phase: "paused" }),
  dictation("transcribing", { phase: "transcribing" }),
  dictation("done", { phase: "done", text: "Dale, te lo mando en un rato." }),
  dictation("error", { phase: "error", error: { code: "network", message: "No hay conexión a internet. El audio quedó guardado." } }),
  { id: "recorder", page: "recorder", label: "recorder", size: [860, 620] },
  { id: "recbar-recording", page: "recbar", label: "recbar", size: [560, 160], play: filming({}) },
  { id: "recbar-drawing", page: "recbar", label: "recbar", size: [760, 160], play: filming({ drawMode: true }) },
  { id: "recframe", page: "recframe", label: "recframe", size: [720, 440] },
  { id: "clicks", page: "recframe", label: "recclicks", size: [720, 440], query: { clicks: "1" }, restsEmpty: true, play: (emit) => emit("recording:click", { x: 200, y: 160 }) },
  { id: "clipboard", page: "clipboard", label: "clipboard", size: [400, 560], play: (emit) => emit("popup:opened") },
  { id: "clipboard-empty", page: "clipboard", label: "clipboard", size: [400, 560], play: (emit) => emit("popup:opened") },
  { id: "shelf", page: "shelf", label: "shelf", size: [320, 440] },
  { id: "shelf-empty", page: "shelf", label: "shelf", size: [320, 440] },
  { id: "trimmer", page: "trimmer", label: "trimmer-1", size: [920, 640], query: { id: "1", path: "C:\\Demo\\video.mp4" } },
];

export function sceneUrl(scene: Scene, extra: Record<string, string> = {}): string {
  return `/${scene.page}.html?${new URLSearchParams({ scene: scene.id, ...scene.query, ...extra })}`;
}
