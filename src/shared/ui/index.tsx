// Shared UI kit. Small, dependency-free, keyboard accessible. Styles in ui.css
// (class prefix `ct-`). Use these instead of re-styling native controls.

import "./ui.css";
import { useEffect, useId, useLayoutEffect, useRef, useState, type ButtonHTMLAttributes, type CSSProperties, type InputHTMLAttributes, type ReactNode } from "react";
import { accelKeys } from "../hotkeyFormat";
import { useRovingChoice } from "./roving";
import type { StatusLabel } from "../types";

/** primary: the lit key, one per view. secondary: a neutral key. leak: a
 *  neutral key leaking a little light from under it, for the important
 *  action that must not shout (save, try). ghost: flat. danger: tinted. */
type Variant = "primary" | "secondary" | "leak" | "ghost" | "danger";

export interface ButtonProps extends ButtonHTMLAttributes<HTMLButtonElement> {
  variant?: Variant;
  size?: "s" | "m" | "l";
  icon?: ReactNode;
  loading?: boolean;
}

export function Button({ variant = "secondary", size = "m", icon, loading, children, className = "", disabled, ...rest }: ButtonProps) {
  // With an icon, the icon sits in a round socket and the spinner takes its
  // place there. Without one, it spins over the label (kept, invisible), so
  // the button never changes width.
  const over = !!loading && icon == null;
  return (
    <button
      type="button"
      className={`ct-btn ct-btn--${variant} ct-btn--${size}${over ? " is-busy-over" : ""} ${className}`}
      disabled={disabled || loading}
      aria-busy={loading || undefined}
      {...rest}
    >
      {icon != null && <span className="ct-btn__sock">{loading ? <Spinner size={14} /> : icon}</span>}
      {children && <span className="ct-btn__label">{children}</span>}
      {over && (
        <span className="ct-btn__spin">
          <Spinner size={14} />
        </span>
      )}
    </button>
  );
}

export interface SplitAction {
  id: string;
  label: string;
  /** Shown in the lit well when this is the usual action (the first). */
  icon?: ReactNode;
  /** The variant's shortcut, shown beside it in the menu. */
  accel?: string | null;
  onSelect: () => void;
}

/** One key for an action and its variants: the usual action on the left
 *  (`actions[0]`, its icon in a lit well), every variant behind the arrow
 *  with its shortcut beside it. The arrow is a menu button: a press, Enter,
 *  Space or ArrowDown open the menu on the first variant, ArrowUp on the
 *  last; the arrows, Home and End move; Escape or a press elsewhere closes
 *  it, and choosing gives the focus back to the arrow. */
export function SplitButton({
  actions,
  menuLabel,
  size = "m",
  disabled,
  className = "",
}: {
  actions: SplitAction[];
  menuLabel: string;
  size?: "m" | "l";
  disabled?: boolean;
  className?: string;
}) {
  const [open, setOpen] = useState<false | "first" | "last">(false);
  const [side, setSide] = useState<"below" | "above">("below");
  const rootRef = useRef<HTMLDivElement>(null);
  const arrowRef = useRef<HTMLButtonElement>(null);
  const menuRef = useRef<HTMLDivElement>(null);
  const menuId = useId();
  const usual = actions[0];

  // Open where it fits (below, or above near the window's bottom edge),
  // then focus the first or the last variant.
  useLayoutEffect(() => {
    const menu = menuRef.current;
    const root = rootRef.current;
    if (!open || !menu || !root) return;
    const r = root.getBoundingClientRect();
    const need = menu.offsetHeight + 8;
    setSide(window.innerHeight - r.bottom < need && r.top > need ? "above" : "below");
    const list = menu.querySelectorAll<HTMLButtonElement>('[role="menuitem"]');
    (open === "last" ? list[list.length - 1] : list[0])?.focus();
  }, [open]);

  // A press anywhere else closes it; the focus stays where that press put it.
  useEffect(() => {
    if (!open) return;
    const away = (e: PointerEvent) => {
      if (!rootRef.current?.contains(e.target as Node)) setOpen(false);
    };
    document.addEventListener("pointerdown", away);
    return () => document.removeEventListener("pointerdown", away);
  }, [open]);

  const onMenuKey = (e: React.KeyboardEvent) => {
    const list = [...(menuRef.current?.querySelectorAll<HTMLButtonElement>('[role="menuitem"]') ?? [])];
    const at = list.indexOf(document.activeElement as HTMLButtonElement);
    const go = (i: number) => list[(i + list.length) % list.length]?.focus();
    if (e.key === "Tab") return setOpen(false);
    const moves: Record<string, () => void> = {
      ArrowDown: () => go(at + 1),
      ArrowUp: () => go(at - 1),
      Home: () => go(0),
      End: () => go(list.length - 1),
      Escape: () => {
        setOpen(false);
        arrowRef.current?.focus();
      },
    };
    const move = moves[e.key];
    if (!move) return;
    e.preventDefault();
    e.stopPropagation();
    move();
  };

  return (
    <div ref={rootRef} className={`ct-split ct-split--${size}${open ? " is-open" : ""} ${className}`.trim()}>
      <button
        type="button"
        className="ct-split__main"
        disabled={disabled}
        onClick={() => {
          setOpen(false);
          usual.onSelect();
        }}
      >
        {usual.icon != null && <span className="ct-split__well">{usual.icon}</span>}
        <span className="ct-split__label">{usual.label}</span>
      </button>
      <i className="ct-split__seam" aria-hidden="true" />
      <button
        ref={arrowRef}
        type="button"
        className="ct-split__more"
        aria-label={menuLabel}
        title={menuLabel}
        aria-haspopup="menu"
        aria-expanded={!!open}
        aria-controls={open ? menuId : undefined}
        disabled={disabled}
        onClick={() => setOpen((o) => (o ? false : "first"))}
        onKeyDown={(e) => {
          if (e.key !== "ArrowDown" && e.key !== "ArrowUp") return;
          e.preventDefault();
          setOpen(e.key === "ArrowUp" ? "last" : "first");
        }}
      >
        <svg width="14" height="14" viewBox="0 0 24 24" aria-hidden="true">
          <path d="m6 9 6 6 6-6" fill="none" stroke="currentColor" strokeWidth="2.4" strokeLinecap="round" strokeLinejoin="round" />
        </svg>
      </button>
      {open && (
        <div ref={menuRef} id={menuId} role="menu" aria-label={menuLabel} className="ct-menu" data-side={side} onKeyDown={onMenuKey}>
          {actions.map((a) => (
            <button
              key={a.id}
              type="button"
              role="menuitem"
              tabIndex={-1}
              className="ct-menu__item"
              onClick={() => {
                setOpen(false);
                arrowRef.current?.focus();
                a.onSelect();
              }}
            >
              <span className="ct-menu__label">{a.label}</span>
              {a.accel && <Keycaps accel={a.accel} size="s" muted />}
            </button>
          ))}
        </div>
      )}
    </div>
  );
}

export interface IconButtonProps extends ButtonHTMLAttributes<HTMLButtonElement> {
  label: string;
  active?: boolean;
  size?: "s" | "m";
  tone?: "default" | "danger";
}

export function IconButton({ label, active, size = "m", tone = "default", children, className = "", ...rest }: IconButtonProps) {
  return (
    <button
      type="button"
      aria-label={label}
      title={label}
      aria-pressed={active}
      className={`ct-icon-btn ct-icon-btn--${size} ${active ? "is-active" : ""} ${tone === "danger" ? "is-danger" : ""} ${className}`}
      {...rest}
    >
      {children}
    </button>
  );
}

export function Toggle({
  checked,
  onChange,
  label,
  disabled,
}: {
  checked: boolean;
  onChange: (v: boolean) => void;
  label: string;
  disabled?: boolean;
}) {
  return (
    <button
      type="button"
      role="switch"
      aria-checked={checked}
      aria-label={label}
      disabled={disabled}
      className={`ct-toggle ${checked ? "is-on" : ""}`}
      onClick={() => onChange(!checked)}
    >
      <span className="ct-toggle__fill" />
      <span className="ct-toggle__hit" aria-hidden="true" />
    </button>
  );
}

export interface Option<T extends string> {
  value: T;
  label: string;
}

export function Select<T extends string>({
  value,
  options,
  onChange,
  label,
  disabled,
  width,
}: {
  value: T;
  options: Option<T>[];
  onChange: (v: T) => void;
  label: string;
  disabled?: boolean;
  width?: number;
}) {
  return (
    <span className="ct-select" style={width ? { width } : undefined}>
      <select aria-label={label} value={value} disabled={disabled} onChange={(e) => onChange(e.target.value as T)}>
        {options.map((o) => (
          <option key={o.value} value={o.value}>
            {o.label}
          </option>
        ))}
      </select>
      <svg className="ct-select__chev" width="12" height="12" viewBox="0 0 12 12" aria-hidden>
        <path d="M3 4.5 6 7.5 9 4.5" fill="none" stroke="currentColor" strokeWidth="1.6" strokeLinecap="round" />
      </svg>
    </span>
  );
}

export function Segmented<T extends string>({
  value,
  options,
  onChange,
  label,
}: {
  value: T;
  options: (Option<T> & { icon?: ReactNode })[];
  onChange: (v: T) => void;
  label: string;
}) {
  // The words sit loose over a groove; one light in the groove slides under
  // the chosen word. It is measured before paint, so it appears in place on
  // mount (no slide from 0) and only moves when the value changes or the
  // layout reflows.
  const roving = useRovingChoice();
  const root = roving.ref;
  const [thumb, setThumb] = useState<{ x: number; y: number; w: number; h: number } | null>(null);
  useLayoutEffect(() => {
    const el = root.current;
    if (!el) return;
    const measure = () => {
      const on = el.querySelector<HTMLElement>('button[aria-checked="true"]');
      if (!on || !on.offsetWidth) {
        setThumb(null);
        return;
      }
      const next = { x: on.offsetLeft, y: on.offsetTop, w: on.offsetWidth, h: on.offsetHeight };
      setThumb((t) => (t && t.x === next.x && t.y === next.y && t.w === next.w && t.h === next.h ? t : next));
    };
    measure();
    if (typeof ResizeObserver === "undefined") return;
    const ro = new ResizeObserver(measure);
    ro.observe(el);
    el.querySelectorAll("button").forEach((b) => ro.observe(b));
    return () => ro.disconnect();
  }, [value, options.map((o) => o.value).join("|")]);
  return (
    <div {...roving} className={`ct-seg${thumb ? " has-thumb" : ""}`} role="radiogroup" aria-label={label}>
      {thumb && (
        <span
          className="ct-seg__thumb"
          aria-hidden
          style={{ width: thumb.w, transform: `translateX(${thumb.x}px)` }}
        />
      )}
      {options.map((o) => (
        <button
          key={o.value}
          type="button"
          role="radio"
          aria-checked={o.value === value}
          className={o.value === value ? "is-on" : ""}
          onClick={() => onChange(o.value)}
        >
          {o.icon}
          {o.label}
        </button>
      ))}
    </div>
  );
}

export function Slider({
  value,
  min,
  max,
  step = 1,
  onChange,
  onCommit,
  label,
  format,
}: {
  value: number;
  min: number;
  max: number;
  step?: number;
  onChange: (v: number) => void;
  /** Fired on the native `change` event (release / keyboard step) — persist here to avoid a write per pixel. */
  onCommit?: (v: number) => void;
  label: string;
  format?: (v: number) => string;
}) {
  const pct = ((value - min) / (max - min)) * 100;
  const ref = useRef<HTMLInputElement>(null);
  const commit = useRef(onCommit);
  commit.current = onCommit;
  // The native `change` event fires on release and after each keyboard step,
  // but not on Tab/other key-ups (React's onChange is the `input` event).
  useEffect(() => {
    const el = ref.current;
    if (!el) return;
    const h = () => commit.current?.(Number(el.value));
    el.addEventListener("change", h);
    return () => el.removeEventListener("change", h);
  }, []);
  return (
    <span className="ct-slider">
      <input
        ref={ref}
        type="range"
        aria-label={label}
        min={min}
        max={max}
        step={step}
        value={value}
        style={{ "--pct": `${pct}%` } as CSSProperties}
        onChange={(e) => onChange(Number(e.target.value))}
      />
      <output>{format ? format(value) : value}</output>
    </span>
  );
}

export interface TextFieldProps extends InputHTMLAttributes<HTMLInputElement> {
  suffix?: ReactNode;
  lead?: ReactNode;
  invalid?: boolean;
}

export function TextField({ suffix, lead, invalid, className = "", ...rest }: TextFieldProps) {
  return (
    <span className={`ct-field-input ${invalid ? "is-invalid" : ""} ${className}`}>
      {lead}
      <input spellCheck={false} {...rest} />
      {suffix}
    </span>
  );
}

/** Accelerator drawn as keys: "Alt+Shift+KeyS" → [Alt] [Shift] [S]. */
export function Keycaps({ accel, size = "m", muted }: { accel: string | null | undefined; size?: "s" | "m"; muted?: boolean }) {
  const keys = accelKeys(accel);
  if (!keys.length) return <span className="ct-keycaps ct-keycaps--empty">Sin atajo</span>;
  return (
    <span className={`ct-keycaps ct-keycaps--${size} ${muted ? "is-muted" : ""}`} aria-label={keys.join(" + ")}>
      {keys.map((k, i) => (
        <kbd key={i}>{k}</kbd>
      ))}
    </span>
  );
}

/** A settings row: label + hint on the left, control on the right. */
export function Field({ label, hint, children, stacked }: { label: ReactNode; hint?: ReactNode; children: ReactNode; stacked?: boolean }) {
  return (
    <div className={`ct-row ${stacked ? "ct-row--stacked" : ""}`}>
      <div className="ct-row__text">
        <div className="ct-row__label">{label}</div>
        {hint && <div className="ct-row__hint">{hint}</div>}
      </div>
      <div className="ct-row__control">{children}</div>
    </div>
  );
}

export type SaveState = "idle" | "saving" | "saved" | "error";

const SAVE_TEXT: Record<SaveState, string> = {
  idle: "",
  saving: "Guardando…",
  saved: "Guardado",
  error: "No se pudo guardar",
};

/** Autosave state as a small sunken chip: a turning ring while it saves, a
 *  check that draws itself and then rests, coral when it fails. One element
 *  in every state, so each change eases instead of popping. */
export function SaveIndicator({ state }: { state: SaveState }) {
  return (
    <span className={`ct-save ct-save--${state}`} aria-live="polite" title={state === "saved" ? "Los cambios se guardan solos" : undefined}>
      <span className="ct-save__icon" aria-hidden>
        <svg className="ct-save__ring" viewBox="0 0 16 16">
          <circle cx="8" cy="8" r="5.6" pathLength={100} />
        </svg>
        <svg className="ct-save__check" viewBox="0 0 16 16">
          <path d="M4.3 8.4l2.4 2.4 5-5.2" pathLength={100} />
        </svg>
        <svg className="ct-save__x" viewBox="0 0 16 16">
          <path d="M5.6 5.6l4.8 4.8M10.4 5.6l-4.8 4.8" />
        </svg>
      </span>
      <span key={state} className="ct-save__text">
        {SAVE_TEXT[state]}
      </span>
    </span>
  );
}

/** Group of rows with a heading. */
/** The light in a group's slot covers its row inset by this much. */
const LIGHT_INSET = 12;
/** The light's drawn height; each row scales it to fit. */
const LIGHT_BASE = 100;

/** A group of rows. Beside the rows runs a slot of light: the light slides to
 *  the row under the pointer or holding focus, and the group carries
 *  `data-lit` while you are anywhere in it, so its title lights up too.
 *  Only transform and opacity move (see ui.css). */
export function Group({ title, children, aside }: { title?: ReactNode; children: ReactNode; aside?: ReactNode }) {
  const groupRef = useRef<HTMLElement>(null);
  const bodyRef = useRef<HTMLDivElement>(null);
  const lightRef = useRef<HTMLElement>(null);
  useEffect(() => {
    const group = groupRef.current;
    const body = bodyRef.current;
    const light = lightRef.current;
    if (!group || !body || !light) return;
    const rowOf = (t: EventTarget | null) => {
      const row = t instanceof Element ? t.closest(".ct-row") : null;
      return row && row.closest(".ct-group__body") === body ? row : null;
    };
    const place = (row: Element) => {
      const b = body.getBoundingClientRect();
      const r = row.getBoundingClientRect();
      const top = Math.round(r.top - b.top - body.clientTop + LIGHT_INSET);
      const height = Math.max(LIGHT_INSET, r.height - 2 * LIGHT_INSET);
      const transform = `translateY(${top}px) scaleY(${Math.round((height / LIGHT_BASE) * 1000) / 1000})`;
      // Coming from off, the light appears in place; between rows it slides.
      if (!group.hasAttribute("data-lit")) {
        light.style.transition = "none";
        light.style.transform = transform;
        void light.offsetWidth;
        light.style.transition = "";
      } else {
        light.style.transform = transform;
      }
    };
    // Measured on every arrival (pointerover fires per element, not per
    // move), so a resize or a row that grew never leaves the light behind.
    const reach = (e: Event) => {
      const row = rowOf(e.target);
      if (!row) return;
      place(row);
      group.setAttribute("data-lit", "");
    };
    const off = () => group.removeAttribute("data-lit");
    const pointerOut = (e: PointerEvent) => {
      const to = e.relatedTarget as Node | null;
      if (to && body.contains(to)) return;
      if (body.contains(document.activeElement)) return;
      off();
    };
    const focusOut = (e: FocusEvent) => {
      const to = e.relatedTarget as Node | null;
      if (to && body.contains(to)) return;
      if (body.matches(":hover")) return;
      off();
    };
    body.addEventListener("pointerover", reach);
    body.addEventListener("focusin", reach);
    body.addEventListener("pointerout", pointerOut);
    body.addEventListener("focusout", focusOut);
    return () => {
      body.removeEventListener("pointerover", reach);
      body.removeEventListener("focusin", reach);
      body.removeEventListener("pointerout", pointerOut);
      body.removeEventListener("focusout", focusOut);
    };
  }, []);
  return (
    <section className="ct-group" ref={groupRef}>
      {(title || aside) && (
        <header className="ct-group__head">
          {title && <h3>{title}</h3>}
          {aside}
        </header>
      )}
      <div className="ct-group__body" ref={bodyRef}>
        <i className="ct-group__light" ref={lightRef} aria-hidden="true" />
        {children}
      </div>
    </section>
  );
}

export function Spinner({ size = 16 }: { size?: number }) {
  return (
    <svg className="ct-spinner" width={size} height={size} viewBox="0 0 24 24" aria-hidden>
      <circle cx="12" cy="12" r="9" fill="none" stroke="currentColor" strokeOpacity=".25" strokeWidth="3" />
      <path d="M21 12a9 9 0 0 0-9-9" fill="none" stroke="currentColor" strokeWidth="3" strokeLinecap="round" />
    </svg>
  );
}

/** Two steps for a destructive action: the first press arms (for 3 s, or until
 *  focus leaves), the second runs it. */
export function useConfirm(onConfirm: () => void) {
  const [armed, setArmed] = useState(false);
  const timer = useRef(0);
  useEffect(() => () => window.clearTimeout(timer.current), []);
  const press = () => {
    window.clearTimeout(timer.current);
    setArmed(!armed);
    if (armed) onConfirm();
    else timer.current = window.setTimeout(() => setArmed(false), 3000);
  };
  return { armed, press, disarm: () => setArmed(false) };
}

/** Two-step destructive button: first click asks, second click confirms. */
export function ConfirmButton({
  onConfirm,
  label,
  confirmLabel = "¿Seguro?",
  icon,
  size = "s",
}: {
  onConfirm: () => void;
  label: string;
  confirmLabel?: string;
  icon?: ReactNode;
  size?: "s" | "m" | "l";
}) {
  const { armed, press, disarm } = useConfirm(onConfirm);
  return (
    <Button
      size={size}
      variant={armed ? "danger" : "ghost"}
      icon={icon}
      onClick={press}
      onBlur={disarm}
    >
      {armed ? confirmLabel : label}
    </Button>
  );
}

const STATUS_TEXT: Record<StatusLabel, string> = {
  ready: "Listo",
  recording: "Grabando",
  paused: "En pausa",
  transcribing: "Transcribiendo",
  video: "Video en curso",
};

export function statusText(label: StatusLabel): string {
  return STATUS_TEXT[label];
}

/** The Lightsper mark: a turquoise L lit on a matte black tile, whose foot
 *  fades out like something said softly. Same drawing as design/lightsper-logo.svg. */
export function Logo({ size = 28 }: { size?: number }) {
  // Gradient ids must be unique per instance: several logos can share a page.
  const id = useId().replace(/:/g, "");
  return (
    <svg width={size} height={size} viewBox="0 0 64 64" aria-label="Lightsper" role="img">
      <defs>
        <linearGradient id={`${id}t`} x1="0" y1="0" x2="0" y2="1">
          <stop offset="0" stopColor="#1c1c20" />
          <stop offset="1" stopColor="#0a0a0b" />
        </linearGradient>
        <linearGradient id={`${id}e`} x1="0" y1="0" x2="0" y2="1">
          <stop offset="0" stopColor="#ffffff" stopOpacity="0.22" />
          <stop offset="1" stopColor="#ffffff" stopOpacity="0.06" />
        </linearGradient>
        <linearGradient id={`${id}s`} x1="0" y1="0" x2="0" y2="1">
          <stop offset="0" stopColor="#b8fff5" />
          <stop offset="1" stopColor="#54e0d0" />
        </linearGradient>
        <linearGradient id={`${id}f`} gradientUnits="userSpaceOnUse" x1="19" y1="0" x2="54" y2="0">
          <stop offset="0" stopColor="#54e0d0" />
          <stop offset="0.25" stopColor="#54e0d0" stopOpacity="0.9" />
          <stop offset="1" stopColor="#54e0d0" stopOpacity="0" />
        </linearGradient>
        <filter id={`${id}g`} x="-30%" y="-30%" width="160%" height="160%">
          <feGaussianBlur stdDeviation="2.4" />
        </filter>
      </defs>
      <rect x="2" y="2" width="60" height="60" rx="16" fill={`url(#${id}t)`} />
      <rect x="2.75" y="2.75" width="58.5" height="58.5" rx="15.25" fill="none" stroke={`url(#${id}e)`} strokeWidth="1.5" />
      <g transform="translate(4 2) scale(0.875)">
        <g filter={`url(#${id}g)`} opacity="0.55">
          <path d="M15 15h8v28h31v8H19a4 4 0 0 1-4-4z" fill={`url(#${id}f)`} />
          <path d="M15 15a4 4 0 0 1 8 0v32h-8z" fill="#54e0d0" />
        </g>
        <path d="M15 15h8v28h31v8H19a4 4 0 0 1-4-4z" fill={`url(#${id}f)`} />
        <path d="M15 15a4 4 0 0 1 8 0v32h-8z" fill={`url(#${id}s)`} />
      </g>
    </svg>
  );
}

/** Cinema camera indicator used by captures and video (S4 "Muestras"). */
export function CinemaCamera({ size = 28, recording }: { size?: number; recording?: boolean }) {
  return (
    <svg className={`ct-cinecam ${recording ? "is-rec" : ""}`} width={size} height={size} viewBox="0 0 32 32" aria-hidden>
      <circle cx="9" cy="8" r="4.2" fill="none" stroke="currentColor" strokeWidth="2" />
      <circle cx="19" cy="7.5" r="4.8" fill="none" stroke="currentColor" strokeWidth="2" />
      <rect x="3" y="13" width="19" height="13" rx="3" fill="currentColor" />
      <path d="M22 17.5 29 14v11l-7-3.5z" fill="currentColor" />
      <circle className="ct-cinecam__dot" cx="8" cy="19.5" r="2.4" />
    </svg>
  );
}

/** Format milliseconds as 0:07 / 12:04 / 1:02:03. */
export function formatDuration(ms: number): string {
  const total = Math.max(0, Math.floor(ms / 1000));
  const h = Math.floor(total / 3600);
  const m = Math.floor((total % 3600) / 60);
  const s = total % 60;
  const ss = String(s).padStart(2, "0");
  return h > 0 ? `${h}:${String(m).padStart(2, "0")}:${ss}` : `${m}:${ss}`;
}

// One formatter each, built on first use: toLocale*String builds a new one per
// call, which a long list pays for on every row.
let hourMinute: Intl.DateTimeFormat | undefined;
let dayMonth: Intl.DateTimeFormat | undefined;

/** "09:14". */
export function formatTime(ts: number): string {
  return (hourMinute ??= new Intl.DateTimeFormat("es", { hour: "2-digit", minute: "2-digit" })).format(ts);
}

/** "hace 3 min", "ayer 18:20", "12 nov 09:14". */
export function formatWhen(ts: number, now = Date.now()): string {
  const d = new Date(ts);
  const diff = Math.max(0, now - ts);
  if (diff < 60_000) return "recién";
  if (diff < 3_600_000) return `hace ${Math.floor(diff / 60_000)} min`;
  const hm = formatTime(ts);
  const today = new Date(now);
  const yest = new Date(now - 86_400_000);
  if (d.toDateString() === today.toDateString()) return `hoy ${hm}`;
  if (d.toDateString() === yest.toDateString()) return `ayer ${hm}`;
  return `${(dayMonth ??= new Intl.DateTimeFormat("es", { day: "numeric", month: "short" })).format(d)} ${hm}`;
}

export function formatBytes(n: number): string {
  if (n < 1024) return `${n} B`;
  if (n < 1024 ** 2) return `${(n / 1024).toFixed(0)} KB`;
  if (n < 1024 ** 3) return `${(n / 1024 ** 2).toFixed(1)} MB`;
  return `${(n / 1024 ** 3).toFixed(2)} GB`;
}
