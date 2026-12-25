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
//
// The box is always the widest island. The pill inside it is shaped by one
// number, `--isl-inset` (how far each side comes in), which the same loop
// eases between states: the rim and the pill move on the same frame, nothing
// is laid out again, the canvas keeps its size, and a change of state halfway
// starts from wherever the pill is.

import { Check, Mic, MicOff, Pause, Play, Square, X } from "lucide-react";
import { useEffect, useRef, useState, type CSSProperties } from "react";
import { isLowPower, lessMotion } from "../shared/motion";
import { formatDuration } from "../shared/ui";
import { Envelope, Flow, FramePace, VoiceTrigger, cubicBezier, rimPoint, type Pace } from "./flow";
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
/** The box, as wide as the widest island (paused), and its height. */
const BOX_W = 280;
const BOX_H = 48;
/** Width of the pill in each state. */
const WIDTH: Record<FolderVisualState, number> = { idle: 272, listening: 272, paused: 280, transcribing: 196, done: 148, error: 164 };
const insetFor = (s: FolderVisualState) => (BOX_W - WIDTH[s]) / 2;
/** A change of shape, on the same curve as --spring. */
const MORPH_MS = 290;
const spring = cubicBezier(0.32, 0.72, 0, 1);
/** The pill's own fade and slide out (island.css). */
const EXIT_MS = 300;
/** Time between two pulses while transcribing. */
const PULSE_MS = 420;
/** Laps per second of the green "done" lap: the whole rim is lit within a
 *  second, so it is seen before a pasted dictation leaves (1.4 s after Ctrl+V). */
const LAP_V = 1.4;
/** A delivery that has not been reported by now is not coming. */
const DELIVERY_WAIT_MS = 3000;
const DIM = [20, 64, 62];
const LIGHT = [84, 224, 208];
const GREEN = [110, 231, 150];
const RED_DIM = [96, 36, 32];
const mix = (a: number[], b: number[], k: number) => `rgb(${a.map((v, i) => Math.round(v + (b[i] - v) * k)).join(",")})`;
// The strings a frame needs, made once: nothing is built inside the loop.
const SHADES = 64;
const LIGHT_SHADES = Array.from({ length: SHADES + 1 }, (_, i) => mix(DIM, LIGHT, i / SHADES));
const GREEN_SHADES = Array.from({ length: SHADES + 1 }, (_, i) => mix(DIM, GREEN, i / SHADES));
const ERROR_SHADE = mix(RED_DIM, RED_DIM, 0);
const BAR_SCALES = Array.from({ length: 1001 }, (_, i) => `scaleY(${(i / 1000).toFixed(3)})`);
/** Whether two light arrays hold the same value in every segment. */
const sameLight = (a: ArrayLike<number>, b: ArrayLike<number>) => {
  for (let i = 0; i < b.length; i++) if (a[i] !== b[i]) return false;
  return true;
};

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
  // The text is ready but not delivered yet: still working, so it keeps that
  // face, and the green lap starts when it is known where the text went.
  const waiting = state === "done" && delivery === null;
  const [gaveUp, setGaveUp] = useState(false);
  useEffect(() => {
    setGaveUp(false);
    if (!waiting) return;
    const t = window.setTimeout(() => setGaveUp(true), DELIVERY_WAIT_MS);
    return () => window.clearTimeout(t);
  }, [waiting]);
  const current = { face: waiting && !gaveUp ? ("transcribing" as const) : state, elapsedMs, muted, delivery };
  // On the way out the island keeps what it showed: it only fades and moves.
  const shown = state !== "idle";
  const last = useRef(current);
  if (shown) last.current = current;
  const view = shown ? current : last.current;
  const zoom = islandZoom(scale);
  const boxRef = useRef<HTMLDivElement>(null);
  const canvasRef = useRef<HTMLCanvasElement>(null);
  const barsRef = useRef<HTMLSpanElement>(null);
  // The loop reads the latest props without restarting.
  const live = useRef({ state: view.face, level, muted: view.muted, zoom, onPace });
  live.current = { state: view.face, level, muted: view.muted, zoom, onPace };
  /** The pill's shape; it outlives the loop, so a new dictation can start
   *  from a pill that is still fading out. */
  const morph = useRef({ inset: 0, from: 0, to: 0, t0: 0, hiddenAt: -Infinity });
  // Low power redraws on these changes only (the level is not one of them).
  const stillKey = isLowPower() ? `${view.face}|${view.muted}|${zoom}` : "";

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
    let dpr = 0;
    let k = 0;
    // The canvas is as large as the widest island, so only the zoom or the
    // monitor's pixel ratio can change it. True when it did (and was cleared).
    const resize = (): boolean => {
      const nextDpr = window.devicePixelRatio || 1;
      // The island is drawn with CSS `zoom` (its size): the canvas lives in
      // the island's own, unzoomed px, and its pixels follow the zoom so the
      // light stays sharp.
      const nextK = live.current.zoom;
      if (nextDpr === dpr && nextK === k) return false;
      dpr = nextDpr;
      k = nextK;
      canvas.width = Math.round((BOX_W + 2 * PAD) * dpr * k);
      canvas.height = Math.round((BOX_H + 2 * PAD) * dpr * k);
      canvas.style.width = `${BOX_W + 2 * PAD}px`;
      canvas.style.height = `${BOX_H + 2 * PAD}px`;
      return true;
    };
    const m = morph.current;
    // A pill that is gone comes in at its own width; one still fading out
    // morphs from where it is.
    let entering = performance.now() - m.hiddenAt > EXIT_MS;
    const shape = (inset: number) => {
      m.inset = inset;
      box.style.setProperty("--isl-inset", `${inset}px`);
    };
    // The rim of the current shape, worked out again only while it morphs.
    const n = flow.segments;
    const xs = new Float64Array(n + 1);
    const ys = new Float64Array(n + 1);
    const point = { x: 0, y: 0 };
    let tracedAt = -1;
    const trace = () => {
      const iw = BOX_W - 2 * m.inset - 1.5;
      for (let i = 0; i <= n; i++) {
        rimPoint(i / n, iw, BOX_H - 1.5, point);
        xs[i] = PAD + 0.75 + m.inset + point.x;
        ys[i] = PAD + 0.75 + point.y;
      }
      tracedAt = m.inset;
    };
    // The picture on the canvas. A pause, an error, the end of "done", silence
    // and reduced motion each hold one still picture: a frame that would draw
    // the same one again leaves the canvas alone (the voice bars still move).
    let drawn = false;
    let drawnPhase: FolderVisualState | null = null;
    let drawnSteady = 0;
    let drawnInset = 0;
    const drawnLight = new Float64Array(n);
    const drawnGreen = new Float64Array(n);

    const pace = new FramePace();
    const frame = (now: number) => {
      if (!still) pace.frame(now);
      const dt = Math.max(0, Math.min(50, now - last));
      last = now;
      const s = live.current;
      if (s.state !== phase) {
        // The voice's pulses finish their run into "transcribing", and the
        // working ones into the green lap: the light never blinks out.
        const carries = (s.state === "transcribing" && phase === "listening") || (s.state === "done" && phase === "transcribing");
        if (!carries) flow.clear();
        phase = s.state;
        since = 0;
        // The first working pulse leaves at once: no dark gap after stop.
        acc = PULSE_MS;
        lapAt = null;
        if (phase === "done") flow.emit({ a: 1, v: LAP_V, green: true, hold: true });
      }
      const to = insetFor(s.state);
      if (entering || (reduced && to !== m.inset)) {
        entering = false;
        m.to = to;
        shape(to);
      } else {
        if (to !== m.to) {
          m.from = m.inset;
          m.to = to;
          m.t0 = now - dt;
        }
        if (m.inset !== to) {
          const p = spring((now - m.t0) / MORPH_MS);
          shape(p >= 1 ? to : m.from + (to - m.from) * p);
        }
      }
      since += dt;
      const voice = env.step(phase === "listening" && !s.muted ? s.level : 0, dt);
      if (!reduced) {
        if (phase === "listening" && trigger.step(voice, now)) flow.emit({ a: 0.55 + voice * 0.5, v: 0.2 });
        if (phase === "transcribing") {
          acc += dt;
          if (acc >= PULSE_MS) {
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
          (bars[i] as HTMLElement).style.transform = BAR_SCALES[Math.round(k * 1000)];
        }
      }

      const cleared = resize();
      const { light, green } = flow;
      const steady = reduced && (phase === "listening" || phase === "transcribing") ? 0.35 : phase === "paused" ? 0.12 : 0;
      const same = drawn && drawnPhase === phase && drawnSteady === steady && drawnInset === m.inset && sameLight(drawnLight, light) && sameLight(drawnGreen, green);
      if (cleared || !same) {
        drawn = true;
        drawnPhase = phase;
        drawnSteady = steady;
        drawnInset = m.inset;
        drawnLight.set(light);
        drawnGreen.set(green);
        if (tracedAt !== m.inset) trace();
        ctx.setTransform(dpr * k, 0, 0, dpr * k, 0, 0);
        ctx.clearRect(0, 0, BOX_W + 2 * PAD, BOX_H + 2 * PAD);
        ctx.lineCap = "round";
        for (let i = 0; i < n; i++) {
          const l = Math.max(light[i], steady);
          const g = green[i];
          const lv = Math.max(l, g);
          ctx.strokeStyle = phase === "error" ? ERROR_SHADE : g > l ? GREEN_SHADES[Math.round(g * SHADES)] : LIGHT_SHADES[Math.round(l * SHADES)];
          ctx.lineWidth = 1 + lv * 2.4;
          ctx.beginPath();
          ctx.moveTo(xs[i], ys[i]);
          ctx.lineTo(xs[i + 1], ys[i + 1]);
          ctx.stroke();
        }
      }
      if (!still) raf = requestAnimationFrame(frame);
    };
    // A canvas the browser lost and hands back (a GPU reset) is blank: the
    // next frame draws the rim again, even when nothing else changed.
    const restored = () => {
      drawn = false;
    };
    const hidden = () => pace.pause();
    document.addEventListener("visibilitychange", hidden);
    canvas.addEventListener("contextrestored", restored);
    // With no loop, a move to a monitor with another pixel ratio has to ask
    // for the redraw itself.
    let density: MediaQueryList | undefined;
    const watchDensity = () => {
      density?.removeEventListener?.("change", redraw);
      density = window.matchMedia?.(`(resolution: ${window.devicePixelRatio || 1}dppx)`);
      density?.addEventListener?.("change", redraw);
    };
    function redraw() {
      frame(performance.now());
      watchDensity();
    }
    if (still) {
      redraw();
    } else raf = requestAnimationFrame(frame);
    return () => {
      cancelAnimationFrame(raf);
      density?.removeEventListener?.("change", redraw);
      canvas.removeEventListener("contextrestored", restored);
      document.removeEventListener("visibilitychange", hidden);
      // A loop that never drew a frame left no shape to morph from.
      if (!entering) m.hiddenAt = performance.now();
      const ran = pace.summary();
      if (ran) live.current.onPace?.(ran);
    };
  }, [shown, stillKey]);

  const face = view.face;
  const capturing = face === "listening" || face === "paused";
  return (
    <div
      ref={boxRef}
      className="isl"
      style={{ "--isl-zoom": zoom } as CSSProperties}
      data-state={face}
      data-shown={shown}
      aria-hidden={!shown}
      role="status"
      aria-label={LABEL[face]}
      title={onDragStart ? "Arrastrá para mover" : undefined}
      onPointerDown={(e) => {
        if (e.button !== 0 || (e.target as Element).closest("button")) return;
        onDragStart?.();
      }}
    >
      {/* The pill: two halves that slide apart or together, and a strip over
          their join. Shadows and all, with nothing to lay out again. */}
      <span className="isl__half" aria-hidden="true">
        <i />
      </span>
      <span className="isl__half isl__half--right" aria-hidden="true">
        <i />
      </span>
      <span className="isl__seam" aria-hidden="true" />
      <canvas ref={canvasRef} className="isl__rim" aria-hidden="true" />
      <div className="isl__body" key={capturing ? "capture" : face}>
        {capturing && (
          <>
            {face === "paused" ? (
              <span className="isl__tag">
                <Pause size={14} aria-hidden /> En pausa
              </span>
            ) : view.muted ? (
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
            <span className="isl__time" aria-hidden="true">{formatDuration(view.elapsedMs)}</span>
            <span className="isl__keys">
              <button type="button" className="isl__key" tabIndex={-1} aria-label={view.muted ? "Activar micrófono" : "Silenciar"} title={view.muted ? "Activar micrófono" : "Silenciar"} onClick={() => onMute(!view.muted)}>
                {view.muted ? <MicOff size={16} /> : <Mic size={16} />}
              </button>
              <button
                type="button"
                className="isl__key"
                tabIndex={-1}
                aria-label={face === "paused" ? "Reanudar" : "Pausar"}
                title={face === "paused" ? "Reanudar" : "Pausar"}
                onClick={() => (face === "paused" ? onResume() : onPause())}
              >
                {face === "paused" ? <Play size={16} /> : <Pause size={16} />}
              </button>
              <button type="button" className="isl__key isl__key--stop" tabIndex={-1} aria-label="Detener y transcribir" title="Detener y transcribir" onClick={onStop}>
                <Square size={12} fill="currentColor" />
              </button>
            </span>
          </>
        )}
        {face === "transcribing" && <span className="isl__label">Transcribiendo</span>}
        {face === "done" && (
          <span className="isl__label isl__label--done">
            <Check size={16} aria-hidden /> {doneText(view.delivery)}
          </span>
        )}
        {face === "error" && (
          <span className="isl__label isl__label--error">
            <X size={16} aria-hidden /> No se pudo
          </span>
        )}
      </div>
    </div>
  );
}
