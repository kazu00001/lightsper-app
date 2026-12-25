// Recorder window: the live timer and its tags, the file tab copy, retries, and
// tabs that keep their work while another one shows.

import { act, Profiler } from "react";
import { createRoot, type Root } from "react-dom/client";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import type { DictationState } from "../shared/types";

const status = vi.hoisted(() => ({ state: null as DictationState | null }));
const drop = vi.hoisted(() => ({ handler: null as ((e: { payload: unknown }) => void) | null }));
const pending = vi.hoisted(() => ({ list: [] as { sessionId: string; createdAt: number; durationMs: number; error: string | null }[], deleted: [] as string[], failDelete: false, calls: [] as string[] }));
// A test's own answers per RPC method, every call with its arguments, and the
// event handlers, so a test can emit what Rust would.
const rpc = vi.hoisted(() => ({
  replies: {} as Record<string, (args: unknown) => Promise<unknown>>,
  log: [] as { method: string; args: unknown }[],
  handlers: new Map<string, (payload: unknown) => void>(),
}));

vi.mock("../shared/rpc", () => ({
  RpcError: class extends Error {
    code: string;
    constructor(e: { code: string; message: string }) {
      super(e.message);
      this.code = e.code;
    }
  },
  call: vi.fn((module: string, method: string, args?: unknown) => {
    pending.calls.push(`${module}.${method}`);
    rpc.log.push({ method, args });
    const reply = rpc.replies[method];
    if (reply) return reply(args);
    if (method === "recorderStatus") return Promise.resolve({ active: !!status.state, state: status.state });
    if (method === "recorderTab") return Promise.resolve(null);
    if (method === "pendingList") return Promise.resolve(pending.list);
    if (method === "deletePending") {
      if (pending.failDelete) return Promise.reject(new Error("locked"));
      pending.deleted.push((args as { sessionId: string }).sessionId);
      return Promise.resolve(true);
    }
    return Promise.resolve(true);
  }),
  on: (event: string, cb: (payload: unknown) => void) => {
    rpc.handlers.set(event, cb);
    return () => {
      if (rpc.handlers.get(event) === cb) rpc.handlers.delete(event);
    };
  },
}));
vi.mock("../shared/bootstrap", () => ({
  useSettings: () => [{ sounds: { enabled: false, pair: "a", volume: 0 } }, vi.fn()],
}));
vi.mock("../shared/sounds", () => ({ warmUpSounds: () => {}, playSound: () => {}, keepSoundsAwake: () => {} }));
vi.mock("@tauri-apps/api/webview", () => ({
  getCurrentWebview: () => ({
    onDragDropEvent: (cb: (e: { payload: unknown }) => void) => {
      drop.handler = cb;
      // Unlistening takes the handler away, as the webview does.
      return Promise.resolve(() => {
        if (drop.handler === cb) drop.handler = null;
      });
    },
  }),
}));
vi.mock("@tauri-apps/api/window", () => ({ getCurrentWindow: () => ({ minimize: vi.fn(), close: vi.fn() }) }));
vi.mock("@tauri-apps/plugin-dialog", () => ({ open: vi.fn() }));

let root: Root;
let host: HTMLDivElement;

beforeEach(() => {
  (globalThis as unknown as { IS_REACT_ACT_ENVIRONMENT: boolean }).IS_REACT_ACT_ENVIRONMENT = true;
  status.state = null;
  pending.list = [];
  pending.deleted = [];
  pending.failDelete = false;
  pending.calls = [];
  drop.handler = null;
  rpc.replies = {};
  rpc.log = [];
  rpc.handlers.clear();
  host = document.createElement("div");
  document.body.appendChild(host);
  root = createRoot(host);
});

afterEach(() => {
  act(() => root.unmount());
  host.remove();
});

async function render() {
  const { App } = await import("./App");
  await act(async () => root.render(<App />));
}

const state = (over: Partial<DictationState>): DictationState => ({ phase: "idle", elapsedMs: 0, muted: false, text: null, error: null, sessionId: null, ...over });

/** What Rust sends the recorder window when its session changes. */
async function emitState(s: DictationState) {
  await act(async () => rpc.handlers.get("dictation:recorder-state")?.(s));
}

async function openTab(label: string) {
  const tab = [...host.querySelectorAll<HTMLButtonElement>('[role="tab"]')].find((t) => t.textContent === label)!;
  await act(async () => tab.click());
}

/** The panel on screen (the other tabs may stay mounted, hidden). */
const shown = () => host.querySelector<HTMLElement>(".rec-body > :not([hidden])")!;

const buttonIn = (el: ParentNode, label: string) => [...el.querySelectorAll<HTMLButtonElement>("button")].find((b) => b.textContent === label);

const argsOf = (method: string) => rpc.log.filter((c) => c.method === method).map((c) => c.args);

async function rpcError(code: string, message: string) {
  const { RpcError } = await import("../shared/rpc");
  return new RpcError({ code, message });
}

function deferred<T>() {
  let resolve!: (value: T) => void;
  const promise = new Promise<T>((r) => (resolve = r));
  return { promise, resolve };
}

describe("Recorder live timer", () => {
  it("shows every digit in a fixed-width cell, inside one flex item", async () => {
    status.state = { phase: "paused", elapsedMs: 5_000, muted: false, text: null, error: null, sessionId: null };
    await render();
    const time = host.querySelector(".rec-live__time")!;
    const clock = time.querySelector(":scope > .rec-live__clock")!;
    expect(clock.textContent).toBe("0:05");
    expect(clock.querySelectorAll(".ct-dg")).toHaveLength(3);
    expect(time.querySelectorAll(":scope > .ct-dg")).toHaveLength(0);
  });
});

describe("Recorder live tags", () => {
  const tags = () => [...host.querySelectorAll<HTMLElement>(".rec-live__time .rec-tag")];
  /** The tags a screen reader reads out: the ones not hidden from it. */
  const heardTags = () => tags().filter((t) => !t.closest('[aria-hidden="true"]')).map((t) => t.textContent);

  it("reads out the pause and mute tags only while each one is on", async () => {
    status.state = state({ phase: "recording", elapsedMs: 5_000, sessionId: "s" });
    await render();
    expect(tags()).toHaveLength(2);
    expect(heardTags()).toEqual([]);
    await emitState(state({ phase: "recording", elapsedMs: 5_000, muted: true, sessionId: "s" }));
    expect(heardTags()).toEqual(["Silenciado"]);
    await emitState(state({ phase: "paused", elapsedMs: 5_000, muted: true, sessionId: "s" }));
    expect(heardTags()).toEqual(["En pausa", "Silenciado"]);
    await emitState(state({ phase: "paused", elapsedMs: 5_000, sessionId: "s" }));
    expect(heardTags()).toEqual(["En pausa"]);
  });
});

describe("Recorder state cues", () => {
  const cue = () => host.querySelector('[role="tab"] [role="img"]');
  const icon = () => host.querySelector(".rec-live__icon svg")!.getAttribute("class")!;

  it("tells recording from paused by shape and name, not only by colour", async () => {
    status.state = state({ phase: "recording", sessionId: "s" });
    await render();
    expect(cue()!.getAttribute("aria-label")).toBe("Grabando");
    expect(cue()!.getAttribute("data-paused")).toBe("false");
    expect(icon()).toContain("lucide-mic");
    await emitState(state({ phase: "paused", sessionId: "s" }));
    expect(cue()!.getAttribute("aria-label")).toBe("En pausa");
    expect(cue()!.getAttribute("data-paused")).toBe("true");
    expect(icon()).toContain("lucide-pause");
    await emitState(state({ phase: "idle" }));
    expect(cue()).toBeNull();
  });
});

describe("Recorder level meter", () => {
  const lvl = () => Number(host.querySelector<HTMLElement>(".rec-meter i")!.style.getPropertyValue("--lvl") || 0);
  const hear = (v: number) => act(async () => rpc.handlers.get("dictation:recorder-level")!(v));
  const wait = (ms: number) => act(async () => void vi.advanceTimersByTime(ms));
  let commits = 0;

  beforeEach(() => vi.useFakeTimers({ toFake: ["setTimeout", "clearTimeout", "performance"] }));
  afterEach(() => vi.useRealTimers());

  async function record() {
    status.state = state({ phase: "recording", sessionId: "s" });
    const { App } = await import("./App");
    await act(async () =>
      root.render(
        <Profiler id="app" onRender={() => commits++}>
          <App />
        </Profiler>,
      ),
    );
  }

  it("rises fast, falls slowly, and draws without rendering the tab", async () => {
    await record();
    const rendered = commits;
    await wait(50);
    await hear(1);
    const first = lvl();
    expect(first).toBeGreaterThan(0);
    expect(first).toBeLessThan(1);
    // No new reading for a steady voice: the meter still gets there.
    await wait(1000);
    expect(lvl()).toBeGreaterThan(0.98);
    await hear(0);
    await wait(100);
    expect(lvl()).toBeGreaterThan(0.5);
    await wait(5000);
    expect(lvl()).toBeLessThan(0.01);
    expect(commits).toBe(rendered);
  });

  it("eases to rest while muted or paused", async () => {
    await record();
    await hear(1);
    await wait(2000);
    await emitState(state({ phase: "recording", muted: true, sessionId: "s" }));
    expect(lvl()).toBeGreaterThan(0.5);
    await wait(5000);
    expect(lvl()).toBeLessThan(0.01);
    await emitState(state({ phase: "recording", sessionId: "s" }));
    await wait(2000);
    expect(lvl()).toBeGreaterThan(0.98);
    await emitState(state({ phase: "paused", sessionId: "s" }));
    await wait(5000);
    expect(lvl()).toBeLessThan(0.01);
  });
});

describe("Recorder notices", () => {
  it("announces the transcription and the audio kept without one", async () => {
    status.state = state({ phase: "transcribing", sessionId: "s" });
    await render();
    expect(shown().querySelector('[role="status"]')?.textContent).toBe("Transcribiendo…");
    await emitState(state({ phase: "recording", sessionId: "s" }));
    rpc.replies.recorderStop = () => Promise.resolve({ sessionId: "s", text: null, historyId: null });
    await act(async () => host.querySelector<HTMLButtonElement>(".rec-live__actions .ct-split__main")!.click());
    await emitState(state({ phase: "idle" }));
    expect(shown().querySelector('.rec-notice[role="status"]')?.textContent).toBe("Audio guardado en Pendientes, sin transcribir.");
  });

  it("announces the error of a pending audio", async () => {
    pending.list = [{ sessionId: "a", createdAt: Date.now(), durationMs: 4_000, error: null }];
    const offline = await rpcError("offline", "Sin conexión.");
    rpc.replies.retry = () => Promise.reject(offline);
    await render();
    await openTab("Pendientes");
    await act(async () => buttonIn(shown(), "Transcribir")!.click());
    expect(shown().querySelector('.rec-item [role="alert"]')?.textContent).toBe("Sin conexión.");
  });
});

describe("Recorder pending list that cannot be read", () => {
  const alert = () => shown().querySelector('.rec-notice--error[role="alert"]');

  it("says so instead of an empty list, and reads it again", async () => {
    rpc.replies.pendingList = () => Promise.reject(new Error("denied"));
    await render();
    await openTab("Pendientes");
    expect(alert()!.textContent).toBe("No se pudieron leer los audios pendientes.Reintentar");
    expect(shown().querySelector(".rec-empty")).toBeNull();
    rpc.replies.pendingList = () => Promise.resolve([]);
    await act(async () => buttonIn(alert()!, "Reintentar")!.click());
    expect(alert()).toBeNull();
    expect(shown().querySelector(".rec-empty p")?.textContent).toBe("No hay audios pendientes.");
  });

  it("keeps the list on screen when a refresh fails", async () => {
    pending.list = [{ sessionId: "a", createdAt: Date.now(), durationMs: 4_000, error: null }];
    await render();
    await openTab("Pendientes");
    rpc.replies.pendingList = () => Promise.reject(new Error("denied"));
    await openTab("Grabar");
    await openTab("Pendientes");
    expect(shown().querySelectorAll(".rec-item")).toHaveLength(1);
    expect(alert()).not.toBeNull();
  });
});

describe("Recorder file tab", () => {
  const openFileTab = async () => {
    await render();
    const tab = [...host.querySelectorAll<HTMLButtonElement>('[role="tab"]')].find((t) => t.textContent === "Transcribir archivo")!;
    await act(async () => tab.click());
  };

  it("invites an audio or a video", async () => {
    await openFileTab();
    const zone = host.querySelector(".rec-drop")!;
    expect(zone.querySelector("p")!.textContent).toBe("Arrastrá un audio o un video acá, o elegí uno");
    expect(zone.querySelector(".rec-hint")!.textContent).toBe("mp3, wav, m4a, mp4, mov y otros");
  });

  it("names audio and video formats when a file is not supported", async () => {
    await openFileTab();
    await act(async () => drop.handler!({ payload: { type: "drop", paths: ["C:\\notas.txt"] } }));
    expect(host.querySelector('[role="alert"]')!.textContent).toBe(
      "Ese archivo no es un audio o video compatible. Probá con mp3, wav, m4a, mp4 o mov.",
    );
  });

  it("stays dark for a second file while one transcribes, and says to wait when it is dropped", async () => {
    const file = deferred<{ text: string; historyId: string }>();
    rpc.replies.transcribeFile = () => file.promise;
    await openFileTab();
    await act(async () => drop.handler!({ payload: { type: "drop", paths: ["C:\\voz.wav"] } }));
    await act(async () => drop.handler!({ payload: { type: "over", position: { x: 10, y: 10 } } }));
    expect(host.querySelector(".rec-drop")!.classList.contains("is-hover")).toBe(false);
    await act(async () => drop.handler!({ payload: { type: "drop", paths: ["C:\\otro.wav"] } }));
    expect(host.querySelector('.rec-file .rec-notice[role="status"]')?.textContent).toBe("Esperá a que termine este archivo y soltá el próximo.");
    expect(argsOf("transcribeFile")).toEqual([{ path: "C:\\voz.wav" }]);
    await act(async () => file.resolve({ text: "hola", historyId: "h" }));
    expect(host.querySelector('.rec-file .rec-notice[role="status"]')).toBeNull();
    expect(host.querySelector<HTMLTextAreaElement>(".rec-file textarea")!.value).toBe("hola");
  });
});

describe("Recorder retry", () => {
  const stopKey = () => host.querySelector<HTMLButtonElement>(".rec-live__actions .ct-split__main")!;

  /** Records and transcribes session "a" in the window, then starts "b". */
  async function recordAThenStartB() {
    await render();
    await act(async () => host.querySelector<HTMLButtonElement>(".rec-big")!.click());
    await emitState(state({ phase: "recording", sessionId: "a" }));
    rpc.replies.recorderStop = () => Promise.resolve({ sessionId: "a", text: "uno", historyId: "a" });
    await act(async () => stopKey().click());
    await emitState(state({ phase: "done", sessionId: "a", text: "uno" }));
    await act(async () => buttonIn(shown(), "Nueva grabación")!.click());
    await emitState(state({ phase: "recording", sessionId: "b" }));
  }

  it("transcribes again the recording that failed, not the one before it", async () => {
    await recordAThenStartB();
    const offline = await rpcError("offline", "Sin conexión.");
    rpc.replies.recorderStop = () => Promise.reject(offline);
    await act(async () => stopKey().click());
    await emitState(state({ phase: "error", sessionId: "b", error: { code: "offline", message: "Sin conexión." } }));
    rpc.replies.retry = () => Promise.resolve({ text: "dos", historyId: "b" });
    await act(async () => buttonIn(shown().querySelector(".rec-notice--error")!, "Reintentar")!.click());
    expect(argsOf("retry")).toEqual([{ sessionId: "b" }]);
    expect(shown().querySelector("textarea")!.value).toBe("dos");
  });

  it("transcribes again a recording that stopped by itself, not the one before it", async () => {
    await recordAThenStartB();
    // The microphone was unplugged: the session stops and transcribes alone.
    await emitState(state({ phase: "transcribing", sessionId: "b" }));
    await emitState(state({ phase: "done", sessionId: "b", text: "dos" }));
    expect(shown().querySelector("textarea")!.value).toBe("dos");
    rpc.replies.retry = () => Promise.resolve({ text: "dos otra vez", historyId: "b" });
    await act(async () => buttonIn(shown().querySelector(".rec-result")!, "Reintentar")!.click());
    expect(argsOf("retry")).toEqual([{ sessionId: "b" }]);
  });

  it("offers no retry when a new recording could not start", async () => {
    status.state = state({ phase: "done", sessionId: "a", text: "uno" });
    const busy = await rpcError("busy_recording", "Ya hay una grabación en curso.");
    rpc.replies.recorderStart = () => Promise.reject(busy);
    await render();
    await act(async () => buttonIn(shown(), "Nueva grabación")!.click());
    const notice = shown().querySelector(".rec-notice--error")!;
    expect(buttonIn(notice, "Reintentar")).toBeUndefined();
    expect(notice.textContent).toBe("Ya hay una grabación en curso.");
  });

  it("offers no retry when the microphone could not be used", async () => {
    const mic = "No se pudo usar el micrófono. Conectá uno o elegí otro en Configuración › Transcripción.";
    status.state = state({ phase: "error", sessionId: "m", error: { code: "mic_unavailable", message: mic } });
    await render();
    const notice = shown().querySelector(".rec-notice--error")!;
    expect(buttonIn(notice, "Reintentar")).toBeUndefined();
    expect(notice.textContent).toBe(mic);
  });

  it("drops the old error once the retried transcript shows", async () => {
    status.state = state({ phase: "error", sessionId: "s", error: { code: "offline", message: "Sin conexión." } });
    rpc.replies.retry = () => Promise.resolve({ text: "hola", historyId: "s" });
    await render();
    await act(async () => buttonIn(shown().querySelector(".rec-notice--error")!, "Reintentar")!.click());
    expect(argsOf("retry")).toEqual([{ sessionId: "s" }]);
    expect(shown().querySelector("textarea")!.value).toBe("hola");
    expect(shown().querySelector(".rec-notice--error")).toBeNull();
  });

  it("does not flash the old error while a new recording starts", async () => {
    status.state = state({ phase: "error", sessionId: "s", error: { code: "offline", message: "Sin conexión." } });
    rpc.replies.retry = () => Promise.resolve({ text: "hola", historyId: "s" });
    const starting = deferred<boolean>();
    rpc.replies.recorderStart = () => starting.promise;
    await render();
    await act(async () => buttonIn(shown().querySelector(".rec-notice--error")!, "Reintentar")!.click());
    await act(async () => buttonIn(shown(), "Nueva grabación")!.click());
    expect(shown().querySelector(".rec-notice--error")).toBeNull();
    await emitState(state({ phase: "recording", sessionId: "t" }));
    await act(async () => starting.resolve(true));
    expect(shown().querySelector(".rec-live")).not.toBeNull();
  });
});

describe("Recorder tabs", () => {
  it("keeps a file transcribing while another tab shows", async () => {
    const file = deferred<{ text: string; historyId: string }>();
    rpc.replies.transcribeFile = () => file.promise;
    await render();
    await openTab("Transcribir archivo");
    await act(async () => drop.handler!({ payload: { type: "drop", paths: ["C:\\voz.wav"] } }));
    await openTab("Grabar");
    await openTab("Transcribir archivo");
    expect(shown().querySelector(".rec-drop p")!.textContent).toBe("Transcribiendo voz.wav…");
    await act(async () => drop.handler!({ payload: { type: "drop", paths: ["C:\\otro.wav"] } }));
    expect(argsOf("transcribeFile")).toEqual([{ path: "C:\\voz.wav" }]);
    await act(async () => file.resolve({ text: "hola", historyId: "h" }));
    expect(shown().querySelector("textarea")!.value).toBe("hola");
  });

  it("takes dropped files only while the file tab shows", async () => {
    await render();
    await openTab("Transcribir archivo");
    await act(async () => drop.handler!({ payload: { type: "enter", paths: ["C:\\voz.wav"], position: { x: 10, y: 10 } } }));
    expect(shown().querySelector(".rec-drop")!.classList.contains("is-hover")).toBe(true);
    await openTab("Grabar");
    // Dropped on another tab, a file goes nowhere.
    await act(async () => drop.handler?.({ payload: { type: "drop", paths: ["C:\\voz.wav"] } }));
    expect(argsOf("transcribeFile")).toEqual([]);
    await openTab("Transcribir archivo");
    expect(shown().querySelector(".rec-drop")!.classList.contains("is-hover")).toBe(false);
  });

  it("keeps a retried transcript on the record tab while another tab shows", async () => {
    status.state = state({ phase: "error", sessionId: "s", error: { code: "offline", message: "Sin conexión." } });
    rpc.replies.retry = () => Promise.resolve({ text: "hola", historyId: "s" });
    await render();
    await act(async () => buttonIn(shown().querySelector(".rec-notice--error")!, "Reintentar")!.click());
    await openTab("Pendientes");
    await openTab("Grabar");
    expect(shown().querySelector("textarea")?.value).toBe("hola");
  });
});

describe("Recorder pending transcription", () => {
  it("marks a transcribed audio as done and leaves out its Transcribir key", async () => {
    pending.list = [{ sessionId: "a", createdAt: Date.now(), durationMs: 42_000, error: "Sin conexión." }];
    rpc.replies.retry = () => Promise.resolve({ text: "hola", historyId: "a" });
    await render();
    await openTab("Pendientes");
    const row = () => shown().querySelector(".rec-item")!;
    await act(async () => buttonIn(row(), "Transcribir")!.click());
    expect(row().querySelector(".rec-item__info span")!.textContent).toBe("0:42 · Transcripto");
    expect(buttonIn(row(), "Transcribir")).toBeUndefined();
    expect(buttonIn(row(), "Eliminar")).toBeDefined();
    expect(row().querySelector("textarea")!.value).toBe("hola");
  });

  it("lets a transcribed audio leave at the next visit, and offers it again if it comes back", async () => {
    pending.list = [{ sessionId: "a", createdAt: Date.now(), durationMs: 42_000, error: null }];
    rpc.replies.retry = () => Promise.resolve({ text: "hola", historyId: "a" });
    await render();
    await openTab("Pendientes");
    await act(async () => buttonIn(shown().querySelector(".rec-item")!, "Transcribir")!.click());
    // Transcribed, it is no longer pending: the next visit lists nothing.
    pending.list = [];
    await openTab("Grabar");
    await openTab("Pendientes");
    expect(shown().querySelector(".rec-empty p")?.textContent).toBe("No hay audios pendientes.");
    // Retried elsewhere and failed: it is pending again.
    pending.list = [{ sessionId: "a", createdAt: Date.now(), durationMs: 42_000, error: "Sin conexión." }];
    await openTab("Grabar");
    await openTab("Pendientes");
    const row = shown().querySelector(".rec-item")!;
    expect(row.querySelector(".rec-item__info span")!.textContent).toBe("0:42 · Sin conexión.");
    expect(buttonIn(row, "Transcribir")).toBeDefined();
  });

  it("says the list is empty once the last audio, transcribed, is deleted", async () => {
    pending.list = [{ sessionId: "a", createdAt: Date.now(), durationMs: 42_000, error: null }];
    rpc.replies.retry = () => Promise.resolve({ text: "hola", historyId: "a" });
    await render();
    await openTab("Pendientes");
    const row = () => shown().querySelector(".rec-item")!;
    await act(async () => buttonIn(row(), "Transcribir")!.click());
    vi.useFakeTimers();
    try {
      const del = () => [...row().querySelectorAll<HTMLButtonElement>("button")].find((b) => b.textContent === "Eliminar" || b.textContent === "¿Seguro?")!;
      await act(async () => del().click());
      await act(async () => del().click());
      await act(async () => void vi.advanceTimersByTime(130));
    } finally {
      vi.useRealTimers();
    }
    expect(shown().querySelector(".rec-empty p")?.textContent).toBe("No hay audios pendientes.");
  });
});

describe("Recorder pending tab", () => {
  it("fades a deleted audio out before it leaves the list", async () => {
    pending.list = [
      { sessionId: "a", createdAt: Date.now(), durationMs: 4_000, error: null },
      { sessionId: "b", createdAt: Date.now(), durationMs: 9_000, error: null },
    ];
    await render();
    const tab = [...host.querySelectorAll<HTMLButtonElement>('[role="tab"]')].find((t) => t.textContent === "Pendientes")!;
    await act(async () => tab.click());
    expect(host.querySelectorAll(".rec-item")).toHaveLength(2);
    vi.useFakeTimers();
    try {
      const del = () => [...host.querySelectorAll<HTMLButtonElement>(".rec-item button")].find((b) => b.textContent === "Eliminar" || b.textContent === "¿Seguro?")!;
      await act(async () => del().click());
      await act(async () => del().click());
      expect(pending.deleted).toEqual(["a"]);
      const items = host.querySelectorAll(".rec-item");
      expect(items).toHaveLength(2);
      expect(items[0].classList.contains("is-leaving")).toBe(true);
      await act(async () => void vi.advanceTimersByTime(130));
      expect([...host.querySelectorAll(".rec-item")].map((i) => i.classList.contains("is-leaving"))).toEqual([false]);
    } finally {
      vi.useRealTimers();
    }
  });
});

describe("Recorder discard", () => {
  it("asks once more before throwing a recording away", async () => {
    status.state = { phase: "recording", elapsedMs: 42_000, muted: false, text: null, error: null, sessionId: "s" };
    await render();
    const discard = () => [...host.querySelectorAll<HTMLButtonElement>(".rec-live__actions button")].at(-1)!;
    expect(discard().textContent).toBe("Descartar");
    await act(async () => discard().click());
    expect(pending.calls).not.toContain("dictation.cancel");
    expect(discard().textContent).toBe("Sí, descartar");
    await act(async () => discard().click());
    expect(pending.calls).toContain("dictation.cancel");
  });
});

describe("Recorder stop key", () => {
  const stops = async () => {
    const { call } = await import("../shared/rpc");
    return vi
      .mocked(call)
      .mock.calls.filter(([, method]) => method === "recorderStop")
      .map(([, , args]) => (args as { transcribe: boolean }).transcribe);
  };

  it("stops and transcribes from the key itself", async () => {
    status.state = { phase: "recording", elapsedMs: 42_000, muted: false, text: null, error: null, sessionId: "s" };
    await render();
    const main = host.querySelector<HTMLButtonElement>(".rec-live__actions .ct-split__main")!;
    expect(main.textContent).toBe("Detener y transcribir");
    const before = (await stops()).length;
    await act(async () => main.click());
    expect((await stops()).slice(before)).toEqual([true]);
  });

  it("keeps the audio without transcribing from behind its arrow", async () => {
    status.state = { phase: "recording", elapsedMs: 42_000, muted: false, text: null, error: null, sessionId: "s" };
    await render();
    const arrow = host.querySelector<HTMLButtonElement>(".rec-live__actions .ct-split__more")!;
    expect(arrow.getAttribute("aria-label")).toBe("Más formas de detener");
    await act(async () => arrow.click());
    const items = [...host.querySelectorAll<HTMLButtonElement>('[role="menuitem"]')];
    expect(items.map((i) => i.textContent)).toEqual(["Detener y transcribir", "Guardar sin transcribir"]);
    const before = (await stops()).length;
    await act(async () => items[1].click());
    expect((await stops()).slice(before)).toEqual([false]);
  });
});

describe("Recorder pending delete failure", () => {
  it("keeps the audio and says so when it could not be deleted", async () => {
    pending.list = [{ sessionId: "a", createdAt: Date.now(), durationMs: 4_000, error: null }];
    pending.failDelete = true;
    await render();
    const tab = [...host.querySelectorAll<HTMLButtonElement>('[role="tab"]')].find((t) => t.textContent === "Pendientes")!;
    await act(async () => tab.click());
    const del = () => [...host.querySelectorAll<HTMLButtonElement>(".rec-item button")].find((b) => b.textContent === "Eliminar" || b.textContent === "¿Seguro?")!;
    await act(async () => del().click());
    await act(async () => del().click());
    await act(async () => new Promise((r) => setTimeout(r, 200)));
    const items = host.querySelectorAll(".rec-item");
    expect(items).toHaveLength(1);
    expect(items[0].classList.contains("is-leaving")).toBe(false);
    expect(items[0].querySelector(".rec-notice--error")!.textContent).toBe("No se pudo eliminar este audio. Probá de nuevo.");
  });
});
