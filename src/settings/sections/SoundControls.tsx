// Sonidos: the two controls under "Sonidos de grabación". Listening lights
// the half that plays; the volume is a row of bars that light up to the
// level, like a meter, set by pointing or with the arrows.

import { Play, Square, Volume1, Volume2, VolumeX } from "lucide-react";
import { useEffect, useRef, useState, type KeyboardEvent, type PointerEvent } from "react";

const PLAYING_MS = 600;
const BARS = 10;

export function ListenPair({ onPlay }: { onPlay: (start: boolean) => void }) {
  const [playing, setPlaying] = useState<"start" | "end" | null>(null);
  const timer = useRef<number>(undefined);
  useEffect(() => () => window.clearTimeout(timer.current), []);
  const play = (which: "start" | "end") => {
    onPlay(which === "start");
    setPlaying(which);
    window.clearTimeout(timer.current);
    timer.current = window.setTimeout(() => setPlaying(null), PLAYING_MS);
  };
  const half = (which: "start" | "end", label: string, text: string, icon: React.ReactNode) => (
    <button
      type="button"
      className={`listen-pair__btn${playing === which ? " is-playing" : ""}`}
      aria-label={label}
      onClick={() => play(which)}
    >
      {icon}
      {text}
    </button>
  );
  return (
    <div className="listen-pair" role="group" aria-label="Escuchar el par elegido">
      {half("start", "Escuchar el inicio", "Inicio", <Play size={13} aria-hidden />)}
      {half("end", "Escuchar el fin", "Fin", <Square size={11} aria-hidden />)}
    </div>
  );
}

const describe = (v: number) => (v === 0 ? "Sin sonido" : `${v} %`);

/** Volume 0-100 in steps of 10: `onChange` while moving, `onCommit` once
 *  it settles (on release, or right away from the keyboard). */
export function VolumeMeter({ value, onChange, onCommit }: { value: number; onChange: (v: number) => void; onCommit: (v: number) => void }) {
  const ref = useRef<HTMLDivElement>(null);
  const live = useRef(value);
  live.current = value;
  const lit = Math.round(value / 10);

  const fromX = (x: number) => {
    const r = ref.current?.getBoundingClientRect();
    if (!r || r.width === 0) return live.current;
    return Math.round(Math.min(1, Math.max(0, (x - r.left) / r.width)) * BARS) * 10;
  };
  const set = (v: number) => {
    live.current = v;
    onChange(v);
  };

  const down = (e: PointerEvent<HTMLDivElement>) => {
    const bar = (e.target as HTMLElement).closest<HTMLElement>(".vol-bar");
    set(bar ? Number(bar.dataset.level) : fromX(e.clientX));
    const move = (m: globalThis.PointerEvent) => set(fromX(m.clientX));
    const up = () => {
      window.removeEventListener("pointermove", move);
      window.removeEventListener("pointerup", up);
      onCommit(live.current);
    };
    window.addEventListener("pointermove", move);
    window.addEventListener("pointerup", up);
  };

  const key = (e: KeyboardEvent<HTMLDivElement>) => {
    const step = { ArrowRight: 10, ArrowUp: 10, ArrowLeft: -10, ArrowDown: -10 }[e.key];
    let next: number | null = null;
    if (step !== undefined) next = Math.min(100, Math.max(0, Math.round(value / 10) * 10 + step));
    if (e.key === "Home") next = 0;
    if (e.key === "End") next = 100;
    if (next === null) return;
    e.preventDefault();
    set(next);
    onCommit(next);
  };

  const Icon = value === 0 ? VolumeX : value < 50 ? Volume1 : Volume2;
  return (
    <div className="vol">
      <Icon size={16} aria-hidden className="vol__icon" />
      <div
        ref={ref}
        className="vol__meter"
        role="slider"
        tabIndex={0}
        aria-label="Volumen"
        aria-valuemin={0}
        aria-valuemax={100}
        aria-valuenow={value}
        aria-valuetext={describe(value)}
        onPointerDown={down}
        onKeyDown={key}
      >
        {Array.from({ length: BARS }, (_, i) => (
          <span key={i} className={`vol-bar${i < lit ? " is-lit" : ""}`} data-level={(i + 1) * 10} style={{ height: `${6 + i * 1.8}px` }} />
        ))}
      </div>
      <span className="vol__value">{describe(value)}</span>
    </div>
  );
}
