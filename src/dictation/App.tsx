// Floating dictation window: folder + liquid controls + timer + bubbles, or
// the island. The window is prewarmed hidden; Rust only shows it. This file is
// event-driven (state events, a ≤20 Hz level and its easing, a 4 Hz timer
// while recording); the one per-frame loop is the island's, only while it is
// on screen (Island.tsx).

import { getCurrentWindow } from "@tauri-apps/api/window";
import { Mic, MicOff, Pause, Play, Square } from "lucide-react";
import { useEffect, useRef, useState, type CSSProperties, type PointerEvent, type ReactNode } from "react";
import { app, dictation } from "../shared/api";
import { orTell } from "../shared/tell";
import { useSettings } from "../shared/bootstrap";
import { on } from "../shared/rpc";
import { keepSoundsAwake, playSound, warmUpSounds } from "../shared/sounds";
import type { AppError, DictationPhase, DictationState, FolderModel } from "../shared/types";
import { dictInternal, EV, type DeliveryEvent } from "./api";
import { Bubble, type BubblePhase } from "./Bubble";
import { Envelope } from "./flow";
import { Folder, type FolderVisualState } from "./Folder";
import { Island, islandZoom } from "./Island";
import { Timer } from "./Timer";
import { timerFace, elapsedNow, errorActions, exitPose, folderVisual, keepsBubble, showDoneBubble, showErrorBubble, soundFor, type DeliveryOutcome, type DeliveryReason } from "./logic";
import "./dictation.css";

const IDLE: DictationState = { phase: "idle", elapsedMs: 0, muted: false, text: null, error: null, sessionId: null };

/** Under the 220 ms Rust waits before hiding the window: the bubble fades
 *  out in 140 ms; the folder holds its last pose until the stage has faded. */
const BUBBLE_EXIT_MS = 140;
const STAGE_EXIT_MS = 200;

/** Rust sends the voice level on a 50 ms tick, and only when it changes: in a
 *  pause or with the mic muted, one 0 and then nothing. With no level for a
 *  tick (plus slack for a late one) the folders keep easing toward the last
 *  level on their own, at the same 20 Hz, until they are this close to it. */
const LEVEL_TICK_MS = 50;
const LEVEL_QUIET_MS = 80;
const LEVEL_SETTLED = 0.005;

/** What a bubble showed, kept so it can fade out with the same content after
 *  the state moved on (a retry clears the error, a new recording the text). */
interface BubbleSnap {
  key: string;
  phase: BubblePhase;
  text: string | null;
  delivery: DeliveryOutcome | null;
  deliveryReason: DeliveryReason | null;
  error: AppError | null;
  details: boolean;
}

/** Two glyphs in one key: the active one shows, the other waits scaled down
 *  and transparent, so a toggle cross-fades instead of swapping. */
function Glyphs({ alt, a, b }: { alt: boolean; a: ReactNode; b: ReactNode }) {
  return (
    <span className="dw-glyphs" data-alt={alt}>
      <span className="dw-glyphs__a">{a}</span>
      <span className="dw-glyphs__b">{b}</span>
    </span>
  );
}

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
    if (!listening || model === "pill" || model === "island" || fallback || typeof PerformanceObserver === "undefined") return;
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
  // The folders get the voice smoothed (rises in ~45 ms, falls over ~500 ms)
  // so their light and papers never flicker; the island smooths its own.
  const [folderLevel, setFolderLevel] = useState(0);
  const folderEnv = useRef<{ env: Envelope; at: number } | null>(null);
  const folderTimer = useRef(0);
  // The island draws the raw level itself: only the folders ease it.
  const easesFolder = useRef(true);
  const [delivery, setDelivery] = useState<DeliveryOutcome | null>(null);
  // The sound-effect hotkey is held: that audio becomes an attachment.
  const [sound, setSound] = useState(false);
  const [deliveryReason, setDeliveryReason] = useState<DeliveryReason | null>(null);
  const [details, setDetails] = useState(false);
  const prev = useRef<DictationPhase | null>(null);
  // The bubble on screen, and the one fading out after the session moved on
  // (back to idle, a retry, a new recording), with the content it had.
  const shownBubble = useRef<BubbleSnap | null>(null);
  const [leaving, setLeaving] = useState<BubbleSnap | null>(null);
  const leaveTimer = useRef(0);
  // Back to idle: the stage is still fading out (the folder keeps its pose).
  const [exiting, setExiting] = useState(false);
  const exitTimer = useRef(0);
  // The start sound of this dictation is still to be played (the mic was not
  // open yet), and the last dictation whose first paint was reported.
  const startDue = useRef(false);
  const paintedFor = useRef<string | null | undefined>(undefined);
  const paintFrame = useRef(0);
  // "Configuración" was pressed for an error that can be retried afterwards:
  // the bubble stays held after the pointer leaves it.
  const keptForSettings = useRef(false);
  const soundsRef = useRef(settings.sounds);
  soundsRef.current = settings.sounds;
  const rootRef = useRef<HTMLDivElement>(null);

  useEffect(() => {
    warmUpSounds();
    // Until a bubble opens this page only draws Big Shoulders and SVG: load
    // the text face now so the first bubble doesn't paint in a fallback font,
    // then swap, rewrap and resize the window again.
    void document.fonts?.load('600 14px "Schibsted Grotesk Variable"').catch(() => {});
    // Steps the folders' level toward `target`; with no new level within
    // `wait` it steps again, every tick, until it gets there.
    const easeFolder = (target: number, wait: number) => {
      window.clearTimeout(folderTimer.current);
      if (!easesFolder.current) {
        folderEnv.current = null;
        setFolderLevel(0);
        return;
      }
      const now = performance.now();
      const f = folderEnv.current ?? (folderEnv.current = { env: new Envelope(), at: now });
      const v = f.env.step(target, now - f.at);
      f.at = now;
      setFolderLevel(v);
      if (Math.abs(v - target) > LEVEL_SETTLED) folderTimer.current = window.setTimeout(() => easeFolder(target, LEVEL_TICK_MS), wait);
    };
    const apply = (s: DictationState) => {
      // A sound held when the session ended must not label the next one.
      if (s.phase !== "recording") setSound(false);
      const change = soundFor(prev.current, s.phase);
      // The start sound says "talk": it waits for an open mic.
      if (change === "start") startDue.current = true;
      else if (s.phase !== "recording") startDue.current = false;
      const starts = startDue.current && s.micOpen !== false;
      if (starts) startDue.current = false;
      const snd = soundsRef.current;
      if ((starts || change === "stop") && snd.enabled) playSound(snd.pair, starts, snd.volume);
      if (s.phase !== "error") keptForSettings.current = false;
      // The first frame runs before the paint, the second one after it.
      if (s.phase === "recording" && paintedFor.current !== s.sessionId) {
        paintedFor.current = s.sessionId;
        paintFrame.current = requestAnimationFrame(() => {
          paintFrame.current = requestAnimationFrame(() => void dictInternal.islandPainted().catch(() => {}));
        });
      }
      keepSoundsAwake(s.phase === "recording" || s.phase === "paused");
      if (s.phase === "recording" && prev.current !== "paused") {
        setDelivery(null);
        setDeliveryReason(null);
        setDetails(false);
      }
      if (s.phase !== "recording") {
        setLevel(0);
        setFolderLevel(0);
        window.clearTimeout(folderTimer.current);
        folderEnv.current = null;
      }
      if (keepsBubble(s.phase, s.error?.code)) {
        window.clearTimeout(leaveTimer.current);
        setLeaving(null);
      } else if (shownBubble.current) {
        setLeaving(shownBubble.current);
        window.clearTimeout(leaveTimer.current);
        leaveTimer.current = window.setTimeout(() => setLeaving(null), BUBBLE_EXIT_MS);
      }
      window.clearTimeout(exitTimer.current);
      if (s.phase === "idle" && prev.current !== null && prev.current !== "idle") {
        setExiting(true);
        exitTimer.current = window.setTimeout(() => setExiting(false), STAGE_EXIT_MS);
      } else {
        setExiting(false);
      }
      prev.current = s.phase;
      setSt(s);
      setReceivedAt(Date.now());
    };
    void dictation.state().then(apply).catch(() => {});
    const offs = [
      on<DictationState>(EV.state, apply),
      on<number>(EV.level, (v) => {
        setLevel(v);
        easeFolder(v, LEVEL_QUIET_MS);
      }),
      on<boolean>(EV.sound, setSound),
      on<DeliveryEvent>(EV.delivery, (e) => {
        setDelivery(e.outcome);
        setDeliveryReason(e.note ?? null);
      }),
    ];
    return () => {
      offs.forEach((f) => f());
      window.clearTimeout(leaveTimer.current);
      window.clearTimeout(exitTimer.current);
      window.clearTimeout(folderTimer.current);
      cancelAnimationFrame(paintFrame.current);
    };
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
  easesFolder.current = model !== "island";
  const now = useNow(phase === "recording");
  const elapsed = elapsedNow(st, receivedAt, now);
  const showBubble = (phase === "done" && showDoneBubble(delivery)) || (phase === "error" && showErrorBubble(st.error?.code));
  const bubblePhase: BubblePhase = phase === "done" ? "done" : "error";
  shownBubble.current = showBubble
    ? { key: `${st.sessionId ?? ""}:${bubblePhase}`, phase: bubblePhase, text: st.text, delivery, deliveryReason, error: st.error, details }
    : null;
  const bubble = shownBubble.current ?? leaving;
  // While the stage fades out the folder keeps its last pose; once it is
  // gone (or at the next session) it rests, with every loop stopped.
  const visual = folderVisual(phase, st.error?.code);
  const lastVisual = useRef<FolderVisualState>("idle");
  if (phase !== "idle") lastVisual.current = visual;
  const pose = exitPose(phase, visual, lastVisual.current, exiting);

  const startDrag = (e: PointerEvent) => {
    if (e.button !== 0) return;
    draggedAt.current = Date.now();
    void getCurrentWindow().startDragging().catch(() => {});
  };

  const soundEl = sound && phase === "recording" && (
    <p className="dw-sound" role="status">
      Grabando sonido
    </p>
  );

  const bubbleEl = bubble && (
    <Bubble
      key={bubble.key}
      phase={bubble.phase}
      leaving={!showBubble}
      text={bubble.text}
      delivery={bubble.delivery}
      deliveryReason={bubble.deliveryReason}
      error={bubble.error}
      details={bubble.details}
      onToggleDetails={() => setDetails((d) => !d)}
      onHold={(on) => {
        if (on || !keptForSettings.current) void dictInternal.hold(on).catch(() => {});
      }}
      onCopy={() => orTell(dictation.copyLast(), "No se pudo copiar el texto.")}
      onRetry={() => void dictInternal.retryLast().catch(() => {})}
      onSettings={() => {
        void app.openSettings("transcription");
        // With a "Reintentar" to come back to, closing would lose the dictation.
        if (errorActions(bubble.error?.code).retry) {
          keptForSettings.current = true;
          void dictInternal.hold(true).catch(() => {});
        } else void dictation.dismiss();
      }}
      onDismiss={() => void dictation.dismiss()}
    />
  );

  // The island hangs from the top of the screen; its bubbles open below it.
  if (model === "island") {
    return (
      <div
        ref={rootRef}
        className={`dw dw--island ${phase === "idle" && !exiting ? "ct-hidden" : ""}`}
        data-phase={phase}
        style={{ "--isl-zoom": islandZoom(ap.islandScale) } as CSSProperties}
      >
        <Island
          state={exiting ? "idle" : pose}
          elapsedMs={elapsed}
          muted={st.muted}
          level={level}
          delivery={delivery}
          scale={ap.islandScale}
          onPace={(p) => void dictInternal.islandPace(p).catch(() => {})}
          onStop={() => void dictation.stop()}
          onPause={() => void dictation.pause()}
          onResume={() => void dictation.resume()}
          onMute={(m) => void dictation.setMuted(m)}
          onDragStart={() => {
            draggedAt.current = Date.now();
            void getCurrentWindow().startDragging().catch(() => {});
          }}
        />
        {soundEl}
        {bubbleEl}
      </div>
    );
  }

  return (
    <div ref={rootRef} className={`dw ${phase === "idle" && !exiting ? "ct-hidden" : ""}`} data-phase={phase} data-pos={ap.controlsPosition}>
      {bubbleEl}
      {soundEl}
      <div className="dw-stage">
        <div className="dw-folder" onPointerDown={startDrag} title="Arrastrá para mover">
          <Folder model={model} color={ap.folderColor} scale={ap.folderScale} motion={ap.papersMotion} state={pose} level={folderLevel} />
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
            <Glyphs alt={st.muted} a={<Mic size={18} />} b={<MicOff size={18} />} />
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
            <Glyphs alt={phase === "paused"} a={<Pause size={18} />} b={<Play size={18} />} />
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

        <Timer phase={phase} face={face} elapsedMs={elapsed} muted={st.muted} onDiscard={() => void dictation.cancel()} />
      </div>
    </div>
  );
}
