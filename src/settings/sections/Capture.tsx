import { open as openDialog } from "@tauri-apps/plugin-dialog";
import { Camera, Clipboard, Download, FolderOpen, History, Mic, Monitor, MousePointer2, Text, Trash2, Video, VolumeX } from "lucide-react";
import { useEffect, useState, type ReactNode } from "react";
import { app, recording } from "../../shared/api";
import type { AudioSource, DeepPartial, Settings, ToolStatus } from "../../shared/types";
import { Button, Keycaps, Segmented, Toggle } from "../../shared/ui";
import { CostNote, GROQ_COST } from "../CostNote";
import { ColorField, DeviceSelect, Notice, ProgressBar, SectionHeader, useEvent } from "../parts";
import { ShortcutChip } from "../ShortcutChip";
import { errorText, useSectionSave, type SectionSave } from "../useSectionSave";

type C = Settings["capture"];
type R = Settings["replay"];
type Tool = "capture" | "video" | "replay";

const SELECTION_PALETTE = ["#ffffff", "#000000", "#ff5468", "#f0b429", "#5bbf72", "#3b82f6", "#c48bff"];

/** Short labels for the replay sound switch. */
const AUDIO_OPTIONS: { value: AudioSource; label: string }[] = [
  { value: "none", label: "Nada" },
  { value: "mic", label: "Voz" },
  { value: "system", label: "PC" },
  { value: "both", label: "Las dos" },
];

const HEAR: { value: AudioSource; name: string; say: string; icon: ReactNode }[] = [
  { value: "none", name: "Sin sonido", say: "Solo la imagen.", icon: <VolumeX size={20} /> },
  { value: "mic", name: "Tu voz", say: "El micrófono.", icon: <Mic size={20} /> },
  { value: "system", name: "La computadora", say: "Lo que suena en la PC.", icon: <Monitor size={20} /> },
  {
    value: "both",
    name: "Las dos",
    say: "Tu voz y la PC.",
    icon: (
      <span className="cv-both">
        <Mic size={18} />
        <Monitor size={18} />
      </span>
    ),
  },
];

const KEEP = [15, 30, 60, 120, 300, 600];

const hasMic = (a: AudioSource) => a === "mic" || a === "both";
const hasSystem = (a: AudioSource) => a === "system" || a === "both";

/** 75 → "1 min 15 s" */
export function formatSecs(s: number): string {
  if (s < 60) return `${s} s`;
  const m = Math.floor(s / 60);
  const r = s % 60;
  return r ? `${m} min ${r} s` : `${m} min`;
}

export function CaptureSection() {
  const sv = useSectionSave();
  const [tool, setTool] = useState<Tool>("capture");
  const hk = sv.settings.hotkeys;
  const replayOn = sv.settings.replay.enabled;

  const tab = (id: Tool, name: string, say: string, accel: string, icon: ReactNode, state?: string) => (
    <button
      type="button"
      role="tab"
      id={`cv-tab-${id}`}
      aria-selected={tool === id}
      aria-controls={`cv-panel-${id}`}
      className="cv-tool"
      data-tool={id}
      onClick={() => setTool(id)}
    >
      {state && (
        <span className="cv-tool__state" data-on={replayOn || undefined}>
          {state}
        </span>
      )}
      <span className="cv-tool__top">
        <span className="cv-tool__glyph" aria-hidden="true">
          {icon}
        </span>
        <b>{name}</b>
      </span>
      <span className="cv-tool__say">{say}</span>
      <Keycaps accel={accel} size="s" />
    </button>
  );

  return (
    <>
      <SectionHeader
        id="capture"
        save={sv}
        aside={
          <>
            <ShortcutChip label="Capturar" accel={hk.capture} />
            <ShortcutChip label="Grabar" accel={hk.record} />
          </>
        }
      />

      <div className="cv-tools" role="tablist" aria-label="Herramientas">
        {tab("capture", "Captura", "Marcás un área y queda copiada.", hk.capture, <Camera size={18} />)}
        {tab("video", "Video", "Grabás la pantalla con tu voz.", hk.record, <Video size={18} />)}
        {tab("replay", "Hacia atrás", "Guarda lo que acaba de pasar.", hk.replay, <History size={18} />, replayOn ? "Prendida" : "Apagada")}
      </div>

      <div className="cv-panel" role="tabpanel" id={`cv-panel-${tool}`} aria-labelledby={`cv-tab-${tool}`} key={tool}>
        {tool === "capture" && <CapturePanel sv={sv} />}
        {tool === "video" && <VideoPanel sv={sv} />}
        {tool === "replay" && <Replay sv={sv} />}
      </div>
    </>
  );
}

/** One row of a settings card: an icon, the words, and its control. */
function Line({ icon, title, hint, children }: { icon?: ReactNode; title: string; hint?: ReactNode; children?: ReactNode }) {
  return (
    <div className="cv-line">
      {icon && (
        <span className="cv-line__ic" aria-hidden="true">
          {icon}
        </span>
      )}
      <span className="cv-line__txt">
        <b>{title}</b>
        {hint && <span>{hint}</span>}
      </span>
      {children && <span className="cv-line__ctl">{children}</span>}
    </div>
  );
}

function Block({ title, children }: { title?: string; children: ReactNode }) {
  return (
    <section className="cv-block">
      {title && <h2>{title}</h2>}
      {children}
    </section>
  );
}

function CapturePanel({ sv }: { sv: SectionSave }) {
  const c = sv.settings.capture;
  const set = (p: DeepPartial<C>) => sv.save({ capture: p });
  return (
    <>
      <Block title="Al soltar el recuadro">
        <div className="ap-picks cv-picks--after" role="radiogroup" aria-label="Al soltar el recuadro">
          <button type="button" role="radio" aria-checked={c.copyOnRelease} className="ap-pick" onClick={() => set({ copyOnRelease: true })}>
            <span className="ap-pick__art" aria-hidden="true">
              <span className="cv-scene">
                <span className="cv-scene__sel" />
                <Clipboard size={16} className="cv-scene__clip" />
              </span>
            </span>
            <b>Copiar al instante</b>
            <small>La imagen queda lista para pegar.</small>
          </button>
          <button type="button" role="radio" aria-checked={!c.copyOnRelease} className="ap-pick" onClick={() => set({ copyOnRelease: false })}>
            <span className="ap-pick__art" aria-hidden="true">
              <span className="cv-scene">
                <span className="cv-scene__ed" />
                <span className="cv-scene__pen" />
              </span>
            </span>
            <b>Abrir el editor</b>
            <small>Marcás o recortás antes de copiar.</small>
          </button>
        </div>
      </Block>

      <Block title="Recuadro">
        <div className="cv-card cv-card--pad">
          <Line title="Color del borde" hint="El que ves mientras marcás el área a capturar o grabar. Blanco por defecto." />
          <ColorField
            value={c.selectionColor.toLowerCase() === "#ffffff" ? null : c.selectionColor}
            original="#ffffff"
            palette={SELECTION_PALETTE}
            resetLabel="Volver al blanco"
            onCommit={(hex) => set({ selectionColor: hex ?? "#ffffff" })}
          />
        </div>
      </Block>

      <Block title="Historial de capturas">
        <div className="cv-card">
          <Line icon={<History size={16} />} title="Guardar lo que copiás" hint="Cada captura copiada queda en el historial para volver a copiarla. Apagado, no queda ningún archivo.">
            <Toggle label="Guardar copias en el historial" checked={c.keepCopiedCaptures} onChange={(keepCopiedCaptures) => set({ keepCopiedCaptures })} />
          </Line>
          {c.keepCopiedCaptures && (
            <Line icon={<Trash2 size={16} />} title="Borrar después de" hint="Las que guardaste vos en una carpeta no se tocan.">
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
            </Line>
          )}
        </div>
      </Block>
    </>
  );
}

function VideoPanel({ sv }: { sv: SectionSave }) {
  const c = sv.settings.capture;
  const cb = sv.settings.clipboard;
  const set = (p: DeepPartial<C>) => sv.save({ capture: p });
  return (
    <>
      <Block title="Qué se escucha">
        <div className="ap-picks cv-picks--hear" role="radiogroup" aria-label="Qué se escucha en el video">
          {HEAR.map((h) => (
            <button key={h.value} type="button" role="radio" aria-checked={c.videoAudio === h.value} className="ap-pick" onClick={() => set({ videoAudio: h.value })}>
              <span className="ap-pick__art cv-hear" aria-hidden="true">
                {h.icon}
              </span>
              <b>{h.name}</b>
              <small>{h.say}</small>
            </button>
          ))}
        </div>
        {(hasMic(c.videoAudio) || hasSystem(c.videoAudio)) && (
          <div className="cv-card">
            {hasMic(c.videoAudio) && (
              <Line icon={<Mic size={16} />} title="Micrófono" hint="El que graba tu voz.">
                <DeviceSelect kind="input" label="Micrófono del video" value={c.videoMicDevice} onChange={(videoMicDevice) => set({ videoMicDevice })} />
              </Line>
            )}
            {hasSystem(c.videoAudio) && (
              <Line icon={<Monitor size={16} />} title="Sonido de la computadora" hint="Los parlantes o auriculares cuyo sonido se graba.">
                <DeviceSelect kind="output" label="Salida de sonido" value={c.videoSystemDevice} onChange={(videoSystemDevice) => set({ videoSystemDevice })} />
              </Line>
            )}
          </div>
        )}
      </Block>

      <Block title="Imagen">
        <div className="cv-card">
          <Line title="Fluidez" hint="60 se ve más suave; 30 alcanza para tutoriales y pesa menos.">
            <span className="cv-fps" data-fps={c.videoFps} aria-hidden="true">
              <i />
            </span>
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
          </Line>
          <Line icon={<MousePointer2 size={16} />} title="Mostrar el mouse" hint="El puntero aparece en el video, útil para mostrar dónde hacés clic.">
            <Toggle label="Mostrar el mouse" checked={c.videoShowCursor} onChange={(videoShowCursor) => set({ videoShowCursor })} />
          </Line>
        </div>
      </Block>

      <Block title="Lo que decís">
        <div className="cv-card">
          <Line
            icon={<Text size={16} />}
            title="Transcribir el video"
            hint={
              hasMic(c.videoAudio)
                ? "Al terminar, pasa a texto tu voz de cada grabación, con el mismo motor del dictado."
                : "Tus videos no graban el micrófono: elegí «Tu voz» o «Las dos» arriba para que haya voz que transcribir."
            }
          >
            <Toggle label="Transcribir lo que decís en el video" checked={cb.transcribeVideoVoice} onChange={(transcribeVideoVoice) => sv.save({ clipboard: { transcribeVideoVoice } })} />
          </Line>
          {cb.transcribeVideoVoice && sv.settings.transcription?.engine === "groq" && <CostNote>{GROQ_COST.video}</CostNote>}
          {cb.transcribeVideoVoice && (
            <Line icon={<Clipboard size={16} />} title="Pegarlo junto al video" hint="Al copiar el video se pega también un .md con el minuto de cada frase, listo para pasarle a una IA.">
              <Toggle
                label="Pegar la transcripción junto al video"
                checked={cb.includeTranscriptOnCopy}
                onChange={(includeTranscriptOnCopy) => sv.save({ clipboard: { includeTranscriptOnCopy } })}
              />
            </Line>
          )}
        </div>
      </Block>

      <VideoTools />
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
      <Block>
        <div className="cv-card">
          <Line icon={<Download size={16} />} title="Herramienta de video" hint={<span className="field-error">{error}</span>} />
        </div>
      </Block>
    ) : null;
  const install = () => {
    setError(null);
    recording.installTools().catch((e) => setError(errorText(e, "No se pudo preparar el video. Revisá tu conexión.")));
  };
  return (
    <Block>
      <div className="cv-card">
        <Line
          icon={<Download size={16} />}
          title="Herramienta de video"
          hint={
            st.ready
              ? st.encoder
                ? `Lista. Comprime con ${st.encoder} (la placa de video), así grabar no pone lenta la PC.`
                : "Lista. Usa la placa de video si es compatible y, si no, el procesador."
              : "Para grabar video hace falta descargarla una sola vez."
          }
        >
          {st.downloading ? null : st.ready ? (
            <span className="ok-text">Lista</span>
          ) : (
            <Button variant="primary" icon={<Download size={16} />} onClick={install}>
              Preparar video
            </Button>
          )}
        </Line>
        {st.downloading && (
          <div className="cv-line">
            <ProgressBar value={st.progress} label="Descarga de la herramienta de video" />
          </div>
        )}
        {(error ?? st.error) && (
          <div className="cv-line">
            <span className="field-error">{error ?? st.error}</span>
          </div>
        )}
      </div>
    </Block>
  );
}

function Replay({ sv }: { sv: SectionSave }) {
  const r = sv.settings.replay;
  const c = sv.settings.capture;
  const set = (p: DeepPartial<R>) => sv.save({ replay: p });
  const [videosDir, setVideosDir] = useState<string | null>(null);
  const [state, setState] = useState<{ running: boolean; bufferedSecs: number; error: string | null } | null>(null);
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
  // The strip fills on a square-root scale of the longest preset (10 min),
  // so short spans stay readable next to "ahora".
  const share = Math.sqrt(Math.min(1, r.durationSecs / KEEP[KEEP.length - 1]));

  return (
    <>
      <Block>
        <div className="cv-card">
          <Line
            icon={<History size={16} />}
            title="Grabación hacia atrás"
            hint={
              <>
                Como la repetición de los juegos: la pantalla se graba en segundo plano y, con <Keycaps accel={sv.settings.hotkeys.replay} size="s" />, guardás lo que acaba de pasar. No guarda nada hasta que apretás el atajo.
              </>
            }
          >
            <Toggle label="Activar la grabación hacia atrás" checked={r.enabled} onChange={(enabled) => set({ enabled })} />
          </Line>
        </div>
        {!r.enabled && <p className="cv-off">Está apagada: no se graba nada en segundo plano.</p>}
      </Block>

      {r.enabled && (
        <>
          {state && (
            <Notice tone={state.error ? "error" : state.running ? "success" : "info"}>
              {state.error ?? (state.running ? `Grabando en segundo plano · ${formatSecs(Math.floor(state.bufferedSecs))} listos para guardar.` : "Arrancando…")}
            </Notice>
          )}
          <Block>
            <div className="cv-card cv-card--pad cv-rewind">
              <div className="cv-rewind__row">
                <b>Cuánto guarda</b>
                <span>Los últimos {formatSecs(r.durationSecs)}</span>
              </div>
              <div className="cv-strip" style={{ "--w": `${Math.max(12, share * 100)}%` } as React.CSSProperties} aria-hidden="true">
                <span className="cv-strip__kept" />
                <span className="cv-strip__from">−{formatSecs(r.durationSecs)}</span>
                <span className="cv-strip__now">ahora</span>
              </div>
              <Segmented
                label="Cuánto guarda"
                value={String(r.durationSecs)}
                onChange={(v) => set({ durationSecs: Number(v) })}
                options={KEEP.map((k) => ({ value: String(k), label: formatSecs(k) }))}
              />
              <p className="cv-rewind__note">Más tiempo usa más memoria.</p>
            </div>
          </Block>
          <Block>
            <div className="cv-card">
              <Line icon={<Mic size={16} />} title="Sonido" hint="Qué se escucha en lo guardado.">
                <Segmented label="Audio de la grabación hacia atrás" value={r.audio} onChange={(a) => set({ audio: a })} options={AUDIO_OPTIONS} />
              </Line>
              {hasMic(r.audio) && !hasMic(c.videoAudio) && (
                <Line icon={<Mic size={16} />} title="Micrófono" hint="El mismo que usan los videos.">
                  <DeviceSelect kind="input" label="Micrófono de la grabación hacia atrás" value={c.videoMicDevice} onChange={(videoMicDevice) => sv.save({ capture: { videoMicDevice } })} />
                </Line>
              )}
              {hasSystem(r.audio) && !hasSystem(c.videoAudio) && (
                <Line icon={<Monitor size={16} />} title="Sonido de la computadora" hint="La misma que usan los videos.">
                  <DeviceSelect kind="output" label="Salida de sonido de la grabación hacia atrás" value={c.videoSystemDevice} onChange={(videoSystemDevice) => sv.save({ capture: { videoSystemDevice } })} />
                </Line>
              )}
              <Line icon={<FolderOpen size={16} />} title="Dónde se guardan" hint={r.folder ?? (videosDir ? `${videosDir} (predeterminada)` : "Carpeta de videos (predeterminada)")}>
                <Button onClick={() => void pickFolder()}>Elegir…</Button>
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
              </Line>
            </div>
          </Block>
        </>
      )}
    </>
  );
}
