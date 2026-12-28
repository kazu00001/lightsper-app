// Fake backend answers for the browser preview (`npm run verify`). Each group is
// typed against the real client in src/shared/api.ts and the windows' own
// api.ts files: a new RPC that returns data fails the typecheck until it has a
// fixture here. RPCs that only answer a boolean get `true` from mock.ts.

import type { captureApi, Begin } from "../capture/api";
import type { clipInternal } from "../clipboard/api";
import type { ClipRow } from "../clipboard/types";
import type { dictInternal } from "../dictation/api";
import type { recInternal } from "../recbar/recApi";
import type * as api from "../shared/api";
import type { DictationState, PendingAudio, RecordingState, Settings, ShelfItem, TranscriptItem } from "../shared/types";

/* eslint-disable @typescript-eslint/no-explicit-any */
type Out<F> = F extends (...a: any[]) => Promise<infer R> ? R : never;
type Fixture<R> = R | ((args: any) => R);
export type Fixtures<T> = { [K in keyof T as Out<T[K]> extends boolean ? never : K]: Fixture<Out<T[K]>> } & {
  [K in keyof T]?: Fixture<Out<T[K]>>;
};

const MIN = 60_000;
const HOUR = 60 * MIN;
const ago = (ms: number) => Date.now() - ms;

/** Same values as `impl Default` in src-tauri/src/settings.rs, but silent and with the guide done. */
export const defaultSettings: Settings = {
  version: 5,
  uiLanguage: "es",
  onboardingDone: true,
  transcription: {
    engine: "groq",
    groqModel: "whisper-large-v3-turbo",
    language: "es",
    micDevice: null,
    keepMicReady: true,
    autoCopy: true,
    autoPaste: true,
    streamChunks: true,
    trimSilence: true,
    localModel: "lightsper",
    holdToTalk: false,
    voiceCommands: false,
    dictateAndSend: false,
    autoStopSecs: 0,
    aiPolish: false,
    aiPolishStyle: "clean",
    voiceEdit: false,
    soundEffects: false,
    transcriptRetention: "48h",
  },
  appearance: {
    theme: "plum",
    mode: "dark",
    customBackground: null,
    folderModel: "island",
    folderColor: null,
    folderScale: 1,
    islandScale: 1,
    controlsPosition: "right",
    papersMotion: "wave",
    power: "normal",
  },
  hotkeys: {
    dictation: "Alt+Shift+Space",
    capture: "Alt+Shift+KeyS",
    record: "Alt+Shift+KeyR",
    clipboard: "Alt+Shift+KeyV",
    replay: "Alt+Shift+KeyB",
    dictateSend: "Alt+Shift+KeyE",
    voiceEdit: "Alt+Shift+KeyM",
    soundEffect: "",
    printScreenTakeover: false,
  },
  capture: {
    copyOnRelease: false,
    selectionColor: "#ffffff",
    videoAudio: "mic",
    videoMicDevice: null,
    videoSystemDevice: null,
    videoFps: 30,
    videoShowCursor: true,
    lastSaveDir: null,
    keepCopiedCaptures: true,
    copiedCapturesDays: 30,
    copiedCapturesMax: 200,
    windowDetect: false,
    ocr: false,
    searchText: false,
    stepTool: false,
    delayedCapture: false,
    delaySecs: 3,
    videoClickHighlight: false,
    videoGifExport: false,
  },
  replay: { enabled: false, folder: null, durationSecs: 30, audio: "system" },
  sounds: { enabled: false, pair: "original", volume: 0.6 },
  clipboard: {
    incognito: false,
    retention: "7d",
    clearOnRestart: false,
    maxItems: 500,
    panelColor: null,
    transcribeVideoVoice: true,
    includeTranscriptOnCopy: true,
    excludedApps: ["1password.exe"],
    quickPasteNumbers: false,
  },
  app: { autostart: true, pauseHotkeysMenu: true },
  updates: { autoCheck: true },
  dev: { prototypes: false },
  uiState: {
    sidebarCollapsed: false,
    folderPos: null,
    islandPos: null,
    captureToolbarOrientation: null,
    captureColor: null,
    captureStroke: null,
    lastSeenVersion: "99.0.0",
  },
};

export const idleDictation: DictationState = { phase: "idle", elapsedMs: 0, muted: false, text: null, error: null, sessionId: null };
export const idleRecording: RecordingState = { phase: "idle", elapsedMs: 0, drawMode: false, rect: null, monitorId: null, escArmed: false };

const longText =
  "Mañana a las diez tenemos la reunión con el equipo de diseño. Antes de eso hay que revisar los textos de la pantalla de inicio, probar la grabación con dos monitores y dejar escrita la lista de cambios para la próxima versión.";

const transcripts: TranscriptItem[] = [
  { id: "t1", text: longText, createdAt: ago(4 * MIN), durationMs: 14_200, engine: "groq", sessionId: "s1", sourceName: null },
  { id: "t2", text: "Dale, te lo mando en un rato.", createdAt: ago(50 * MIN), durationMs: 2_100, engine: "lightsper", sessionId: "s2", sourceName: null },
  { id: "t3", text: "Entrevista completa, primera parte.", createdAt: ago(26 * HOUR), durationMs: 754_000, engine: "groq", sessionId: null, sourceName: "entrevista-larga-con-un-nombre-de-archivo-muy-extenso.m4a" },
];

const pendingAudio: PendingAudio[] = [
  { sessionId: "p1", path: "C:\\Demo\\sesiones\\p1.wav", createdAt: ago(3 * HOUR), durationMs: 32_000, error: "Sin conexión a internet." },
];

const clip = (id: string, over: Partial<ClipRow>): ClipRow => ({
  id,
  kind: "text",
  text: null,
  paths: [],
  thumbUrl: null,
  createdAt: ago(5 * MIN),
  lastUsedAt: ago(5 * MIN),
  pinned: false,
  sourceApp: "Code.exe",
  sizeBytes: 128,
  width: null,
  height: null,
  transcript: null,
  textKind: "plain",
  truncated: false,
  sourceTitle: "Visual Studio Code",
  ...over,
});

const clips: ClipRow[] = [
  clip("c1", { text: longText, pinned: true }),
  clip("c2", { text: "#14b8a6", textKind: "color" }),
  clip("c3", { text: "const total = items.reduce((sum, item) => sum + item.price, 0);", textKind: "code" }),
  clip("c4", { kind: "link", text: "https://example.com/una/direccion/bastante/larga?con=parametros", textKind: null, sourceApp: "chrome.exe", sourceTitle: "Google Chrome" }),
  clip("c5", { kind: "image", textKind: null, paths: ["C:\\Demo\\captura.png"], thumbUrl: "http://ct.localhost/clipboard/thumb/c5", width: 1280, height: 720, sizeBytes: 482_000 }),
  clip("c6", { kind: "file", textKind: null, text: "informe-final.pdf", paths: ["C:\\Demo\\informe-final.pdf"], sizeBytes: 1_900_000, sourceApp: "explorer.exe", sourceTitle: "Descargas" }),
];

const shelf: ShelfItem[] = [
  { id: "h1", kind: "text", text: "Texto suelto para arrastrar después", path: null, name: "Texto", addedAt: ago(MIN) },
  { id: "h2", kind: "image", text: null, path: "C:\\Demo\\captura.png", name: "captura.png", addedAt: ago(2 * MIN) },
  { id: "h3", kind: "file", text: null, path: "C:\\Demo\\informe-final.pdf", name: "informe-final-con-nombre-largo-para-probar-el-corte.pdf", addedAt: ago(3 * MIN) },
];

const rules = [
  { id: "r1", from: "lait esper", to: "Lightsper", enabled: true },
  { id: "r2", from: "guísper", to: "Whisper", enabled: false },
];

/** A frozen screen of 1280x720; mock.ts draws the image behind `framePath`. */
const begin = (mode: Begin["mode"]): Begin => ({
  gen: 1,
  mode,
  monitor: 0,
  monitorName: "Monitor de prueba",
  monitorCount: 1,
  monitors: [{ index: 0, name: "Monitor de prueba", primary: true, width: 1280, height: 720 }],
  primary: true,
  scale: 1,
  image: mode === "video" ? null : [1280, 720],
  framePath: mode === "video" ? null : "capture/frame/0",
  focused: true,
  cursor: [400, 300],
  sourceName: null,
});

export function createBackend(scene: string, settings: { get: () => Settings; set: (next: Settings) => Settings }) {
  const empty = scene.endsWith("-empty");
  const version = "0.0.0";
  const update = { phase: "upToDate" as const, currentVersion: version, version: null, notes: null, date: null, progress: null, error: null, checkedAt: ago(HOUR) };
  const model = { installed: true, legacy: false, model: "lightsper", version: "v1", sizeBytes: 670_000_000, installing: false, progress: null, error: null };
  const devices = [
    { id: "d1", name: "Micrófono (USB Audio)", isDefault: true },
    { id: "d2", name: "Auriculares con un nombre de dispositivo larguísimo (Hands-Free AG Audio)", isDefault: false },
  ];
  const screen = { x: 0, y: 0, w: 1920, h: 1080 };

  const app: Fixtures<typeof api.app> = {
    info: { name: "Lightsper", version, platform: "windows", debug: true, buildDate: "2026-01-01", windowsBuild: "Windows 11 (10.0.26300)" },
    status: { dictation: "idle", video: false, replay: false, label: "ready" },
    takePendingWhatsNew: null,
    logs: [
      { ts: ago(2 * MIN), level: "INFO", target: "core", message: "started" },
      { ts: ago(MIN), level: "WARN", target: "net", message: "slow answer (2140 ms)" },
    ],
    monitors: [{ id: "m1", name: "Monitor de prueba", rect: screen, work: { ...screen, h: 1032 }, scale: 1, primary: true, index: 0 }],
    audioInputs: devices,
    audioOutputs: devices,
    dataDirs: { data: "C:\\Demo", videos: "C:\\Demo\\Videos", pictures: "C:\\Demo\\Imágenes", sessions: "C:\\Demo\\sesiones", logs: "C:\\Demo\\logs" },
  };

  const settingsRpc: Fixtures<Omit<typeof api.settingsApi, "exportTo" | "importFrom">> & { import: Fixture<Settings> } = {
    get: () => settings.get(),
    update: (patch) => settings.set(merge(settings.get(), patch)),
    defaults: defaultSettings,
    reset: () => settings.set(defaultSettings),
    import: () => settings.get(),
  };

  const secrets: Fixtures<typeof api.secrets> = {
    groqStatus: { present: !empty, masked: empty ? null : "gsk_…demo" },
    setGroqKey: { ok: true, code: null, message: null },
    validateGroqKey: { ok: true, code: null, message: null },
  };

  const hotkeys: Fixtures<typeof api.hotkeys> & { paused: boolean } = {
    validate: (a) => ({ ok: true, accel: a.accel, error: null }),
    set: (a) => ({ ok: true, accel: a.accel, error: null }),
    resume: [],
    status: { suspended: false, paused: false, registered: 5, failed: [] },
    paused: false,
  };

  const media: Fixtures<typeof api.media> = {
    list: empty
      ? []
      : [
          { id: "i1", kind: "image", path: "C:\\Demo\\captura.png", thumb: "http://ct.localhost/media/i1", createdAt: ago(3 * MIN), width: 1280, height: 720, durationMs: 0, transcript: null, hasAudio: false, missing: false },
          { id: "v1", kind: "video", path: "C:\\Demo\\video.mp4", thumb: "http://ct.localhost/media/v1", createdAt: ago(2 * HOUR), width: 1920, height: 1080, durationMs: 83_000, transcript: longText, hasAudio: true, missing: false },
        ],
  };

  const updates: Fixtures<typeof api.updates> = { state: update, check: update };

  const capture: Fixtures<typeof api.capture> & Fixtures<typeof captureApi> = {
    current: scene === "capture-video" ? begin("video") : begin("image"),
    output: { status: "done" },
    outputPixels: { status: "done" },
    ocr: { status: "done" },
  };

  // The dictation windows narrow some shared answers, so theirs are typed apart.
  const dictationShared: Omit<Fixtures<typeof api.dictation>, "recorderStop" | "retry" | "transcribeFile"> = {
    state: idleDictation,
    recentFiles: transcripts.filter((t) => t.sourceName),
    pendingList: empty ? [] : pendingAudio,
    history: ({ query }: { query: string }) => {
      const items = empty ? [] : transcripts.filter((t) => t.text.toLowerCase().includes((query ?? "").toLowerCase()));
      return { items, total: items.length };
    },
    dictList: empty ? [] : rules,
    dictAdd: ({ from, to }: { from: string; to: string }) => ({ id: `r${from}`, from, to, enabled: true }),
    learnSuggestions: { corrections: [{ from: "sprin", to: "sprint", seen: 4 }], words: [{ word: "Tauri", seen: 9 }] },
    localModelStatus: model,
  };
  const dictationOwn: Fixtures<typeof dictInternal> = {
    recorderStatus: { state: idleDictation, active: false },
    recorderTab: null,
    recorderStop: { sessionId: "s1", text: longText, historyId: "t1" },
    retry: { text: longText, historyId: "t1" },
    transcribeFile: { text: longText, historyId: "t1", durationMs: 14_200, name: "audio.m4a" } as { text: string; historyId: string },
  };

  const recording: Fixtures<typeof api.recording> & Fixtures<typeof recInternal> = {
    state: idleRecording,
    pendingList: empty ? [] : [{ id: "pv1", createdAt: ago(HOUR), segments: 3, sizeBytes: 48_000_000 }],
    recover: { path: "C:\\Demo\\recuperado.mp4" },
    trim: { path: "C:\\Demo\\recorte.mp4" },
    gifCopy: { path: "C:\\Demo\\recorte.gif" },
    probe: { durationMs: 3000, width: 320, height: 180, hasAudio: false },
    replayState: { running: false, bufferedSecs: 0, error: null },
    toolStatus: { ready: true, downloading: false, progress: null, error: null, encoder: "h264_nvenc" },
    frameInfo: () => ({
      visible: true,
      rect: { x: 100, y: 90, w: 520, h: 280 },
      monitor: { x: 0, y: 0, w: 720, h: 440 },
      scale: 1,
      fullScreen: false,
      drawMode: false,
    }),
    micLevel: () => 0.35 + Math.random() * 0.3,
  };

  const clipboard: Fixtures<typeof api.clipboard> & Fixtures<typeof clipInternal> = {
    pruneCount: 0,
    list: ({ filter, query }: { filter: string; query: string }) => {
      const q = (query ?? "").toLowerCase();
      const items = empty ? [] : clips.filter((c) => (filter === "all" || c.kind === filter) && (c.text ?? "").toLowerCase().includes(q));
      return { items, total: items.length };
    },
    get: ({ id }: { id: string }) => clips.find((c) => c.id === id) ?? clips[0],
    clearAll: 0,
    stats: { count: empty ? 0 : clips.length, pinned: 1, sizeBytes: 2_400_000 },
    shelfList: empty ? [] : shelf,
  };

  return { app, settings: settingsRpc, secrets, hotkeys, media, updates, capture, dictation: { ...dictationShared, ...dictationOwn }, recording, clipboard };
}

/** Deep merge for `settings.update` patches; arrays and null replace. */
export function merge<T>(base: T, patch: unknown): T {
  if (!patch || typeof patch !== "object" || Array.isArray(patch)) return patch as T;
  const out: Record<string, unknown> = { ...(base as Record<string, unknown>) };
  for (const [k, v] of Object.entries(patch)) {
    const isObject = v !== null && typeof v === "object" && !Array.isArray(v);
    out[k] = isObject ? merge(out[k] ?? {}, v) : v;
  }
  return out as T;
}
