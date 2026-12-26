// Custom tray menu (S3, L1 section 1). The window is prewarmed hidden; it
// renders from state it already holds (status, update, version) and never
// waits on an RPC when it opens (S0: tray click → menu visible ≤ 60 ms).

import { lessMotion } from "../shared/motion";
import {
  ClipboardList,
  Download,
  FileAudio,
  Keyboard,
  KeyboardOff,
  Mic,
  Power,
  RefreshCw,
  Settings as SettingsIcon,
  Camera,
  Check,
  CircleAlert,
  Timer,
} from "lucide-react";
import { useCallback, useEffect, useLayoutEffect, useRef, useState, type ReactNode } from "react";
import { app, capture, clipboard, dictation, recording, updates } from "../shared/api";
import { useSettings } from "../shared/bootstrap";
import { on, onSelf, type RpcError } from "../shared/rpc";
import type { AppStatus, UpdateState } from "../shared/types";
import { CinemaCamera, Keycaps, Logo, Spinner, statusText } from "../shared/ui";
import { popupClass, usePopupMotion } from "../shared/ui/popupMotion";
import { useBackgroundAccess } from "../settings/background";
import { EVENT_HOTKEYS_PAUSED, trayExtras } from "./extrasApi";
import { CURRENT_REST, CURRENT_TARGET, stepCurrent, type CurrentMode } from "./current";
import { keyToNav, moveFocus } from "./menuNav";

const IDLE: AppStatus = { dictation: "idle", video: false, replay: false, label: "ready" };

type CheckNote = { tone: "ok" | "info" | "error"; text: string } | null;

interface Item {
  id: string;
  run: () => void;
  enabled: boolean;
}

declare global {
  interface Window {
    /** Last tray open timings (popup:opened → first frame), for latency checks. */
    __ctTrayPerf?: number[];
  }
}

function reportError(e: unknown) {
  const msg = (e as RpcError)?.message || "No se pudo completar la acción. Probá de nuevo.";
  void app.toast(msg, "error").catch(() => {});
}

export function TrayMenu() {
  const [settings] = useSettings();
  useBackgroundAccess(settings);
  const [status, setStatus] = useState<AppStatus>(IDLE);
  const [update, setUpdate] = useState<UpdateState | null>(null);
  const [version, setVersion] = useState("");
  const [active, setActive] = useState(-1);
  const [note, setNote] = useState<CheckNote>(null);
  const [checking, setChecking] = useState(false);
  const rootRef = useRef<HTMLDivElement>(null);
  const noteTimer = useRef(0);
  const lastHeight = useRef(0);
  const reportHeight = useRef<(() => void) | null>(null);
  const motion = usePopupMotion();

  // Prewarm: fetch once while hidden, then stay live through events.
  useEffect(() => {
    void app.status().then(setStatus).catch(() => {});
    void updates.state().then(setUpdate).catch(() => {});
    void app.info().then((i) => setVersion(i.version)).catch(() => {});
    const offs = [on<AppStatus>("status:changed", setStatus), on<UpdateState>("update:state", setUpdate)];
    return () => offs.forEach((f) => f());
  }, []);

  // Opening: no RPC, only local resets + focus. Measures time to next frame.
  useEffect(
    () =>
      onSelf("popup:opened", () => {
        const t0 = performance.now();
        setActive(-1);
        // Re-send the height on every open: the window may have moved to a
        // monitor with another scale since the last report.
        lastHeight.current = 0;
        reportHeight.current?.();
        rootRef.current?.focus({ preventScroll: true });
        motion.open();
        requestAnimationFrame(() => {
          const perf = (window.__ctTrayPerf ??= []);
          perf.push(Math.round(performance.now() - t0));
          if (perf.length > 20) perf.shift();
          if (import.meta.env.DEV) console.debug(`[tray] popup:opened → frame ${perf[perf.length - 1]} ms`);
        });
      }),
    // eslint-disable-next-line react-hooks/exhaustive-deps
    [],
  );

  // The window height follows the content (trayResize clamps 120–900).
  useLayoutEffect(() => {
    const el = rootRef.current;
    if (!el) return;
    const report = () => {
      const h = Math.ceil(el.getBoundingClientRect().height);
      if (h > 0 && h !== lastHeight.current) {
        lastHeight.current = h;
        void app.trayResize(h, window.devicePixelRatio).catch(() => {});
      }
    };
    reportHeight.current = report;
    report();
    const ro = new ResizeObserver(report);
    ro.observe(el);
    return () => ro.disconnect();
  }, []);

  // Optional entries (S0: off by default, and nothing runs for them while off).
  const delayOn = settings.capture.delayedCapture;
  const pauseOn = settings.app.pauseHotkeysMenu;
  const [hkPaused, setHkPaused] = useState(false);
  const paused = pauseOn && hkPaused;

  // S11: hear the pause only while its entry is on; ask the state on turning it on.
  useEffect(() => {
    if (!pauseOn) return;
    let live = true;
    void trayExtras
      .hotkeysPaused()
      .then((p) => live && setHkPaused(p))
      .catch(() => {});
    const off = on<boolean>(EVENT_HOTKEYS_PAUSED, setHkPaused);
    return () => {
      live = false;
      off();
      // Turning the entry off resumes the hotkeys (tray.rs); forget the pause.
      setHkPaused(false);
    };
  }, [pauseOn]);

  useEffect(() => () => window.clearTimeout(noteTimer.current), []);

  const flash = useCallback((n: CheckNote) => {
    setNote(n);
    window.clearTimeout(noteTimer.current);
    noteTimer.current = window.setTimeout(() => setNote(null), 4000);
  }, []);

  /** Hide first, then do the work (contracts: latency rules). */
  const hideThen = (fn: () => Promise<unknown>) => () => {
    void app.trayHide().catch(() => {});
    fn().catch(reportError);
  };

  const phase = update?.phase ?? "idle";
  const busyUpdate = phase === "downloading" || phase === "verifying" || phase === "installing";

  const checkUpdates = async () => {
    if (checking) return;
    setChecking(true);
    setNote(null);
    try {
      const s = await updates.check();
      setUpdate(s);
      if (s.phase === "upToDate") flash({ tone: "ok", text: "Lightsper está al día" });
      else if (s.phase === "unconfigured") flash({ tone: "info", text: "Las actualizaciones todavía no están configuradas" });
      else if (s.phase === "error") flash({ tone: "error", text: "No se pudo buscar. Revisá tu conexión" });
    } catch {
      flash({ tone: "error", text: "No se pudo buscar. Revisá tu conexión" });
    } finally {
      setChecking(false);
    }
  };

  const updateAction = () => {
    if (phase === "available") {
      void app.openSettings("updates").catch(reportError);
      void updates.install().catch(reportError);
    } else if (busyUpdate) {
      void app.openSettings("updates").catch(reportError);
    } else {
      void checkUpdates();
    }
  };

  const dictating = status.dictation === "recording" || status.dictation === "paused";
  const transcribing = status.dictation === "transcribing";

  const items: Item[] = [
    { id: "dictation", enabled: true, run: hideThen(() => dictation.toggle()) },
    { id: "record", enabled: true, run: hideThen(() => recording.toggle()) },
    { id: "capture", enabled: true, run: hideThen(() => capture.start("image")) },
    { id: "clipboard", enabled: true, run: hideThen(() => clipboard.togglePanel()) },
    ...(delayOn ? [{ id: "delayedCapture", enabled: true, run: hideThen(() => trayExtras.startDelayedCapture()) }] : []),
    { id: "transcribe", enabled: true, run: hideThen(() => dictation.openTranscribeFile()) },
    ...(pauseOn ? [{ id: "pauseHotkeys", enabled: true, run: hideThen(() => trayExtras.setHotkeysPaused(!paused)) }] : []),
    { id: "settings", enabled: true, run: () => void app.openSettings().catch(reportError) },
    { id: "update", enabled: !checking, run: updateAction },
    { id: "quit", enabled: true, run: () => void app.quit().catch(reportError) },
  ];
  const enabled = items.map((i) => i.enabled);
  const indexOf = (id: string) => items.findIndex((i) => i.id === id);

  const onKeyDown = (e: React.KeyboardEvent) => {
    const intent = keyToNav(e.key, e.shiftKey);
    if (!intent) return;
    e.preventDefault();
    if (intent === "close") motion.leave(() => void app.trayHide().catch(() => {}));
    else if (intent === "activate") {
      if (active >= 0 && items[active]?.enabled) items[active].run();
    } else setActive((a) => moveFocus(a, intent, enabled));
  };

  const bind = (id: string): Bound => {
    const i = indexOf(id);
    return {
      id: `tray-${id}`,
      role: "menuitem",
      tabIndex: -1,
      "aria-disabled": !items[i].enabled || undefined,
      className: active === i ? "is-active" : "",
      onPointerMove: () => active !== i && setActive(i),
      onClick: () => items[i].enabled && items[i].run(),
    };
  };

  const hk = settings.hotkeys;
  // The light the menu's top edge carries: the voice while dictating or
  // transcribing, coral while a video records, none at rest.
  const tone = dictating || transcribing ? "voice" : status.video ? "video" : "off";
  // The highlighted entry, if any. Turning an optional entry off shortens the
  // list while the tray is hidden, so `active` can point past its end until
  // the next open resets it.
  const current: Item | undefined = items[active];

  return (
    <div
      ref={rootRef}
      // While paused, the keycaps show that the hotkeys do nothing (S11).
      className={`tray ${paused ? "is-hk-paused" : ""} ${popupClass(motion.phase)}`.replace(/\s+/g, " ").trim()}
      role="menu"
      aria-label="Menú de Lightsper"
      tabIndex={-1}
      data-tone={tone}
      aria-activedescendant={current ? `tray-${current.id}` : undefined}
      onKeyDown={onKeyDown}
      onPointerLeave={() => setActive(-1)}
    >
      <header className="tray__head">
        <Logo size={22} />
        <div className="tray__brand">
          <strong>Lightsper</strong>
          <span>{version ? `v${version}` : " "}</span>
        </div>
        {/* The state in words, coloured by what is happening; no dot. */}
        <span className="tray__state" data-label={status.label} role="status">
          {statusText(status.label)}
        </span>
      </header>

      <div className="tray__big">
        <BigButton
          {...bind("dictation")}
          lit={dictating}
          // "Transcribiendo…" does not fit the key: the spinner says it, the
          // status pill names it, and `busy` tells screen readers.
          busy={transcribing}
          icon={transcribing ? <Spinner size={20} /> : <Mic size={20} />}
          label={dictating ? "Terminar dictado" : "Dictado"}
          accel={hk.dictation}
          light={dictating ? "voice" : transcribing ? "busy" : "off"}
        />
        <BigButton
          {...bind("record")}
          lit={status.video}
          tone="video"
          icon={<CinemaCamera size={22} recording={status.video} />}
          label={status.video ? "Terminar video" : "Video"}
          accel={hk.record}
        />
        <BigButton {...bind("capture")} icon={<Camera size={20} />} label="Captura" accel={hk.capture} />
      </div>

      <div className="tray__list">
        <Row {...bind("clipboard")} icon={<ClipboardList size={17} />} label="Portapapeles" aside={<Keycaps accel={hk.clipboard} size="s" muted />} />
        {delayOn && (
          <Row
            {...bind("delayedCapture")}
            icon={<Timer size={17} />}
            label="Captura con espera"
            aside={<span className="tray-row__aside">{settings.capture.delaySecs} s</span>}
          />
        )}
        <Row {...bind("transcribe")} icon={<FileAudio size={17} />} label="Transcribir archivo…" />
        {pauseOn && (
          <Row
            {...bind("pauseHotkeys")}
            className={`${bind("pauseHotkeys").className} ${paused ? "tray-row--paused" : ""}`}
            icon={paused ? <Keyboard size={17} /> : <KeyboardOff size={17} />}
            label={paused ? "Reanudar atajos" : "Pausar atajos"}
            // A light tube, lit while the hotkeys are paused.
            aside={
              <span className={`tray-tube ${paused ? "is-on" : ""}`} aria-hidden="true">
                <i />
              </span>
            }
          />
        )}
        <Row {...bind("settings")} icon={<SettingsIcon size={17} />} label="Configuración" />
        <UpdateRow bind={bind("update")} update={update} checking={checking} note={note} />
        <div className="tray__sep" role="separator" />
        <Row {...bind("quit")} icon={<Power size={17} />} label="Salir de Lightsper" danger />
      </div>
    </div>
  );
}

/** Props every menu item receives from `bind()`. */
interface Bound {
  id: string;
  role: "menuitem";
  tabIndex: number;
  "aria-disabled"?: boolean;
  className: string;
  onPointerMove: () => void;
  onClick: () => void;
}

function BigButton({
  lit,
  busy,
  tone,
  icon,
  label,
  accel,
  className,
  light,
  ...rest
}: Bound & { lit?: boolean; busy?: boolean; tone?: "video"; icon: ReactNode; label: string; accel: string; light?: "off" | "voice" | "busy" }) {
  return (
    <button
      type="button"
      {...rest}
      aria-busy={busy || undefined}
      className={`tray-big ${lit ? "is-lit" : ""} ${tone === "video" ? "tray-big--video" : ""} ${className}`}
    >
      {/* The icon sits in a round socket. "Corriente": one turquoise light
          keeps circling the socket's ring while you dictate, faster while it
          transcribes. It never restarts. */}
      <span className="tray-big__icon tray-sock">
        {light && <CurrentLight mode={light} />}
        {icon}
      </span>
      <span className="tray-big__label">{label}</span>
      {/* Absolute (sr-only), so it takes no place in the key's flex column. */}
      {busy && <span className="sr-only">, transcribiendo</span>}
      <Keycaps accel={accel} size="s" />
    </button>
  );
}

/** The light on the dictation key; animates only while it is lit or fading.
 *  Drawn still, it stops as soon as it reaches the mode's look. */
function CurrentLight({ mode }: { mode: CurrentMode }) {
  const ref = useRef<HTMLSpanElement>(null);
  const state = useRef(CURRENT_REST);
  const modeRef = useRef(mode);
  modeRef.current = mode;
  useEffect(() => {
    const el = ref.current;
    if (!el || (mode === "off" && state.current.alpha < 0.01)) return;
    const still = lessMotion();
    let raf = 0;
    let last = performance.now();
    const frame = (now: number) => {
      let s = stepCurrent(state.current, modeRef.current, Math.min(64, now - last));
      last = now;
      // Drawn still, only the brightness eases. Once it is a hair from the
      // mode's look, rest exactly on it and ask for no more frames: low power
      // and reduce motion exist to drop frame loops (shared/motion.ts).
      const target = CURRENT_TARGET[modeRef.current].alpha;
      const settled = still && Math.abs(s.alpha - target) < 0.005;
      if (settled) s = { ...s, alpha: target };
      state.current = s;
      // Turned as a layer: a new gradient angle would repaint it every frame.
      el.style.transform = `rotate(${still ? 0 : s.angle.toFixed(1)}deg)`;
      el.style.setProperty("--al", s.alpha.toFixed(3));
      // Rounded, so a tail that has arrived stops repainting the gradient.
      el.style.setProperty("--tl", `${Math.round((still ? 1 : s.tail) * 1000) / 10}%`);
      const more = !settled && (modeRef.current !== "off" || s.alpha > 0.01);
      // Its own layer only while it moves.
      el.style.willChange = more && !still ? "transform" : "";
      if (more) raf = requestAnimationFrame(frame);
    };
    raf = requestAnimationFrame(frame);
    return () => cancelAnimationFrame(raf);
  }, [mode]);
  return <span ref={ref} className="tray-big__light" data-mode={mode} aria-hidden="true" />;
}

function Row({ icon, label, aside, danger, className, ...rest }: Bound & { icon: ReactNode; label: ReactNode; aside?: ReactNode; danger?: boolean }) {
  return (
    <button type="button" {...rest} className={`tray-row ${danger ? "tray-row--danger" : ""} ${className}`}>
      <span className="tray-row__icon tray-sock">{icon}</span>
      <span className="tray-row__label">{label}</span>
      {aside}
    </button>
  );
}

function UpdateRow({ bind, update, checking, note }: { bind: Bound; update: UpdateState | null; checking: boolean; note: CheckNote }) {
  const phase = update?.phase ?? "idle";
  if (phase === "available") {
    return (
      <Row
        {...bind}
        className={`${bind.className} tray-row--update`}
        icon={<Download size={17} />}
        label={`Actualizar Lightsper${update?.version ? ` v${update.version}` : ""}`}
        aside={<span className="tray-badge">Nueva</span>}
      />
    );
  }
  if (phase === "downloading") {
    const progress = Math.min(1, Math.max(0, update?.progress ?? 0));
    const pct = Math.round(progress * 100);
    return (
      <>
        <Row {...bind} icon={<Spinner size={17} />} label={`Descargando actualización… ${pct} %`} />
        {/* A light tube that fills with the download. */}
        <span className="tray-progress" aria-hidden="true">
          <i style={{ transform: `scaleX(${progress})` }} />
        </span>
      </>
    );
  }
  if (phase === "verifying") return <Row {...bind} icon={<Spinner size={17} />} label="Verificando la firma…" />;
  if (phase === "installing") return <Row {...bind} icon={<Spinner size={17} />} label="Instalando actualización…" />;
  if (checking || phase === "checking") return <Row {...bind} icon={<Spinner size={17} />} label="Buscando actualizaciones…" />;
  if (note) {
    const icon = note.tone === "ok" ? <Check size={17} /> : <CircleAlert size={17} />;
    return <Row {...bind} className={`${bind.className} tray-row--note-${note.tone}`} icon={icon} label={note.text} />;
  }
  return <Row {...bind} icon={<RefreshCw size={17} />} label="Buscar actualizaciones" />;
}
