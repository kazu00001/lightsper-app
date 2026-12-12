import { Check, Cloud, Cpu, Download, HardDrive } from "lucide-react";
import { useEffect, useRef, useState } from "react";
import { dictation } from "../../shared/api";
import type { DeepPartial, LocalModelStatus, Settings } from "../../shared/types";
import { Button, ConfirmButton, Field, Group, Segmented, Select, Toggle, formatBytes } from "../../shared/ui";
import { CostNote, GROQ_COST } from "../CostNote";
import { GroqKeyField } from "../GroqKeyField";
import { MicTest } from "../MicTest";
import { DeviceSelect, ExternalLinkButton, Notice, ProgressBar, SectionHeader, useEvent } from "../parts";
import { errorText, useSectionSave } from "../useSectionSave";

type T = Settings["transcription"];

const LOCAL_MODELS: { value: T["localModel"]; name: string; label: string; size: string; ram: string }[] = [
  { value: "base", name: "Base", label: "Base — el más rápido", size: "unos 150 MB", ram: "unos 400 MB" },
  { value: "small", name: "Small", label: "Small — equilibrado", size: "unos 490 MB", ram: "unos 850 MB" },
  { value: "large-v3-turbo", name: "Large v3 Turbo", label: "Large v3 Turbo — el más preciso", size: "unos 575 MB", ram: "unos 1 GB" },
];

/** Removing is instant on disk; the emptying bar lasts this long so it is seen. */
const REMOVE_MS = 900;
/** How long "Modelo quitado" stays before the field is back to normal. */
const REMOVED_MS = 4000;

/** Friendly model name for copy ("Large v3 Turbo", not "large-v3-turbo"). */
const modelName = (id: string) => LOCAL_MODELS.find((m) => m.value === id)?.name ?? id;

export function TranscriptionSection() {
  const sv = useSectionSave();
  const t = sv.settings.transcription;
  const set = (p: DeepPartial<T>) => sv.save({ transcription: p });

  return (
    <>
      <SectionHeader id="transcription" save={sv} />

      <Group title="Motor">
        <Field
          label="Motor de transcripción"
          hint={
            t.engine === "groq"
              ? "Groq, en la nube: rápido y preciso. Necesita clave e internet."
              : "Local, en tu PC: sin internet y sin que el audio salga de la computadora. Requiere instalar un modelo."
          }
        >
          <Segmented
            label="Motor de transcripción"
            value={t.engine}
            onChange={(engine) => set({ engine })}
            options={[
              { value: "groq", label: "Groq (nube)", icon: <Cloud size={14} /> },
              { value: "local", label: "Local (PC)", icon: <Cpu size={14} /> },
            ]}
          />
        </Field>
        {t.engine === "groq" ? (
          <Field
            label="Modelo de Groq"
            hint={
              <>
                Turbo responde más rápido; Large v3 es un poco más preciso.
                {t.groqModel === "whisper-large-v3" && <CostNote>{GROQ_COST.largeV3}</CostNote>}
              </>
            }
          >
            <Select
              label="Modelo de Groq"
              value={t.groqModel}
              width={240}
              onChange={(groqModel) => set({ groqModel })}
              options={[
                { value: "whisper-large-v3-turbo", label: "Whisper Large v3 Turbo" },
                { value: "whisper-large-v3", label: "Whisper Large v3" },
              ]}
            />
          </Field>
        ) : (
          <LocalModel selected={t.localModel} onSelect={(localModel) => set({ localModel })} />
        )}
      </Group>

      <Group title="Clave de Groq" aside={<ExternalLinkButton url="https://console.groq.com/keys">Sacar una clave</ExternalLinkButton>}>
        <Field
          stacked
          label="Tu clave"
          hint={
            t.engine === "groq"
              ? "Se guarda en el almacén seguro del sistema y se muestra enmascarada."
              : "No hace falta con el motor local. Se usa también para transcribir la voz de los videos."
          }
        >
          <GroqKeyField track={sv.track} />
        </Field>
      </Group>

      <Group title="Audio">
        <Field label="Idioma del audio" hint="Elegir el idioma fijo da mejores resultados que la detección automática.">
          <Select
            label="Idioma del audio"
            value={t.language}
            onChange={(language) => set({ language })}
            options={[
              { value: "es", label: "Español" },
              { value: "en", label: "Inglés" },
              { value: "pt", label: "Portugués" },
              { value: "auto", label: "Detección automática" },
            ]}
          />
        </Field>
        <Field label="Micrófono" hint="El predeterminado del sistema o uno específico.">
          <DeviceSelect kind="input" label="Micrófono" value={t.micDevice} onChange={(micDevice) => set({ micDevice })} />
        </Field>
        <Field
          label="Micrófono siempre listo"
          hint="Empieza a escuchar en el instante en que tocás el atajo, incluso con auriculares inalámbricos. Windows muestra el micrófono en uso; nada se guarda fuera del dictado."
        >
          <Toggle label="Micrófono siempre listo" checked={t.keepMicReady} onChange={(keepMicReady) => set({ keepMicReady })} />
        </Field>
        <Field label="Probar el micrófono" hint="Graba 5 segundos sin transcribir y los borra.">
          <MicTest />
        </Field>
      </Group>

      <Group title="Al terminar">
        <Field label="Copiar el texto automáticamente" hint="El texto queda en el portapapeles listo para pegar.">
          <Toggle label="Copiar el texto automáticamente" checked={t.autoCopy} onChange={(autoCopy) => set({ autoCopy })} />
        </Field>
        <Field label="Pegarlo en el campo exacto donde estabas" hint="Vuelve al campo donde escribías, incluso en el navegador, y pega una sola vez.">
          <Toggle label="Pegar en el campo donde estabas" checked={t.autoPaste} onChange={(autoPaste) => set({ autoPaste })} />
        </Field>
        <Field label="Transcribir mientras grabás" hint="Por tramos en segundo plano: al terminar solo falta el último tramo.">
          <Toggle label="Transcribir mientras grabás" checked={t.streamChunks} onChange={(streamChunks) => set({ streamChunks })} />
        </Field>
        <Field label="Reducir los silencios" hint="Acorta las pausas largas antes de enviar el audio. Es más rápido y gasta menos.">
          <Toggle label="Reducir los silencios" checked={t.trimSilence} onChange={(trimSilence) => set({ trimSilence })} />
        </Field>
      </Group>
    </>
  );
}

function LocalModel({ selected, onSelect }: { selected: T["localModel"]; onSelect: (m: T["localModel"]) => void }) {
  const [st, setSt] = useState<LocalModelStatus | null>(null);
  const [error, setError] = useState<string | null>(null);
  // From the click until the download reports in: the key shows it is busy.
  const [starting, setStarting] = useState(false);
  // Removing: the bytes being freed, while the bar empties. Removed: the
  // bytes freed, said for a few seconds.
  const [removing, setRemoving] = useState<number | null>(null);
  const [removed, setRemoved] = useState<number | null>(null);
  const removedTimer = useRef(0);
  useEffect(() => () => window.clearTimeout(removedTimer.current), []);
  useEffect(() => {
    let live = true;
    dictation
      .localModelStatus(selected)
      .then((s) => live && setSt(s))
      .catch((e) => live && setError(errorText(e, "No se pudo leer el estado del modelo local.")));
    return () => {
      live = false;
    };
  }, [selected]);
  useEvent<LocalModelStatus>("dictation:local-model", (s) => {
    setSt(s);
    setStarting(false);
    if (!s.error) setError(null);
  });

  const info = LOCAL_MODELS.find((m) => m.value === selected)!;
  const installedHere = !!st?.installed && st.model === selected;
  const install = () => {
    if (starting) return;
    setError(null);
    setStarting(true);
    dictation.localModelInstall(selected).catch((e) => {
      setStarting(false);
      setError(errorText(e, "No se pudo instalar el modelo. Revisá tu conexión."));
    });
  };
  const remove = async () => {
    if (removing !== null || !st) return;
    const bytes = st.sizeBytes;
    setError(null);
    setRemoving(bytes);
    const seen = new Promise((r) => window.setTimeout(r, REMOVE_MS));
    try {
      await Promise.all([dictation.localModelRemove(), seen]);
    } catch (e) {
      await seen;
      setRemoving(null);
      setError(errorText(e));
      return;
    }
    setRemoving(null);
    setSt((s) => s && { ...s, installed: false, sizeBytes: 0 });
    setRemoved(bytes);
    window.clearTimeout(removedTimer.current);
    removedTimer.current = window.setTimeout(() => setRemoved(null), REMOVED_MS);
  };
  const err = error ?? st?.error ?? null;

  return (
    <>
      <Field label="Modelo local" hint={`Se descarga una sola vez (${info.size}). Mientras dictás queda cargado y usa ${info.ram} de memoria; se libera solo al rato de no usarlo.`}>
        <Select label="Modelo local" value={selected} width={280} onChange={onSelect} options={LOCAL_MODELS} />
      </Field>
      <Field label="Estado del modelo" stacked={!!st?.installing || removing !== null}>
        {removing !== null ? (
          <div className="stack">
            <span className="muted">
              Quitando «{info.name}»… se liberan {formatBytes(removing)}
            </span>
            <div className="progress progress--drain" role="progressbar" aria-label="Quitando el modelo local">
              <i style={{ animationDuration: `${REMOVE_MS}ms` }} />
            </div>
          </div>
        ) : st?.installing ? (
          <div className="stack">
            <span className="muted">Descargando el modelo… {st.progress !== null ? `${Math.round(st.progress * 100)} %` : ""}</span>
            <ProgressBar value={st.progress} label="Descarga del modelo local" />
          </div>
        ) : installedHere ? (
          <>
            <span className="ok-text">
              <HardDrive size={14} /> Instalado · {formatBytes(st!.sizeBytes)}
            </span>
            <ConfirmButton label="Quitar" confirmLabel="¿Quitar el modelo?" onConfirm={() => void remove()} />
          </>
        ) : (
          <>
            {removed !== null && (
              <span className="ok-text model-removed" role="status">
                <Check size={14} className="model-removed__check" /> Modelo quitado · {formatBytes(removed)} liberados
              </span>
            )}
          <Button variant="primary" icon={<Download size={16} />} loading={starting} onClick={install}>
            {st?.installed ? `Instalar ${info.name}` : "Instalar modelo"}
          </Button>
          </>
        )}
      </Field>
      {st?.installed && !installedHere && !st.installing && (
        <Notice tone="info">
          Tenés instalado el modelo «{modelName(st.model)}». Instalá «{info.name}» para usarlo, o volvé a elegir «{modelName(st.model)}».
        </Notice>
      )}
      {err && (
        <Notice tone="error" action={!st?.installing && <Button size="s" loading={starting} onClick={install}>Reintentar</Button>}>
          {err}
        </Notice>
      )}
      {!st?.installed && !st?.installing && !err && removing === null && removed === null && (
        <Notice tone="warn">Sin un modelo instalado, el dictado local no puede transcribir.</Notice>
      )}
    </>
  );
}
