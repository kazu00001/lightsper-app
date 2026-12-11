import { open as openDialog } from "@tauri-apps/plugin-dialog";
import { ImagePlus, Play, X } from "lucide-react";
import { useEffect, useRef, useState } from "react";
import { Folder, type FolderVisualState } from "../../dictation/Folder";
import { ISLAND_SCALE, Island } from "../../dictation/Island";
import { app } from "../../shared/api";
import type { DeepPartial, FolderModel, Settings } from "../../shared/types";
import { Button, Field, Group, Segmented, Slider } from "../../shared/ui";
import type { PowerLevel } from "../../shared/types";
import { ColorField, Notice, SectionHeader, dirOf, fileSrc } from "../parts";
import { errorText, useSectionSave } from "../useSectionSave";

type A = Settings["appearance"];

const MODELS: { id: FolderModel; name: string; short: string; hint: string; original: string }[] = [
  { id: "island", name: "Isla", short: "Arriba, al centro", hint: "Una píldora negra arriba de la pantalla. La luz turquesa del borde sigue tu voz.", original: "#54e0d0" },
  { id: "realistic", name: "Realista 3D", short: "Obsidiana y oro", hint: "Obsidiana y oro.", original: "#c9a24a" },
  { id: "edge", name: "Filo de luz", short: "Negra con borde de luz", hint: "Negra mate. El borde de arriba se prende con tu voz.", original: "#54e0d0" },
  { id: "glass", name: "Vidrio", short: "Con la onda de tu voz", hint: "Una carpeta translúcida. En el papel se dibuja la onda de tu voz.", original: "#54e0d0" },
  { id: "line", name: "Trazo de luz", short: "Solo una línea de luz", hint: "La carpeta dibujada con una línea de luz. La que menos tapa.", original: "#54e0d0" },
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

const POWER_LEVELS: { value: PowerLevel; label: string }[] = [
  { value: "normal", label: "Completo" },
  { value: "light", label: "Liviano" },
  { value: "saver", label: "Ultra ahorro" },
];

const POWER_HINT: Record<PowerLevel, string> = {
  normal: "Todo cargado y animado: cada ventana se abre al instante.",
  light: "Sin animaciones, luces en movimiento ni medidor de voz en vivo. Las ventanas que no usás liberan memoria antes.",
  saver:
    "Como Liviano, y además solo quedan cargados el dictado y la captura. El portapapeles, los avisos y la barra de grabación tardan un poco más en abrirse si no los usaste hace rato.",
};

export function AppearanceSection() {
  const sv = useSectionSave();
  const onSecretTitle = useSecretClicks(() => sv.save({ dev: { prototypes: true } }));
  const a = sv.settings.appearance;
  const power: PowerLevel = a.power === "light" || a.power === "saver" ? a.power : "normal";
  const set = (p: DeepPartial<A>) => sv.save({ appearance: p });

  // Live values while dragging; persisted on release.
  const [liveColor, setLiveColor] = useState<string | null>(a.folderColor);
  const [liveScale, setLiveScale] = useState(a.folderScale);
  const [liveIsland, setLiveIsland] = useState(a.islandScale ?? 1);
  const [previewState, setPreviewState] = useState<FolderVisualState>("listening");
  const [bgError, setBgError] = useState<string | null>(null);
  // The picked image can be moved or deleted later; say so instead of a blank.
  const [bgMissing, setBgMissing] = useState(false);
  useEffect(() => setBgMissing(false), [a.customBackground]);
  useEffect(() => setLiveColor(a.folderColor), [a.folderColor]);
  useEffect(() => setLiveScale(a.folderScale), [a.folderScale]);
  useEffect(() => setLiveIsland(a.islandScale ?? 1), [a.islandScale]);

  const model = MODELS.find((m) => m.id === a.folderModel) ?? MODELS[0];
  const island = a.folderModel === "island";
  // The light stroke has no papers, so it has no papers motion.
  const papers = a.folderModel !== "line";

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

  const mode = a.mode ?? "dark";
  const bgName = a.customBackground ? a.customBackground.split(/[\\/]/).pop() : null;

  return (
    <>
      <SectionHeader id="appearance" save={sv} />

      {/* A live preview first: what you pick below shows up here. */}
      <div className="ap-stage" data-mode={mode} data-island={island || undefined}>
        <div className="ap-stage__ind" data-controls={island ? undefined : a.controlsPosition}>
          {island ? (
            <IslandPreview state={previewState} scale={liveIsland} />
          ) : (
            <>
              <Folder model={a.folderModel} color={liveColor} scale={liveScale} motion={a.papersMotion} state={previewState} level={0.55} />
              <ControlsDots position={a.controlsPosition} />
            </>
          )}
        </div>
        <div className="ap-stage__win" aria-hidden="true">
          <span className="ap-stage__side">
            <i />
            <i />
            <i />
            <i />
          </span>
          <span className="ap-stage__body">
            <i />
            <i />
            <i />
            <i />
          </span>
        </div>
      </div>
      <div className="ap-stage__states">
        <Segmented label="Estado de la vista previa" value={previewState} onChange={setPreviewState} options={PREVIEW_STATES} />
      </div>

      <section className="ap-block">
        <h2 className="secret-title" onClick={onSecretTitle}>
          Indicador de dictado
        </h2>
        <p className="ap-lead">Lo que ves mientras hablás. Elegilo por cómo se ve; la vista previa de arriba lo muestra en vivo.</p>
        <div className="ap-picks ap-picks--models" role="radiogroup" aria-label="Indicador de dictado">
          {MODELS.map((m) => (
            <button
              key={m.id}
              type="button"
              role="radio"
              aria-checked={a.folderModel === m.id}
              title={m.hint}
              className="ap-pick"
              onClick={() => set({ folderModel: m.id })}
            >
              <span className="ap-pick__art" aria-hidden="true">
                <span className={`ap-art ap-art--${m.id}`} style={{ "--c": m.original } as React.CSSProperties} />
              </span>
              <b>{m.name}</b>
              <small>{m.short}</small>
            </button>
          ))}
        </div>
        {island ? (
          <div className="ap-card">
            <Field label="Tamaño" hint={`De ${ISLAND_SCALE.min * 100} % a ${ISLAND_SCALE.max * 100} %.`}>
              <Slider
                label="Tamaño de la isla"
                min={ISLAND_SCALE.min * 100}
                max={ISLAND_SCALE.max * 100}
                step={5}
                value={Math.round(liveIsland * 100)}
                format={(v) => `${v} %`}
                onChange={(v) => setLiveIsland(v / 100)}
                onCommit={(v) => set({ islandScale: v / 100 })}
              />
            </Field>
          </div>
        ) : (
          <div className="ap-card">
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
            <Field label="Posición de los controles" hint="Silenciar, pausar y detener, al lado de la carpeta mientras dictás.">
              <Segmented
                label="Posición de los controles"
                value={a.controlsPosition}
                onChange={(controlsPosition) => set({ controlsPosition })}
                options={[
                  { value: "left", label: "Izquierda" },
                  { value: "top", label: "Arriba" },
                  { value: "bottom", label: "Abajo" },
                  { value: "right", label: "Derecha" },
                ]}
              />
            </Field>
            {papers && (
              <Field label="Movimiento de los papeles" hint="Cómo se mueven los papeles de la carpeta con tu voz.">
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
            )}
          </div>
        )}
      </section>

      <section className="ap-block">
        <h2>Modo de color</h2>
        <p className="ap-lead">«Como Windows» cambia solo cuando cambia el tema del sistema. Una imagen de fondo oscura mantiene sus colores.</p>
        <div className="ap-picks ap-picks--modes" role="radiogroup" aria-label="Modo de color">
          {COLOR_MODES.map((m) => (
            <button key={m.value} type="button" role="radio" aria-checked={mode === m.value} className="ap-pick" onClick={() => set({ mode: m.value })}>
              <span className="ap-pick__art" aria-hidden="true">
                <span className={`ap-win ap-win--${m.value}`}>
                  <i />
                </span>
              </span>
              <b>{m.label}</b>
            </button>
          ))}
        </div>
      </section>

      <section className="ap-block">
        <h2>Consumo</h2>
        <p className="ap-lead">Cuánto de la app queda listo en memoria. Todas las funciones andan en los tres niveles, y los colores y el diseño no cambian.</p>
        <Segmented label="Consumo" value={power} onChange={(p) => set({ power: p })} options={POWER_LEVELS} />
        <p className="ap-lead ap-power-hint">{POWER_HINT[power]}</p>
      </section>

      <section className="ap-block">
        <h2>Fondo de la app</h2>
        <p className="ap-lead">Una imagen detrás de todo. Los textos se ajustan para que se sigan leyendo.</p>
        <div className="ap-bg">
          <span className="ap-bg__thumb">
            {a.customBackground && !bgMissing ? (
              <img src={fileSrc(a.customBackground)!} alt="Fondo actual" onError={() => setBgMissing(true)} />
            ) : (
              <ImagePlus size={18} aria-hidden="true" />
            )}
          </span>
          <span className="ap-bg__text">
            <b>{bgName ?? "Sin imagen"}</b>
            <span>PNG, JPG, WebP, BMP o GIF.</span>
          </span>
          <Button onClick={() => void pickBackground()}>{a.customBackground ? "Cambiar" : "Elegir imagen"}</Button>
          {a.customBackground && (
            <Button variant="ghost" icon={<X size={14} />} onClick={() => set({ customBackground: null })}>
              Quitar
            </Button>
          )}
        </div>
        {bgError && <Notice tone="error">{bgError}</Notice>}
        {bgMissing && <Notice tone="warn">No se encuentra la imagen de fondo. Puede que se haya movido o borrado: elegí otra o quitala.</Notice>}
      </section>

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
          <IslandPreview state={state} scale={a.islandScale} />
        ) : (
          <Folder model={a.folderModel} color={liveColor} scale={a.folderScale} motion={a.papersMotion} state={state} level={0.6} surface={surface} />
        )}
      </div>
    </Group>
  );
}

/** The island as it looks while dictating, with a steady sample voice. */
function IslandPreview({ state, scale }: { state: FolderVisualState; scale?: number }) {
  const noop = () => {};
  return <Island state={state} scale={scale} elapsedMs={5000} muted={false} level={0.55} delivery="pasted" onStop={noop} onPause={noop} onResume={noop} onMute={noop} />;
}
