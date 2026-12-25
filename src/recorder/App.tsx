// Recorder window (S6 "Ventana de grabadora completa" + "Transcribir archivo").
// Records without pasting: stop and transcribe, or keep the audio without
// transcribing; edit, copy and retry; pending audios and their folder.

import { getCurrentWebview } from "@tauri-apps/api/webview";
import { getCurrentWindow } from "@tauri-apps/api/window";
import { open as openDialog } from "@tauri-apps/plugin-dialog";
import { Copy, FileAudio, FolderOpen, History, Mic, MicOff, Pause, Play, RotateCcw, Save, Square, Trash2, Upload, X } from "lucide-react";
import { memo, useCallback, useEffect, useMemo, useRef, useState } from "react";
import { app, dictation } from "../shared/api";
import { orTell } from "../shared/tell";
import { useSettings } from "../shared/bootstrap";
import { on, RpcError } from "../shared/rpc";
import { keepSoundsAwake, playSound, warmUpSounds } from "../shared/sounds";
import type { DictationPhase, DictationState, PendingAudio } from "../shared/types";
import { Button, ConfirmButton, formatDuration, formatWhen, IconButton, SaveIndicator, Spinner, SplitButton, type SaveState } from "../shared/ui";
import { dictInternal, EV, type RecorderTab } from "../dictation/api";
import { Envelope } from "../dictation/flow";
import { Digits } from "../recbar/Digits";
import { useKeyThumb } from "../recbar/thumb";
import { elapsedNow, soundFor } from "../dictation/logic";
import { canSave, fileName, isMediaPath, LEAVE_MS, MEDIA_EXTS } from "./logic";
import "./recorder.css";

const IDLE: DictationState = { phase: "idle", elapsedMs: 0, muted: false, text: null, error: null, sessionId: null };

function message(e: unknown): string {
  return e instanceof RpcError ? e.message : "Algo salió mal. Probá de nuevo.";
}

function useNow(active: boolean): number {
  const [now, setNow] = useState(() => Date.now());
  useEffect(() => {
    if (!active) return;
    setNow(Date.now());
    const t = window.setInterval(() => setNow(Date.now()), 250);
    return () => window.clearInterval(t);
  }, [active]);
  return now;
}

// ------------------------------------------------------------- editor ----

interface Result {
  text: string;
  historyId: string | null;
  sessionId: string | null;
}

function ResultEditor({ result, onRetry, retrying }: { result: Result; onRetry?: () => void; retrying?: boolean }) {
  const [text, setText] = useState(result.text);
  const [saved, setSaved] = useState(result.text);
  const [save, setSave] = useState<SaveState>("idle");
  useEffect(() => {
    setText(result.text);
    setSaved(result.text);
    setSave("idle");
  }, [result]);

  const doSave = async () => {
    if (!result.historyId) return;
    setSave("saving");
    try {
      await dictation.historyUpdate(result.historyId, text);
      setSaved(text);
      setSave("saved");
    } catch {
      setSave("error");
    }
  };

  return (
    <div className="rec-result">
      <textarea
        className="rec-result__text"
        value={text}
        onChange={(e) => {
          setText(e.target.value);
          setSave("idle");
        }}
        spellCheck
        aria-label="Transcripción"
      />
      <div className="rec-result__bar">
        <Button variant="primary" icon={<Copy size={15} />} onClick={() => orTell(dictation.copyText(text), "No se pudo copiar el texto.")} disabled={!text.trim()}>
          Copiar
        </Button>
        {result.historyId && (
          <Button variant="leak" icon={<Save size={15} />} onClick={() => void doSave()} disabled={!canSave(saved, text)}>
            Guardar cambios
          </Button>
        )}
        {onRetry && (
          <Button variant="ghost" icon={<RotateCcw size={15} />} onClick={onRetry} loading={retrying}>
            Reintentar
          </Button>
        )}
        <span className="rec-grow" />
        <SaveIndicator state={save} />
      </div>
    </div>
  );
}

// -------------------------------------------------------- level meter ----

/** The voice as the island and folders draw it (rises in ~45 ms, falls over
 *  ~500 ms), written straight to the bar: 20 readings a second must not
 *  render the whole tab. */
function LevelMeter({ quiet }: { quiet: boolean }) {
  const bar = useRef<HTMLElement>(null);
  const resting = useRef(quiet);
  resting.current = quiet;
  const ease = useRef(() => {});
  useEffect(() => {
    const env = new Envelope();
    let voice = 0;
    let at = performance.now();
    let timer = 0;
    // Rust sends nothing while the level holds still, so it keeps stepping
    // until it gets there.
    const step = () => {
      window.clearTimeout(timer);
      const now = performance.now();
      const target = resting.current ? 0 : voice;
      // Capped: after a long steady stretch it must still ease, not jump.
      const v = env.step(target, Math.min(64, now - at));
      at = now;
      bar.current?.style.setProperty("--lvl", v.toFixed(3));
      if (Math.abs(v - target) > 0.005) timer = window.setTimeout(step, 50);
    };
    ease.current = step;
    const off = on<number>(EV.recLevel, (v) => {
      voice = v;
      step();
    });
    return () => {
      off();
      window.clearTimeout(timer);
    };
  }, []);
  useEffect(() => ease.current(), [quiet]);
  return (
    <div className="rec-meter" aria-hidden>
      <i ref={bar} />
    </div>
  );
}

// --------------------------------------------------------- record tab ----

/** What went wrong, and the recording "Reintentar" transcribes again: none
 *  when nothing was recorded (a refused start, no microphone). */
interface Failure {
  message: string;
  sessionId: string | null;
}

function RecordTab({ st, receivedAt }: { st: DictationState; receivedAt: number }) {
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<Failure | null>(null);
  const [result, setResult] = useState<Result | null>(null);
  const [saved, setSaved] = useState<string | null>(null);
  const [retrying, setRetrying] = useState(false);
  const capturing = st.phase === "recording" || st.phase === "paused";
  const now = useNow(st.phase === "recording");
  // A session that ended without this view's stop (it stopped by itself, or
  // before the window opened) shows from the session state.
  const fromState = useMemo<Result | null>(
    () => (st.phase === "done" && st.text ? { text: st.text, historyId: st.sessionId, sessionId: st.sessionId } : null),
    [st.phase, st.text, st.sessionId],
  );
  const shown = result ?? fromState;
  // The session's own error stands until a retry shows its text or a new
  // recording starts.
  const stateError: Failure | null =
    st.phase === "error" && st.error && !result && !busy
      ? { message: st.error.message, sessionId: st.error.code === "mic_unavailable" ? null : st.sessionId }
      : null;
  const notice = error ?? stateError;
  const noticeRetry = notice?.sessionId ?? null;
  const shownRetry = shown?.sessionId ?? null;

  const start = async () => {
    setError(null);
    setResult(null);
    setSaved(null);
    setBusy(true);
    try {
      await dictation.recorderStart();
    } catch (e) {
      // Refused (busy, an update installing): nothing was recorded.
      setError({ message: message(e), sessionId: null });
    } finally {
      setBusy(false);
    }
  };

  const stop = async (transcribe: boolean) => {
    const sessionId = st.sessionId;
    setError(null);
    try {
      const r = await dictInternal.recorderStop(transcribe);
      if (r.text != null) setResult({ text: r.text, historyId: r.historyId, sessionId: r.sessionId });
      else setSaved("Audio guardado en Pendientes, sin transcribir.");
    } catch (e) {
      if (e instanceof RpcError && e.code === "cancelled") return;
      setError({ message: message(e), sessionId });
    }
  };

  const retry = async (sessionId: string) => {
    setRetrying(true);
    setError(null);
    try {
      const r = await dictInternal.retry(sessionId);
      setResult({ text: r.text, historyId: r.historyId, sessionId });
      setSaved(null);
    } catch (e) {
      setError({ message: message(e), sessionId });
    } finally {
      setRetrying(false);
    }
  };

  if (capturing) {
    const elapsed = elapsedNow(st, receivedAt, now);
    return (
      <section className="rec-live" data-phase={st.phase}>
        <div className="rec-live__time">
          <span className="rec-live__icon" aria-hidden>
            {st.phase === "paused" ? <Pause size={32} /> : <Mic size={32} />}
          </span>
          {/* One flex item: the row's gap would split the digit cells. */}
          <span className="rec-live__clock">
            <Digits text={formatDuration(elapsed)} />
          </span>
          {/* Always mounted: they slide open and closed instead of popping in.
              Closed, they are hidden from screen readers too. */}
          <span className="rec-tag" data-on={st.phase === "paused"} aria-hidden={st.phase !== "paused"}>
            En pausa
          </span>
          <span className="rec-tag" data-on={st.muted} aria-hidden={!st.muted}>
            Silenciado
          </span>
        </div>
        <LevelMeter quiet={st.muted || st.phase === "paused"} />
        <div className="rec-live__controls">
          <IconButton label={st.muted ? "Activar micrófono" : "Silenciar"} active={st.muted} onClick={() => void dictation.setMuted(!st.muted)}>
            {st.muted ? <MicOff size={18} /> : <Mic size={18} />}
          </IconButton>
          <IconButton label={st.phase === "paused" ? "Reanudar" : "Pausar"} onClick={() => void (st.phase === "paused" ? dictation.resume() : dictation.pause())}>
            {st.phase === "paused" ? <Play size={18} /> : <Pause size={18} />}
          </IconButton>
        </div>
        <div className="rec-live__actions">
          {/* The red studio stop key, split: keeping the audio without
              transcribing waits behind its arrow. */}
          <SplitButton
            size="l"
            className="rec-stop"
            menuLabel="Más formas de detener"
            actions={[
              { id: "transcribe", label: "Detener y transcribir", icon: <Square size={13} fill="currentColor" />, onSelect: () => void stop(true) },
              { id: "keep", label: "Guardar sin transcribir", onSelect: () => void stop(false) },
            ]}
          />
          <ConfirmButton
            size="l"
            icon={<X size={16} />}
            label="Descartar"
            confirmLabel="Sí, descartar"
            onConfirm={() => orTell(dictation.cancel(), "No se pudo descartar la grabación.")}
          />
        </div>
      </section>
    );
  }

  if (st.phase === "transcribing") {
    return (
      <section className="rec-center">
        <Spinner size={28} />
        <p role="status">Transcribiendo…</p>
      </section>
    );
  }

  return (
    <section className="rec-record">
      {!shown && (
        <div className="rec-center">
          <button type="button" className="rec-big" onClick={() => void start()} disabled={busy} aria-label="Grabar">
            {busy ? <Spinner size={26} /> : <Mic size={30} />}
          </button>
          <p className="rec-hint">Grabá, detené y transcribí. Nada se pega solo: editá y copiá cuando quieras.</p>
        </div>
      )}
      {saved && (
        <p className="rec-notice" role="status">
          {saved}
        </p>
      )}
      {notice && (
        <p className="rec-notice rec-notice--error" role="alert">
          {notice.message}
          {noticeRetry && (
            <Button size="s" variant="ghost" icon={<RotateCcw size={13} />} onClick={() => void retry(noticeRetry)} loading={retrying}>
              Reintentar
            </Button>
          )}
        </p>
      )}
      {shown && (
        <>
          <ResultEditor result={shown} onRetry={shownRetry ? () => void retry(shownRetry) : undefined} retrying={retrying} />
          <div className="rec-again">
            <Button variant="leak" icon={<Mic size={15} />} onClick={() => void start()} loading={busy}>
              Nueva grabación
            </Button>
          </div>
        </>
      )}
    </section>
  );
}

// ----------------------------------------------------------- file tab ----

// Memoized: it stays mounted behind the other tabs, and the live level must
// not re-render it while a recording runs.
const FileTab = memo(function FileTab({ active }: { active: boolean }) {
  const [hover, setHover] = useState(false);
  const [working, setWorking] = useState<string | null>(null);
  const [waiting, setWaiting] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [result, setResult] = useState<Result | null>(null);
  const workingRef = useRef(false);

  const run = useCallback(async (path: string) => {
    if (workingRef.current) {
      // One file at a time: a second one is answered, never ignored.
      setWaiting(true);
      return;
    }
    if (!isMediaPath(path)) {
      setError("Ese archivo no es un audio o video compatible. Probá con mp3, wav, m4a, mp4 o mov.");
      return;
    }
    workingRef.current = true;
    setWorking(fileName(path));
    setError(null);
    setResult(null);
    try {
      const r = await dictInternal.transcribeFile(path);
      setResult({ text: r.text, historyId: r.historyId, sessionId: null });
    } catch (e) {
      setError(message(e));
    } finally {
      workingRef.current = false;
      setWorking(null);
      setWaiting(false);
    }
  }, []);

  // The webview hears drops anywhere in the window: only this tab, while it
  // shows, takes them.
  useEffect(() => {
    if (!active) return;
    let un: (() => void) | null = null;
    let dead = false;
    void getCurrentWebview()
      .onDragDropEvent((e) => {
        const p = e.payload;
        if (p.type === "enter" || p.type === "over") setHover(true);
        else if (p.type === "leave") setHover(false);
        else if (p.type === "drop") {
          setHover(false);
          if (p.paths[0]) void run(p.paths[0]);
        }
      })
      .then((u) => (dead ? u() : (un = u)));
    return () => {
      dead = true;
      un?.();
      setHover(false);
    };
  }, [active, run]);

  const pick = async () => {
    const p = await openDialog({ multiple: false, directory: false, filters: [{ name: "Audio y video", extensions: MEDIA_EXTS }] });
    if (typeof p === "string") void run(p);
  };

  return (
    <section className="rec-file">
      {/* Busy, it does not light for another file: it could not take it. */}
      <div className={`rec-drop ${hover && !working ? "is-hover" : ""}`} data-busy={!!working}>
        {working ? (
          <>
            <Spinner size={26} />
            <p>
              Transcribiendo <strong>{working}</strong>…
            </p>
            <span className="rec-hint">Los archivos largos se procesan por partes.</span>
          </>
        ) : (
          <>
            <FileAudio size={34} strokeWidth={1.6} />
            <p>Arrastrá un audio o un video acá, o elegí uno</p>
            <span className="rec-hint">mp3, wav, m4a, mp4, mov y otros</span>
            <Button variant="primary" icon={<Upload size={15} />} onClick={() => void pick()}>
              Elegir archivo
            </Button>
          </>
        )}
      </div>
      {waiting && (
        <p className="rec-notice" role="status">
          Esperá a que termine este archivo y soltá el próximo.
        </p>
      )}
      {error && (
        <p className="rec-notice rec-notice--error" role="alert">
          {error}
        </p>
      )}
      {result && <ResultEditor result={result} />}
    </section>
  );
});

// -------------------------------------------------------- pending tab ----

/** The entries whose row is still in the list. */
function listedOnly<T>(byId: Record<string, T>, list: PendingAudio[]): Record<string, T> {
  const ids = new Set(list.map((p) => p.sessionId));
  return Object.fromEntries(Object.entries(byId).filter(([id]) => ids.has(id)));
}

// Memoized for the same reason as FileTab.
const PendingTab = memo(function PendingTab({ active, refreshKey }: { active: boolean; refreshKey: number }) {
  const [items, setItems] = useState<PendingAudio[] | null>(null);
  const [loading, setLoading] = useState(false);
  const [failed, setFailed] = useState(false);
  const [busy, setBusy] = useState<string | null>(null);
  const [errors, setErrors] = useState<Record<string, string>>({});
  const [results, setResults] = useState<Record<string, Result>>({});
  // Deleted rows fade out before the list closes over them.
  const [leaving, setLeaving] = useState<ReadonlySet<string>>(() => new Set());
  const leaveTimers = useRef<number[]>([]);
  useEffect(() => () => leaveTimers.current.forEach((t) => window.clearTimeout(t)), []);

  const load = useCallback(() => {
    setLoading(true);
    void dictation
      .pendingList()
      .then((list) => {
        setFailed(false);
        setItems(list);
        // A row that left the list (transcribed) takes its transcript and its
        // error along; if it comes back pending, it starts clean.
        setResults((m) => listedOnly(m, list));
        setErrors((m) => listedOnly(m, list));
      })
      // A list already on screen stays: "nothing pending" would be a lie.
      .catch(() => setFailed(true))
      .finally(() => setLoading(false));
  }, []);
  // Loaded each time the tab shows, and on each refresh while it shows.
  useEffect(() => {
    if (active) load();
  }, [active, load, refreshKey]);

  const transcribe = async (id: string) => {
    setBusy(id);
    setErrors((e) => ({ ...e, [id]: "" }));
    try {
      const r = await dictInternal.retry(id);
      setResults((m) => ({ ...m, [id]: { text: r.text, historyId: r.historyId, sessionId: id } }));
    } catch (e) {
      setErrors((m) => ({ ...m, [id]: message(e) }));
    } finally {
      setBusy(null);
    }
  };

  const remove = async (id: string) => {
    try {
      await dictation.deletePending(id);
    } catch {
      setErrors((m) => ({ ...m, [id]: "No se pudo eliminar este audio. Probá de nuevo." }));
      return;
    }
    setLeaving((s) => new Set(s).add(id));
    leaveTimers.current.push(
      window.setTimeout(() => {
        setItems((l) => (l ?? []).filter((p) => p.sessionId !== id));
        setLeaving((s) => {
          const next = new Set(s);
          next.delete(id);
          return next;
        });
      }, LEAVE_MS),
    );
  };

  return (
    <section className="rec-pending">
      <header className="rec-pending__head">
        <p className="rec-hint">Audios que no se transcribieron o que guardaste sin transcribir. Se borran solos a las 48 horas.</p>
        <Button size="s" icon={<FolderOpen size={14} />} onClick={() => orTell(dictation.openSessionsFolder(), "No se pudo abrir la carpeta.")}>
          Abrir carpeta
        </Button>
      </header>
      {failed && (
        <p className="rec-notice rec-notice--error" role="alert">
          No se pudieron leer los audios pendientes.
          <Button size="s" variant="ghost" icon={<RotateCcw size={13} />} onClick={load} loading={loading}>
            Reintentar
          </Button>
        </p>
      )}
      {failed && !items?.length ? null : items === null ? (
        <div className="rec-center">
          <Spinner />
        </div>
      ) : items.length === 0 ? (
        <div className="rec-center rec-empty">
          <FileAudio size={30} strokeWidth={1.6} aria-hidden />
          <p>No hay audios pendientes.</p>
        </div>
      ) : (
        <ul className="rec-list">
          {items.map((p) => {
            const result = results[p.sessionId];
            return (
              <li key={p.sessionId} className={`rec-item${leaving.has(p.sessionId) ? " is-leaving" : ""}`}>
                <div className="rec-item__row">
                  <div className="rec-item__info">
                    <strong>{formatWhen(p.createdAt)}</strong>
                    <span>
                      {formatDuration(p.durationMs)}
                      {result ? " · Transcripto" : p.error ? ` · ${p.error}` : " · Sin transcribir"}
                    </span>
                  </div>
                  {/* Done, it has no key to transcribe it again: the row
                      leaves the list at the next load. */}
                  {!result && (
                    <Button size="s" variant="primary" icon={<RotateCcw size={13} />} onClick={() => void transcribe(p.sessionId)} loading={busy === p.sessionId} disabled={!!busy && busy !== p.sessionId}>
                      Transcribir
                    </Button>
                  )}
                  <ConfirmButton label="Eliminar" icon={<Trash2 size={13} />} onConfirm={() => void remove(p.sessionId)} />
                </div>
                {errors[p.sessionId] && (
                  <p className="rec-notice rec-notice--error" role="alert">
                    {errors[p.sessionId]}
                  </p>
                )}
                {result && <ResultEditor result={result} />}
              </li>
            );
          })}
        </ul>
      )}
    </section>
  );
});

// --------------------------------------------------------------- app ----

const TABS: { id: RecorderTab; label: string }[] = [
  { id: "record", label: "Grabar" },
  { id: "file", label: "Transcribir archivo" },
  { id: "pending", label: "Pendientes" },
];

export function App() {
  const [settings] = useSettings();
  const [tab, setTab] = useState<RecorderTab>("record");
  const [st, setSt] = useState<DictationState>(IDLE);
  const [receivedAt, setReceivedAt] = useState(() => Date.now());
  const [pendingKey, setPendingKey] = useState(0);
  const prev = useRef<DictationPhase | null>(null);
  const tabWell = useRef<HTMLElement>(null);
  const thumb = useKeyThumb(tabWell, ".rec-tab.is-active", tab);
  const soundsRef = useRef(settings.sounds);
  soundsRef.current = settings.sounds;

  useEffect(() => {
    warmUpSounds();
    const apply = (s: DictationState) => {
      const sound = soundFor(prev.current, s.phase);
      const snd = soundsRef.current;
      if (sound && snd.enabled) playSound(snd.pair, sound === "start", snd.volume);
      keepSoundsAwake(s.phase === "recording" || s.phase === "paused");
      prev.current = s.phase;
      setSt(s);
      setReceivedAt(Date.now());
      if (s.phase === "done" || s.phase === "error") setPendingKey((k) => k + 1);
    };
    void dictInternal
      .recorderStatus()
      .then((r) => r.active && apply(r.state))
      .catch(() => {});
    void dictInternal
      .recorderTab()
      .then((t) => t && setTab(t))
      .catch(() => {});
    const offs = [
      on<DictationState>(EV.recState, apply),
      on<RecorderTab>(EV.recTab, (t) => setTab(t)),
    ];
    return () => offs.forEach((f) => f());
  }, []);

  const capturing = st.phase === "recording" || st.phase === "paused";

  return (
    <div className="rec">
      <header className="rec-head" data-tauri-drag-region>
        <h1 data-tauri-drag-region>Grabadora</h1>
        <nav ref={tabWell} className={`rec-tabs${thumb ? " has-thumb" : ""}`} role="tablist" aria-label="Secciones">
          {thumb && <span className="rec-tabs__thumb" aria-hidden style={{ width: thumb.w, height: thumb.h, transform: `translate(${thumb.x}px, ${thumb.y}px)` }} />}
          {TABS.map((t) => (
            <button
              key={t.id}
              type="button"
              role="tab"
              aria-selected={tab === t.id}
              className={`rec-tab ${tab === t.id ? "is-active" : ""}`}
              onClick={() => {
                setTab(t.id);
                if (t.id === "pending") setPendingKey((k) => k + 1);
              }}
            >
              {t.label}
              {/* A lit line under the tab: whole while recording, broken
                  like the pause mark while paused. */}
              {t.id === "record" && capturing && (
                <i className="rec-tab__line" data-paused={st.phase === "paused"} role="img" aria-label={st.phase === "paused" ? "En pausa" : "Grabando"} />
              )}
            </button>
          ))}
        </nav>
        <span className="rec-grow" data-tauri-drag-region />
        <Button size="s" variant="ghost" icon={<History size={14} />} onClick={() => void app.openSettings("history")}>
          Historial
        </Button>
        <IconButton label="Minimizar" size="s" onClick={() => void getCurrentWindow().minimize()}>
          <svg width="12" height="12" viewBox="0 0 12 12" aria-hidden>
            <path d="M2 6h8" stroke="currentColor" strokeWidth="1.4" strokeLinecap="round" />
          </svg>
        </IconButton>
        <IconButton label="Cerrar" size="s" onClick={() => void getCurrentWindow().close()}>
          <X size={14} />
        </IconButton>
      </header>
      {/* Every tab stays mounted, hidden while another shows, so leaving one
          never drops its work (a file transcribing, a retried transcript).
          Showing it again replays its entrance. */}
      <main className="rec-body">
        <div hidden={tab !== "record"}>
          <RecordTab st={st} receivedAt={receivedAt} />
        </div>
        <div hidden={tab !== "file"}>
          <FileTab active={tab === "file"} />
        </div>
        <div hidden={tab !== "pending"}>
          <PendingTab active={tab === "pending"} refreshKey={pendingKey} />
        </div>
      </main>
    </div>
  );
}
