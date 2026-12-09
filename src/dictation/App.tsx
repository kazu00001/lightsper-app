// Floating dictation window: folder + liquid controls + timer + bubbles.
// The window is prewarmed hidden; Rust only shows it. Everything here is
// event-driven (state events, ≤20 Hz level, a 4 Hz timer while recording):
// no per-frame JavaScript.

import { getCurrentWindow } from "@tauri-apps/api/window";
import { Copy, Mic, MicOff, Pause, Play, RotateCcw, Settings, Square, X } from "lucide-react";
import { useEffect, useRef, useState, type CSSProperties, type PointerEvent } from "react";
import { app, dictation } from "../shared/api";
import { useSettings } from "../shared/bootstrap";
import { on } from "../shared/rpc";
import { playSound, warmUpSounds } from "../shared/sounds";
import type { DictationPhase, DictationState, FolderModel } from "../shared/types";
import { formatDuration } from "../shared/ui";
import { dictInternal, EV, type DeliveryEvent } from "./api";
import { Folder } from "./Folder";
import { deliveryNote, timerFace, elapsedNow, errorActions, isUndoDiscard, retryLabel, preview, showDoneBubble, showErrorBubble, soundFor, toVisual, type DeliveryOutcome } from "./logic";
import "./dictation.css";

const IDLE: DictationState = { phase: "idle", elapsedMs: 0, muted: false, text: null, error: null, sessionId: null };

function useNow(active: boolean, ms = 250): number {
  const [now, setNow] = useState(() => Date.now());
  useEffect(() => {
    if (!active) return;
    setNow(Date.now());
    const t = window.setInterval(() => setNow(Date.now()), ms);
    return () => window.clearInterval(t);
  }, [active, ms]);
  return now;
}

/** Long tasks while listening mean the heavy models cost too much here:
 *  switch to the pill for the rest of this session (S13 fallback). */
function useLongTaskFallback(listening: boolean, model: FolderModel): boolean {
  const [fallback, setFallback] = useState(false);
  useEffect(() => {
    if (!listening || model === "pill" || fallback || typeof PerformanceObserver === "undefined") return;
    let count = 0;
    const obs = new PerformanceObserver((list) => {
      count += list.getEntries().length;
      if (count >= 3) {
        console.warn("dictation: long tasks while listening, using the pill model");
        setFallback(true);
        obs.disconnect();
      }
    });
    try {
      obs.observe({ type: "longtask", buffered: false });
    } catch {
      return;
    }
    const t = window.setTimeout(() => obs.disconnect(), 5000);
    return () => {
      obs.disconnect();
      window.clearTimeout(t);
    };
  }, [listening, model, fallback]);
  return fallback;
}

export function App() {
  const [settings] = useSettings();
  const ap = settings.appearance;
  const [st, setSt] = useState<DictationState>(IDLE);
  const [receivedAt, setReceivedAt] = useState(() => Date.now());
  const [level, setLevel] = useState(0);
  const [delivery, setDelivery] = useState<DeliveryOutcome | null>(null);
  const [details, setDetails] = useState(false);
  const prev = useRef<DictationPhase | null>(null);
  const soundsRef = useRef(settings.sounds);
  soundsRef.current = settings.sounds;
  const rootRef = useRef<HTMLDivElement>(null);

  useEffect(() => {
    warmUpSounds();
    const apply = (s: DictationState) => {
      const sound = soundFor(prev.current, s.phase);
      const snd = soundsRef.current;
      if (sound && snd.enabled) playSound(snd.pair, sound === "start", snd.volume);
      if (s.phase === "recording" && prev.current !== "paused") {
        setDelivery(null);
        setDetails(false);
      }
      if (s.phase !== "recording") setLevel(0);
      prev.current = s.phase;
      setSt(s);
      setReceivedAt(Date.now());
    };
    void dictation.state().then(apply).catch(() => {});
    const offs = [
      on<DictationState>(EV.state, apply),
      on<number>(EV.level, (v) => setLevel(v)),
      on<DeliveryEvent>(EV.delivery, (e) => setDelivery(e.outcome)),
    ];
    return () => offs.forEach((f) => f());
  }, []);

  // Window size follows the content (Rust anchors it at the bottom-center).
  useEffect(() => {
    const el = rootRef.current;
    if (!el) return;
    let last = "";
    const report = () => {
      const r = el.getBoundingClientRect();
      const key = `${Math.ceil(r.width)}x${Math.ceil(r.height)}`;
      if (key === last) return;
      last = key;
      void dictation.setFolderSize(Math.ceil(r.width), Math.ceil(r.height)).catch(() => {});
    };
    const ro = new ResizeObserver(report);
    ro.observe(el);
    report();
    return () => ro.disconnect();
  }, []);

  // Save the position after the user drags the folder.
  const draggedAt = useRef(0);
  useEffect(() => {
    let timer = 0;
    let un: (() => void) | null = null;
    let dead = false;
    void getCurrentWindow()
      .onMoved(({ payload }) => {
        if (Date.now() - draggedAt.current > 8000) return;
        window.clearTimeout(timer);
        timer = window.setTimeout(() => void dictation.setFolderPosition(payload.x, payload.y).catch(() => {}), 350);
      })
      .then((u) => (dead ? u() : (un = u)));
    return () => {
      dead = true;
      window.clearTimeout(timer);
      un?.();
    };
  }, []);

  const phase = st.phase;
  const capturing = phase === "recording" || phase === "paused";
  // Last phase the timer was visible in, read during render (no extra render).
  const lastVisible = useRef<DictationPhase>("idle");
  const face = timerFace(phase, lastVisible.current);
  if (capturing || phase === "transcribing") lastVisible.current = phase;
  const fallback = useLongTaskFallback(phase === "recording", ap.folderModel);
  const model: FolderModel = fallback ? "pill" : ap.folderModel;
  const now = useNow(phase === "recording");
  const elapsed = elapsedNow(st, receivedAt, now);
  const showBubble = (phase === "done" && showDoneBubble(delivery)) || (phase === "error" && showErrorBubble(st.error?.code));
  const actions = errorActions(st.error?.code);

  const startDrag = (e: PointerEvent) => {
    if (e.button !== 0) return;
    draggedAt.current = Date.now();
    void getCurrentWindow().startDragging().catch(() => {});
  };

  return (
    <div ref={rootRef} className={`dw ${phase === "idle" ? "ct-hidden" : ""}`} data-phase={phase} data-pos={ap.controlsPosition}>
      {showBubble && (
        <div
          className={`dw-bubble dw-bubble--${phase}`}
          onPointerEnter={() => void dictInternal.hold(true).catch(() => {})}
          onPointerLeave={() => void dictInternal.hold(false).catch(() => {})}
        >
          {phase === "done" ? (
            <>
              <div className="dw-bubble__text">
                <strong>{preview(st.text) || "Listo"}</strong>
                <span>{deliveryNote(delivery)}</span>
              </div>
              <div className="dw-bubble__actions">
                <button type="button" className="dw-chip dw-chip--primary" onClick={() => void dictation.copyLast().catch(() => {})}>
                  <Copy size={14} /> Copiar transcripción
                </button>
                <button type="button" className="dw-x" aria-label="Cerrar" title="Cerrar" onClick={() => void dictation.dismiss()}>
                  <X size={14} />
                </button>
              </div>
            </>
          ) : (
            <>
              <button type="button" className="dw-bubble__text dw-bubble__text--btn" onClick={() => setDetails((d) => !d)} title="Ver detalles">
                <strong>{st.error?.message ?? "Algo salió mal"}</strong>
                {details ? (
                  <span className="dw-detail">{st.error?.detail ?? "Sin más detalles."}</span>
                ) : (
                  st.error?.detail && <span>Tocá para ver detalles</span>
                )}
              </button>
              <div className="dw-bubble__actions">
                {(actions.retry || isUndoDiscard(st.error?.code)) && (
                  <button type="button" className="dw-chip dw-chip--primary" onClick={() => void dictInternal.retryLast().catch(() => {})}>
                    <RotateCcw size={14} /> {retryLabel(st.error?.code)}
                  </button>
                )}
                {actions.settings && (
                  <button
                    type="button"
                    className="dw-chip"
                    onClick={() => {
                      void app.openSettings("transcription");
                      void dictation.dismiss();
                    }}
                  >
                    <Settings size={14} /> Configuración
                  </button>
                )}
                <button type="button" className="dw-x" aria-label="Cerrar" title="Cerrar" onClick={() => void dictation.dismiss()}>
                  <X size={14} />
                </button>
              </div>
            </>
          )}
        </div>
      )}

      <div className="dw-stage">
        <div className="dw-folder" onPointerDown={startDrag} title="Arrastrá para mover">
          <Folder model={model} color={ap.folderColor} scale={ap.folderScale} motion={ap.papersMotion} state={toVisual(phase)} level={level} />
        </div>

        <div className="dw-ctl" data-open={capturing}>
          <i className="dw-ctl__goo" />
          <button
            type="button"
            className={`dw-ctl__btn ${st.muted ? "is-on" : ""}`}
            style={{ "--i": 0 } as CSSProperties}
            aria-label={st.muted ? "Activar micrófono" : "Silenciar"}
            title={st.muted ? "Activar micrófono" : "Silenciar"}
            tabIndex={-1}
            onClick={() => void dictation.setMuted(!st.muted)}
          >
            {st.muted ? <MicOff size={18} /> : <Mic size={18} />}
          </button>
          <button
            type="button"
            className="dw-ctl__btn"
            style={{ "--i": 1 } as CSSProperties}
            aria-label={phase === "paused" ? "Reanudar" : "Pausar"}
            title={phase === "paused" ? "Reanudar" : "Pausar"}
            tabIndex={-1}
            onClick={() => void (phase === "paused" ? dictation.resume() : dictation.pause())}
          >
            {phase === "paused" ? <Play size={18} /> : <Pause size={18} />}
          </button>
          <button
            type="button"
            className="dw-ctl__btn dw-ctl__btn--stop"
            style={{ "--i": 2 } as CSSProperties}
            aria-label="Detener y transcribir"
            title="Detener y transcribir"
            tabIndex={-1}
            onClick={() => void dictation.stop()}
          >
            <Square size={14} fill="currentColor" />
          </button>
        </div>

        <div className="dw-timer" data-phase={phase}>
          {face === "transcribing" ? (
            <span>Transcribiendo…</span>
          ) : (
            <>
              <i className="dw-timer__dot" />
              <span className="dw-timer__time">{formatDuration(elapsed)}</span>
              {phase === "paused" && <span className="dw-timer__tag">En pausa</span>}
              {st.muted && capturing && <span className="dw-timer__tag">Silenciado</span>}
            </>
          )}
          {(capturing || phase === "transcribing") && (
            <button type="button" className="dw-x dw-x--s" aria-label="Descartar" title="Descartar" tabIndex={-1} onClick={() => void dictation.cancel()}>
              <X size={11} />
            </button>
          )}
        </div>
      </div>
    </div>
  );
}
