// Floating dictation window: folder + liquid controls + timer + bubbles.
// The window is prewarmed hidden; Rust only shows it. Everything here is
// event-driven (state events, ≤20 Hz level, a 4 Hz timer while recording):
// no per-frame JavaScript.

import { getCurrentWindow } from "@tauri-apps/api/window";
import { Mic, MicOff, Pause, Play, Square } from "lucide-react";
import { useEffect, useRef, useState, type CSSProperties, type PointerEvent } from "react";
import { app, dictation } from "../shared/api";
import { useSettings } from "../shared/bootstrap";
import { on } from "../shared/rpc";
import { playSound, warmUpSounds } from "../shared/sounds";
import type { DictationPhase, DictationState, FolderModel } from "../shared/types";
import { dictInternal, EV, type DeliveryEvent } from "./api";
import { Bubble, type BubblePhase } from "./Bubble";
import { Folder } from "./Folder";
import { Timer } from "./Timer";
import { timerFace, elapsedNow, folderVisual, showDoneBubble, showErrorBubble, soundFor, type DeliveryOutcome } from "./logic";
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
  // The bubble on screen, and the one fading out with the folder after the
  // session went back to idle (idle snapshots keep their text and error).
  const shownBubble = useRef<BubblePhase | null>(null);
  const [leaving, setLeaving] = useState<BubblePhase | null>(null);
  const leaveTimer = useRef(0);
  const soundsRef = useRef(settings.sounds);
  soundsRef.current = settings.sounds;
  const rootRef = useRef<HTMLDivElement>(null);

  useEffect(() => {
    warmUpSounds();
    // Until a bubble opens this page only draws Big Shoulders and SVG: load
    // the text face now so the first bubble doesn't paint in a fallback font,
    // then swap, rewrap and resize the window again.
    void document.fonts?.load('600 14px "Schibsted Grotesk Variable"').catch(() => {});
    const apply = (s: DictationState) => {
      const sound = soundFor(prev.current, s.phase);
      const snd = soundsRef.current;
      if (sound && snd.enabled) playSound(snd.pair, sound === "start", snd.volume);
      if (s.phase === "recording" && prev.current !== "paused") {
        setDelivery(null);
        setDetails(false);
      }
      if (s.phase !== "recording") setLevel(0);
      if (s.phase !== "idle") {
        window.clearTimeout(leaveTimer.current);
        setLeaving(null);
      } else if (shownBubble.current) {
        // Under the 220 ms Rust waits before hiding the window.
        setLeaving(shownBubble.current);
        window.clearTimeout(leaveTimer.current);
        leaveTimer.current = window.setTimeout(() => setLeaving(null), 140);
      }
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
    return () => {
      offs.forEach((f) => f());
      window.clearTimeout(leaveTimer.current);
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
  const now = useNow(phase === "recording");
  const elapsed = elapsedNow(st, receivedAt, now);
  const showBubble = (phase === "done" && showDoneBubble(delivery)) || (phase === "error" && showErrorBubble(st.error?.code));
  shownBubble.current = showBubble ? (phase === "done" ? "done" : "error") : null;
  const bubble = shownBubble.current ?? leaving;

  const startDrag = (e: PointerEvent) => {
    if (e.button !== 0) return;
    draggedAt.current = Date.now();
    void getCurrentWindow().startDragging().catch(() => {});
  };

  return (
    <div ref={rootRef} className={`dw ${phase === "idle" ? "ct-hidden" : ""}`} data-phase={phase} data-pos={ap.controlsPosition}>
      {bubble && (
        <Bubble
          phase={bubble}
          leaving={!showBubble}
          text={st.text}
          delivery={delivery}
          error={st.error}
          details={details}
          onToggleDetails={() => setDetails((d) => !d)}
          onHold={(on) => void dictInternal.hold(on).catch(() => {})}
          onCopy={() => void dictation.copyLast().catch(() => {})}
          onRetry={() => void dictInternal.retryLast().catch(() => {})}
          onSettings={() => {
            void app.openSettings("transcription");
            void dictation.dismiss();
          }}
          onDismiss={() => void dictation.dismiss()}
        />
      )}

      <div className="dw-stage">
        <div className="dw-folder" onPointerDown={startDrag} title="Arrastrá para mover">
          <Folder model={model} color={ap.folderColor} scale={ap.folderScale} motion={ap.papersMotion} state={folderVisual(phase, st.error?.code)} level={level} />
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

        <Timer phase={phase} face={face} elapsedMs={elapsed} muted={st.muted} onDiscard={() => void dictation.cancel()} />
      </div>
    </div>
  );
}
