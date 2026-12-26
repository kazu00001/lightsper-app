// Mirrors src-tauri/src/settings.rs (camelCase). Keep in sync.

export type ThemeId = "plum" | "sand" | "night" | "forest" | "graphite" | "slate";
export type FolderModel = "island" | "animated" | "metallic" | "realistic" | "pill" | "edge" | "glass" | "line" | "bellows" | "grille";
export type ControlsPosition = "right" | "left" | "top" | "bottom";
export type PapersMotion = "wave" | "stairs";
export type AudioSource = "none" | "mic" | "system" | "both";

export type PowerLevel = "normal" | "light";

export interface Settings {
  version: number;
  uiLanguage: "es" | "en";
  onboardingDone: boolean;
  transcription: {
    engine: "groq" | "local";
    groqModel: "whisper-large-v3-turbo" | "whisper-large-v3";
    language: "es" | "en" | "pt" | "auto";
    micDevice: string | null;
    keepMicReady: boolean;
    autoCopy: boolean;
    autoPaste: boolean;
    streamChunks: boolean;
    trimSilence: boolean;
    /** Lightsper Model (Parakeet TDT v3); the only local model. */
    localModel: "lightsper";
    /** Optional: hold the hotkey to talk, release to transcribe. */
    holdToTalk: boolean;
    /** Optional: spoken formatting commands. */
    voiceCommands: boolean;
    /** Optional: second hotkey that pastes and presses Enter. */
    dictateAndSend: boolean;
    /** Optional: seconds of quiet that end a hotkey dictation by itself; 0 = off, else 1.5, 2, 3 or 5. */
    autoStopSecs: number;
    /** Optional: a hotkey dictation is rewritten by Groq's text model before it is pasted. */
    aiPolish: boolean;
    /** The shape the AI polish gives the text. */
    aiPolishStyle: "clean" | "message" | "mail";
    /** Optional: a hotkey rewrites the selected text of the app in front as a spoken instruction says. Sends the selection to Groq. */
    voiceEdit: boolean;
    /** Optional: a held hotkey turns part of a dictation into an audio attachment. Its hotkey registers only while on. */
    soundEffects: boolean;
    transcriptRetention: "48h" | "7d" | "30d" | "never";
  };
  appearance: {
    theme: ThemeId;
    /** Optional colour mode; "dark" is the original look. */
    mode: "dark" | "light" | "system";
    customBackground: string | null;
    folderModel: FolderModel;
    folderColor: string | null;
    folderScale: number;
    /** Dictation island size, 0.85..1.3 (its own range, apart from the folders). */
    islandScale: number;
    controlsPosition: ControlsPosition;
    papersMotion: PapersMotion;
    /** Consumo: Completo | Liviano ("saver", the former Ultra ahorro, reads as Liviano). */
    power: PowerLevel;
  };
  hotkeys: {
    dictation: string;
    capture: string;
    record: string;
    clipboard: string;
    replay: string;
    dictateSend: string;
    voiceEdit: string;
    /** Held during a dictation: that audio is pasted as a file. Empty = off. */
    soundEffect: string;
    printScreenTakeover: boolean;
  };
  capture: {
    copyOnRelease: boolean;
    selectionColor: string;
    videoAudio: AudioSource;
    videoMicDevice: string | null;
    videoSystemDevice: string | null;
    videoFps: 24 | 30 | 60;
    videoShowCursor: boolean;
    lastSaveDir: string | null;
    keepCopiedCaptures: boolean;
    copiedCapturesDays: number;
    copiedCapturesMax: number;
    windowDetect: boolean;
    ocr: boolean;
    /** Optional: read the text of the captures in the history (offline) so they can be searched. */
    searchText: boolean;
    stepTool: boolean;
    delayedCapture: boolean;
    delaySecs: number;
    videoClickHighlight: boolean;
    videoGifExport: boolean;
  };
  replay: {
    enabled: boolean;
    folder: string | null;
    durationSecs: number;
    audio: AudioSource;
  };
  sounds: { enabled: boolean; pair: string; volume: number };
  clipboard: {
    incognito: boolean;
    retention: "never" | "24h" | "48h" | "7d" | "30d";
    clearOnRestart: boolean;
    maxItems: number;
    panelColor: string | null;
    transcribeVideoVoice: boolean;
    includeTranscriptOnCopy: boolean;
    /** Executable names (`1password.exe`) whose copies are never recorded. */
    excludedApps: string[];
    quickPasteNumbers: boolean;
  };
  app: { autostart: boolean; pauseHotkeysMenu: boolean };
  updates: { autoCheck: boolean };
  dev: { prototypes: boolean };
  uiState: {
    sidebarCollapsed: boolean;
    folderPos: [number, number] | null;
    islandPos: [number, number] | null;
    captureToolbarOrientation: "vertical" | "horizontal" | null;
    captureColor: string | null;
    captureStroke: number | null;
    lastSeenVersion: string;
  };
}

export type DeepPartial<T> = { [K in keyof T]?: T[K] extends object | null ? DeepPartial<T[K]> | null : T[K] };

export interface AppError {
  code: string;
  message: string;
  detail?: string;
}

export type StatusLabel = "ready" | "recording" | "paused" | "transcribing" | "video";

export interface AppStatus {
  dictation: "idle" | "recording" | "paused" | "transcribing";
  video: boolean;
  replay: boolean;
  label: StatusLabel;
}

export interface Rect {
  x: number;
  y: number;
  w: number;
  h: number;
}

export interface MonitorInfo {
  id: string;
  name: string;
  rect: Rect;
  work: Rect;
  scale: number;
  primary: boolean;
  index: number;
}

export interface AudioDevice {
  id: string;
  name: string;
  isDefault: boolean;
}

export interface MediaItem {
  id: string;
  kind: "image" | "video";
  path: string;
  thumb: string;
  createdAt: number;
  width: number;
  height: number;
  durationMs: number;
  transcript: string | null;
  hasAudio: boolean;
  missing: boolean;
}

export interface UpdateState {
  phase:
    | "idle"
    | "unconfigured"
    | "checking"
    | "upToDate"
    | "available"
    | "downloading"
    | "verifying"
    | "installing"
    | "error";
  currentVersion: string;
  version: string | null;
  notes: string | null;
  date: string | null;
  progress: number | null;
  error: string | null;
  checkedAt: number | null;
}

export interface LogLine {
  ts: number;
  level: string;
  target: string;
  message: string;
}

export type HotkeyAction = "dictation" | "capture" | "record" | "clipboard" | "replay" | "dictateSend" | "voiceEdit" | "soundEffect";

export interface HotkeyCheck {
  ok: boolean;
  accel: string | null;
  error: { code: string; message: string } | null;
}

// ------------------------------------------------------------ dictation ----

export type DictationPhase = "idle" | "recording" | "paused" | "transcribing" | "done" | "error";

export interface DictationState {
  phase: DictationPhase;
  elapsedMs: number;
  muted: boolean;
  /** While recording: false until the microphone is open. */
  micOpen?: boolean;
  /** Last result text (phase "done"). */
  text: string | null;
  /** Error (phase "error"). */
  error: AppError | null;
  sessionId: string | null;
}

export interface TranscriptItem {
  id: string;
  text: string;
  createdAt: number;
  durationMs: number;
  engine: string;
  sessionId: string | null;
  /** The file's name, for a transcribed audio or video file. */
  sourceName: string | null;
}

/** What the dictionary learned: fixes you repeat and words you keep saying. */
export interface LearnSuggestions {
  corrections: { from: string; to: string; seen: number }[];
  words: { word: string; seen: number }[];
}

export interface DictRule {
  id: string;
  from: string;
  to: string;
  enabled: boolean;
}

export interface PendingAudio {
  sessionId: string;
  path: string;
  createdAt: number;
  durationMs: number;
  error: string | null;
}

export interface LocalModelStatus {
  installed: boolean;
  /** Lightsper Model is not in, but an older model still dictates. */
  legacy: boolean;
  model: string;
  /** Lightsper Model version on disk ("v1"), or the one an install gets. */
  version: string;
  sizeBytes: number;
  installing: boolean;
  progress: number | null;
  error: string | null;
}

// ------------------------------------------------------------ recording ----

export interface RecordingState {
  phase: "idle" | "starting" | "recording" | "paused" | "finishing";
  elapsedMs: number;
  drawMode: boolean;
  rect: Rect | null;
  monitorId: string | null;
  /** Escape was pressed once; a second press within the window stops. */
  escArmed: boolean;
}

export interface PendingVideo {
  id: string;
  createdAt: number;
  segments: number;
  sizeBytes: number;
}

export interface ToolStatus {
  ready: boolean;
  downloading: boolean;
  progress: number | null;
  error: string | null;
  encoder: string | null;
}

// ------------------------------------------------------------ clipboard ----

export type ClipKind = "text" | "link" | "image" | "video" | "file";

export interface ClipItem {
  id: string;
  kind: ClipKind;
  /** Text content, link URL, or file name list for files. */
  text: string | null;
  /** Absolute file paths (images are stored as PNG files). */
  paths: string[];
  /** `http://ct.localhost/clipboard/thumb/<id>` or null. */
  thumbUrl: string | null;
  createdAt: number;
  lastUsedAt: number;
  pinned: boolean;
  sourceApp: string | null;
  sizeBytes: number;
  width: number | null;
  height: number | null;
  transcript: string | null;
}

export interface ShelfItem {
  id: string;
  kind: "file" | "text" | "image";
  text: string | null;
  path: string | null;
  name: string;
  addedAt: number;
}

/** Response of `hotkeys.status`. `failed` may be absent (older backends): no failures. */
export interface HotkeyStatus {
  suspended: boolean;
  /** Paused from the tray ("Pausar atajos"). */
  paused?: boolean;
  registered: number;
  failed?: { action: string; reason: "taken" | "invalid" }[];
}
