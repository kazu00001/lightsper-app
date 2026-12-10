// Engine step of the first-run guide: Groq (cloud, key) or local (a model
// downloaded once). The local download keeps going after the guide moves on.

import { Check, Cloud, Cpu, Download } from "lucide-react";
import { useEffect, useState } from "react";
import { dictation } from "../shared/api";
import type { LocalModelStatus, Settings } from "../shared/types";
import { Button, Select } from "../shared/ui";
import { ProgressBar, useEvent } from "../settings/parts";
import type { Strings } from "./i18n";

type Engine = Settings["transcription"]["engine"];
type LocalId = Settings["transcription"]["localModel"];

export function EngineChoice({ t, engine, onEngine }: { t: Strings; engine: Engine; onEngine: (e: Engine) => void }) {
  const cards: { id: Engine; icon: typeof Cloud; name: string; hint: string }[] = [
    { id: "groq", icon: Cloud, name: t.engineGroq, hint: t.engineGroqHint },
    { id: "local", icon: Cpu, name: t.engineLocal, hint: t.engineLocalHint },
  ];
  return (
    <div className="ob-engines" role="radiogroup" aria-label={t.engineTitle}>
      {cards.map(({ id, icon: Icon, name, hint }) => (
        <button key={id} type="button" role="radio" aria-checked={engine === id} className={`model-card ob-engine ${engine === id ? "is-on" : ""}`} onClick={() => onEngine(id)}>
          <strong>
            <Icon size={16} aria-hidden /> {name}
          </strong>
          <span>{hint}</span>
        </button>
      ))}
    </div>
  );
}

/** Model picker and download. Reports "installed or downloading" upward. */
export function LocalSetup({ t, model, onModel, onReady }: { t: Strings; model: LocalId; onModel: (m: LocalId) => void; onReady: (ready: boolean) => void }) {
  const [st, setSt] = useState<LocalModelStatus | null>(null);
  const [error, setError] = useState<string | null>(null);
  // From the click until the download reports in: the key shows it is busy.
  const [starting, setStarting] = useState(false);

  useEffect(() => {
    let live = true;
    dictation
      .localModelStatus(model)
      .then((s) => live && setSt(s))
      .catch(() => live && setError(t.localError));
    return () => {
      live = false;
    };
  }, [model, t.localError]);
  useEvent<LocalModelStatus>("dictation:local-model", (s) => {
    setSt(s);
    setStarting(false);
    if (s.error) setError(s.error);
  });

  const installed = !!st?.installed && st.model === model;
  const installing = !!st?.installing;
  useEffect(() => onReady(installed || installing), [installed, installing, onReady]);

  const install = () => {
    if (starting) return;
    setError(null);
    setStarting(true);
    dictation.localModelInstall(model).catch(() => {
      setStarting(false);
      setError(t.localError);
    });
  };
  const info = t.localModels.find((m) => m.value === model) ?? t.localModels[0];

  return (
    <div className="ob-key">
      <Select label={t.localModel} value={model} width={320} disabled={installing} onChange={onModel} options={t.localModels} />
      {installing ? (
        <div className="ob-local-progress">
          <span className="muted">
            {t.localInstalling} {st?.progress != null ? `${Math.round(st.progress * 100)} %` : ""}
          </span>
          <ProgressBar value={st?.progress ?? null} label={t.localInstalling} />
          <span className="muted small">{t.localKeepGoing}</span>
        </div>
      ) : installed ? (
        <span className="ok-text">
          <Check size={14} /> {t.localInstalled}
        </span>
      ) : (
        <Button variant="primary" icon={<Download size={16} />} loading={starting} onClick={install}>
          {t.localInstall(info.size)}
        </Button>
      )}
      {error && !installing && <span className="field-error">{error}</span>}
    </div>
  );
}
