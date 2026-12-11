import { open as openDialog } from "@tauri-apps/plugin-dialog";
import { Download, FolderOpen } from "lucide-react";
import { useEffect, useState } from "react";
import { app, recording } from "../../shared/api";
import type { AudioSource, DeepPartial, Settings, ToolStatus } from "../../shared/types";
import { Button, Field, Group, Keycaps, Segmented, Slider, Toggle } from "../../shared/ui";
import { ColorField, DeviceSelect, Notice, ProgressBar, SectionHeader, useEvent } from "../parts";
import { ShortcutChip } from "../ShortcutChip";
import { errorText, useSectionSave, type SectionSave } from "../useSectionSave";

type C = Settings["capture"];
type R = Settings["replay"];

const SELECTION_PALETTE = ["#ffffff", "#000000", "#ff5468", "#f0b429", "#5bbf72", "#3b82f6", "#c48bff"];

/** One wording and order for both audio pickers (videos and replay). */
const AUDIO_OPTIONS: { value: AudioSource; label: string }[] = [
  { value: "none", label: "Sin audio" },
  { value: "mic", label: "Micrófono" },
  { value: "system", label: "Sonido del sistema" },
  { value: "both", label: "Ambos" },
];

/** 75 → "1 min 15 s" */
export function formatSecs(s: number): string {
  if (s < 60) return `${s} s`;
  const m = Math.floor(s / 60);
  const r = s % 60;
  return r ? `${m} min ${r} s` : `${m} min`;
}

export function CaptureSection() {
  const sv = useSectionSave();
  const c = sv.settings.capture;
  const set = (p: DeepPartial<C>) => sv.save({ capture: p });

  return (
    <>
      <SectionHeader
        id="capture"
        save={sv}
        aside={
          <>
            <ShortcutChip label="Capturar" accel={sv.settings.hotkeys.capture} />
            <ShortcutChip label="Grabar" accel={sv.settings.hotkeys.record} />
          </>
        }
      />

      <Group title="Captura de pantalla">
        <Field label="Copiar sin abrir el editor" hint="Al soltar el recuadro, la imagen se copia directo para pegarla. Apagado, se abre el editor para marcar o recortar antes.">
          <Toggle label="Copiar sin abrir el editor" checked={c.copyOnRelease} onChange={(copyOnRelease) => set({ copyOnRelease })} />
        </Field>
        <Field label="Guardar copias en el historial" hint="Al copiar una captura se guarda una imagen para volver a copiarla desde el historial. Apagado, no queda ningún archivo.">
          <Toggle label="Guardar copias en el historial" checked={c.keepCopiedCaptures} onChange={(keepCopiedCaptures) => set({ keepCopiedCaptures })} />
        </Field>
        {c.keepCopiedCaptures && (
          <Field label="Borrar copias viejas" hint="Las capturas copiadas se borran solas pasado este tiempo. Las que guardaste vos en una carpeta no se tocan.">
            <Segmented
              label="Borrar copias viejas"
              value={String(c.copiedCapturesDays)}
              onChange={(v) => set({ copiedCapturesDays: Number(v) })}
              options={[
                { value: "7", label: "7 días" },
                { value: "30", label: "30 días" },
                { value: "90", label: "90 días" },
                { value: "0", label: "Nunca" },
              ]}
            />
          </Field>
        )}
        <Field stacked label="Color del recuadro" hint="El borde que ves mientras marcás el área a capturar o grabar. Blanco por defecto.">
          <ColorField
            value={c.selectionColor.toLowerCase() === "#ffffff" ? null : c.selectionColor}
            original="#ffffff"
            palette={SELECTION_PALETTE}
            resetLabel="Volver al blanco"
            onCommit={(hex) => set({ selectionColor: hex ?? "#ffffff" })}
          />
        </Field>
      </Group>

      <Group title="Grabación de pantalla">
        <Field label="Sonido" hint="Qué se escucha en el video: tu voz, lo que suena en la computadora o las dos cosas.">
          <Segmented
            label="Sonido del video"
            value={c.videoAudio}
            onChange={(videoAudio) => set({ videoAudio })}
            options={AUDIO_OPTIONS}
          />
        </Field>
        {(c.videoAudio === "mic" || c.videoAudio === "both") && (
          <Field label="Micrófono" hint="El que graba tu voz.">
            <DeviceSelect kind="input" label="Micrófono del video" value={c.videoMicDevice} onChange={(videoMicDevice) => set({ videoMicDevice })} />
          </Field>
        )}
        {(c.videoAudio === "system" || c.videoAudio === "both") && (
          <Field label="Sonido de la computadora" hint="Los parlantes o auriculares cuyo sonido se graba.">
            <DeviceSelect kind="output" label="Salida de sonido" value={c.videoSystemDevice} onChange={(videoSystemDevice) => set({ videoSystemDevice })} />
          </Field>
        )}
        <Field label="Fluidez" hint="Cuadros por segundo. 60 se ve más suave (juegos, movimientos rápidos); 30 alcanza para tutoriales y pesa menos.">
          <Segmented
            label="Cuadros por segundo"
            value={String(c.videoFps) as "24" | "30" | "60"}
            onChange={(v) => set({ videoFps: Number(v) as C["videoFps"] })}
            options={[
              { value: "24", label: "24" },
              { value: "30", label: "30" },
              { value: "60", label: "60" },
            ]}
          />
        </Field>
        <Field label="Mostrar el mouse" hint="El puntero aparece en el video, útil para mostrar dónde hacés clic.">
          <Toggle label="Mostrar el mouse" checked={c.videoShowCursor} onChange={(videoShowCursor) => set({ videoShowCursor })} />
        </Field>
        <Field
          label="Transcribir lo que decís en el video"
          hint={
            c.videoAudio === "mic" || c.videoAudio === "both"
              ? "Pasa a texto tu voz de cada grabación, con el mismo motor del dictado."
              : "Tus videos no graban el micrófono: elegí «Micrófono» o «Ambos» en Sonido para que haya voz que transcribir."
          }
        >
          <Toggle
            label="Transcribir lo que decís en el video"
            checked={sv.settings.clipboard.transcribeVideoVoice}
            onChange={(transcribeVideoVoice) => sv.save({ clipboard: { transcribeVideoVoice } })}
          />
        </Field>
        <Field
          label="Pegar la transcripción junto al video"
          hint={sv.settings.clipboard.transcribeVideoVoice ? "Al copiar el video se pega también un .md con el minuto de cada frase, listo para pasarle a una IA." : "Activá primero la transcripción."}
        >
          <Toggle
            label="Pegar la transcripción junto al video"
            checked={sv.settings.clipboard.includeTranscriptOnCopy}
            disabled={!sv.settings.clipboard.transcribeVideoVoice}
            onChange={(includeTranscriptOnCopy) => sv.save({ clipboard: { includeTranscriptOnCopy } })}
          />
        </Field>
        <VideoTools />
      </Group>

      <Replay sv={sv} />
    </>
  );
}

function VideoTools() {
  const [st, setSt] = useState<ToolStatus | null>(null);
  const [error, setError] = useState<string | null>(null);
  useEffect(() => {
    recording
      .toolStatus()
      .then(setSt)
      .catch((e) => setError(errorText(e, "No se pudo leer el estado de la herramienta de video.")));
  }, []);
  useEvent<ToolStatus>("recording:tools", setSt);
  if (!st)
    return error ? (
      <Field label="Herramienta de video">
        <span className="field-error">{error}</span>
      </Field>
    ) : null;
  const install = () => {
    setError(null);
    recording.installTools().catch((e) => setError(errorText(e, "No se pudo preparar el video. Revisá tu conexión.")));
  };
  return (
    <Field
      label="Herramienta de video"
      stacked={st.downloading}
      hint={
        st.ready
          ? st.encoder
            ? `Lista. Comprime con ${st.encoder} (la placa de video), así grabar no pone lenta la PC.`
            : "Lista. Usa la placa de video si es compatible y, si no, el procesador."
          : "Para grabar video hace falta descargarla una sola vez."
      }
    >
      {st.downloading ? (
        <ProgressBar value={st.progress} label="Descarga de la herramienta de video" />
      ) : st.ready ? (
        <span className="ok-text">Lista</span>
      ) : (
        <Button variant="primary" icon={<Download size={16} />} onClick={install}>
          Preparar video
        </Button>
      )}
      {(error ?? st.error) && <span className="field-error">{error ?? st.error}</span>}
    </Field>
  );
}

function Replay({ sv }: { sv: SectionSave }) {
  const r = sv.settings.replay;
  const set = (p: DeepPartial<R>) => sv.save({ replay: p });
  const [duration, setDuration] = useState(r.durationSecs);
  const [videosDir, setVideosDir] = useState<string | null>(null);
  const [state, setState] = useState<{ running: boolean; bufferedSecs: number; error: string | null } | null>(null);
  useEffect(() => setDuration(r.durationSecs), [r.durationSecs]);
  useEffect(() => {
    void app
      .dataDirs()
      .then((d) => setVideosDir(`${d.videos}\\Repeticiones`))
      .catch(() => {});
  }, []);
  useEffect(() => {
    if (!r.enabled) {
      setState(null);
      return;
    }
    const poll = () => void recording.replayState().then(setState).catch(() => {});
    poll();
    // Skip while Settings is hidden (it hides on close instead of unloading).
    const id = window.setInterval(() => document.visibilityState === "visible" && poll(), 2000);
    return () => window.clearInterval(id);
  }, [r.enabled]);

  const pickFolder = async () => {
    const dir = await openDialog({ directory: true, multiple: false, title: "Carpeta para la grabación hacia atrás" }).catch(() => null);
    if (typeof dir === "string") set({ folder: dir });
  };

  return (
    <Group title="Grabación hacia atrás">
      <Field
        label="Activar"
        hint={
          <>
            Como la repetición de los juegos: la pantalla principal se graba todo el tiempo en segundo plano y, con <Keycaps accel={sv.settings.hotkeys.replay} size="s" />, guardás lo que acaba de pasar y se abre el recortador. No guarda nada hasta que apretás el atajo.
          </>
        }
      >
        <Toggle label="Activar la grabación hacia atrás" checked={r.enabled} onChange={(enabled) => set({ enabled })} />
      </Field>
      {r.enabled && state && (
        <Notice tone={state.error ? "error" : state.running ? "success" : "info"}>
          {state.error ?? (state.running ? `Grabando en segundo plano · ${formatSecs(Math.floor(state.bufferedSecs))} listos para guardar.` : "Arrancando…")}
        </Notice>
      )}
      <Field label="Cuánto guarda" hint="Los últimos segundos que entran en cada guardado. Más tiempo usa más memoria.">
        <span className="slider-wide">
          <Slider label="Duración" min={5} max={600} step={5} value={duration} format={formatSecs} onChange={setDuration} onCommit={(durationSecs) => set({ durationSecs })} />
        </span>
      </Field>
      <Field label="Sonido" hint="Qué se escucha en lo guardado.">
        <Segmented label="Audio de la grabación hacia atrás" value={r.audio} onChange={(a) => set({ audio: a })} options={AUDIO_OPTIONS} />
      </Field>
      {(r.audio === "mic" || r.audio === "both") && !(sv.settings.capture.videoAudio === "mic" || sv.settings.capture.videoAudio === "both") && (
        <Field label="Micrófono" hint="El mismo que usan los videos.">
          <DeviceSelect kind="input" label="Micrófono de la grabación hacia atrás" value={sv.settings.capture.videoMicDevice} onChange={(videoMicDevice) => sv.save({ capture: { videoMicDevice } })} />
        </Field>
      )}
      {(r.audio === "system" || r.audio === "both") && !(sv.settings.capture.videoAudio === "system" || sv.settings.capture.videoAudio === "both") && (
        <Field label="Sonido de la computadora" hint="La misma que usan los videos.">
          <DeviceSelect kind="output" label="Salida de sonido de la grabación hacia atrás" value={sv.settings.capture.videoSystemDevice} onChange={(videoSystemDevice) => sv.save({ capture: { videoSystemDevice } })} />
        </Field>
      )}
      <Field label="Dónde se guardan" hint={r.folder ?? (videosDir ? `${videosDir} (predeterminada)` : "Carpeta de videos (predeterminada)")}>
        <Button icon={<FolderOpen size={16} />} onClick={() => void pickFolder()}>
          Elegir carpeta…
        </Button>
        {(r.folder ?? videosDir) && (
          <Button variant="ghost" onClick={() => void app.openPath((r.folder ?? videosDir)!).catch(() => {})}>
            Abrir
          </Button>
        )}
        {r.folder && (
          <Button variant="ghost" onClick={() => set({ folder: null })}>
            Usar la predeterminada
          </Button>
        )}
      </Field>
    </Group>
  );
}
