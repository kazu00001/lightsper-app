// Typed client for every RPC method. This file IS the contract between the UI
// and the Rust modules (see docs/contracts.md). Rust handlers must accept the
// exact argument names below (camelCase) and return the documented shapes.

import { call } from "./rpc";
import type {
  AppStatus,
  AudioDevice,
  ClipItem,
  ClipKind,
  DeepPartial,
  DictationState,
  DictRule,
  LearnSuggestions,
  HotkeyAction,
  HotkeyCheck,
  HotkeyStatus,
  LocalModelStatus,
  LogLine,
  MediaItem,
  MonitorInfo,
  PendingAudio,
  PendingVideo,
  RecordingState,
  Rect,
  Settings,
  ShelfItem,
  ToolStatus,
  TranscriptItem,
  UpdateState,
} from "./types";

// ------------------------------------------------------------------ core ----

export interface AppInfo {
  name: string;
  version: string;
  platform: string;
  debug: boolean;
  /** Day the build was compiled, `YYYY-MM-DD`. */
  buildDate: string;
  /** "Windows 11 (10.0.26300)"; empty off Windows. */
  windowsBuild: string;
}

export const app = {
  info: () => call<AppInfo>("app", "info"),
  status: () => call<AppStatus>("app", "status"),
  /** Every page calls this once after its first render (shows pending windows). */
  windowReady: () => call<boolean>("app", "windowReady"),
  pong: () => call<boolean>("app", "pong"),
  /** Report a client-side error to the Rust log (message is length-capped there). */
  clientLog: (level: "warn" | "error", message: string) => call<boolean>("app", "clientLog", { level, message }),
  openSettings: (section?: string) => call<boolean>("app", "openSettings", { section }),
  openOnboarding: () => call<boolean>("app", "openOnboarding"),
  finishOnboarding: () => call<boolean>("app", "finishOnboarding"),
  hideWindow: () => call<boolean>("app", "hideWindow"),
  /** The "what's new" card Rust wants Settings to show ("0.1.9" or "welcome"), taken once. */
  takePendingWhatsNew: () => call<string | null>("app", "takePendingWhatsNew"),
  quit: () => call<boolean>("app", "quit"),
  restart: () => call<never>("app", "restart"),
  logs: () => call<LogLine[]>("app", "logs"),
  openPath: (path: string) => call<boolean>("app", "openPath", { path }),
  revealPath: (path: string) => call<boolean>("app", "revealPath", { path }),
  setAutostart: (enabled: boolean) => call<boolean>("app", "setAutostart", { enabled }),
  trayResize: (height: number, dpr?: number) => call<boolean>("app", "trayResize", { height, dpr }),
  trayHide: () => call<boolean>("app", "trayHide"),
  toast: (text: string, kind: "success" | "info" | "error" = "success") => call<boolean>("app", "toast", { text, kind }),
  monitors: () => call<MonitorInfo[]>("app", "monitors"),
  audioInputs: () => call<AudioDevice[]>("app", "audioInputs"),
  audioOutputs: () => call<AudioDevice[]>("app", "audioOutputs"),
  dataDirs: () => call<{ data: string; videos: string; pictures: string; sessions: string; logs: string }>("app", "dataDirs"),
  allowAssetDir: (path: string) => call<boolean>("app", "allowAssetDir", { path }),
};

export const settingsApi = {
  get: () => call<Settings>("settings", "get"),
  update: (patch: DeepPartial<Settings>) => call<Settings>("settings", "update", patch),
  defaults: () => call<Settings>("settings", "defaults"),
  /** Back to the defaults (the guide state is kept). History and the Groq key live elsewhere and are untouched. */
  reset: () => call<Settings>("settings", "reset"),
  /** Write the settings, without secrets, to a JSON file. */
  exportTo: (path: string) => call<boolean>("settings", "export", { path }),
  /** Validate, normalize and apply the settings in a JSON file. Rejects with a Spanish message on a bad file. */
  importFrom: (path: string) => call<Settings>("settings", "import", { path }),
};

export interface KeyValidation {
  ok: boolean;
  code: string | null;
  message: string | null;
}

export const secrets = {
  groqStatus: () => call<{ present: boolean; masked: string | null }>("secrets", "groqStatus"),
  /** Validates against Groq first; stores only an accepted key. */
  setGroqKey: (key: string) => call<KeyValidation>("secrets", "setGroqKey", { key }),
  validateGroqKey: (key: string) => call<KeyValidation>("secrets", "validateGroqKey", { key }),
  clearGroqKey: () => call<boolean>("secrets", "clearGroqKey"),
};

/** Sent by the backend, with no payload, after a retry registered a hotkey that start-up could not. */
export const HOTKEYS_STATUS_EVENT = "hotkeys:status";

export const hotkeys = {
  validate: (action: HotkeyAction, accel: string) => call<HotkeyCheck>("hotkeys", "validate", { action, accel }),
  set: (action: HotkeyAction, accel: string) => call<HotkeyCheck>("hotkeys", "set", { action, accel }),
  /** Release our hotkeys while a field is being edited. */
  suspend: () => call<boolean>("hotkeys", "suspend"),
  resume: () => call<{ action: HotkeyAction; error: { code: string; message: string } }[]>("hotkeys", "resume"),
  status: () => call<HotkeyStatus>("hotkeys", "status"),
  setPrintScreen: (enabled: boolean) => call<boolean>("hotkeys", "setPrintScreen", { enabled }),
};

export const media = {
  /** `query`: with "Buscar dentro de las capturas" on, only the items whose text holds it. */
  list: (limit = 12, offset = 0, query = "") => call<MediaItem[]>("media", "list", { limit, offset, query }),
  copy: (id: string) => call<boolean>("media", "copy", { id }),
  open: (id: string) => call<boolean>("media", "open", { id }),
  reveal: (id: string) => call<boolean>("media", "reveal", { id }),
  remove: (id: string) => call<boolean>("media", "remove", { id }),
};

export const updates = {
  state: () => call<UpdateState>("updates", "state"),
  check: () => call<UpdateState>("updates", "check"),
  install: () => call<boolean>("updates", "install"),
};

// --------------------------------------------------------------- capture ----

export const capture = {
  /** Start a capture (image) or the area picker for a recording (video). */
  start: (mode: "image" | "video" = "image") => call<boolean>("capture", "start", { mode }),
};

// ------------------------------------------------------------- dictation ----

export const dictation = {
  toggle: () => call<boolean>("dictation", "toggle"),
  start: () => call<boolean>("dictation", "start"),
  stop: () => call<boolean>("dictation", "stop"),
  pause: () => call<boolean>("dictation", "pause"),
  resume: () => call<boolean>("dictation", "resume"),
  setMuted: (muted: boolean) => call<boolean>("dictation", "setMuted", { muted }),
  cancel: () => call<boolean>("dictation", "cancel"),
  state: () => call<DictationState>("dictation", "state"),
  /** Copy the last transcription again (bubble "Copiar transcripción"). */
  copyLast: () => call<boolean>("dictation", "copyLast"),
  dismiss: () => call<boolean>("dictation", "dismiss"),
  openRecorder: () => call<boolean>("dictation", "openRecorder"),
  openTranscribeFile: () => call<boolean>("dictation", "openTranscribeFile"),
  /** Full recorder window (no auto paste). */
  recorderStart: () => call<boolean>("dictation", "recorderStart"),
  recorderStop: (transcribe: boolean) => call<{ sessionId: string; text: string | null }>("dictation", "recorderStop", { transcribe }),
  retry: (sessionId: string) => call<{ text: string }>("dictation", "retry", { sessionId }),
  transcribeFile: (path: string) =>
    call<{ text: string; historyId: string; durationMs: number; name: string }>("dictation", "transcribeFile", { path }),
  /** The last transcribed files still in the history, newest first. */
  recentFiles: () => call<TranscriptItem[]>("dictation", "recentFiles"),
  pendingList: () => call<PendingAudio[]>("dictation", "pendingList"),
  deletePending: (sessionId: string) => call<boolean>("dictation", "deletePending", { sessionId }),
  openSessionsFolder: () => call<boolean>("dictation", "openSessionsFolder"),
  history: (query: string, offset = 0, limit = 50) =>
    call<{ items: TranscriptItem[]; total: number }>("dictation", "history", { query, offset, limit }),
  historyUpdate: (id: string, text: string) => call<boolean>("dictation", "historyUpdate", { id, text }),
  historyDelete: (id: string) => call<boolean>("dictation", "historyDelete", { id }),
  copyText: (text: string) => call<boolean>("dictation", "copyText", { text }),
  dictList: (query = "") => call<DictRule[]>("dictation", "dictList", { query }),
  dictAdd: (from: string, to: string) => call<DictRule>("dictation", "dictAdd", { from, to }),
  dictUpdate: (rule: DictRule) => call<boolean>("dictation", "dictUpdate", rule),
  dictDelete: (id: string) => call<boolean>("dictation", "dictDelete", { id }),
  learnSuggestions: () => call<LearnSuggestions>("dictation", "learnSuggestions"),
  /** Never offer this fix again; an empty `to` hides a suggested word. */
  learnDismiss: (from: string, to = "") => call<boolean>("dictation", "learnDismiss", { from, to }),
  localModelStatus: (model?: string) => call<LocalModelStatus>("dictation", "localModelStatus", { model: model ?? "" }),
  localModelInstall: (model: string) => call<boolean>("dictation", "localModelInstall", { model }),
  localModelRemove: () => call<boolean>("dictation", "localModelRemove"),
  /** Floating folder dragged by the user (physical px). */
  setFolderPosition: (x: number, y: number) => call<boolean>("dictation", "setFolderPosition", { x, y }),
  /** Folder window content size changed (logical px). */
  setFolderSize: (width: number, height: number) => call<boolean>("dictation", "setFolderSize", { width, height }),
};

// ------------------------------------------------------------- recording ----

export const recording = {
  toggle: () => call<boolean>("recording", "toggle"),
  startWith: (monitorId: string, rect: Rect, fullScreen: boolean) =>
    call<boolean>("recording", "startWith", { monitorId, rect, fullScreen }),
  pause: () => call<boolean>("recording", "pause"),
  resume: () => call<boolean>("recording", "resume"),
  stop: () => call<boolean>("recording", "stop"),
  cancel: () => call<boolean>("recording", "cancel"),
  snapshot: () => call<boolean>("recording", "snapshot"),
  setDrawMode: (on: boolean) => call<boolean>("recording", "setDrawMode", { on }),
  moveArea: (rect: Rect) => call<boolean>("recording", "moveArea", { rect }),
  state: () => call<RecordingState>("recording", "state"),
  pendingList: () => call<PendingVideo[]>("recording", "pendingList"),
  recover: (id: string) => call<{ path: string }>("recording", "recover", { id }),
  discard: (id: string) => call<boolean>("recording", "discard", { id }),
  openTrimmer: (path: string) => call<boolean>("recording", "openTrimmer", { path }),
  /** Seconds. Returns the new file. */
  trim: (path: string, start: number, end: number, mute: boolean) => call<{ path: string }>("recording", "trim", { path, start, end, mute }),
  /** Optional "Copiar como GIF": seconds; copies the GIF and returns it. */
  gifCopy: (path: string, start: number, end: number) => call<{ path: string }>("recording", "gifCopy", { path, start, end }),
  probe: (path: string) => call<{ durationMs: number; width: number; height: number; hasAudio: boolean }>("recording", "probe", { path }),
  replaySave: () => call<boolean>("recording", "replaySave"),
  replayState: () => call<{ running: boolean; bufferedSecs: number; error: string | null }>("recording", "replayState"),
  toolStatus: () => call<ToolStatus>("recording", "toolStatus"),
  installTools: () => call<boolean>("recording", "installTools"),
};

// ------------------------------------------------------------- clipboard ----

export const clipboard = {
  /** Items that these limits would delete right now. */
  pruneCount: (retention: string, maxItems: number) => call<number>("clipboard", "pruneCount", { retention, maxItems }),
  togglePanel: () => call<boolean>("clipboard", "togglePanel"),
  hidePanel: () => call<boolean>("clipboard", "hidePanel"),
  list: (filter: ClipKind | "all", query: string, offset = 0, limit = 60) =>
    call<{ items: ClipItem[]; total: number }>("clipboard", "list", { filter, query, offset, limit }),
  copy: (id: string) => call<boolean>("clipboard", "copy", { id }),
  /** Copy and paste into the app that was focused before the panel opened. */
  paste: (id: string) => call<boolean>("clipboard", "paste", { id }),
  pin: (id: string, pinned: boolean) => call<boolean>("clipboard", "pin", { id, pinned }),
  remove: (id: string) => call<boolean>("clipboard", "remove", { id }),
  update: (id: string, text: string) => call<boolean>("clipboard", "update", { id, text }),
  clearAll: () => call<number>("clipboard", "clearAll"),
  startDrag: (id: string) => call<boolean>("clipboard", "startDrag", { id }),
  editImage: (id: string) => call<boolean>("clipboard", "editImage", { id }),
  trimVideo: (id: string) => call<boolean>("clipboard", "trimVideo", { id }),
  reveal: (id: string) => call<boolean>("clipboard", "reveal", { id }),
  stats: () => call<{ count: number; pinned: number; sizeBytes: number }>("clipboard", "stats"),
  shelfOpen: () => call<boolean>("clipboard", "shelfOpen"),
  shelfList: () => call<ShelfItem[]>("clipboard", "shelfList"),
  shelfAddPaths: (paths: string[]) => call<boolean>("clipboard", "shelfAddPaths", { paths }),
  shelfAddText: (text: string) => call<boolean>("clipboard", "shelfAddText", { text }),
  shelfRemove: (id: string) => call<boolean>("clipboard", "shelfRemove", { id }),
  shelfClear: () => call<boolean>("clipboard", "shelfClear"),
  shelfDrag: (id: string) => call<boolean>("clipboard", "shelfDrag", { id }),
  shelfCopy: (id: string) => call<boolean>("clipboard", "shelfCopy", { id }),
};
