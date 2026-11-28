import { open as openDialog } from "@tauri-apps/plugin-dialog";
import { Download, FolderOpen, RotateCcw, Scissors, Trash2 } from "lucide-react";
import { useCallback, useEffect, useState } from "react";
import { app, recording } from "../../shared/api";
import type { AudioSource, DeepPartial, PendingVideo, Settings, ToolStatus } from "../../shared/types";
import { Button, ConfirmButton, Field, Group, Segmented, Slider, Toggle, formatBytes, formatWhen } from "../../shared/ui";
import { HotkeyField } from "../HotkeyField";
import { ColorField, DeviceSelect, LoadingRow, MediaGrid, Notice, ProgressBar, SectionHeader, isBusy, useAppStatus, useEvent } from "../parts";
import { errorText, useSectionSave, type SectionSave } from "../useSectionSave";
import { useDefaultHotkeys } from "./Hotkeys";

type C = Settings["capture"];
type R = Settings["replay"];

const SELECTION_PALETTE = ["#ffffff", "#000000", "#ff5468", "#f0b429", "#5bbf72", "#3b82f6", "#c48bff"];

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
      <SectionHeader id="capture" save={sv} />

      <Group title="Capturas">
        <Field label="Copiar al soltar" hint="La captura va directo al portapapeles sin abrir el editor.">
          <Toggle label="Copiar al soltar" checked={c.copyOnRelease} onChange={(copyOnRelease) => set({ copyOnRelease })} />
        </Field>
        <Field stacked label="Color del recuadro de selección" hint="Blanco por defecto.">
          <ColorField
            value={c.selectionColor.toLowerCase() === "#ffffff" ? null : c.selectionColor}
            original="#ffffff"
            palette={SELECTION_PALETTE}
            resetLabel="Volver al blanco"
            onCommit={(hex) => set({ selectionColor: hex ?? "#ffffff" })}
          />
        </Field>
      </Group>

      <Group title="Video">
        <Field label="Sonido del video" hint="Qué audio se graba junto con la pantalla.">
          <Segmented
            label="Sonido del video"
            value={c.videoAudio}
            onChange={(videoAudio) => set({ videoAudio })}
            options={[
              { value: "none", label: "Sin audio" },
              { value: "mic", label: "Micrófono" },
              { value: "system", label: "Sonido del sistema" },
              { value: "both", label: "Ambos" },
            ]}
          />
        </Field>
        {(c.videoAudio === "mic" || c.videoAudio === "both") && (
          <Field label="Micrófono del video">
            <DeviceSelect kind="input" label="Micrófono del video" value={c.videoMicDevice} onChange={(videoMicDevice) => set({ videoMicDevice })} />
          </Field>
        )}
        {(c.videoAudio === "system" || c.videoAudio === "both") && (
          <Field label="Salida de sonido a grabar">
            <DeviceSelect kind="output" label="Salida de sonido" value={c.videoSystemDevice} onChange={(videoSystemDevice) => set({ videoSystemDevice })} />
          </Field>
        )}
        <Field label="Cuadros por segundo" hint="60 se ve más fluido; 30 ocupa menos espacio.">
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
        <Field label="Mostrar el cursor en el video">
          <Toggle label="Mostrar el cursor" checked={c.videoShowCursor} onChange={(videoShowCursor) => set({ videoShowCursor })} />
        </Field>
        <VideoTools />
      </Group>

      <Group title="Historial de capturas" aside={<span className="muted small">Las últimas 12 imágenes y videos</span>}>
        <div className="group-pad">
          <MediaGrid pageSize={12} />
        </div>
      </Group>

      <Group title="Videos pendientes de recuperación">
        <div className="group-pad">
          <PendingVideos />
        </div>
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
      <Field label="Codificación">
        <span className="field-error">{error}</span>
      </Field>
    ) : null;
  const install = () => {
    setError(null);
    recording.installTools().catch((e) => setError(errorText(e, "No se pudo preparar el video. Revisá tu conexión.")));
  };
  return (
    <Field
      label="Codificación"
      stacked={st.downloading}
      hint={
        st.ready
          ? st.encoder
            ? `Usa ${st.encoder}. Si la placa de video no es compatible, usa el procesador.`
            : "Usa la placa de video si hay una compatible y, si no, el procesador."
          : "Para grabar video hace falta descargar una herramienta una sola vez."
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

function PendingVideos() {
  const [items, setItems] = useState<PendingVideo[] | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [recovered, setRecovered] = useState<Record<string, string>>({});
  const [busy, setBusy] = useState<string | null>(null);
  const load = useCallback(() => {
    recording
      .pendingList()
      .then((l) => (setItems(l), setError(null)))
      .catch((e) => setError(errorText(e, "No se pudo leer la lista de videos pendientes.")));
  }, []);
  useEffect(load, [load]);

  const recover = async (id: string) => {
    setBusy(id);
    try {
      const { path } = await recording.recover(id);
      setRecovered((r) => ({ ...r, [id]: path }));
      void app.toast("Video recuperado").catch(() => {});
    } catch (e) {
      setError(errorText(e, "No se pudo recuperar ese video."));
    } finally {
      setBusy(null);
    }
  };
  const discard = async (id: string) => {
    try {
      await recording.discard(id);
      load();
    } catch (e) {
      setError(errorText(e));
    }
  };

  if (error && !items) return <Notice tone="error">{error}</Notice>;
  if (!items) return <LoadingRow>Buscando…</LoadingRow>;
  if (!items.length) return <Notice tone="success">No hay videos pendientes. Todas las grabaciones se guardaron bien.</Notice>;
  return (
    <div className="list">
      {error && <Notice tone="error">{error}</Notice>}
      {items.map((v) => {
        const path = recovered[v.id];
        return (
          <div key={v.id} className="list-row">
            <div className="list-row__text">
              <strong>Grabación del {formatWhen(v.createdAt)}</strong>
              <span className="muted small">
                {v.segments} {v.segments === 1 ? "tramo" : "tramos"} · {formatBytes(v.sizeBytes)}
              </span>
            </div>
            {path ? (
              <>
                <Button size="s" icon={<FolderOpen size={14} />} onClick={() => void app.revealPath(path).catch(() => {})}>
                  Mostrar
                </Button>
                <Button size="s" icon={<Scissors size={14} />} onClick={() => void recording.openTrimmer(path).catch((e) => setError(errorText(e)))}>
                  Recortar
                </Button>
              </>
            ) : (
              <>
                <Button size="s" variant="primary" icon={<RotateCcw size={14} />} loading={busy === v.id} onClick={() => void recover(v.id)}>
                  Recuperar
                </Button>
                <ConfirmButton icon={<Trash2 size={14} />} label="Descartar" confirmLabel="¿Descartar?" onConfirm={() => void discard(v.id)} />
              </>
            )}
          </div>
        );
      })}
    </div>
  );
}

function Replay({ sv }: { sv: SectionSave }) {
  const r = sv.settings.replay;
  const set = (p: DeepPartial<R>) => sv.save({ replay: p });
  const [duration, setDuration] = useState(r.durationSecs);
  const [videosDir, setVideosDir] = useState<string | null>(null);
  const [state, setState] = useState<{ running: boolean; bufferedSecs: number; error: string | null } | null>(null);
  const status = useAppStatus();
  const defaults = useDefaultHotkeys();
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

  const audio: { value: AudioSource; label: string }[] = [
    { value: "none", label: "Ninguno" },
    { value: "system", label: "De la computadora" },
    { value: "mic", label: "Micrófono" },
    { value: "both", label: "Los dos" },
  ];

  return (
    <Group title="Grabación hacia atrás">
      <Field label="Activar la grabación hacia atrás" hint="Graba en segundo plano el monitor principal. Con su atajo guardás lo que acaba de pasar y se abre el recortador.">
        <Toggle label="Activar la grabación hacia atrás" checked={r.enabled} onChange={(enabled) => set({ enabled })} />
      </Field>
      {r.enabled && state && (
        <Notice tone={state.error ? "error" : state.running ? "success" : "info"}>
          {state.error ?? (state.running ? `Grabando en segundo plano · ${formatSecs(Math.floor(state.bufferedSecs))} listos para guardar.` : "Arrancando…")}
        </Notice>
      )}
      <Field label="Atajo propio" hint="Guarda los últimos segundos.">
        <HotkeyField action="replay" label="Grabación hacia atrás" value={sv.settings.hotkeys.replay} defaultAccel={defaults?.replay} locked={isBusy(status)} track={sv.track} />
      </Field>
      <Field label="Duración" hint="De 5 segundos a 10 minutos. Más duración usa más memoria.">
        <span className="slider-wide">
          <Slider label="Duración" min={5} max={600} step={5} value={duration} format={formatSecs} onChange={setDuration} onCommit={(durationSecs) => set({ durationSecs })} />
        </span>
      </Field>
      <Field label="Audio">
        <Segmented label="Audio de la grabación hacia atrás" value={r.audio} onChange={(a) => set({ audio: a })} options={audio} />
      </Field>
      {(r.audio === "mic" || r.audio === "both") && !(sv.settings.capture.videoAudio === "mic" || sv.settings.capture.videoAudio === "both") && (
        <Field label="Micrófono" hint="El mismo que usan los videos.">
          <DeviceSelect kind="input" label="Micrófono de la grabación hacia atrás" value={sv.settings.capture.videoMicDevice} onChange={(videoMicDevice) => sv.save({ capture: { videoMicDevice } })} />
        </Field>
      )}
      {(r.audio === "system" || r.audio === "both") && !(sv.settings.capture.videoAudio === "system" || sv.settings.capture.videoAudio === "both") && (
        <Field label="Salida de sonido a grabar" hint="La misma que usan los videos.">
          <DeviceSelect kind="output" label="Salida de sonido de la grabación hacia atrás" value={sv.settings.capture.videoSystemDevice} onChange={(videoSystemDevice) => sv.save({ capture: { videoSystemDevice } })} />
        </Field>
      )}
      <Field label="Carpeta de los videos" hint={r.folder ?? (videosDir ? `${videosDir} (predeterminada)` : "Carpeta de videos (predeterminada)")}>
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
