// The dictation island (approved design, "Isla: la luz «Flujo»"): a black
// pill that hangs from the top of the screen while you dictate. Its border
// carries the turquoise Flujo light (flow.ts): a pulse each time you start
// speaking, even pulses while transcribing, one green lap when it is done.
// It is gone when nothing is happening.
//
// The light runs on a canvas in one requestAnimationFrame loop, only while
// the island is shown; the voice is smoothed so nothing flickers, and the rim
// is drawn again only when its picture changes. In "Bajo consumo" there is no
// loop: the rim is drawn once for each state.

import { Check, Mic, MicOff, Pause, Play, Square, X } from "lucide-react";
import { useEffect, useRef, type CSSProperties } from "react";
import { isLowPower, lessMotion } from "../shared/motion";
import { formatDuration } from "../shared/ui";
import { Envelope, Flow, FramePace, VoiceTrigger, rimPoint, type Pace } from "./flow";
import type { FolderVisualState } from "./Folder";
import type { DeliveryOutcome } from "./logic";
import "./island.css";

export interface IslandProps {
  state: FolderVisualState;
  elapsedMs: number;
  muted: boolean;
  /** 0..1 microphone level, at most 20 times per second. */
  level: number;
  delivery: DeliveryOutcome | null;
  onStop: () => void;
  onPause: () => void;
  onResume: () => void;
  onMute: (muted: boolean) => void;
  /** A press on the body (not a key): the window starts moving with the cursor. */
  onDragStart?: () => void;
  /** Size chosen in Apariencia (`islandScale`), 1 = full size. */
  scale?: number;
  /** How smooth the light ran, once it is gone (not in Liviano: no loop). */
  onPace?: (pace: Pace) => void;
}

/** Island size range. Below 85 % its text and keys stop being legible; above
 * 130 % it stops reading as a small pill at the top of the screen. */
export const ISLAND_SCALE = { min: 0.85, max: 1.3 } as const;

export function islandZoom(scale: number | undefined): number {
  if (scale === undefined || !Number.isFinite(scale)) return 1;
  return Math.min(ISLAND_SCALE.max, Math.max(ISLAND_SCALE.min, scale));
}

const BARS = 12;
/** Bell shape of the voice bars: tall in the middle, short at the ends. */
const BELL = Array.from({ length: BARS }, (_, i) => Math.sin(((i + 0.5) / BARS) * Math.PI));
const PAD = 6;
const DIM = [20, 64, 62];
const LIGHT = [84, 224, 208];
const GREEN = [110, 231, 150];
const RED_DIM = [96, 36, 32];
const mix = (a: number[], b: number[], k: number) => `rgb(${a.map((v, i) => Math.round(v + (b[i] - v) * k)).join(",")})`;
/** Whether two light arrays hold the same value in every segment. */
const sameLight = (a: number[], b: number[]) => a.length === b.length && a.every((v, i) => v === b[i]);

const LABEL: Record<FolderVisualState, string> = {
  idle: "",
  listening: "Dictado: escuchando",
  paused: "Dictado en pausa",
  transcribing: "Transcribiendo",
  done: "Dictado terminado",
  error: "El dictado no pudo terminar",
};

function doneText(d: DeliveryOutcome | null): string {
  if (d === "pasted") return "Pegado";
  if (d === "copied") return "Copiado";
  return "Listo";
}

export function Island({ state, elapsedMs, muted, level, delivery, onStop, onPause, onResume, onMute, onDragStart, scale, onPace }: IslandProps) {
  const shown = state !== "idle";
  const boxRef = useRef<HTMLDivElement>(null);
  const canvasRef = useRef<HTMLCanvasElement>(null);
  const barsRef = useRef<HTMLSpanElement>(null);
  // The loop reads the latest props without restarting.
  const live = useRef({ state, level, muted, onPace });
  live.current = { state, level, muted, onPace };
  // Low power redraws on these changes only (the level is not one of them).
  const stillKey = isLowPower() ? `${state}|${muted}` : "";

  useEffect(() => {
    if (!shown) return;
    const box = boxRef.current;
    const canvas = canvasRef.current;
    const ctx = canvas?.getContext?.("2d") ?? null;
    if (!box || !canvas || !ctx) return;
    const still = isLowPower();
    const reduced = lessMotion();
    const flow = new Flow(160);
    const env = new Envelope();
    const trigger = new VoiceTrigger();
    let phase: FolderVisualState | null = null;
    let since = 0;
    let acc = 0;
    let lapAt: number | null = null;
    let last = performance.now();
    let raf = 0;
    let w = 0;
    let h = 0;
    const dpr = window.devicePixelRatio || 1;
    let k = 1;
    // True when the canvas changed size, which also clears it.
    const resize = (): boolean => {
      // The island is drawn with CSS `zoom` (its size): the canvas lives in
      // the island's own, unzoomed px, and its pixels follow the zoom so the
      // light stays sharp.
      const lw = box.offsetWidth;
      const lh = box.offsetHeight;
      const vw = box.getBoundingClientRect().width;
      const nk = lw > 0 && vw > 0 ? vw / lw : 1;
      if (Math.abs(lw - w) < 0.5 && Math.abs(lh - h) < 0.5 && Math.abs(nk - k) < 0.01) return false;
      w = lw;
      h = lh;
      k = nk;
      canvas.width = Math.round((w + 2 * PAD) * dpr * k);
      canvas.height = Math.round((h + 2 * PAD) * dpr * k);
      canvas.style.width = `${w + 2 * PAD}px`;
      canvas.style.height = `${h + 2 * PAD}px`;
      return true;
    };
    // The picture on the canvas. A pause, an error, the end of "done", silence
    // and reduced motion each hold one still picture: a frame that would draw
    // the same one again leaves the canvas alone (the voice bars still move).
    let drawn: { phase: FolderVisualState | null; steady: number; light: number[]; green: number[] } | null = null;

    const pace = new FramePace();
    const frame = (now: number) => {
      if (!still) pace.frame(now);
      const dt = Math.min(50, now - last);
      last = now;
      const s = live.current;
      if (s.state !== phase) {
        phase = s.state;
        since = 0;
        acc = 0;
        lapAt = null;
        flow.clear();
        if (phase === "done") flow.emit({ a: 1, v: 0.9, green: true, hold: true });
      }
      since += dt;
      const voice = env.step(phase === "listening" && !s.muted ? s.level : 0, dt);
      if (!reduced) {
        if (phase === "listening" && trigger.step(voice, now)) flow.emit({ a: 0.55 + voice * 0.5, v: 0.2 });
        if (phase === "transcribing") {
          acc += dt;
          if (acc >= 420) {
            acc = 0;
            flow.emit({ a: 0.5, v: 0.42, decay: 1 });
          }
        }
        if (phase === "done" && flow.lapDone && lapAt === null) lapAt = since;
        if (lapAt !== null) flow.base = 0.85 * Math.min(1, (since - lapAt) / 250);
        flow.tick(dt);
      } else {
        flow.tick(0);
        flow.base = phase === "done" ? 0.85 : 0;
      }

      // Voice bars: the smoothed level times a fixed bell, with a slow sway.
      const bars = barsRef.current?.children;
      if (bars) {
        for (let i = 0; i < bars.length; i++) {
          const sway = reduced ? 1 : 0.78 + 0.22 * Math.sin(now / 300 + i * 1.3);
          const k = 0.22 + BELL[i] * voice * 0.78 * sway;
          (bars[i] as HTMLElement).style.transform = `scaleY(${k.toFixed(3)})`;
        }
      }

      const cleared = resize();
      const light = flow.levels();
      const green = flow.greens();
      const steady = reduced && (phase === "listening" || phase === "transcribing") ? 0.35 : phase === "paused" ? 0.12 : 0;
      const same = drawn !== null && drawn.phase === phase && drawn.steady === steady && sameLight(drawn.light, light) && sameLight(drawn.green, green);
      if (cleared || !same) {
        drawn = { phase, steady, light, green };
        ctx.setTransform(dpr * k, 0, 0, dpr * k, 0, 0);
        ctx.clearRect(0, 0, w + 2 * PAD, h + 2 * PAD);
        if (w > 0 && h > 0) {
          const n = light.length;
          const iw = w - 1.5;
          const ih = h - 1.5;
          ctx.lineCap = "round";
          let p0 = rimPoint(0, iw, ih);
          for (let i = 0; i < n; i++) {
            const p1 = rimPoint((i + 1) / n, iw, ih);
            const l = Math.max(light[i], steady);
            const g = green[i];
            const lv = Math.max(l, g);
            ctx.strokeStyle = phase === "error" ? mix(RED_DIM, RED_DIM, 0) : g > l ? mix(DIM, GREEN, g) : mix(DIM, LIGHT, l);
            ctx.lineWidth = 1 + lv * 2.4;
            ctx.beginPath();
            ctx.moveTo(PAD + 0.75 + p0.x, PAD + 0.75 + p0.y);
            ctx.lineTo(PAD + 0.75 + p1.x, PAD + 0.75 + p1.y);
            ctx.stroke();
            p0 = p1;
          }
        }
      }
      if (!still) raf = requestAnimationFrame(frame);
    };
    // Drawn once per state when still, but the width follows the state with
    // a transition: draw again once it ends, or the rim keeps the old size.
    const resized = (e: Event) => {
      if (e.target === box) frame(performance.now());
    };
    // A canvas the browser lost and hands back (a GPU reset) is blank: the
    // next frame draws the rim again, even when nothing else changed.
    const restored = () => {
      drawn = null;
    };
    const hidden = () => pace.pause();
    document.addEventListener("visibilitychange", hidden);
    canvas.addEventListener("contextrestored", restored);
    if (still) {
      frame(performance.now());
      box.addEventListener("transitionend", resized);
    } else raf = requestAnimationFrame(frame);
    return () => {
      cancelAnimationFrame(raf);
      box.removeEventListener("transitionend", resized);
      canvas.removeEventListener("contextrestored", restored);
      document.removeEventListener("visibilitychange", hidden);
      const ran = pace.summary();
      if (ran) live.current.onPace?.(ran);
    };
  }, [shown, stillKey]);

  const capturing = state === "listening" || state === "paused";
  return (
    <div
      ref={boxRef}
      className="isl"
      style={{ "--isl-zoom": islandZoom(scale) } as CSSProperties}
      data-state={state}
      data-shown={shown}
      aria-hidden={!shown}
      role="status"
      aria-label={LABEL[state]}
      title={onDragStart ? "Arrastrá para mover" : undefined}
      onPointerDown={(e) => {
        if (e.button !== 0 || (e.target as Element).closest("button")) return;
        onDragStart?.();
      }}
    >
      <canvas ref={canvasRef} className="isl__rim" aria-hidden="true" />
      <div className="isl__body" key={capturing ? "capture" : state}>
        {capturing && (
          <>
            {state === "paused" ? (
              <span className="isl__tag">
                <Pause size={14} aria-hidden /> En pausa
              </span>
            ) : muted ? (
              <span className="isl__tag">
                <MicOff size={14} aria-hidden /> Silenciado
              </span>
            ) : (
              <span ref={barsRef} className="isl__bars" aria-hidden="true">
                {BELL.map((_, i) => (
                  <i key={i} style={{ "--i": i } as CSSProperties} />
                ))}
              </span>
            )}
            {/* Kept out of the live region: it changes every second and would be read out each time. */}
            <span className="isl__time" aria-hidden="true">{formatDuration(elapsedMs)}</span>
            <span className="isl__keys">
              <button type="button" className="isl__key" tabIndex={-1} aria-label={muted ? "Activar micrófono" : "Silenciar"} title={muted ? "Activar micrófono" : "Silenciar"} onClick={() => onMute(!muted)}>
                {muted ? <MicOff size={16} /> : <Mic size={16} />}
              </button>
              <button
                type="button"
                className="isl__key"
                tabIndex={-1}
                aria-label={state === "paused" ? "Reanudar" : "Pausar"}
                title={state === "paused" ? "Reanudar" : "Pausar"}
                onClick={() => (state === "paused" ? onResume() : onPause())}
              >
                {state === "paused" ? <Play size={16} /> : <Pause size={16} />}
              </button>
              <button type="button" className="isl__key isl__key--stop" tabIndex={-1} aria-label="Detener y transcribir" title="Detener y transcribir" onClick={onStop}>
                <Square size={12} fill="currentColor" />
              </button>
            </span>
          </>
        )}
        {state === "transcribing" && <span className="isl__label">Transcribiendo</span>}
        {state === "done" && (
          <span className="isl__label isl__label--done">
            <Check size={16} aria-hidden /> {doneText(delivery)}
          </span>
        )}
        {state === "error" && (
          <span className="isl__label isl__label--error">
            <X size={16} aria-hidden /> No se pudo
          </span>
        )}
      </div>
    </div>
  );
}
