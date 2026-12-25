// "Recortar video": mark the start and end, save only that part.
// Keys: Espacio reproduce/pausa · I marca el inicio · O marca el fin ·
// ←/→ mueven 0,1 s (Shift: 1 s) · Enter guarda · Escape cierra.
// A focused trim handle is a slider: its arrows move that mark instead.
// With the optional "Copiar como GIF" on, a button copies the span as a GIF.

import { convertFileSrc } from "@tauri-apps/api/core";
import { getCurrentWindow } from "@tauri-apps/api/window";
import { useCallback, useEffect, useRef, useState, type KeyboardEvent as RKeyboardEvent, type PointerEvent as RPointerEvent } from "react";
import { app as appApi, recording } from "../shared/api";
import { useSettings } from "../shared/bootstrap";
import { orTell } from "../shared/tell";
import { RpcError } from "../shared/rpc";
import { Button, IconButton, Keycaps, Spinner } from "../shared/ui";
import { Digits } from "../recbar/Digits";
import { IconClose, IconFolder, IconMuted, IconPause, IconPlay, IconScissors, IconSound } from "../recbar/icons";
import { formatTime, MIN_CLIP, setHandle, xToTime, type Range } from "./timeline";

interface Probe {
  durationMs: number;
  width: number;
  height: number;
  hasAudio: boolean;
}

type Phase =
  | { kind: "loading" }
  | { kind: "ready" }
  | { kind: "saving" }
  | { kind: "saved"; path: string }
  | { kind: "gif" }
  | { kind: "gifCopied"; path: string }
  | { kind: "error"; message: string };

function fileName(p: string): string {
  return p.split(/[\\/]/).pop() ?? p;
}

/** Time updates arrive about every 250 ms: this close to the end mark, a timer
 *  stops the preview right at it instead of up to one update past it. */
const STOP_LEAD = 0.3;

/** Arrow keys on a focused trim handle: → and ↑ forward, ← and ↓ back. */
const HANDLE_STEPS: Record<string, number> = { ArrowRight: 1, ArrowUp: 1, ArrowLeft: -1, ArrowDown: -1 };

export function Trimmer({ path }: { path: string }) {
  const [settings] = useSettings();
  const gifOn = settings.capture.videoGifExport;
  const video = useRef<HTMLVideoElement>(null);
  const track = useRef<HTMLDivElement>(null);
  const hoverLine = useRef<HTMLDivElement>(null);
  const [probe, setProbe] = useState<Probe | null>(null);
  const [range, setRange] = useState<Range>({ start: 0, end: 0 });
  const [time, setTime] = useState(0);
  const [playing, setPlaying] = useState(false);
  const [phase, setPhase] = useState<Phase>({ kind: "loading" });
  // The webview cannot decode this file: the bar still works, the picture does not.
  const [noPreview, setNoPreview] = useState(false);
  // Save without sound; the preview goes silent too.
  const [mute, setMute] = useState(false);
  const dragging = useRef<"start" | "end" | "seek" | null>(null);
  // The latest marks, for the preview's stop timer.
  const rangeNow = useRef(range);
  rangeNow.current = range;
  const stopTimer = useRef<number | undefined>(undefined);

  const duration = probe ? probe.durationMs / 1000 : 0;

  useEffect(() => {
    if (!path) {
      setPhase({ kind: "error", message: "No se indicó ningún video." });
      return;
    }
    recording
      .probe(path)
      .then((p) => {
        setProbe(p);
        setRange({ start: 0, end: p.durationMs / 1000 });
        setPhase({ kind: "ready" });
      })
      .catch((e: unknown) => setPhase({ kind: "error", message: e instanceof RpcError ? e.message : "No se pudo abrir el video." }));
  }, [path]);

  const clearStop = () => {
    window.clearTimeout(stopTimer.current);
    stopTimer.current = undefined;
  };
  useEffect(() => () => window.clearTimeout(stopTimer.current), []);

  const seek = useCallback((t: number) => {
    const v = video.current;
    if (!v) return;
    // A pending stop was timed from the old position; the next time update re-arms it.
    clearStop();
    v.currentTime = Math.min(Math.max(t, 0), duration || v.duration || 0);
    setTime(v.currentTime);
  }, [duration]);

  // Where the video really is: `time` only follows the ~4 Hz time updates, so
  // marks and steps read the frame on screen.
  const now = useCallback(() => video.current?.currentTime ?? time, [time]);

  /** Puts the start or end mark at the frame on screen. */
  const mark = useCallback(
    (which: "start" | "end") => {
      const t = now();
      setRange((r) => setHandle(r, which, t, duration));
    },
    [now, duration],
  );

  const togglePlay = useCallback(() => {
    const v = video.current;
    // A video the webview cannot decode cannot play either; trying would only
    // move its position away from the readout, without a word.
    if (!v || noPreview) return;
    if (v.paused) {
      // Play inside the chosen part.
      if (v.currentTime < range.start || v.currentTime >= range.end - 0.05) v.currentTime = range.start;
      void v.play().catch(() => {});
    } else {
      v.pause();
    }
  }, [range, noPreview]);

  const save = useCallback(async () => {
    if (phase.kind === "saving" || phase.kind === "gif" || !probe) return;
    videoPause();
    setPhase({ kind: "saving" });
    try {
      const r = await recording.trim(path, range.start, range.end, mute);
      setPhase({ kind: "saved", path: r.path });
    } catch (e) {
      setPhase({ kind: "error", message: e instanceof RpcError ? e.message : "No se pudo recortar el video." });
    }
  }, [phase.kind, probe, path, range, mute]);

  const copyGif = useCallback(async () => {
    if (phase.kind === "saving" || phase.kind === "gif" || !probe) return;
    videoPause();
    setPhase({ kind: "gif" });
    try {
      const r = await recording.gifCopy(path, range.start, range.end);
      setPhase({ kind: "gifCopied", path: r.path });
    } catch (e) {
      setPhase({ kind: "error", message: e instanceof RpcError ? e.message : "No se pudo crear el GIF." });
    }
  }, [phase.kind, probe, path, range]);

  function videoPause() {
    video.current?.pause();
  }

  const close = () => void getCurrentWindow().close().catch(() => {});

  // Keyboard shortcuts.
  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      const k = e.key.toLowerCase();
      // Escape closes in every state, also while opening or after a failed open.
      if (k === "escape") {
        close();
        return;
      }
      if (!probe) return;
      // A focused control handles its own activation keys: Enter on
      // "Copiar como GIF" must not run "Guardar tramo".
      if ((k === "enter" || k === " ") && e.target instanceof Element && e.target.closest("button, a, input, textarea, select")) return;
      if (k === " ") {
        e.preventDefault();
        togglePlay();
      } else if (k === "i") {
        mark("start");
      } else if (k === "o") {
        mark("end");
      } else if (k === "arrowleft" || k === "arrowright") {
        e.preventDefault();
        const step = (e.shiftKey ? 1 : 0.1) * (k === "arrowleft" ? -1 : 1);
        seek(now() + step);
      } else if (k === "enter") {
        e.preventDefault();
        void save();
      }
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [probe, now, mark, togglePlay, seek, save]);

  // Stop at the end mark while previewing the selection. Time updates come
  // about every 250 ms, so the last stretch runs on a timer that stops right
  // at the mark instead of up to one update past it.
  const stopAtEnd = (v: HTMLVideoElement) => {
    clearStop();
    v.pause();
    v.currentTime = rangeNow.current.end;
    setTime(v.currentTime);
  };
  const onTimeUpdate = () => {
    const v = video.current;
    if (!v) return;
    const left = range.end - v.currentTime;
    if (!v.paused && left <= 0) {
      stopAtEnd(v);
      return;
    }
    if (!v.paused && left <= STOP_LEAD && stopTimer.current === undefined) {
      const rate = v.playbackRate > 0 ? v.playbackRate : 1;
      stopTimer.current = window.setTimeout(() => {
        stopTimer.current = undefined;
        const el = video.current;
        // The marks are read afresh: an end mark moved further on waits for the next update.
        if (el && !el.paused && rangeNow.current.end - el.currentTime <= STOP_LEAD) stopAtEnd(el);
      }, (left / rate) * 1000);
    }
    setTime(v.currentTime);
  };

  // ------------------------------------------------------------ timeline --
  const timeAt = (e: RPointerEvent) => {
    const r = track.current!.getBoundingClientRect();
    return xToTime(e.clientX - r.left, r.width, duration);
  };
  const onTrackDown = (which: "start" | "end" | "seek") => (e: RPointerEvent) => {
    if (!probe) return;
    e.preventDefault();
    e.stopPropagation();
    (e.currentTarget as HTMLElement).setPointerCapture(e.pointerId);
    dragging.current = which;
    if (which === "seek") seek(timeAt(e));
  };
  // Handles capture the pointer and their moves bubble here: one handler
  // per move, so a drag seeks the video once per event.
  const onTrackMove = (e: RPointerEvent) => {
    const d = dragging.current;
    if (!d) {
      // Hover guide: where a click would land. Set on the element itself, so
      // following the pointer never re-renders the window.
      const r = track.current!.getBoundingClientRect();
      const x = Math.min(Math.max(e.clientX - r.left, 0), r.width);
      if (hoverLine.current) hoverLine.current.style.transform = `translateX(${x}px)`;
      return;
    }
    const t = timeAt(e);
    if (d === "seek") seek(t);
    else {
      setRange((r) => setHandle(r, d, t, duration));
      seek(t);
    }
  };
  const onTrackUp = () => {
    dragging.current = null;
  };

  // A focused handle is a slider: its arrows (Shift: 1 s) move that mark and
  // take the playhead there, and the window's own arrows do not run as well.
  const onHandleKey = (which: "start" | "end") => (e: RKeyboardEvent) => {
    const dir: number | undefined = HANDLE_STEPS[e.key];
    let t: number;
    if (dir !== undefined) t = range[which] + dir * (e.shiftKey ? 1 : 0.1);
    else if (e.key === "Home") t = 0;
    else if (e.key === "End") t = duration;
    else return;
    e.preventDefault();
    e.stopPropagation();
    const next = setHandle(range, which, t, duration);
    setRange(next);
    seek(next[which]);
  };

  const pct = (t: number) => (duration > 0 ? (t / duration) * 100 : 0);
  const clipLen = range.end - range.start;
  const busy = phase.kind === "saving";
  const makingGif = phase.kind === "gif";

  const handle = (which: "start" | "end", label: string, hint: string) => (
    <div
      className={`tr__handle tr__handle--${which}`}
      style={{ left: `${pct(range[which])}%` }}
      role="slider"
      tabIndex={0}
      aria-label={label}
      aria-valuemin={0}
      aria-valuemax={duration}
      aria-valuenow={Math.round(range[which] * 10) / 10}
      aria-valuetext={formatTime(range[which])}
      title={hint}
      onPointerDown={onTrackDown(which)}
      onKeyDown={onHandleKey(which)}
    />
  );

  return (
    <div className="tr">
      <header className="tr__bar" data-tauri-drag-region>
        <IconScissors />
        <div className="tr__title" data-tauri-drag-region>
          <strong data-tauri-drag-region>Recortar video</strong>
          <span data-tauri-drag-region title={path}>
            {fileName(path)}
          </span>
        </div>
        <IconButton label="Cerrar" onClick={close}>
          <IconClose />
        </IconButton>
      </header>

      <div className="tr__stage">
        {phase.kind === "loading" && (
          <div className="tr__state" role="status">
            <Spinner size={22} />
            <p className="tr__state-hint">Abriendo el video…</p>
          </div>
        )}
        {phase.kind === "error" && !probe && (
          <div className="tr__state" role="alert">
            <p className="tr__state-title tr__error">{phase.message}</p>
            <p className="tr__state-hint">Cerrá esta ventana y volvé a intentarlo.</p>
          </div>
        )}
        {probe && (
          <video
            ref={video}
            className="tr__video"
            src={convertFileSrc(path)}
            preload="auto"
            hidden={noPreview}
            muted={mute}
            onClick={togglePlay}
            onPlay={() => setPlaying(true)}
            onPause={() => {
              clearStop();
              setPlaying(false);
            }}
            onTimeUpdate={onTimeUpdate}
            onSeeked={() => setTime(video.current?.currentTime ?? 0)}
            onError={() => setNoPreview(true)}
          />
        )}
        {noPreview && (
          <div className="tr__state" role="status">
            <p className="tr__state-title">Este video no se puede mostrar acá.</p>
            <p className="tr__state-hint">Igual podés marcar el tramo en la barra y guardarlo.</p>
          </div>
        )}
      </div>

      {probe && (
        <div className="tr__controls">
          <div className="tr__row">
            <IconButton label={playing ? "Pausar" : "Reproducir el tramo"} onClick={togglePlay}>
              {playing ? <IconPause /> : <IconPlay />}
            </IconButton>
            {probe.hasAudio && (
              <IconButton label={mute ? "Volver a poner el sonido" : "Quitar el sonido"} onClick={() => setMute((m) => !m)}>
                {mute ? <IconMuted /> : <IconSound />}
              </IconButton>
            )}
            <span className="tr__time">
              <Digits text={formatTime(time)} />{" "}
              <span className="tr__total">
                / <Digits text={formatTime(duration)} />
              </span>
            </span>
            <div className="tr__spacer" />
            <span className="tr__len">
              Tramo: <Digits text={formatTime(clipLen)} />
            </span>
          </div>

          <div className={`tr__track ${playing ? "is-playing" : ""}`} ref={track} onPointerDown={onTrackDown("seek")} onPointerMove={onTrackMove} onPointerUp={onTrackUp} onPointerCancel={onTrackUp}>
            <div className="tr__rail" />
            <div className="tr__hover" ref={hoverLine} aria-hidden />
            <div className="tr__sel" style={{ left: `${pct(range.start)}%`, width: `${pct(clipLen)}%` }} />
            <div className="tr__head" style={{ transform: `translateX(${pct(time)}cqw)` }} />
            {handle("start", "Inicio", "Arrastrá para marcar el inicio")}
            {handle("end", "Fin", "Arrastrá para marcar el fin")}
          </div>

          <div className={gifOn ? "tr__row tr__row--gif" : "tr__row"}>
            <Button size="s" variant="ghost" onClick={() => mark("start")}>
              Marcar inicio <Keycaps accel="KeyI" size="s" muted />
            </Button>
            {/* One grid item: the mark is an inline grid. */}
            <span className="tr__mark">
              <span>
                <Digits text={formatTime(range.start)} />
              </span>
            </span>
            <Button size="s" variant="ghost" onClick={() => mark("end")}>
              Marcar fin <Keycaps accel="KeyO" size="s" muted />
            </Button>
            <span className="tr__mark">
              <span>
                <Digits text={formatTime(range.end)} />
              </span>
            </span>
            <div className="tr__spacer" />
            {phase.kind === "saved" && (
              <span className="tr__ok" role="status">
                <span className="tr__ok-text" title={phase.path}>
                  Copiado y guardado como {fileName(phase.path)}
                </span>
                <IconButton label="Mostrar en la carpeta" size="s" onClick={() => orTell(appApi.revealPath(phase.path), "No se pudo abrir la carpeta.")}>
                  <IconFolder />
                </IconButton>
              </span>
            )}
            {phase.kind === "gifCopied" && (
              <span className="tr__ok" role="status">
                <span className="tr__ok-text" title={phase.path}>
                  GIF copiado para pegar
                </span>
                <IconButton label="Mostrar en la carpeta" size="s" onClick={() => orTell(appApi.revealPath(phase.path), "No se pudo abrir la carpeta.")}>
                  <IconFolder />
                </IconButton>
              </span>
            )}
            {phase.kind === "error" && (
              <span className="tr__error" role="alert" title={phase.message}>
                {phase.message}
              </span>
            )}
            {gifOn && (
              <Button className="tr__gif" loading={makingGif} disabled={clipLen < MIN_CLIP || busy} onClick={() => void copyGif()}>
                {makingGif ? "Creando GIF…" : "Copiar como GIF"}
              </Button>
            )}
            <Button variant="primary" loading={busy} disabled={clipLen < MIN_CLIP || makingGif} onClick={() => void save()}>
              {busy ? "Guardando…" : mute ? "Guardar sin sonido" : "Guardar tramo"}
            </Button>
          </div>
        </div>
      )}
    </div>
  );
}
