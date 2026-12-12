// First-run guide (S5, L1 section 3): language screen, then 7 steps with a
// progress bar (+ macOS permissions screen on Mac). Finish → app.finishOnboarding.

import { getCurrentWindow } from "@tauri-apps/api/window";
import { openUrl } from "@tauri-apps/plugin-opener";
import { ArrowLeft, ArrowRight, Check, ClipboardPaste, Cloud, Cpu, ExternalLink, Keyboard, Mic, MonitorUp, Power, ShieldCheck, UserX, X } from "lucide-react";
import { useCallback, useEffect, useMemo, useRef, useState, type ReactNode } from "react";
import { app, HOTKEYS_STATUS_EVENT, hotkeys as hotkeysApi } from "../shared/api";
import { orTell } from "../shared/tell";
import { useSettings } from "../shared/bootstrap";
import { on } from "../shared/rpc";
import type { DeepPartial, HotkeyStatus, Settings } from "../shared/types";
import { Button, Field, Keycaps, Logo, Segmented, Select, Toggle } from "../shared/ui";
import { useBackgroundAccess } from "../settings/background";
import { GroqKeyField } from "../settings/GroqKeyField";
import { HotkeyField } from "../settings/HotkeyField";
import { MicTest } from "../settings/MicTest";
import { DeviceSelect, isBusy, useAppStatus } from "../settings/parts";
import { useDefaultHotkeys } from "../settings/sections/Hotkeys";
import { EngineChoice, LocalSetup } from "./EngineStep";
import { GroqGuide } from "./GroqGuide";
import { STRINGS, type Strings } from "./i18n";
import { onboardingKeyAction, readOnboardingTarget } from "./keys";
import { buildSteps, canAdvance, flowReduce, initialFlow, progress, type Flow, type FlowAction, type StepId } from "./steps";
import { useOptimisticSave } from "./useOptimisticSave";

const GROQ_CONSOLE = "https://console.groq.com/keys";
const MAC_PANES = {
  mic: "x-apple.systempreferences:com.apple.preference.security?Privacy_Microphone",
  screen: "x-apple.systempreferences:com.apple.preference.security?Privacy_ScreenCapture",
  access: "x-apple.systempreferences:com.apple.preference.security?Privacy_Accessibility",
};

export function Onboarding() {
  const [live, update] = useSettings();
  const [error, setError] = useState<string | null>(null);
  // A failed save is reported in the stored language: the switch did not land.
  const [settings, save] = useOptimisticSave(live, update, () => setError(STRINGS[live.uiLanguage === "en" ? "en" : "es"].saveError));
  const lang = settings.uiLanguage === "en" ? "en" : "es";
  const t = STRINGS[lang];
  const [platform, setPlatform] = useState<string | null>(null);
  const [flow, setFlow] = useState<Flow>(() => initialFlow(buildSteps("windows")));
  const [groqReady, setGroqReady] = useState(false);
  const [groqSkipped, setGroqSkipped] = useState(false);
  const [localReady, setLocalReady] = useState(false);
  const onLocalReady = useCallback((v: boolean) => setLocalReady(v), []);
  const [blockedHint, setBlockedHint] = useState(false);
  const [finishing, setFinishing] = useState(false);
  // The first screen is drawn in place: the window appears mid-fade otherwise.
  const [moved, setMoved] = useState(false);
  useBackgroundAccess(settings);

  useEffect(() => {
    void app
      .info()
      .then((i) => {
        setPlatform(i.platform);
        setFlow((f) => ({ ...initialFlow(buildSteps(i.platform)), index: f.index }));
      })
      .catch(() => setPlatform("windows"));
  }, []);

  const engine = settings.transcription.engine;
  const ctx = { engine, groqReady, localReady, groqSkipped, dictationHotkeySet: settings.hotkeys.dictation.trim() !== "" };
  const dispatch = (a: FlowAction) => {
    const next = flowReduce(flow, a, ctx);
    setError(null);
    setBlockedHint(a.type === "next" && next === flow && flow.index >= 0);
    if (next !== flow) setMoved(true);
    setFlow(next);
  };

  // Screen readers pick their voice from the page language (onboarding.html says "es").
  useEffect(() => {
    document.documentElement.lang = lang;
  }, [lang]);

  const setLang = (l: "es" | "en") => {
    // A new try replaces the last failure; it comes back if this one fails too.
    setError(null);
    const patch: DeepPartial<Settings> = { uiLanguage: l };
    // Help the default: someone reading the guide in English likely speaks English.
    if (l === "en" && settings.transcription.language === "es") patch.transcription = { language: "en" };
    if (l === "es" && settings.transcription.language === "en") patch.transcription = { language: "es" };
    save(patch);
  };

  const finish = async () => {
    setFinishing(true);
    setError(null);
    try {
      await app.finishOnboarding();
    } catch {
      setError(t.finishError);
      setFinishing(false);
    }
  };

  const step: StepId | null = flow.index >= 0 ? flow.steps[flow.index] : null;
  const last = flow.index === flow.steps.length - 1;
  const allowed = step ? canAdvance(step, ctx) : true;

  // Enter runs the primary action and Esc goes back (S14). The listener is
  // bound once and reads the latest screen through a ref.
  const keyRef = useRef<(e: KeyboardEvent) => void>(() => {});
  keyRef.current = (e) => {
    const act = onboardingKeyAction(e, { step, last, allowed, busy: finishing, welcomeReady: platform !== null, ...readOnboardingTarget(document, e.target instanceof Element ? e.target : null) });
    if (!act) return;
    e.preventDefault();
    if (act === "finish") void finish();
    else dispatch({ type: act });
  };
  useEffect(() => {
    const onKey = (e: KeyboardEvent) => keyRef.current(e);
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, []);

  // "Empezar" (or a step's own control) can leave with the screen it was on;
  // the focus then goes to the footer's primary key, not back to the start.
  const footRef = useRef<HTMLElement>(null);
  useEffect(() => {
    if (step !== null && focusLost()) footRef.current?.querySelector<HTMLButtonElement>(".ct-btn--primary")?.focus();
  }, [step]);

  return (
    <div className="ob">
      <div className="ob-titlebar" data-tauri-drag-region>
        <span className="ob-titlebar__brand" data-tauri-drag-region>
          <Logo size={16} /> Lightsper
        </span>
        <button type="button" className="ob-close" aria-label={t.close} title={t.close} onClick={() => void getCurrentWindow().close()}>
          <X size={16} />
        </button>
      </div>
      <div
        className="ob-progress"
        role="progressbar"
        aria-label={t.progress}
        aria-valuemin={0}
        aria-valuemax={100}
        aria-valuenow={Math.round(progress(flow) * 100)}
        aria-valuetext={step !== null ? t.stepOf(flow.index + 1, flow.steps.length) : undefined}
      >
        <i style={{ transform: `scaleX(${progress(flow)})` }} />
      </div>

      <div className="ob-body">
        <div key={step ?? "welcome"} className={`ob-step ${flow.dir > 0 ? "is-fwd" : "is-back"}${moved ? "" : " is-initial"}`}>
          {step === null ? (
            <Welcome t={t} lang={lang} onLang={setLang} onStart={() => dispatch({ type: "next" })} ready={platform !== null} error={error} />
          ) : (
            <StepView
              step={step}
              t={t}
              lang={lang}
              settings={settings}
              save={save}
              groq={{ ready: groqReady, skipped: groqSkipped, setReady: setGroqReady, setSkipped: setGroqSkipped, onLocalReady }}
            />
          )}
        </div>
      </div>

      {step !== null && (
        <footer className="ob-foot" ref={footRef}>
          <Button variant="ghost" icon={<ArrowLeft size={15} />} onClick={() => dispatch({ type: "back" })}>
            {t.back}
          </Button>
          {/* Polite live region: the step count, why "Siguiente" does nothing, and a failed save. */}
          <span className="ob-foot__count" role="status">
            {error ? <span className="field-error">{error}</span> : blockedHint && !allowed ? <span className="ob-warn">{step === "hotkey" ? t.hotkeyNeeded : engine === "local" ? t.localNeeded : t.groqNeeded}</span> : t.stepOf(flow.index + 1, flow.steps.length)}
          </span>
          {last ? (
            <Button variant="primary" size="l" icon={<Check size={16} />} loading={finishing} onClick={() => void finish()}>
              {finishing ? t.finishing : t.finish}
            </Button>
          ) : (
            <Button variant="primary" size="l" className={allowed ? "" : "is-soft-disabled"} aria-disabled={!allowed || undefined} onClick={() => dispatch({ type: "next" })}>
              {t.next} <ArrowRight size={16} />
            </Button>
          )}
        </footer>
      )}
    </div>
  );
}

/** Nothing has the focus: it sits on the page itself. */
function focusLost(): boolean {
  const el = document.activeElement;
  return !el || el === document.body;
}

function Welcome({
  t,
  lang,
  onLang,
  onStart,
  ready,
  error,
}: {
  t: Strings;
  lang: "es" | "en";
  onLang: (l: "es" | "en") => void;
  onStart: () => void;
  ready: boolean;
  error: string | null;
}) {
  // autoFocus cannot work here: the key is still off at mount, until the
  // platform is known. It takes the focus once it can be used, unless the
  // user already put the focus somewhere.
  const ref = useRef<HTMLDivElement>(null);
  useEffect(() => {
    if (ready && focusLost()) ref.current?.querySelector<HTMLButtonElement>(".ct-btn--primary")?.focus();
  }, [ready]);
  return (
    <div className="ob-welcome" ref={ref}>
      <Logo size={72} />
      <h1>{t.welcomeTitle}</h1>
      <p>{t.welcomeText}</p>
      <div className="ob-welcome__lang">
        <span>{t.guideLanguage}</span>
        <Segmented
          label={t.guideLanguage}
          value={lang}
          onChange={onLang}
          options={[
            { value: "es", label: "Español" },
            { value: "en", label: "English" },
          ]}
        />
      </div>
      {/* A span, not a <p>: ".ob-welcome p" would paint it as body text. */}
      {error && (
        <span className="field-error" role="alert">
          {error}
        </span>
      )}
      <Button variant="primary" size="l" disabled={!ready} onClick={onStart}>
        {t.start} <ArrowRight size={16} />
      </Button>
    </div>
  );
}

interface GroqState {
  ready: boolean;
  skipped: boolean;
  setReady: (v: boolean) => void;
  setSkipped: (v: boolean) => void;
  onLocalReady: (v: boolean) => void;
}

function Head({ icon, title, text }: { icon: ReactNode; title: string; text: string }) {
  return (
    <header className="ob-head">
      <span className="ob-head__icon">{icon}</span>
      <div>
        <h2>{title}</h2>
        <p>{text}</p>
      </div>
    </header>
  );
}

function StepView({
  step,
  t,
  lang,
  settings,
  save,
  groq,
}: {
  step: StepId;
  t: Strings;
  lang: "es" | "en";
  settings: Settings;
  save: (p: DeepPartial<Settings>) => void;
  groq: GroqState;
}) {
  switch (step) {
    case "permissions":
      return <Permissions t={t} />;
    case "engine": {
      const local = settings.transcription.engine === "local";
      return (
        <>
          <Head icon={local ? <Cpu size={20} /> : <Cloud size={20} />} title={t.engineTitle} text={t.engineText} />
          <EngineChoice
            t={t}
            engine={settings.transcription.engine}
            onEngine={(engine) => {
              // A skip belongs to the engine it was made on: the other engine shows its own setup.
              if (engine !== settings.transcription.engine) groq.setSkipped(false);
              save({ transcription: { engine } });
            }}
          />
          {groq.skipped ? (
            <div className="ob-note">
              <span>{local ? t.localSkipped : t.skipped}</span>
              <Button size="s" variant="ghost" onClick={() => groq.setSkipped(false)}>
                {local ? t.localUndoSkip : t.undoSkip}
              </Button>
            </div>
          ) : local ? (
            <>
              <LocalSetup t={t} model={settings.transcription.localModel} onReady={groq.onLocalReady} />
              <Button size="s" variant="ghost" className="ob-skip" onClick={() => groq.setSkipped(true)}>
                {t.skip}
              </Button>
            </>
          ) : (
            <div className="ob-key">
              <GroqKeyField lang={lang} onStatus={groq.setReady} />
              {groq.ready ? (
                <span className="ok-text">
                  <Check size={14} /> {t.groqReady}
                </span>
              ) : (
                <Button size="s" variant="ghost" onClick={() => groq.setSkipped(true)}>
                  {t.skip}
                </Button>
              )}
            </div>
          )}
          {!local && (
            <>
              <div className="ob-guide-head">
                <h3>{t.groqGuideTitle}</h3>
                <Button size="s" icon={<ExternalLink size={14} />} onClick={() => orTell(openUrl(GROQ_CONSOLE), "No se pudo abrir el enlace.")}>
                  {t.openConsole}
                </Button>
              </div>
              <GroqGuide steps={t.guide} />
            </>
          )}
        </>
      );
    }
    case "voice":
      return (
        <>
          <Head icon={<Mic size={20} />} title={t.voiceTitle} text={t.voiceText} />
          <div className="ob-card">
            <Field label={t.audioLanguage}>
              <Select
                label={t.audioLanguage}
                value={settings.transcription.language}
                onChange={(language) => save({ transcription: { language } })}
                options={[
                  { value: "es", label: t.langEs },
                  { value: "en", label: t.langEn },
                  { value: "pt", label: t.langPt },
                  { value: "auto", label: t.langAuto },
                ]}
              />
            </Field>
            <Field label={t.mic}>
              <DeviceSelect
                kind="input"
                label={t.mic}
                value={settings.transcription.micDevice}
                defaultLabel={t.micDefault}
                refreshLabel={t.refresh}
                missingLabel={t.missing}
                onChange={(micDevice) => save({ transcription: { micDevice } })}
              />
            </Field>
            <Field label={t.micTest}>
              <MicTest lang={lang} />
            </Field>
          </div>
        </>
      );
    case "hotkey":
      return <HotkeyStep t={t} lang={lang} settings={settings} />;
    case "paste":
      return (
        <>
          <Head icon={<ClipboardPaste size={20} />} title={t.pasteTitle} text={t.pasteText} />
          <div className="ob-card">
            <Field label={t.autoPaste}>
              <Toggle label={t.autoPaste} checked={settings.transcription.autoPaste} onChange={(autoPaste) => save({ transcription: { autoPaste } })} />
            </Field>
            <Field label={t.autoCopy}>
              <Toggle label={t.autoCopy} checked={settings.transcription.autoCopy} onChange={(autoCopy) => save({ transcription: { autoCopy } })} />
            </Field>
          </div>
          <PasteArt />
        </>
      );
    case "autostart":
      return <AutostartStep t={t} settings={settings} />;
    case "privacy":
      return (
        <>
          <Head icon={<ShieldCheck size={20} />} title={t.privacyTitle} text={t.privacyText} />
          <ul className="ob-privacy">
            {[UserX, MonitorUp, Cloud, Cpu].map((Icon, i) => (
              <li key={i}>
                <Icon size={18} />
                {t.privacy[i]}
              </li>
            ))}
          </ul>
        </>
      );
    case "done":
      return (
        <div className="ob-done">
          <span className="ob-done__badge">
            <Check size={30} strokeWidth={2.6} />
          </span>
          <h1>{t.doneTitle}</h1>
          <p>{t.doneText}</p>
          <span className="ob-done__keys">
            <Keycaps accel={settings.hotkeys.dictation} />
          </span>
          <p className="muted">{t.doneHint}</p>
        </div>
      );
  }
}

export function HotkeyStep({ t, lang, settings }: { t: Strings; lang: "es" | "en"; settings: Settings }) {
  const status = useAppStatus();
  const defaults = useDefaultHotkeys();
  const hk = settings.hotkeys;
  const [failed, setFailed] = useState<HotkeyStatus["failed"]>([]);
  // A hotkey the backend registered on a later try changes the failed list.
  const [retried, setRetried] = useState(0);
  useEffect(() => on(HOTKEYS_STATUS_EVENT, () => setRetried((n) => n + 1)), []);
  useEffect(() => {
    let live = true;
    void hotkeysApi
      .status()
      .then((s) => live && setFailed(Array.isArray(s?.failed) ? s.failed : []))
      .catch(() => live && setFailed([]));
    return () => {
      live = false;
    };
  }, [hk.dictation, retried]);
  const dictationFailure = hk.dictation.trim() ? failed?.find((f) => f.action === "dictation") : undefined;
  return (
    <>
      <Head icon={<Keyboard size={20} />} title={t.hotkeyTitle} text={t.hotkeyText} />
      <div className="ob-card">
        <Field label={t.dictation}>
          <HotkeyField action="dictation" label={t.dictation} value={hk.dictation} defaultAccel={defaults?.dictation} locked={isBusy(status)} lang={lang} />
        </Field>
        {dictationFailure && (
          <span className="field-error" role="alert">
            {dictationFailure.reason === "taken" ? t.hotkeyTaken : t.hotkeyInvalid}
          </span>
        )}
      </div>
      <p className="ob-sub">{t.otherHotkeys}</p>
      <div className="ob-others">
        {(
          [
            [t.hkCapture, hk.capture],
            [t.hkRecord, hk.record],
            [t.hkClipboard, hk.clipboard],
          ] as const
        ).map(([label, accel]) => (
          <span key={label}>
            {label}
            <Keycaps accel={accel} size="s" muted />
          </span>
        ))}
      </div>
    </>
  );
}

function AutostartStep({ t, settings }: { t: Strings; settings: Settings }) {
  const [on, setOn] = useState(settings.app.autostart);
  const [error, setError] = useState(false);
  useEffect(() => setOn(settings.app.autostart), [settings.app.autostart]);
  const change = async (v: boolean) => {
    setOn(v);
    setError(false);
    try {
      await app.setAutostart(v);
    } catch {
      setOn(!v);
      setError(true);
    }
  };
  return (
    <>
      <Head icon={<Power size={20} />} title={t.autostartTitle} text={t.autostartText} />
      <div className="ob-card">
        <Field label={t.autostart}>
          <Toggle label={t.autostart} checked={on} onChange={(v) => void change(v)} />
        </Field>
      </div>
      {error && (
        <p className="field-error" role="alert">
          {t.autostartError}
        </p>
      )}
    </>
  );
}

function Permissions({ t }: { t: Strings }) {
  const [error, setError] = useState(false);
  const rows = useMemo(
    () => [
      { icon: <Mic size={18} />, title: t.permMic, hint: t.permMicHint, url: MAC_PANES.mic },
      { icon: <MonitorUp size={18} />, title: t.permScreen, hint: t.permScreenHint, url: MAC_PANES.screen },
      { icon: <ClipboardPaste size={18} />, title: t.permAccess, hint: t.permAccessHint, url: MAC_PANES.access },
    ],
    [t],
  );
  return (
    <>
      <Head icon={<ShieldCheck size={20} />} title={t.permissionsTitle} text={t.permissionsText} />
      <div className="ob-card">
        {rows.map((r) => (
          <Field
            key={r.title}
            label={
              <span className="row-gap">
                {r.icon}
                {r.title}
              </span>
            }
            hint={`${r.hint} ${t.permStatus}.`}
          >
            <Button size="s" icon={<ExternalLink size={14} />} onClick={() => void openUrl(r.url).catch(() => setError(true))}>
              {t.permOpen}
            </Button>
          </Field>
        ))}
      </div>
      {error && (
        <p className="field-error" role="alert">
          {t.permOpenError}
        </p>
      )}
    </>
  );
}

/** Small illustration: text goes back to the field you were typing in. */
function PasteArt() {
  return (
    <svg className="ob-paste-art" viewBox="0 0 320 90" aria-hidden>
      <rect className="gi-frame" x="2" y="8" width="150" height="74" rx="8" />
      <rect className="gi-line gi-soft" x="14" y="22" width="80" height="6" rx="3" />
      <rect className="gi-input" x="14" y="40" width="126" height="18" rx="4" />
      <rect className="gi-hi" x="20" y="45" width="64" height="8" rx="2" />
      <rect className="gi-caret" x="86" y="43" width="2" height="12" />
      <path className="gi-arrow" d="M240 48 C 210 48, 190 48, 160 48" />
      <path className="gi-arrow" d="M168 42 L160 48 L168 54" />
      <rect className="gi-card" x="238" y="20" width="76" height="56" rx="10" />
      <circle className="gi-hi" cx="276" cy="44" r="12" />
      <rect className="gi-line gi-soft" x="254" y="62" width="44" height="5" rx="2.5" />
    </svg>
  );
}
