// Building blocks shared by the settings sections (and the onboarding).

import { convertFileSrc } from "@tauri-apps/api/core";
import { openUrl } from "@tauri-apps/plugin-opener";
import { Check, CircleAlert, CircleCheck, Copy, ExternalLink, Film, FolderOpen, ImageIcon, Info, RefreshCw, Search, Trash2, TriangleAlert } from "lucide-react";
import { useCallback, useEffect, useRef, useState, type CSSProperties, type ReactNode } from "react";
import { app, dictation, media } from "../shared/api";
import { orTell } from "../shared/tell";
import { on } from "../shared/rpc";
import type { AppStatus, AudioDevice, MediaItem } from "../shared/types";
import { Button, IconButton, SaveIndicator, Select, Slider, Spinner, TextField, formatDuration, formatWhen } from "../shared/ui";
import { hexToHsv, hsToWheel, hsvToHex, normalizeHex, wheelToHs } from "./color";
import { SECTIONS, type SectionId } from "./sections";
import { errorText, type SectionSave } from "./useSectionSave";

// ------------------------------------------------------------- hooks ----

/** Subscribe to a Rust event for the component's lifetime. */
export function useEvent<T>(event: string, cb: (payload: T) => void) {
  const ref = useRef(cb);
  ref.current = cb;
  useEffect(() => on<T>(event, (p) => ref.current(p)), [event]);
}

const IDLE: AppStatus = { dictation: "idle", video: false, replay: false, label: "ready" };

export function useAppStatus(): AppStatus {
  const [s, setS] = useState(IDLE);
  useEffect(() => {
    void app.status().then(setS).catch(() => {});
  }, []);
  useEvent<AppStatus>("status:changed", setS);
  return s;
}

/** True while a recording is running (hotkeys stay locked). */
export function isBusy(s: AppStatus): boolean {
  return s.dictation !== "idle" || s.video;
}

export async function copyToClipboard(text: string): Promise<void> {
  try {
    await navigator.clipboard.writeText(text);
  } catch {
    await dictation.copyText(text);
  }
}

export async function openExternal(url: string): Promise<void> {
  await openUrl(url);
}

export function fileSrc(path: string | null | undefined): string | null {
  return path ? convertFileSrc(path) : null;
}

/** Current value of a theme color variable as HEX (for pickers), or the fallback. */
export function themeHex(variable: string, fallback: string): string {
  const v = getComputedStyle(document.documentElement).getPropertyValue(variable);
  return normalizeHex(v) ?? fallback;
}

export function dirOf(path: string): string {
  return path.replace(/[\\/][^\\/]+$/, "");
}

// ------------------------------------------------------------ layout ----

export function SectionHeader({ id, save, aside }: { id: SectionId; save?: SectionSave; aside?: ReactNode }) {
  const def = SECTIONS.find((s) => s.id === id)!;
  return (
    <header className="sec-head">
      <div className="sec-head__text">
        <h1>{def.title}</h1>
        <p>{def.subtitle}</p>
      </div>
      <div className="sec-head__aside">
        {aside}
        {save && (
          <span className="sec-head__save" title={save.error ?? undefined}>
            <SaveIndicator state={save.state} />
          </span>
        )}
      </div>
      {save?.state === "error" && save.error && (
        <div className="sec-head__error" role="alert">
          {save.error}
        </div>
      )}
    </header>
  );
}

const NOTICE_ICON = {
  info: <Info size={16} />,
  warn: <TriangleAlert size={16} />,
  error: <CircleAlert size={16} />,
  success: <CircleCheck size={16} />,
};

export function Notice({
  tone = "info",
  icon,
  children,
  action,
}: {
  tone?: keyof typeof NOTICE_ICON;
  /** Replaces the tone's icon (16 px). */
  icon?: ReactNode;
  children: ReactNode;
  action?: ReactNode;
}) {
  return (
    <div className={`notice notice--${tone}`} role={tone === "error" ? "alert" : undefined}>
      <span className="notice__icon">{icon ?? NOTICE_ICON[tone]}</span>
      <div className="notice__body">{children}</div>
      {action && <div className="notice__action">{action}</div>}
    </div>
  );
}

/** value 0..1, or null for indeterminate. Animated with transform only. */
export function ProgressBar({ value, label }: { value: number | null; label: string }) {
  const pct = value === null ? undefined : Math.round(Math.max(0, Math.min(1, value)) * 100);
  return (
    <div className={`progress ${value === null ? "is-indeterminate" : ""}`} role="progressbar" aria-label={label} aria-valuenow={pct} aria-valuemin={0} aria-valuemax={100}>
      <i style={value === null ? undefined : ({ transform: `scaleX(${Math.max(0, Math.min(1, value))})` } as CSSProperties)} />
    </div>
  );
}

export function EmptyState({ icon, title, hint, action }: { icon: ReactNode; title: string; hint?: ReactNode; action?: ReactNode }) {
  return (
    <div className="empty">
      <span className="empty__icon">{icon}</span>
      <strong>{title}</strong>
      {hint && <p>{hint}</p>}
      {action}
    </div>
  );
}

/** A waiting row: spinner and a short text, centered in its panel. */
export function LoadingRow({ children }: { children: ReactNode }) {
  return (
    <div className="loading-row" role="status">
      <Spinner size={16} />
      <span>{children}</span>
    </div>
  );
}

/** Copy with inline confirmation ("Copiado") — no toast round trip. */
export function CopyButton({ onCopy, label = "Copiar", size = "s" }: { onCopy: () => Promise<unknown>; label?: string; size?: "s" | "m" }) {
  const [state, setState] = useState<"idle" | "done" | "error">("idle");
  const t = useRef(0);
  useEffect(() => () => window.clearTimeout(t.current), []);
  return (
    <Button
      size={size}
      variant="secondary"
      icon={state === "done" ? <Check size={14} /> : state === "error" ? <CircleAlert size={14} /> : <Copy size={14} />}
      onClick={async () => {
        try {
          await onCopy();
          setState("done");
        } catch {
          setState("error");
        }
        window.clearTimeout(t.current);
        t.current = window.setTimeout(() => setState("idle"), 1400);
      }}
    >
      {state === "done" ? "Copiado" : state === "error" ? "No se pudo copiar" : label}
    </Button>
  );
}

/** Icon button that asks once before a destructive action. */
export function ConfirmIconButton({ label, confirmLabel, onConfirm, children }: { label: string; confirmLabel: string; onConfirm: () => void; children: ReactNode }) {
  const [armed, setArmed] = useState(false);
  const t = useRef(0);
  useEffect(() => () => window.clearTimeout(t.current), []);
  return (
    <IconButton
      size="s"
      tone="danger"
      label={armed ? confirmLabel : label}
      className={armed ? "is-armed" : ""}
      onBlur={() => setArmed(false)}
      onClick={() => {
        if (armed) {
          setArmed(false);
          onConfirm();
        } else {
          setArmed(true);
          window.clearTimeout(t.current);
          t.current = window.setTimeout(() => setArmed(false), 3000);
        }
      }}
    >
      {armed ? <Check size={16} /> : children}
    </IconButton>
  );
}

export function ExternalLinkButton({ url, children }: { url: string; children: ReactNode }) {
  return (
    <Button variant="ghost" size="s" icon={<ExternalLink size={14} />} onClick={() => orTell(openExternal(url), "No se pudo abrir el enlace.")}>
      {children}
    </Button>
  );
}

// ----------------------------------------------------------- devices ----

const DEFAULT_DEVICE = "__default";

export function DeviceSelect({
  kind,
  value,
  onChange,
  label,
  disabled,
  defaultLabel = "Predeterminado del sistema",
  refreshLabel = "Actualizar lista",
  missingLabel = "no conectado",
}: {
  kind: "input" | "output";
  value: string | null;
  onChange: (id: string | null) => void;
  label: string;
  disabled?: boolean;
  defaultLabel?: string;
  refreshLabel?: string;
  missingLabel?: string;
}) {
  const [devices, setDevices] = useState<AudioDevice[] | null>(null);
  const [loading, setLoading] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const load = useCallback(async () => {
    setLoading(true);
    setError(null);
    try {
      setDevices(await (kind === "input" ? app.audioInputs() : app.audioOutputs()));
    } catch (e) {
      setError(errorText(e, "No se pudo leer la lista de dispositivos."));
    } finally {
      setLoading(false);
    }
  }, [kind]);
  useEffect(() => {
    void load();
  }, [load]);

  const options = [{ value: DEFAULT_DEVICE, label: defaultLabel }, ...(devices ?? []).map((d) => ({ value: d.id, label: d.name }))];
  // The id is the device name, so the stored choice can be shown before the
  // list arrives (or when it cannot be read); "missing" only once it is known.
  if (value && !(devices ?? []).some((d) => d.id === value)) options.push({ value, label: devices ? `${value} (${missingLabel})` : value });
  return (
    <span className="device-select">
      <Select
        label={label}
        value={value ?? DEFAULT_DEVICE}
        options={options}
        disabled={disabled}
        width={260}
        onChange={(v) => onChange(v === DEFAULT_DEVICE ? null : v)}
      />
      <IconButton label={refreshLabel} onClick={() => void load()} disabled={loading}>
        {loading ? <Spinner size={16} /> : <RefreshCw size={16} />}
      </IconButton>
      {error && <span className="field-error">{error}</span>}
    </span>
  );
}

// ------------------------------------------------------------- color ----

export function ColorField({
  value,
  original,
  palette,
  onPreview,
  onCommit,
  resetLabel = "Volver al original",
  picker = "pad",
}: {
  /** null = original color. */
  value: string | null;
  original: string;
  palette: string[];
  onPreview?: (hex: string) => void;
  onCommit: (hex: string | null) => void;
  resetLabel?: string;
  /** "wheel": hue around, white in the centre (a border colour); "pad":
   *  intensity and brightness square plus a hue slider. */
  picker?: "pad" | "wheel";
}) {
  const shown = value ?? original;
  const [hsv, setHsv] = useState(() => hexToHsv(shown));
  const [hexText, setHexText] = useState(shown);
  const [invalid, setInvalid] = useState(false);
  useEffect(() => {
    setHsv(hexToHsv(shown));
    setHexText(shown);
    setInvalid(false);
  }, [shown]);

  const fromHsv = (h: number, s: number, v: number) => {
    const hex = hsvToHex(h, s, v);
    setHsv({ h, s, v });
    setHexText(hex);
    onPreview?.(hex);
    return hex;
  };
  const commitHex = () => {
    const n = normalizeHex(hexText);
    if (!n) {
      setInvalid(true);
      return;
    }
    setInvalid(false);
    onPreview?.(n);
    onCommit(n);
  };

  const latest = useRef(hsv);
  latest.current = hsv;
  const pad = useRef<HTMLDivElement>(null);
  const fromPad = (e: { clientX: number; clientY: number }) => {
    const r = pad.current?.getBoundingClientRect();
    if (!r || !r.width || !r.height) return;
    const sat = Math.min(1, Math.max(0, (e.clientX - r.left) / r.width));
    const val = Math.min(1, Math.max(0, 1 - (e.clientY - r.top) / r.height));
    fromHsv(latest.current.h, sat, val);
  };
  const commitLatest = () => onCommit(hsvToHex(latest.current.h, latest.current.s, latest.current.v));
  const padKey = (e: React.KeyboardEvent) => {
    const step = e.shiftKey ? 0.1 : 0.02;
    const { h, s: sat, v } = latest.current;
    const moves: Record<string, [number, number]> = { ArrowLeft: [-step, 0], ArrowRight: [step, 0], ArrowUp: [0, step], ArrowDown: [0, -step] };
    const m = moves[e.key];
    if (!m) return;
    e.preventDefault();
    const hex = fromHsv(h, Math.min(1, Math.max(0, sat + m[0])), Math.min(1, Math.max(0, v + m[1])));
    onCommit(hex);
  };

  const wheel = useRef<HTMLDivElement>(null);
  const fromWheel = (e: { clientX: number; clientY: number }) => {
    const r = wheel.current?.getBoundingClientRect();
    if (!r || !r.width) return;
    const { h, s: sat } = wheelToHs(e.clientX - (r.left + r.width / 2), e.clientY - (r.top + r.height / 2), r.width / 2);
    fromHsv(h, sat, 1);
  };
  const wheelKey = (e: React.KeyboardEvent) => {
    const { h, s: sat } = latest.current;
    const turn = e.shiftKey ? 15 : 5;
    const moves: Record<string, [number, number]> = { ArrowLeft: [-turn, 0], ArrowRight: [turn, 0], ArrowUp: [0, 0.05], ArrowDown: [0, -0.05] };
    const m = moves[e.key];
    if (!m) return;
    e.preventDefault();
    const nh = (Math.round(h) + m[0] + 360) % 360;
    const ns = Math.round(Math.min(1, Math.max(0, sat + m[1])) * 100) / 100;
    onCommit(fromHsv(nh, ns, 1));
  };
  const knob = hsToWheel(hsv.h, hsv.s, 50);

  return (
    <div className="color-field">
      {picker === "wheel" ? (
        <div className="color-field__pick color-field__pick--wheel">
          <div
            ref={wheel}
            className="color-wheel"
            role="slider"
            tabIndex={0}
            aria-label="Color del borde"
            aria-valuetext={hsv.s < 0.02 ? "Blanco" : `Tono ${Math.round(hsv.h)}°, intensidad ${Math.round(hsv.s * 100)} %`}
            onPointerDown={(e) => {
              e.currentTarget.setPointerCapture(e.pointerId);
              fromWheel(e);
            }}
            onPointerMove={(e) => e.buttons & 1 && fromWheel(e)}
            onPointerUp={commitLatest}
            onKeyDown={wheelKey}
          >
            <span className="color-wheel__frame" style={{ borderColor: hsvToHex(hsv.h, hsv.s, hsv.v) }} aria-hidden />
            <span
              className="color-wheel__knob"
              style={{ left: `${50 + knob.x}%`, top: `${50 + knob.y}%`, background: hsvToHex(hsv.h, hsv.s, hsv.v) }}
              aria-hidden
            />
          </div>
          <span className="color-field__caption color-wheel__hint">Arrastrá hacia el borde para más color; al centro, blanco.</span>
        </div>
      ) : (
      <div className="color-field__pick">
        <div
          ref={pad}
          className="sv-pad"
          style={{ "--hue": `hsl(${Math.round(hsv.h)} 100% 50%)` } as CSSProperties}
          role="slider"
          tabIndex={0}
          aria-label="Intensidad y brillo"
          aria-valuetext={`Intensidad ${Math.round(hsv.s * 100)} %, brillo ${Math.round(hsv.v * 100)} %`}
          onPointerDown={(e) => {
            e.currentTarget.setPointerCapture(e.pointerId);
            fromPad(e);
          }}
          onPointerMove={(e) => e.buttons & 1 && fromPad(e)}
          onPointerUp={commitLatest}
          onKeyDown={padKey}
        >
          <span className="sv-pad__knob" style={{ left: `${hsv.s * 100}%`, top: `${(1 - hsv.v) * 100}%`, background: hsvToHex(hsv.h, hsv.s, hsv.v) }} />
        </div>
        <span className="hue-slider">
          <Slider
            label="Tono"
            min={0}
            max={359}
            value={Math.round(hsv.h)}
            onChange={(h) => fromHsv(h, hsv.s < 0.05 ? 0.75 : hsv.s, hsv.v < 0.05 ? 0.8 : hsv.v)}
            onCommit={commitLatest}
          />
        </span>
      </div>
      )}
      <div className="color-field__side">
        <span className="color-field__caption">Colores rápidos</span>
        <div className="color-field__swatches" role="radiogroup" aria-label="Colores rápidos">
          {palette.map((c) => (
            <button
              key={c}
              type="button"
              role="radio"
              aria-checked={shown.toLowerCase() === c.toLowerCase()}
              aria-label={`Color ${c}`}
              className="swatch"
              style={{ background: c }}
              onClick={() => {
                onPreview?.(c);
                onCommit(c);
              }}
            />
          ))}
        </div>
        <span className="color-field__caption">Código del color</span>
        <div className="color-field__hex">
          <span className="color-field__preview" style={{ background: invalid ? "transparent" : hexText }} aria-hidden />
          <TextField
            aria-label="Código HEX"
            value={hexText}
            invalid={invalid}
            maxLength={7}
            style={{ width: 90 }}
            onChange={(e) => setHexText(e.target.value)}
            onBlur={commitHex}
            onKeyDown={(e) => e.key === "Enter" && commitHex()}
          />
          <Button size="s" variant="ghost" disabled={value === null} onClick={() => onCommit(null)}>
            {resetLabel}
          </Button>
        </div>
        {invalid && <span className="field-error">Escribí un código como #8E55F0.</span>}
      </div>
    </div>
  );
}

// ------------------------------------------------------------- media ----

/** `query`: only the items whose text holds it ("Buscar dentro de las capturas"). */
export function MediaGrid({ pageSize = 12, pageable = false, query = "", onClearQuery }: { pageSize?: number; pageable?: boolean; query?: string; onClearQuery?: () => void }) {
  const [items, setItems] = useState<MediaItem[] | null>(null);
  const [limit, setLimit] = useState(pageSize);
  const [error, setError] = useState<string | null>(null);
  const [done, setDone] = useState(false);

  const reqId = useRef(0);
  const load = useCallback(
    async (n: number) => {
      const id = ++reqId.current;
      try {
        const list = await media.list(n, 0, query);
        if (id !== reqId.current) return; // a newer search won
        setItems(list);
        setDone(list.length < n);
        setError(null);
      } catch (e) {
        if (id === reqId.current) setError(errorText(e, "No se pudo leer el historial de capturas."));
      }
    },
    [query],
  );
  useEffect(() => {
    void load(limit);
  }, [load, limit]);
  useEvent("media:changed", () => void load(limit));

  const act = (fn: () => Promise<unknown>) => () => void fn().catch((e) => setError(errorText(e)));

  if (error && !items) return <Notice tone="error" action={<Button size="s" onClick={() => void load(limit)}>Reintentar</Button>}>{error}</Notice>;
  if (!items)
    return (
      <div className="media-grid">
        {Array.from({ length: Math.min(pageSize, 6) }, (_, i) => (
          <div key={i} className="media-card is-skeleton" />
        ))}
      </div>
    );
  if (!items.length && query)
    return (
      <EmptyState
        icon={<Search size={22} />}
        title={`Nada coincide con «${query}»`}
        action={
          onClearQuery && (
            <Button size="s" onClick={onClearQuery}>
              Limpiar búsqueda
            </Button>
          )
        }
      />
    );
  if (!items.length)
    return <EmptyState icon={<ImageIcon size={22} />} title="Todavía no hay capturas ni videos" hint="Las últimas aparecen acá para volver a copiarlas o abrir el archivo." />;

  return (
    <>
      {error && <Notice tone="error">{error}</Notice>}
      <div className="media-grid">
        {items.map((m) => (
          <article key={m.id} className={`media-card ${m.missing ? "is-missing" : ""}`}>
            <div className="media-card__thumb">
              {m.thumb && !m.missing ? <img src={fileSrc(m.thumb)!} alt="" loading="lazy" decoding="async" /> : m.kind === "video" ? <Film size={22} /> : <ImageIcon size={22} />}
              {m.kind === "video" && <span className="media-card__badge">{formatDuration(m.durationMs)}</span>}
              {m.missing && <span className="media-card__missing">Archivo no encontrado</span>}
            </div>
            <div className="media-card__meta">
              <span>
                {m.kind === "video" ? "Video" : "Captura"} · {formatWhen(m.createdAt)}
              </span>
              <span className="media-card__dims">
                {m.width}×{m.height}
                {m.transcript ? " · con transcripción" : ""}
              </span>
            </div>
            <div className="media-card__actions">
              <MediaCopy disabled={m.missing} onCopy={() => media.copy(m.id)} />
              <IconButton size="s" label="Abrir archivo" disabled={m.missing} onClick={act(() => media.open(m.id))}>
                <ExternalLink size={16} />
              </IconButton>
              <IconButton size="s" label="Mostrar en la carpeta" disabled={m.missing} onClick={act(() => media.reveal(m.id))}>
                <FolderOpen size={16} />
              </IconButton>
              <span className="grow" />
              <ConfirmIconButton label="Quitar del historial" confirmLabel="Confirmar: quitar del historial" onConfirm={act(() => media.remove(m.id))}>
                <Trash2 size={16} />
              </ConfirmIconButton>
            </div>
          </article>
        ))}
      </div>
      {pageable && !done && (
        <div className="load-more">
          <Button onClick={() => setLimit((l) => l + pageSize)}>Cargar más</Button>
        </div>
      )}
    </>
  );
}

function MediaCopy({ onCopy, disabled }: { onCopy: () => Promise<unknown>; disabled?: boolean }) {
  const [ok, setOk] = useState(false);
  const t = useRef(0);
  useEffect(() => () => window.clearTimeout(t.current), []);
  return (
    <IconButton
      size="s"
      label={ok ? "Copiado" : "Copiar"}
      active={ok}
      disabled={disabled}
      onClick={() =>
        void onCopy()
          .then(() => {
            setOk(true);
            window.clearTimeout(t.current);
            t.current = window.setTimeout(() => setOk(false), 1300);
          })
          .catch(() => {})
      }
    >
      {ok ? <Check size={16} /> : <Copy size={16} />}
    </IconButton>
  );
}
