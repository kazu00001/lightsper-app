// Groq API key: validated against Groq before it is stored (secrets.setGroqKey),
// kept in the OS secure store and shown masked. Used by settings and onboarding.

import { Eye, EyeOff, KeyRound } from "lucide-react";
import { useEffect, useState } from "react";
import { secrets } from "../shared/api";
import { Button, ConfirmButton, Spinner, TextField } from "../shared/ui";
import { errorText } from "./useSectionSave";

const STRINGS = {
  es: {
    placeholder: "Pegá tu clave (empieza con gsk_)",
    save: "Validar y guardar",
    checking: "Validando…",
    change: "Cambiar",
    remove: "Quitar",
    confirmRemove: "¿Quitar la clave?",
    cancel: "Cancelar",
    show: "Mostrar la clave",
    hide: "Ocultar la clave",
    saved: "Clave válida y guardada",
    empty: "Pegá la clave antes de validarla.",
    format: "Las claves de Groq empiezan con gsk_. Revisá que la copiaste entera.",
    fallback: "No se pudo validar la clave. Revisá tu conexión y probá de nuevo.",
    loading: "Leyendo la clave guardada…",
    removeFailed: "No se pudo quitar la clave. Probá de nuevo.",
  },
  en: {
    placeholder: "Paste your key (starts with gsk_)",
    save: "Validate and save",
    checking: "Validating…",
    change: "Change",
    remove: "Remove",
    confirmRemove: "Remove the key?",
    cancel: "Cancel",
    show: "Show the key",
    hide: "Hide the key",
    saved: "Valid key saved",
    empty: "Paste the key before validating it.",
    format: "Groq keys start with gsk_. Check that you copied all of it.",
    fallback: "Couldn't validate the key. Check your connection and try again.",
    loading: "Reading the saved key…",
    removeFailed: "Couldn't remove the key. Try again.",
  },
};

export function GroqKeyField({
  onStatus,
  track,
  lang = "es",
}: {
  /** Called with whether a valid key is stored. */
  onStatus?: (present: boolean) => void;
  track?: <T>(p: Promise<T>) => Promise<T | undefined>;
  lang?: "es" | "en";
}) {
  const t = STRINGS[lang];
  const [status, setStatus] = useState<{ present: boolean; masked: string | null } | null>(null);
  const [editing, setEditing] = useState(false);
  const [key, setKey] = useState("");
  const [reveal, setReveal] = useState(false);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [justSaved, setJustSaved] = useState(false);

  useEffect(() => {
    secrets
      .groqStatus()
      .then((s) => {
        setStatus(s);
        onStatus?.(s.present);
      })
      .catch(() => setStatus({ present: false, masked: null }));
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, []);

  const submit = async () => {
    if (busy) return;
    const k = key.trim();
    if (!k) return setError(t.empty);
    if (!k.startsWith("gsk_")) return setError(t.format);
    setBusy(true);
    setError(null);
    try {
      // `track` swallows rejections, so keep the real error to show it.
      let failure: unknown;
      const op = secrets.setGroqKey(k).catch((e) => {
        failure = e;
        throw e;
      });
      const res = track ? await track(op) : await op;
      if (!res) throw failure ?? new Error(t.fallback);
      if (!res.ok) {
        setError(lang === "es" && res.message ? res.message : t.fallback);
        return;
      }
      const s = await secrets.groqStatus();
      setStatus(s);
      setKey("");
      setEditing(false);
      setJustSaved(true);
      onStatus?.(s.present);
    } catch (e) {
      setError(lang === "es" ? errorText(e, t.fallback) : t.fallback);
    } finally {
      setBusy(false);
    }
  };

  const remove = async () => {
    let failure: unknown;
    const op = secrets.clearGroqKey().catch((e) => {
      failure = e;
      throw e;
    });
    await (track ? track(op) : op.catch(() => undefined));
    if (failure !== undefined) {
      setError(lang === "es" ? errorText(failure, t.removeFailed) : t.removeFailed);
      return;
    }
    setError(null);
    setStatus({ present: false, masked: null });
    setJustSaved(false);
    onStatus?.(false);
  };

  if (!status)
    return (
      <span className="row-gap muted">
        <Spinner size={14} /> {t.loading}
      </span>
    );

  if (status.present && !editing) {
    return (
      <div className="groq-key">
        <span className="groq-key__masked">
          <KeyRound size={16} />
          <code>{status.masked ?? "gsk_••••"}</code>
          {justSaved && <span className="ok-text">{t.saved}</span>}
        </span>
        <Button size="s" onClick={() => setEditing(true)}>
          {t.change}
        </Button>
        <ConfirmButton label={t.remove} confirmLabel={t.confirmRemove} onConfirm={() => void remove()} />
        {error && (
          <span className="field-error" role="alert">
            {error}
          </span>
        )}
      </div>
    );
  }

  return (
    <div className="groq-key groq-key--edit">
      <div className="groq-key__row">
        <TextField
          type={reveal ? "text" : "password"}
          value={key}
          autoFocus={editing}
          placeholder={t.placeholder}
          aria-label="Clave de Groq"
          invalid={!!error}
          style={{ flex: 1, minWidth: 0 }}
          onChange={(e) => {
            setKey(e.target.value);
            setError(null);
          }}
          onKeyDown={(e) => e.key === "Enter" && !busy && void submit()}
          suffix={
            <button type="button" className="field-eye" aria-label={reveal ? t.hide : t.show} title={reveal ? t.hide : t.show} onClick={() => setReveal((r) => !r)}>
              {reveal ? <EyeOff size={16} /> : <Eye size={16} />}
            </button>
          }
        />
        <Button variant="primary" loading={busy} onClick={() => void submit()}>
          {busy ? t.checking : t.save}
        </Button>
        {status.present && (
          <Button variant="ghost" onClick={() => (setEditing(false), setError(null), setKey(""))}>
            {t.cancel}
          </Button>
        )}
      </div>
      {error && (
        <span className="field-error" role="alert">
          {error}
        </span>
      )}
    </div>
  );
}
