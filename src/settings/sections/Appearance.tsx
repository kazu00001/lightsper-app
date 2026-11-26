import { open as openDialog } from "@tauri-apps/plugin-dialog";
import { ImagePlus, Play, X } from "lucide-react";
import { useEffect, useRef, useState } from "react";
import { Folder, type FolderVisualState } from "../../dictation/Folder";
import { app } from "../../shared/api";
import { THEMES } from "../../shared/theme";
import type { DeepPartial, FolderModel, Settings } from "../../shared/types";
import { Button, CinemaCamera, Field, Group, Logo, Segmented, Slider } from "../../shared/ui";
import { ColorField, Notice, SectionHeader, dirOf, fileSrc } from "../parts";
import { errorText, useSectionSave } from "../useSectionSave";

type A = Settings["appearance"];

const MODELS: { id: FolderModel; name: string; hint: string; original: string }[] = [
  { id: "animated", name: "Animada original", hint: "La clásica, en violeta.", original: "#8e55f0" },
  { id: "metallic", name: "Metálica", hint: "Se tiñe de cualquier color y conserva los brillos.", original: "#9aa3b5" },
  { id: "realistic", name: "Realista 3D", hint: "Obsidiana y oro.", original: "#c9a24a" },
  { id: "pill", name: "Píldora", hint: "La más liviana: una pastilla mínima.", original: "#8e55f0" },
];

const PALETTE = ["#8e55f0", "#e0457b", "#ff7a45", "#f0b429", "#5bbf72", "#1fa2a8", "#3b82f6", "#9aa3b5", "#2a2a2e"];

const PREVIEW_STATES: { value: FolderVisualState; label: string }[] = [
  { value: "listening", label: "Escuchando" },
  { value: "paused", label: "En pausa" },
  { value: "transcribing", label: "Transcribiendo" },
  { value: "done", label: "Listo" },
];

export function AppearanceSection() {
  const sv = useSectionSave();
  const a = sv.settings.appearance;
  const set = (p: DeepPartial<A>) => sv.save({ appearance: p });

  // Live values while dragging; persisted on release.
  const [liveColor, setLiveColor] = useState<string | null>(a.folderColor);
  const [liveScale, setLiveScale] = useState(a.folderScale);
  const [previewState, setPreviewState] = useState<FolderVisualState>("listening");
  const [bgError, setBgError] = useState<string | null>(null);
  useEffect(() => setLiveColor(a.folderColor), [a.folderColor]);
  useEffect(() => setLiveScale(a.folderScale), [a.folderScale]);

  const model = MODELS.find((m) => m.id === a.folderModel) ?? MODELS[0];

  const pickBackground = async () => {
    setBgError(null);
    try {
      const path = await openDialog({
        title: "Elegí una imagen de fondo",
        multiple: false,
        directory: false,
        filters: [{ name: "Imágenes", extensions: ["png", "jpg", "jpeg", "webp", "bmp", "gif"] }],
      });
      if (typeof path !== "string") return;
      await app.allowAssetDir(dirOf(path));
      set({ customBackground: path });
    } catch (e) {
      setBgError(errorText(e, "No se pudo usar esa imagen. Probá con otra."));
    }
  };

  return (
    <>
      <SectionHeader id="appearance" save={sv} />

      <Group title="Tema de la app">
        <div className="themes" role="radiogroup" aria-label="Tema de la app">
          {THEMES.map((th) => (
            <button
              key={th.id}
              type="button"
              role="radio"
              aria-checked={a.theme === th.id}
              className={`theme-card ${a.theme === th.id ? "is-on" : ""}`}
              onClick={() => set({ theme: th.id })}
            >
              <span className="theme-card__swatch" style={{ background: th.swatch[0] }}>
                <i style={{ background: th.swatch[1] }} />
                <b style={{ background: th.swatch[2] }} />
              </span>
              <span className="theme-card__name">
                {th.name}
                {th.id === "plum" && <small>Por defecto</small>}
              </span>
            </button>
          ))}
        </div>
        <Field label="Fondo personalizado" hint="Una imagen de fondo para la app. Los textos se adaptan para mantener el contraste.">
          {a.customBackground && <img className="bg-thumb" src={fileSrc(a.customBackground)!} alt="Fondo actual" />}
          <Button icon={<ImagePlus size={15} />} onClick={() => void pickBackground()}>
            {a.customBackground ? "Cambiar imagen…" : "Elegir imagen…"}
          </Button>
          {a.customBackground && (
            <Button variant="ghost" icon={<X size={14} />} onClick={() => set({ customBackground: null })}>
              Quitar
            </Button>
          )}
        </Field>
        {bgError && <Notice tone="error">{bgError}</Notice>}
      </Group>

      <Group title="Carpeta de dictado">
        <div className="folder-editor">
          <div className="folder-editor__preview">
            <div className="folder-stage" data-controls={a.controlsPosition}>
              <Folder model={a.folderModel} color={liveColor} scale={liveScale} motion={a.papersMotion} state={previewState} level={0.55} />
              <ControlsDots position={a.controlsPosition} />
            </div>
            <Segmented label="Estado de la vista previa" value={previewState} onChange={setPreviewState} options={PREVIEW_STATES} />
          </div>
          <div className="folder-editor__models" role="radiogroup" aria-label="Modelo de carpeta">
            {MODELS.map((m) => (
              <button
                key={m.id}
                type="button"
                role="radio"
                aria-checked={a.folderModel === m.id}
                className={`model-card ${a.folderModel === m.id ? "is-on" : ""}`}
                onClick={() => set({ folderModel: m.id })}
              >
                <strong>{m.name}</strong>
                <span>{m.hint}</span>
              </button>
            ))}
          </div>
        </div>
        <Field stacked label="Color" hint="Paleta, tono, brillo o un código HEX. «Volver al original» recupera el color del modelo.">
          <ColorField value={a.folderColor} original={model.original} palette={PALETTE} onPreview={setLiveColor} onCommit={(folderColor) => (setLiveColor(folderColor), set({ folderColor }))} />
        </Field>
        <Field label="Tamaño" hint="De 60 % a 125 %.">
          <Slider
            label="Tamaño de la carpeta"
            min={60}
            max={125}
            step={5}
            value={Math.round(liveScale * 100)}
            format={(v) => `${v} %`}
            onChange={(v) => setLiveScale(v / 100)}
            onCommit={(v) => set({ folderScale: v / 100 })}
          />
        </Field>
        <Field label="Posición de los controles" hint="Dónde aparecen silenciar, pausar y detener.">
          <Segmented
            label="Posición de los controles"
            value={a.controlsPosition}
            onChange={(controlsPosition) => set({ controlsPosition })}
            options={[
              { value: "right", label: "Derecha" },
              { value: "left", label: "Izquierda" },
              { value: "top", label: "Arriba" },
              { value: "bottom", label: "Abajo" },
            ]}
          />
        </Field>
        <Field label="Movimiento de los papeles" hint="Cómo se mueven mientras escucha.">
          <Segmented
            label="Movimiento de los papeles"
            value={a.papersMotion}
            onChange={(papersMotion) => set({ papersMotion })}
            options={[
              { value: "wave", label: "Ola" },
              { value: "stairs", label: "Escalera" },
            ]}
          />
        </Field>
      </Group>

      <Samples onSecret={() => sv.save({ dev: { prototypes: true } })} />

      {sv.settings.dev.prototypes && <Prototypes settings={sv.settings} liveColor={liveColor} onHide={() => sv.save({ dev: { prototypes: false } })} />}
    </>
  );
}

function ControlsDots({ position }: { position: A["controlsPosition"] }) {
  return (
    <span className={`controls-dots controls-dots--${position}`} aria-hidden>
      <i />
      <i />
      <i />
    </span>
  );
}

/** "Muestras de otros indicadores". Five quick clicks on the title reveal the hidden prototypes mode. */
function Samples({ onSecret }: { onSecret: () => void }) {
  const clicks = useRef<number[]>([]);
  const onTitle = () => {
    const now = Date.now();
    clicks.current = [...clicks.current.filter((t) => now - t < 2500), now];
    if (clicks.current.length >= 5) {
      clicks.current = [];
      onSecret();
      void app.toast("Modo de prototipos activado", "info").catch(() => {});
    }
  };
  const dots = ["", "var(--st-recording)", "var(--st-paused)", "var(--st-transcribing)"];
  return (
    <Group
      title={
        <span className="secret-title" onClick={onTitle}>
          Muestras de otros indicadores
        </span>
      }
    >
      <div className="samples">
        <figure>
          <div className="samples__row">
            <CinemaCamera size={32} />
            <CinemaCamera size={32} recording />
          </div>
          <figcaption>Cámara de cine (capturas y video)</figcaption>
        </figure>
        <figure>
          <div className="samples__row">
            {[16, 20, 24, 32].map((size, i) => (
              <span key={size} className="tray-sample" title={`${size} px`}>
                <Logo size={size} />
                {dots[i] && <i style={{ background: dots[i], width: Math.max(5, size * 0.38), height: Math.max(5, size * 0.38) }} />}
              </span>
            ))}
          </div>
          <figcaption>Icono de la bandeja en varios tamaños y estados</figcaption>
        </figure>
      </div>
    </Group>
  );
}

const SIM: { state: FolderVisualState; ms: number }[] = [
  { state: "listening", ms: 3200 },
  { state: "transcribing", ms: 1800 },
  { state: "done", ms: 1800 },
  { state: "idle", ms: 0 },
];

function Prototypes({ settings, liveColor, onHide }: { settings: Settings; liveColor: string | null; onHide: () => void }) {
  const a = settings.appearance;
  const [surface, setSurface] = useState<"light" | "dark" | "black">("dark");
  const [state, setState] = useState<FolderVisualState>("idle");
  const timers = useRef<number[]>([]);
  useEffect(() => () => timers.current.forEach(clearTimeout), []);
  const simulate = () => {
    timers.current.forEach(clearTimeout);
    let at = 0;
    timers.current = SIM.map((s) => {
      const id = window.setTimeout(() => setState(s.state), at);
      at += s.ms;
      return id;
    });
  };
  return (
    <Group title="Modo oculto de prototipos" aside={<Button size="s" variant="ghost" onClick={onHide}>Ocultar este modo</Button>}>
      <Field label="Superficie" hint="Simulá cómo se ve una grabación sobre fondos claros, oscuros o negros.">
        <Segmented
          label="Superficie"
          value={surface}
          onChange={setSurface}
          options={[
            { value: "light", label: "Claro" },
            { value: "dark", label: "Oscuro" },
            { value: "black", label: "Negro" },
          ]}
        />
        <Button variant="primary" icon={<Play size={14} />} onClick={simulate}>
          Simular grabación
        </Button>
      </Field>
      <div className={`proto-stage proto-stage--${surface}`}>
        <Folder model={a.folderModel} color={liveColor} scale={a.folderScale} motion={a.papersMotion} state={state} level={0.6} surface={surface} />
      </div>
    </Group>
  );
}
