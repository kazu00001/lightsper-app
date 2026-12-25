// Recording controls: time, pause, photo, draw, stop, cancel. Never takes
// focus and is excluded from the video (Rust side).
//
// Look (approved "barra de grabación" v3): a matte black capsule. Pause, photo
// and draw sit in one sunken track; Detener is a round shutter with a light
// turning round its ring while it records; the X is a small circle that turns
// into a bin with a draining ring while it asks to discard.

import { emit } from "@tauri-apps/api/event";
import { useEffect, useLayoutEffect, useRef, useState, type ReactElement } from "react";
import { recording } from "../shared/api";
import { isLowPower, lessMotion } from "../shared/motion";
import { on } from "../shared/rpc";
import { formatDuration } from "../shared/ui";
import type { Tool } from "../recframe/draw";
import {
  IconArrow,
  IconBin,
  IconClose,
  IconEllipse,
  IconEraser,
  IconHighlighter,
  IconPause,
  IconPen,
  IconPhoto,
  IconPlay,
  IconRect,
  IconUndo,
} from "./icons";
import { Digits } from "./Digits";
import { elapsedNow, EVENT_PEN, EVENT_STATE, recInternal, type PenEvent, type RecState } from "./recApi";

const TOOLBOX: { tool: Tool; label: string; Icon: () => ReactElement }[] = [
  { tool: "pen", label: "Lápiz", Icon: IconPen },
  { tool: "highlighter", label: "Resaltador", Icon: IconHighlighter },
  { tool: "arrow", label: "Flecha", Icon: IconArrow },
  { tool: "rect", label: "Rectángulo", Icon: IconRect },
  { tool: "ellipse", label: "Elipse", Icon: IconEllipse },
];

/** Pen colors come from theme tokens (resolved to real colors for the canvas). */
// Four clearly different inks (turquoise and paused yellow are too close to pair).
const PENS = [
  ["--st-recording", "Rojo"],
  ["--accent", "Turquesa"],
  ["--st-ready", "Verde"],
  ["--st-transcribing", "Celeste"],
] as const;

/** How long the discard ask waits for the second tap; the ring empties in this time. */
export const DISCARD_MS = 3000;
/** How long the tools take to fold back (recbar.css .rb__drawer) before they leave the page. */
const FOLD_MS = 340;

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
  // The drawing tools unfold inside the track: mounted folded, opened once the
  // window fits them, folded back, then unmounted.
  const [toolsMounted, setToolsMounted] = useState(false);
  const [open, setOpen] = useState(false);
  const root = useRef<HTMLDivElement>(null);
  // Dragging the bar by its body. One move in flight at a time: Rust reads
  // the cursor itself, so skipped moves lose nothing.
  const dragging = useRef(false);
  const moving = useRef(false);
  const dragStart = (e: React.PointerEvent<HTMLDivElement>) => {
    if (e.button !== 0 || (e.target as Element).closest("button, a, input, select, [role='slider']")) return;
    dragging.current = true;
    e.currentTarget.setPointerCapture?.(e.pointerId);
    void recInternal.barDrag("start").catch(() => {});
  };
  const dragMove = () => {
    if (!dragging.current || moving.current) return;
    moving.current = true;
    void recInternal
      .barDrag("move")
      .catch(() => {})
      .finally(() => (moving.current = false));
  };
  const dragEnd = () => {
    if (!dragging.current) return;
    dragging.current = false;
    void recInternal.barDrag("end").catch(() => {});
  };
  const drawer = useRef<HTMLDivElement>(null);
  const drawerRow = useRef<HTMLDivElement>(null);
  const label = useRef<HTMLSpanElement>(null);
  const labelRow = useRef<HTMLSpanElement>(null);
  const wantOpen = useRef(false);
  const reportRef = useRef<() => void>(() => {});

  useEffect(() => {
    // Listen, then ask. The page loads while the recording starts, so a state
    // event can land before the reply; the event is newer, so the reply is
    // dropped (and so is one that lands after this effect is gone).
    let stale = false;
    const off = on<RecState>(EVENT_STATE, (x) => {
      stale = true;
      setS(x);
      setRecvAt(performance.now());
      setNow(performance.now());
      if (x.phase === "idle" || x.phase === "finishing") setConfirmCancel(false);
    });
    void recording
      .state()
      .then((x) => {
        if (stale) return;
        setS(x as RecState);
        setRecvAt(performance.now());
      })
      .catch(() => {});
    return () => {
      stale = true;
      off();
    };
  }, []);

  // The clock text updates 4×/s only while the clock runs.
  const running = s.phase === "recording" && s.ticking !== false;
  useEffect(() => {
    if (!running) return;
    const id = window.setInterval(() => setNow(performance.now()), 250);
    return () => window.clearInterval(id);
  }, [running]);

  // Fit the window to the bar. While the tools unfold or fold, the window
  // takes the larger of the two sizes at once (the bar sits at its left and
  // Rust keeps the window's left edge, so the tools unfold to the right),
  // so it is resized once per change instead of on every frame.
  useLayoutEffect(() => {
    const el = root.current;
    if (!el) return;
    let last = 0;
    let lastH = 0;
    const report = () => {
      const r = el.getBoundingClientRect();
      const want = wantOpen.current;
      const delta = (box: HTMLElement | null, row: HTMLElement | null) => (box ? (want && row ? row.offsetWidth : 0) - box.offsetWidth : 0);
      const now = Math.ceil(r.width) + 2;
      const target = Math.ceil(r.width + delta(drawer.current, drawerRow.current) + delta(label.current, labelRow.current)) + 2;
      // Growing: the final size right away. Shrinking: keep it until the bar has folded.
      const w = target < last && now > target ? last : target;
      const h = Math.ceil(r.height) + 2;
      if (Math.abs(w - last) <= 1 && h === lastH) return;
      last = w;
      lastH = h;
      void recInternal.barSize(w, h).catch(() => {});
    };
    reportRef.current = report;
    const ro = new ResizeObserver(report);
    ro.observe(el);
    report();
    return () => ro.disconnect();
  }, []);

  useEffect(() => {
    if (s.drawMode) {
      setToolsMounted(true);
      return;
    }
    setOpen(false);
    const t = window.setTimeout(() => setToolsMounted(false), FOLD_MS);
    return () => window.clearTimeout(t);
  }, [s.drawMode]);

  // With the tools in the page (still folded), size the window for them, then
  // unfold them once it has grown, so the bar never opens past its window.
  useLayoutEffect(() => {
    wantOpen.current = s.drawMode;
    reportRef.current();
    if (!s.drawMode || !toolsMounted) return;
    let done = false;
    const go = () => {
      if (done) return;
      done = true;
      setOpen(true);
    };
    window.addEventListener("resize", go, { once: true });
    const t = window.setTimeout(go, 120);
    return () => {
      window.removeEventListener("resize", go);
      window.clearTimeout(t);
    };
  }, [s.drawMode, toolsMounted]);

  useEffect(() => {
    if (!confirmCancel) return;
    const t = window.setTimeout(() => setConfirmCancel(false), DISCARD_MS);
    return () => window.clearTimeout(t);
  }, [confirmCancel]);

  const sendPen = (next: { index?: number; tool?: Tool; action?: PenEvent["action"] } = {}) => {
    const ev: PenEvent = { tool: next.tool ?? tool, color: cssVar(PENS[next.index ?? pen][0]), action: next.action };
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
  const look = confirmCancel ? "confirm" : running ? "rec" : "still";

  return (
    <div
      className="rb"
      ref={root}
      data-phase={s.phase}
      data-look={look}
      onPointerDown={dragStart}
      onPointerMove={dragMove}
      onPointerUp={dragEnd}
      onPointerCancel={dragEnd}
      onLostPointerCapture={dragEnd}
    >
      <div className="rb__time">
        <Meter active={running} />
        <span className="rb__read">
          {/* Only the lamp is live: the ticking clock would bury its state changes. */}
          <span
            aria-live="polite"
            className={`rb__onair ${running && !armed ? "is-on" : ""} ${armed ? "is-esc" : ""}`}
            title={confirmCancel ? "Tocá la X otra vez para descartar" : s.escArmed ? "Apretá Escape otra vez para terminar" : undefined}
          >
            {LAMP.map((l) => (
              <span key={l} className={`rb__lamp ${l === lamp ? "is-shown" : ""}`} aria-hidden={l !== lamp}>
                {l}
              </span>
            ))}
          </span>
          {/* The hint takes the clock's place without changing the bar's width. */}
          <span className="rb__cell">
            <span role="timer" className={`rb__clock ${paused ? "is-paused" : ""} ${confirmCancel ? "is-hidden" : ""}`}>
              <Digits text={formatDuration(elapsed)} />
            </span>
            <span className={`rb__hint ${confirmCancel ? "is-shown" : ""}`} aria-hidden>
              Tocá otra vez
            </span>
          </span>
        </span>
      </div>

      {/* Controls stay while saving (disabled), so the bar keeps its width. */}
      <div className="rb__track">
        <button
          type="button"
          className={`rb__seg rb__seg--pause ${paused ? "is-on" : ""}`}
          aria-label={paused ? "Reanudar" : "Pausar"}
          title={paused ? "Reanudar" : "Pausar"}
          disabled={!live || starting}
          onClick={() => act("pause", paused ? recording.resume : recording.pause)}
        >
          <span className="rb__swap">
            <span className={paused ? "" : "is-on"}>
              <IconPause />
            </span>
            <span className={paused ? "is-on" : ""}>
              <IconPlay />
            </span>
          </span>
        </button>
        <button
          type="button"
          className="rb__seg"
          aria-label="Sacar una foto del área"
          title="Sacar una foto del área"
          disabled={!live || busy === "photo"}
          onClick={() => act("photo", recording.snapshot)}
        >
          <IconPhoto />
        </button>
        <button
          type="button"
          className={`rb__seg rb__seg--draw ${s.drawMode ? "is-on" : ""} ${open ? "is-open" : ""}`}
          aria-label={s.drawMode ? "Dejar de dibujar" : "Dibujar encima"}
          aria-pressed={s.drawMode}
          title={s.drawMode ? "Dejar de dibujar" : "Dibujar encima"}
          disabled={!live}
          onClick={() => act("draw", () => recording.setDrawMode(!s.drawMode))}
        >
          <IconPen />
          {/* The label grows with the tools, so the pill and the drawer open as one. */}
          <span className="rb__grow" ref={label}>
            <span className="rb__grow-clip">
              <span className="rb__grow-row" ref={labelRow}>
                Dibujando
              </span>
            </span>
          </span>
        </button>
        <div className={`rb__drawer ${open ? "is-open" : ""}`} ref={drawer}>
          <div className="rb__drawer-clip">
            {toolsMounted && (
              <div className="rb__drawer-row" ref={drawerRow}>
                <span className="rb__tick rb__in" style={{ "--i": 0 } as React.CSSProperties} aria-hidden />
                <div className="rb__tools" role="radiogroup" aria-label="Herramienta de dibujo">
                  {TOOLBOX.map(({ tool: t, label: name, Icon }, k) => (
                    <button
                      key={t}
                      type="button"
                      role="radio"
                      aria-checked={tool === t}
                      aria-label={name}
                      title={name}
                      className={`rb__seg rb__tool rb__in ${tool === t ? "is-on" : ""}`}
                      style={{ "--i": k + 1 } as React.CSSProperties}
                      onClick={() => {
                        setTool(t);
                        sendPen({ tool: t });
                      }}
                    >
                      <Icon />
                    </button>
                  ))}
                </div>
                <div className="rb__pens rb__in" role="radiogroup" aria-label="Color" style={{ "--i": 6 } as React.CSSProperties}>
                  {PENS.map(([v, name], i) => (
                    <button
                      key={v}
                      type="button"
                      role="radio"
                      aria-checked={pen === i}
                      aria-label={name}
                      title={name}
                      className={`rb__pen ${pen === i ? "is-on" : ""}`}
                      style={{ "--c": `var(${v})` } as React.CSSProperties}
                      onClick={() => {
                        setPen(i);
                        sendPen({ index: i });
                      }}
                    />
                  ))}
                </div>
                <button
                  type="button"
                  className="rb__seg rb__tool rb__in"
                  style={{ "--i": 7 } as React.CSSProperties}
                  aria-label="Deshacer"
                  title="Deshacer"
                  onClick={() => sendPen({ action: "undo" })}
                >
                  <IconUndo />
                </button>
                <button
                  type="button"
                  className="rb__seg rb__tool rb__in"
                  style={{ "--i": 8 } as React.CSSProperties}
                  aria-label="Borrar dibujos"
                  title="Borrar dibujos"
                  onClick={() => sendPen({ action: "clear" })}
                >
                  <IconEraser />
                </button>
              </div>
            )}
          </div>
        </div>
      </div>

      <button type="button" className="rb__shutter" title="Detener y guardar" aria-label="Detener y guardar" disabled={!live} onClick={() => act("stop", recording.stop)}>
        <span className="rb__ring" aria-hidden />
        <span className="rb__sq" aria-hidden />
      </button>

      {/* A second tap on the same key discards; the lamp asks and the ring counts down. */}
      <button
        type="button"
        className={`rb__close ${confirmCancel ? "is-armed" : ""}`}
        aria-label={confirmCancel ? "Tocá otra vez para descartar" : "Cancelar y descartar"}
        title={confirmCancel ? "Tocá otra vez para descartar" : "Cancelar y descartar"}
        disabled={!live}
        style={{ "--wait": `${DISCARD_MS}ms` } as React.CSSProperties}
        onClick={() => (confirmCancel ? act("cancel", recording.cancel) : setConfirmCancel(true))}
      >
        {confirmCancel && (
          <svg className="rb__wait" viewBox="0 0 42 42" aria-hidden>
            <circle cx="21" cy="21" r="19.5" pathLength={100} />
          </svg>
        )}
        <span className="rb__x">
          <IconClose />
        </span>
        <span className="rb__bin">
          <IconBin />
        </span>
      </button>
    </div>
  );
}

/** Bars per meter and their share of the level: a voice-like hump. */
const SHAPE = [0.55, 0.8, 1, 0.92, 0.72, 0.5];
const REST = 0.12;
/** Close enough to rest to stop drawing. */
const SETTLED = 0.004;

/** Your voice while recording: polls the mic level and eases each bar
 *  (up in ~90 ms, down in ~500 ms) so it moves smoothly, never flickers. */
function Meter({ active: running }: { active: boolean }) {
  // Liviano: the bars stay at rest; no level reads, no frames.
  const active = running && !isLowPower();
  const wrap = useRef<HTMLSpanElement>(null);
  const target = useRef(0);
  const level = useRef(SHAPE.map(() => REST));
  const live = useRef(false);
  const raf = useRef(0);

  useEffect(() => {
    if (!active) {
      target.current = 0;
      return;
    }
    // A read still in flight when the poll ends must not lift the resting bars.
    let alive = true;
    const poll = () =>
      void recInternal
        .micLevel()
        .then((v) => {
          if (alive) target.current = typeof v === "number" ? v : 0;
        })
        .catch(() => {});
    poll();
    const id = window.setInterval(poll, 80);
    return () => {
      alive = false;
      window.clearInterval(id);
      target.current = 0;
    };
  }, [active]);

  // The drawing loop runs while there is a voice to draw. When the clock
  // stops it lets the bars fall to rest and then asks for no more frames.
  useEffect(() => {
    live.current = active;
    if (!active || raf.current || typeof requestAnimationFrame !== "function") return;
    const bars = wrap.current ? [...wrap.current.querySelectorAll<HTMLElement>("i")] : [];
    if (!bars.length) return;
    const still = lessMotion();
    const cur = level.current;
    let last = 0;
    const step = (now: number) => {
      const dt = last ? Math.min(64, now - last) : 0;
      last = now;
      const t = now / 1000;
      let moving = live.current;
      bars.forEach((el, k) => {
        const sway = still ? 1 : 0.78 + 0.22 * Math.sin(t * 6 + k * 1.3);
        const want = Math.max(REST, Math.min(1, target.current * SHAPE[k] * sway));
        const tau = want > cur[k] ? 90 : 500;
        cur[k] += (want - cur[k]) * (1 - Math.exp(-dt / tau));
        if (!live.current && Math.abs(cur[k] - REST) < SETTLED) cur[k] = REST;
        else moving = true;
        el.style.transform = `scaleY(${cur[k].toFixed(3)})`;
      });
      raf.current = moving ? requestAnimationFrame(step) : 0;
    };
    raf.current = requestAnimationFrame(step);
  }, [active]);

  useEffect(
    () => () => {
      cancelAnimationFrame(raf.current);
      raf.current = 0;
    },
    [],
  );

  return (
    <span className={`rb__meter ${active ? "is-on" : ""}`} ref={wrap} aria-hidden>
      {SHAPE.map((_, k) => (
        <i key={k} />
      ))}
    </span>
  );
}
