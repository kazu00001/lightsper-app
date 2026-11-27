// Recording controls: time, pause, photo, draw, stop, cancel. Never takes
// focus and is excluded from the video (Rust side).

import { emit } from "@tauri-apps/api/event";
import { useEffect, useLayoutEffect, useRef, useState } from "react";
import { recording } from "../shared/api";
import { on } from "../shared/rpc";
import { formatDuration, IconButton, Spinner } from "../shared/ui";
import { IconClose, IconEraser, IconPause, IconPen, IconPhoto, IconPlay, IconStop } from "./icons";
import { elapsedNow, EVENT_PEN, EVENT_STATE, recInternal, type RecState } from "./recApi";



/** Pen colors come from theme tokens (resolved to real colors for the canvas). */
// Four clearly different inks (amber and paused yellow are too close to pair).
const PEN_VARS = ["--st-recording", "--accent", "--st-ready", "--st-transcribing"] as const;

function cssVar(name: string): string {
  return getComputedStyle(document.documentElement).getPropertyValue(name).trim() || "currentColor";
}

const IDLE: RecState = { phase: "idle", elapsedMs: 0, drawMode: false, rect: null, monitorId: null, escArmed: false };

export function RecBar() {
  const [s, setS] = useState<RecState>(IDLE);
  const [recvAt, setRecvAt] = useState(() => performance.now());
  const [now, setNow] = useState(() => performance.now());
  const [confirmCancel, setConfirmCancel] = useState(false);
  const [pen, setPen] = useState(0);
  const [busy, setBusy] = useState<string | null>(null);
  const root = useRef<HTMLDivElement>(null);

  useEffect(() => {
    void recording
      .state()
      .then((x) => {
        setS(x as RecState);
        setRecvAt(performance.now());
      })
      .catch(() => {});
    return on<RecState>(EVENT_STATE, (x) => {
      setS(x);
      setRecvAt(performance.now());
      setNow(performance.now());
      if (x.phase === "idle" || x.phase === "finishing") setConfirmCancel(false);
    });
  }, []);

  // The clock text updates 4×/s only while the clock runs; no animation loop.
  const running = s.phase === "recording" && s.ticking !== false;
  useEffect(() => {
    if (!running) return;
    const id = window.setInterval(() => setNow(performance.now()), 250);
    return () => window.clearInterval(id);
  }, [running]);

  // Fit the window to the bar.
  useLayoutEffect(() => {
    const el = root.current;
    if (!el) return;
    const report = () => {
      const r = el.getBoundingClientRect();
      void recInternal.barSize(Math.ceil(r.width) + 2, Math.ceil(r.height) + 2).catch(() => {});
    };
    const ro = new ResizeObserver(report);
    ro.observe(el);
    report();
    return () => ro.disconnect();
  }, []);

  useEffect(() => {
    if (!confirmCancel) return;
    const t = window.setTimeout(() => setConfirmCancel(false), 2600);
    return () => window.clearTimeout(t);
  }, [confirmCancel]);

  const sendPen = (index: number, clear = false) => void emit(EVENT_PEN, { color: cssVar(PEN_VARS[index]), clear }).catch(() => {});

  useEffect(() => {
    if (s.drawMode) sendPen(pen);
  }, [s.drawMode]); // eslint-disable-line react-hooks/exhaustive-deps

  const act = (name: string, fn: () => Promise<unknown>) => {
    setBusy(name);
    void fn()
      .catch(() => {})
      .finally(() => setBusy(null));
  };

  const elapsed = elapsedNow(s, recvAt, now);
  const paused = s.phase === "paused";
  const finishing = s.phase === "finishing";
  const starting = s.phase === "starting" || (s.phase === "recording" && s.ticking === false);
  const live = s.phase === "recording" || paused || s.phase === "starting";

  let status: string | null = null;
  if (finishing) status = "Guardando…";
  else if (s.escArmed) status = "Escape otra vez para terminar";
  else if (starting) status = "Iniciando…";

  return (
    <div className="rb" ref={root} data-phase={s.phase}>
      <div className="rb__time" aria-live="polite">
        <span className={`rb__onair ${s.phase === "recording" && !starting ? "is-on" : ""}`}>{paused ? "En pausa" : "Grabando"}</span>
        <span className={`rb__clock ${paused ? "is-paused" : ""}`}>{formatDuration(elapsed)}</span>
      </div>

      {status && <span className={`rb__status ${s.escArmed ? "is-esc" : ""}`}>{status}</span>}

      {finishing ? (
        <Spinner size={16} />
      ) : (
        <>
          <span className="rb__sep" />
          <IconButton
            label={paused ? "Reanudar" : "Pausar"}
            disabled={!live || starting}
            onClick={() => act("pause", paused ? recording.resume : recording.pause)}
          >
            {paused ? <IconPlay /> : <IconPause />}
          </IconButton>
          <IconButton label="Sacar una foto del área" disabled={!live || busy === "photo"} onClick={() => act("photo", recording.snapshot)}>
            <IconPhoto />
          </IconButton>
          <IconButton label={s.drawMode ? "Dejar de dibujar" : "Dibujar encima"} active={s.drawMode} disabled={!live} onClick={() => act("draw", () => recording.setDrawMode(!s.drawMode))}>
            <IconPen />
          </IconButton>
          {s.drawMode && (
            <div className="rb__pens" role="radiogroup" aria-label="Color del lápiz">
              {PEN_VARS.map((v, i) => (
                <button
                  key={v}
                  type="button"
                  role="radio"
                  aria-checked={pen === i}
                  aria-label={`Color ${i + 1}`}
                  className={`rb__pen ${pen === i ? "is-on" : ""}`}
                  style={{ background: `var(${v})` }}
                  onClick={() => {
                    setPen(i);
                    sendPen(i);
                  }}
                />
              ))}
              <IconButton label="Borrar dibujos" size="s" onClick={() => sendPen(pen, true)}>
                <IconEraser />
              </IconButton>
            </div>
          )}
          <span className="rb__sep" />
          <button type="button" className="rb__stop" title="Detener y guardar" aria-label="Detener y guardar" disabled={!live} onClick={() => act("stop", recording.stop)}>
            <IconStop />
            <span>Detener</span>
          </button>
          {confirmCancel ? (
            <button type="button" className="rb__discard" onClick={() => act("cancel", recording.cancel)}>
              ¿Descartar?
            </button>
          ) : (
            <IconButton label="Cancelar y descartar" tone="danger" disabled={!live} onClick={() => setConfirmCancel(true)}>
              <IconClose />
            </IconButton>
          )}
        </>
      )}
    </div>
  );
}
