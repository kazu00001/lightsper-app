// Recording controls: time, pause, photo, draw, stop, cancel. Never takes
// focus and is excluded from the video (Rust side).

import { emit } from "@tauri-apps/api/event";
import { useEffect, useLayoutEffect, useRef, useState, type ReactElement } from "react";
import { recording } from "../shared/api";
import { on } from "../shared/rpc";
import { formatDuration, IconButton } from "../shared/ui";
import type { Tool } from "../recframe/draw";
import {
  IconArrow,
  IconClose,
  IconEllipse,
  IconEraser,
  IconHighlighter,
  IconPause,
  IconPen,
  IconPhoto,
  IconPlay,
  IconRect,
  IconStop,
  IconUndo,
} from "./icons";
import { Digits } from "./Digits";
import { useKeyThumb } from "./thumb";
import { elapsedNow, EVENT_PEN, EVENT_STATE, recInternal, type PenEvent, type RecState } from "./recApi";

const TOOLBOX: { tool: Tool; label: string; Icon: () => ReactElement }[] = [
  { tool: "pen", label: "Lápiz", Icon: IconPen },
  { tool: "highlighter", label: "Resaltador", Icon: IconHighlighter },
  { tool: "arrow", label: "Flecha", Icon: IconArrow },
  { tool: "rect", label: "Recuadro", Icon: IconRect },
  { tool: "ellipse", label: "Círculo", Icon: IconEllipse },
];



/** Pen colors come from theme tokens (resolved to real colors for the canvas). */
// Four clearly different inks (turquoise and paused yellow are too close to pair).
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
  const [tool, setTool] = useState<Tool>("pen");
  const [busy, setBusy] = useState<string | null>(null);
  const root = useRef<HTMLDivElement>(null);
  const toolWell = useRef<HTMLDivElement>(null);
  // The well mounts with draw mode, so the thumb re-measures on both.
  const toolThumb = useKeyThumb(toolWell, ".rb__tool.is-on", `${s.drawMode}:${tool}`);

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

  const sendPen = (next: { index?: number; tool?: Tool; action?: PenEvent["action"] } = {}) => {
    const ev: PenEvent = { tool: next.tool ?? tool, color: cssVar(PEN_VARS[next.index ?? pen]), action: next.action };
    void emit(EVENT_PEN, ev).catch(() => {});
  };

  useEffect(() => {
    if (s.drawMode) sendPen();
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

  // Every state is shown inside the lamp, which is as wide as its longest
  // label, so the bar never changes width and stays centered under the area.
  // That includes the discard confirm: the close key stays where it is.
  const LAMP = ["Grabando", "En pausa", "Iniciando", "Esc otra vez", "¿Descartar?", "Guardando"] as const;
  const lamp: (typeof LAMP)[number] = confirmCancel
    ? "¿Descartar?"
    : finishing
      ? "Guardando"
      : s.escArmed
        ? "Esc otra vez"
        : starting
          ? "Iniciando"
          : paused
            ? "En pausa"
            : "Grabando";
  const armed = s.escArmed || confirmCancel;

  return (
    <div className="rb" ref={root} data-phase={s.phase}>
      {/* Only the lamp is live: the ticking clock would bury its state changes. */}
      <div className="rb__time">
        <span
          aria-live="polite"
          className={`rb__onair ${s.phase === "recording" && !starting && !armed ? "is-on" : ""} ${armed ? "is-esc" : ""}`}
          title={confirmCancel ? "Tocá la X otra vez para descartar" : s.escArmed ? "Apretá Escape otra vez para terminar" : undefined}
        >
          {LAMP.map((l) => (
            <span key={l} className={`rb__lamp ${l === lamp ? "is-shown" : ""}`} aria-hidden={l !== lamp}>
              {l}
            </span>
          ))}
        </span>
        <span role="timer" className={`rb__clock ${paused ? "is-paused" : ""}`}>
          <Digits text={formatDuration(elapsed)} />
        </span>
      </div>

      {/* Controls stay while saving (disabled), so the bar keeps its width. */}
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
            <div ref={toolWell} className={`rb__tools${toolThumb ? " has-thumb" : ""}`} role="radiogroup" aria-label="Herramienta de dibujo">
              {toolThumb && (
                <span
                  className="rb__tools-thumb"
                  aria-hidden
                  style={{ width: toolThumb.w, height: toolThumb.h, transform: `translate(${toolThumb.x}px, ${toolThumb.y}px)` }}
                />
              )}
              {TOOLBOX.map(({ tool: t, label, Icon }) => (
                <button
                  key={t}
                  type="button"
                  role="radio"
                  aria-checked={tool === t}
                  aria-label={label}
                  title={label}
                  className={`rb__tool ${tool === t ? "is-on" : ""}`}
                  onClick={() => {
                    setTool(t);
                    sendPen({ tool: t });
                  }}
                >
                  <Icon />
                </button>
              ))}
            </div>
          )}
          {s.drawMode && (
            <div className="rb__pens" role="radiogroup" aria-label="Color">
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
                    sendPen({ index: i });
                  }}
                />
              ))}
              <IconButton label="Deshacer" size="s" onClick={() => sendPen({ action: "undo" })}>
                <IconUndo />
              </IconButton>
              <IconButton label="Borrar dibujos" size="s" onClick={() => sendPen({ action: "clear" })}>
                <IconEraser />
              </IconButton>
            </div>
          )}
          <span className="rb__sep" />
          <button type="button" className="rb__stop" title="Detener y guardar" aria-label="Detener y guardar" disabled={!live} onClick={() => act("stop", recording.stop)}>
            <IconStop />
            <span>Detener</span>
          </button>
          {/* A second tap on the same key discards; the lamp asks. */}
          <IconButton
            label={confirmCancel ? "Tocá otra vez para descartar" : "Cancelar y descartar"}
            tone="danger"
            className={confirmCancel ? "is-armed" : undefined}
            disabled={!live}
            onClick={() => (confirmCancel ? act("cancel", recording.cancel) : setConfirmCancel(true))}
          >
            <IconClose />
          </IconButton>
        </>
    </div>
  );
}
