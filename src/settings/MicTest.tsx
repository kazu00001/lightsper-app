// Microphone test through the real capture pipeline (the same device and
// code path dictation uses): records a few seconds without transcribing,
// shows the level from `dictation:level`, then deletes the test audio.

import { Mic, Square } from "lucide-react";
import { useEffect, useRef, useState, type CSSProperties } from "react";
import { dictation } from "../shared/api";
import { on } from "../shared/rpc";
import { Button } from "../shared/ui";
import { errorText } from "./useSectionSave";

const TEST_MS = 5000;

const STRINGS = {
  es: {
    start: "Probar micrófono",
    stop: "Detener",
    listening: "Hablá para ver el nivel…",
    good: "Se escucha bien.",
    quiet: "No llegó sonido. Revisá que el micrófono esté conectado y elegido arriba.",
    unknown: "No pudimos medir el nivel. Probá dictar una vez para comprobarlo.",
    level: "Nivel del micrófono",
  },
  en: {
    start: "Test microphone",
    stop: "Stop",
    listening: "Speak to see the level…",
    good: "Sounds good.",
    quiet: "No sound came through. Check that the mic is plugged in and selected above.",
    unknown: "We couldn't measure the level. Try dictating once to check it.",
    level: "Microphone level",
  },
};

export function MicTest({ lang = "es" }: { lang?: "es" | "en" }) {
  const t = STRINGS[lang];
  const [running, setRunning] = useState(false);
  const [level, setLevel] = useState(0);
  const [result, setResult] = useState<{ tone: "ok" | "warn" | "error"; text: string } | null>(null);
  const stats = useRef({ events: 0, peak: 0 });
  const timer = useRef(0);
  const runningRef = useRef(false);

  useEffect(() => {
    if (!running) return;
    const onLevel = (v: number) => {
      stats.current.events++;
      stats.current.peak = Math.max(stats.current.peak, v);
      setLevel(v);
    };
    // Recorder-mode sessions report the level as `dictation:recorder-level`
    // (dictation/session.rs); folder sessions as `dictation:level`.
    const offs = [on<number>("dictation:recorder-level", onLevel), on<number>("dictation:level", onLevel)];
    return () => offs.forEach((f) => f());
  }, [running]);

  const finish = async () => {
    if (!runningRef.current) return;
    runningRef.current = false;
    window.clearTimeout(timer.current);
    setRunning(false);
    setLevel(0);
    try {
      const r = await dictation.recorderStop(false);
      if (r?.sessionId) void dictation.deletePending(r.sessionId).catch(() => {});
    } catch {
      /* nothing recorded */
    }
    const { events, peak } = stats.current;
    if (!events) setResult({ tone: "warn", text: t.unknown });
    else if (peak < 0.04) setResult({ tone: "error", text: t.quiet });
    else setResult({ tone: "ok", text: t.good });
  };

  const begin = async () => {
    setResult(null);
    stats.current = { events: 0, peak: 0 };
    try {
      await dictation.recorderStart();
    } catch (e) {
      setResult({ tone: "error", text: errorText(e) });
      return;
    }
    runningRef.current = true;
    setRunning(true);
    timer.current = window.setTimeout(() => void finish(), TEST_MS);
  };

  useEffect(
    () => () => {
      if (runningRef.current) {
        runningRef.current = false;
        window.clearTimeout(timer.current);
        void dictation
          .recorderStop(false)
          .then((r) => (r?.sessionId ? dictation.deletePending(r.sessionId) : false))
          .catch(() => {});
      }
    },
    [],
  );

  return (
    <div className="mic-test">
      <Button size="s" variant={running ? "danger" : "secondary"} icon={running ? <Square size={13} /> : <Mic size={14} />} onClick={() => void (running ? finish() : begin())}>
        {running ? t.stop : t.start}
      </Button>
      <div className="meter" role="meter" aria-label={t.level} aria-valuemin={0} aria-valuemax={100} aria-valuenow={Math.round(level * 100)}>
        <i style={{ transform: `scaleX(${Math.min(1, level * 1.6)})` } as CSSProperties} />
      </div>
      <span className={`mic-test__text ${result ? `is-${result.tone}` : ""}`} aria-live="polite">
        {running ? t.listening : result?.text}
      </span>
    </div>
  );
}
