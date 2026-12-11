// "Recortar video": mark the start and end, save only that part.
// Keys: Espacio reproduce/pausa · I marca el inicio · O marca el fin ·
// ←/→ mueven 0,1 s (Shift: 1 s) · Enter guarda · Escape cierra.
// With the optional "Copiar como GIF" on, a button copies the span as a GIF.

import { convertFileSrc } from "@tauri-apps/api/core";
import { getCurrentWindow } from "@tauri-apps/api/window";
import { useCallback, useEffect, useRef, useState, type PointerEvent as RPointerEvent } from "react";
import { app as appApi, recording } from "../shared/api";
import { useSettings } from "../shared/bootstrap";
import { orTell } from "../shared/tell";
import { RpcError } from "../shared/rpc";
import { Button, IconButton, Keycaps, Spinner } from "../shared/ui";
import { Digits } from "../recbar/Digits";
import { IconClose, IconFolder, IconPause, IconPlay, IconScissors } from "../recbar/icons";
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
  const dragging = useRef<"start" | "end" | "seek" | null>(null);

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

  const seek = useCallback((t: number) => {
    const v = video.current;
    if (!v) return;
    v.currentTime = Math.min(Math.max(t, 0), duration || v.duration || 0);
    setTime(v.currentTime);
  }, [duration]);

  const togglePlay = useCallback(() => {
    const v = video.current;
    if (!v) return;
    if (v.paused) {
      // Play inside the chosen part.
      if (v.currentTime < range.start || v.currentTime >= range.end - 0.05) v.currentTime = range.start;
      void v.play().catch(() => {});
    } else {
      v.pause();
    }
  }, [range]);

  const save = useCallback(async () => {
    if (phase.kind === "saving" || phase.kind === "gif" || !probe) return;
    videoPause();
    setPhase({ kind: "saving" });
    try {
      const r = await recording.trim(path, range.start, range.end);
      setPhase({ kind: "saved", path: r.path });
    } catch (e) {
      setPhase({ kind: "error", message: e instanceof RpcError ? e.message : "No se pudo recortar el video." });
    }
  }, [phase.kind, probe, path, range]);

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
      if (!probe) return;
      const k = e.key.toLowerCase();
      // A focused control handles its own activation keys: Enter on
      // "Copiar como GIF" must not run "Guardar tramo".
      if ((k === "enter" || k === " ") && e.target instanceof Element && e.target.closest("button, a, input, textarea, select")) return;
      if (k === " ") {
        e.preventDefault();
        togglePlay();
      } else if (k === "i") {
        setRange((r) => setHandle(r, "start", time, duration));
      } else if (k === "o") {
        setRange((r) => setHandle(r, "end", time, duration));
      } else if (k === "arrowleft" || k === "arrowright") {
        e.preventDefault();
        const step = (e.shiftKey ? 1 : 0.1) * (k === "arrowleft" ? -1 : 1);
        seek(time + step);
      } else if (k === "enter") {
        e.preventDefault();
        void save();
      } else if (k === "escape") {
        close();
      }
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [probe, time, duration, togglePlay, seek, save]);

  // Stop at the end mark while previewing the selection.
  const onTimeUpdate = () => {
    const v = video.current;
    if (!v) return;
    if (!v.paused && v.currentTime >= range.end) {
      v.pause();
      v.currentTime = range.end;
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

  const pct = (t: number) => (duration > 0 ? (t / duration) * 100 : 0);
  const clipLen = range.end - range.start;
  const busy = phase.kind === "saving";
  const makingGif = phase.kind === "gif";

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
            onClick={togglePlay}
            onPlay={() => setPlaying(true)}
            onPause={() => setPlaying(false)}
            onTimeUpdate={onTimeUpdate}
            onSeeked={() => setTime(video.current?.currentTime ?? 0)}
          />
        )}
      </div>

      {probe && (
        <div className="tr__controls">
          <div className="tr__row">
            <IconButton label={playing ? "Pausar" : "Reproducir el tramo"} onClick={togglePlay}>
              {playing ? <IconPause /> : <IconPlay />}
            </IconButton>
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
            <button
              type="button"
              className="tr__handle tr__handle--start"
              style={{ left: `${pct(range.start)}%` }}
              aria-label={`Inicio ${formatTime(range.start)}`}
              title="Arrastrá para marcar el inicio"
              onPointerDown={onTrackDown("start")}
            />
            <button
              type="button"
              className="tr__handle tr__handle--end"
              style={{ left: `${pct(range.end)}%` }}
              aria-label={`Fin ${formatTime(range.end)}`}
              title="Arrastrá para marcar el fin"
              onPointerDown={onTrackDown("end")}
            />
          </div>

          <div className={gifOn ? "tr__row tr__row--gif" : "tr__row"}>
            <Button size="s" variant="ghost" onClick={() => setRange((r) => setHandle(r, "start", time, duration))}>
              Marcar inicio <Keycaps accel="KeyI" size="s" muted />
            </Button>
            {/* One grid item: the mark is an inline grid. */}
            <span className="tr__mark">
              <span>
                <Digits text={formatTime(range.start)} />
              </span>
            </span>
            <Button size="s" variant="ghost" onClick={() => setRange((r) => setHandle(r, "end", time, duration))}>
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
              {busy ? "Guardando…" : "Guardar tramo"}
            </Button>
          </div>
        </div>
      )}
    </div>
  );
}
