import { open as openDialog } from "@tauri-apps/plugin-dialog";
import { ImagePlus, Play, X } from "lucide-react";
import { useEffect, useRef, useState } from "react";
import { Folder, type FolderVisualState } from "../../dictation/Folder";
import { Island } from "../../dictation/Island";
import { app } from "../../shared/api";
import type { DeepPartial, FolderModel, Settings } from "../../shared/types";
import { Button, Field, Group, Segmented, Slider } from "../../shared/ui";
import { ColorField, Notice, SectionHeader, dirOf, fileSrc } from "../parts";
import { errorText, useSectionSave } from "../useSectionSave";

type A = Settings["appearance"];

const MODELS: { id: FolderModel; name: string; hint: string; original: string }[] = [
  { id: "island", name: "Isla", hint: "Una píldora negra arriba de la pantalla. La luz turquesa del borde sigue tu voz.", original: "#54e0d0" },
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

const COLOR_MODES: { value: A["mode"]; label: string }[] = [
  { value: "dark", label: "Oscuro" },
  { value: "light", label: "Claro" },
  { value: "system", label: "Como Windows" },
];

export function AppearanceSection() {
  const sv = useSectionSave();
  const onSecretTitle = useSecretClicks(() => sv.save({ dev: { prototypes: true } }));
  const a = sv.settings.appearance;
  const set = (p: DeepPartial<A>) => sv.save({ appearance: p });

  // Live values while dragging; persisted on release.
  const [liveColor, setLiveColor] = useState<string | null>(a.folderColor);
  const [liveScale, setLiveScale] = useState(a.folderScale);
  const [previewState, setPreviewState] = useState<FolderVisualState>("listening");
  const [bgError, setBgError] = useState<string | null>(null);
  // The picked image can be moved or deleted later; say so instead of a blank.
  const [bgMissing, setBgMissing] = useState(false);
  useEffect(() => setBgMissing(false), [a.customBackground]);
  useEffect(() => setLiveColor(a.folderColor), [a.folderColor]);
  useEffect(() => setLiveScale(a.folderScale), [a.folderScale]);

  const model = MODELS.find((m) => m.id === a.folderModel) ?? MODELS[0];
  const island = a.folderModel === "island";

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

      <Group title="Colores">
        <Field label="Modo de color" hint="Oscuro es el aspecto de siempre. «Como Windows» cambia solo cuando cambia el tema del sistema. Una imagen de fondo oscura mantiene sus colores.">
          <Segmented label="Modo de color" value={a.mode ?? "dark"} onChange={(mode) => set({ mode })} options={COLOR_MODES} />
        </Field>
      </Group>

      <Group title="Fondo de la app">
        <Field label="Fondo personalizado" hint="Una imagen de fondo para la app. Los textos se adaptan para mantener el contraste.">
          {a.customBackground && !bgMissing && <img className="bg-thumb" src={fileSrc(a.customBackground)!} alt="Fondo actual" onError={() => setBgMissing(true)} />}
          <Button icon={<ImagePlus size={16} />} onClick={() => void pickBackground()}>
            {a.customBackground ? "Cambiar imagen…" : "Elegir imagen…"}
          </Button>
          {a.customBackground && (
            <Button variant="ghost" icon={<X size={14} />} onClick={() => set({ customBackground: null })}>
              Quitar
            </Button>
          )}
        </Field>
        {bgError && <Notice tone="error">{bgError}</Notice>}
        {bgMissing && <Notice tone="warn">No se encuentra la imagen de fondo. Puede que se haya movido o borrado: elegí otra o quitala.</Notice>}
      </Group>

      <Group
        title={
          <span className="secret-title" onClick={onSecretTitle}>
            Indicador de dictado
          </span>
        }
      >
        <div className="folder-editor">
          <div className="folder-editor__preview">
            <div className="folder-stage" data-controls={island ? undefined : a.controlsPosition} data-island={island || undefined}>
              {island ? (
                <IslandPreview state={previewState} />
              ) : (
                <>
                  <Folder model={a.folderModel} color={liveColor} scale={liveScale} motion={a.papersMotion} state={previewState} level={0.55} />
                  <ControlsDots position={a.controlsPosition} />
                </>
              )}
            </div>
            <Segmented label="Estado de la vista previa" value={previewState} onChange={setPreviewState} options={PREVIEW_STATES} />
          </div>
          <div className="folder-editor__models" role="radiogroup" aria-label="Indicador de dictado">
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
        {!island && (
          <>
        <Field stacked label="Color" hint="Tocá un color rápido, arrastrá en el cuadro o escribí su código. «Volver al original» recupera el color del modelo.">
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
        <Field label="Posición de los controles" hint="Los botones de silenciar, pausar y detener, al lado de la carpeta mientras dictás.">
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
        <Field label="Movimiento de los papeles" hint="Cómo se mueven los papeles de la carpeta con tu voz mientras dictás.">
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
          </>
        )}
      </Group>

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

/** Five quick clicks on a title reveal the hidden prototypes mode. */
function useSecretClicks(onSecret: () => void) {
  const clicks = useRef<number[]>([]);
  return () => {
    const now = Date.now();
    clicks.current = [...clicks.current.filter((t) => now - t < 2500), now];
    if (clicks.current.length >= 5) {
      clicks.current = [];
      onSecret();
      void app.toast("Modo de prototipos activado", "info").catch(() => {});
    }
  };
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
        {a.folderModel === "island" ? (
          <IslandPreview state={state} />
        ) : (
          <Folder model={a.folderModel} color={liveColor} scale={a.folderScale} motion={a.papersMotion} state={state} level={0.6} surface={surface} />
        )}
      </div>
    </Group>
  );
}

/** The island as it looks while dictating, with a steady sample voice. */
function IslandPreview({ state }: { state: FolderVisualState }) {
  const noop = () => {};
  return <Island state={state} elapsedMs={5000} muted={false} level={0.55} delivery="pasted" onStop={noop} onPause={noop} onResume={noop} onMute={noop} />;
}
