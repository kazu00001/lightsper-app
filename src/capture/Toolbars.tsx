// The two Lightshot-style bars: tools (vertical by default, docked right of
// the selection) and actions (horizontal, docked below). Presentational: all
// state lives in CaptureApp.

import {
  ArrowLeftRight,
  ArrowUpDown,
  ChevronsDown,
  ChevronsUp,
  Circle,
  Copy,
  Diamond,
  Eraser,
  GripHorizontal,
  GripVertical,
  Grid3x3,
  Hexagon,
  Highlighter,
  ListOrdered,
  LoaderCircle,
  LocateFixed,
  Minus,
  MousePointer2,
  MoveUpRight,
  Pencil,
  Printer,
  Redo2,
  Save,
  ScanText,
  Square,
  SquareDashed,
  Star,
  Trash,
  Triangle,
  Type,
  Undo2,
  X,
  type LucideIcon,
} from "lucide-react";
import { memo, useCallback, useEffect, useRef, useState, type PointerEvent as ReactPointerEvent, type ReactNode } from "react";
import { IconButton } from "../shared/ui";
import type { TipAlign } from "./geometry";
import type { ShapeKind } from "./shapes";

export type Tool = "pointer" | "pen" | "highlighter" | "line" | "arrow" | "shapes" | "text" | "blur" | "step";
export type TipSide = "left" | "right" | "top" | "bottom";

interface ToolDef {
  id: Exclude<Tool, "shapes">;
  label: string;
  key: string;
  icon: LucideIcon;
}

export const TOOLS: ToolDef[] = [
  { id: "pointer", label: "Puntero", key: "V", icon: MousePointer2 },
  { id: "pen", label: "Lápiz", key: "P", icon: Pencil },
  { id: "highlighter", label: "Resaltador", key: "M", icon: Highlighter },
  { id: "line", label: "Línea", key: "L", icon: Minus },
  { id: "arrow", label: "Flecha", key: "A", icon: MoveUpRight },
];
export const TOOLS_AFTER: ToolDef[] = [
  { id: "text", label: "Texto", key: "T", icon: Type },
  { id: "blur", label: "Difuminar", key: "B", icon: Grid3x3 },
];
/** Optional (S7, `capture.stepTool`): numbered steps, after the others. */
export const STEP_TOOL: ToolDef = { id: "step", label: "Pasos numerados", key: "N", icon: ListOrdered };

export const SHAPES: { id: ShapeKind; label: string; key?: string; icon: LucideIcon }[] = [
  { id: "rect", label: "Rectángulo", key: "R", icon: Square },
  { id: "ellipse", label: "Elipse", key: "E", icon: Circle },
  { id: "triangle", label: "Triángulo", icon: Triangle },
  { id: "rhombus", label: "Rombo", icon: Diamond },
  { id: "hexagon", label: "Hexágono", icon: Hexagon },
  { id: "star", label: "Estrella", icon: Star },
];

export const COLORS = ["#ff3b30", "#ff9500", "#ffcc00", "#34c759", "#0a84ff", "#bf5af2", "#ffffff", "#1c1c1e"];
/** Spoken names of the palette (screen readers would read the hex code). */
const COLOR_NAMES: Record<string, string> = {
  "#ff3b30": "Rojo",
  "#ff9500": "Naranja",
  "#ffcc00": "Amarillo",
  "#34c759": "Verde",
  "#0a84ff": "Azul",
  "#bf5af2": "Violeta",
  "#ffffff": "Blanco",
  "#1c1c1e": "Negro",
};
export const STROKES: { value: number; label: string }[] = [
  { value: 2, label: "Fino" },
  { value: 4, label: "Medio" },
  { value: 6, label: "Grueso" },
  { value: 10, label: "Muy grueso" },
];

const tip = (label: string, key?: string) => (key ? `${label} · ${key}` : label);

function Btn({
  label,
  hint,
  tipSide,
  active,
  expanded,
  danger,
  disabled,
  onClick,
  children,
  className,
}: {
  label: string;
  hint?: string;
  tipSide: TipSide;
  active?: boolean;
  /** Opens a popover: says whether it is open. */
  expanded?: boolean;
  danger?: boolean;
  disabled?: boolean;
  onClick: () => void;
  children: ReactNode;
  className?: string;
}) {
  return (
    <IconButton
      label={label}
      // The kit sets a native title; the bars use their own faster tooltip.
      title={undefined}
      data-tip={tip(label, hint)}
      data-tip-side={tipSide}
      active={active}
      aria-expanded={expanded}
      tone={danger ? "danger" : "default"}
      disabled={disabled}
      className={`cap-btn ${className ?? ""}`}
      onClick={onClick}
    >
      {children}
    </IconButton>
  );
}

type Pop = "shapes" | "color" | "stroke" | null;

/** How long a closed popover stays mounted to fade out (matches capture.css). */
export const POP_LEAVE_MS = 100;

/** The popover to render: the open one, or the one that just closed while it
 * fades out (`leaving`). Opening another popover replaces it at once. */
function usePopPresence(pop: Pop): { shown: Pop; leaving: boolean } {
  const [last, setLast] = useState<Pop>(pop);
  useEffect(() => {
    if (pop) {
      setLast(pop);
      return;
    }
    const id = window.setTimeout(() => setLast(null), POP_LEAVE_MS);
    return () => window.clearTimeout(id);
  }, [pop]);
  return { shown: pop ?? last, leaving: !pop && last !== null };
}

/** The hover delay before a bar's first tooltip (matches capture.css). */
export const TIP_DELAY_MS = 380;
/** Leaving a bar and coming back within this time skips the delay again. */
export const TIP_COOL_MS = 300;

/**
 * Tooltips wait before the first one shows; once one has shown, the next
 * keys of the same bar show theirs at once (`data-tip-warm`, no delay and no
 * slide), until the pointer leaves the bar. Written straight to the DOM so
 * the memoized bars never re-render for it.
 */
function useWarmTips() {
  const t = useRef({ timer: 0, over: null as Element | null, coolUntil: 0 });
  useEffect(() => () => window.clearTimeout(t.current.timer), []);
  const onPointerOver = useCallback((e: ReactPointerEvent<HTMLElement>) => {
    const s = t.current;
    const bar = e.currentTarget;
    const key = (e.target as Element).closest?.("[data-tip]") ?? null;
    if (key === s.over) return;
    s.over = key;
    window.clearTimeout(s.timer);
    if (!key || bar.dataset.tipWarm !== undefined) return;
    if (performance.now() < s.coolUntil) {
      bar.dataset.tipWarm = "";
      return;
    }
    s.timer = window.setTimeout(() => (bar.dataset.tipWarm = ""), TIP_DELAY_MS);
  }, []);
  const onPointerLeave = useCallback((e: ReactPointerEvent<HTMLElement>) => {
    const s = t.current;
    window.clearTimeout(s.timer);
    s.over = null;
    const bar = e.currentTarget;
    // Only a bar whose tooltip was showing gets the grace period; the last
    // tooltip fades out normally.
    s.coolUntil = bar.dataset.tipWarm !== undefined ? performance.now() + TIP_COOL_MS : 0;
    delete bar.dataset.tipWarm;
  }, []);
  return { onPointerOver, onPointerLeave };
}

export interface ToolsBarProps {
  orientation: "vertical" | "horizontal";
  collapsed: boolean;
  tool: Tool;
  shape: ShapeKind;
  color: string;
  stroke: number;
  canUndo: boolean;
  canRedo: boolean;
  canDelete: boolean;
  canClear: boolean;
  /** Show the optional numbered-steps tool. */
  stepTool?: boolean;
  moved: boolean;
  tipSide: TipSide;
  /** Horizontal bar near a screen edge: its outer tooltips anchor to it. */
  tipAlign?: TipAlign;
  /** Popovers open toward this side of the bar. */
  popSide: TipSide;
  /** Changes when the user clicks outside: closes popovers. */
  outsideTick: number;
  onTool: (t: Tool) => void;
  onShape: (s: ShapeKind) => void;
  onColor: (c: string) => void;
  onStroke: (n: number) => void;
  onUndo: () => void;
  onRedo: () => void;
  onDelete: () => void;
  onClear: () => void;
  onGripDown: (e: ReactPointerEvent) => void;
  onToggleCollapse: () => void;
  onToggleOrientation: () => void;
  onReturn: () => void;
}

export const ToolsBar = memo(function ToolsBar(p: ToolsBarProps) {
  const [pop, setPop] = useState<Pop>(null);
  const { shown, leaving } = usePopPresence(pop);
  const tips = useWarmTips();
  const barRef = useRef<HTMLDivElement>(null);
  const popCls = leaving ? " is-leaving" : "";
  // A closing popover is hidden and then unmounted: a choice still focused in
  // it would drop the keyboard (and a screen reader) back to the page, so the
  // focus goes back to the key that opened it first. A mouse choice shows no
  // ring there, as :focus-visible follows the choice it came from.
  const closePop = useCallback(() => {
    const open = barRef.current?.querySelector(".cap-pop");
    if (open?.contains(document.activeElement)) {
      open.closest(".cap-pop-anchor")?.querySelector<HTMLElement>(":scope > button")?.focus();
    }
    setPop(null);
  }, []);
  useEffect(() => setPop(null), [p.outsideTick, p.collapsed, p.orientation]);
  useEffect(() => {
    if (!pop) return;
    const onKey = (e: KeyboardEvent) => {
      if (e.key === "Escape") {
        e.stopPropagation();
        e.preventDefault();
        closePop();
      }
    };
    window.addEventListener("keydown", onKey, { capture: true });
    return () => window.removeEventListener("keydown", onKey, { capture: true });
  }, [pop, closePop]);

  const vertical = p.orientation === "vertical";
  const ShapeIcon = SHAPES.find((s) => s.id === p.shape)?.icon ?? Square;
  const toggle = (which: Exclude<Pop, null>) => setPop((cur) => (cur === which ? null : which));
  const current = [...TOOLS, ...TOOLS_AFTER, STEP_TOOL].find((t) => t.id === p.tool);
  const after = p.stepTool ? [...TOOLS_AFTER, STEP_TOOL] : TOOLS_AFTER;
  const CurrentIcon = p.tool === "shapes" ? ShapeIcon : (current?.icon ?? MousePointer2);
  const s = p.tipSide;

  return (
    <div
      ref={barRef}
      className={`cap-bar cap-tools ${vertical ? "is-vertical" : "is-horizontal"} ${p.collapsed ? "is-collapsed" : ""}`}
      role="toolbar"
      aria-label="Herramientas"
      aria-orientation={p.orientation}
      data-tip-align={p.tipAlign}
      {...tips}
    >
      <div className="cap-grip" onPointerDown={p.onGripDown} data-tip="Arrastrá para mover" data-tip-side={s}>
        {vertical ? <GripHorizontal size={14} /> : <GripVertical size={14} />}
      </div>

      {p.collapsed ? (
        <Btn label="Herramienta actual" tipSide={s} active onClick={p.onToggleCollapse}>
          <CurrentIcon size={18} />
        </Btn>
      ) : (
        <>
          {TOOLS.map((t) => (
            <Btn key={t.id} label={t.label} hint={t.key} tipSide={s} active={p.tool === t.id} onClick={() => p.onTool(t.id)}>
              <t.icon size={18} className={t.id === "line" ? "cap-rot-45" : undefined} />
            </Btn>
          ))}
          <div className="cap-pop-anchor">
            <Btn
              label="Formas"
              hint="R, E"
              tipSide={s}
              active={p.tool === "shapes"}
              expanded={pop === "shapes"}
              onClick={() => {
                if (p.tool !== "shapes") p.onTool("shapes");
                toggle("shapes");
              }}
            >
              <ShapeIcon size={18} />
            </Btn>
            {shown === "shapes" && (
              <div className={`cap-pop cap-pop--${p.popSide} cap-pop--grid${popCls}`} role="group" aria-hidden={leaving || undefined} aria-label="Formas">
                {SHAPES.map((sh) => (
                  <Btn
                    key={sh.id}
                    label={sh.label}
                    hint={sh.key}
                    tipSide={p.popSide}
                    active={p.shape === sh.id}
                    onClick={() => {
                      p.onShape(sh.id);
                      closePop();
                    }}
                  >
                    <sh.icon size={18} />
                  </Btn>
                ))}
              </div>
            )}
          </div>
          {after.map((t) => (
            <Btn key={t.id} label={t.label} hint={t.key} tipSide={s} active={p.tool === t.id} onClick={() => p.onTool(t.id)}>
              <t.icon size={18} />
            </Btn>
          ))}

          <span className="cap-sep" />

          <div className="cap-pop-anchor">
            <Btn label="Color" tipSide={s} expanded={pop === "color"} onClick={() => toggle("color")}>
              <span className="cap-swatch" style={{ background: p.color }} />
            </Btn>
            {shown === "color" && (
              <div className={`cap-pop cap-pop--${p.popSide} cap-pop--colors${popCls}`} role="group" aria-hidden={leaving || undefined} aria-label="Color">
                {COLORS.map((c) => (
                  <button
                    key={c}
                    type="button"
                    className={`cap-color ${c.toLowerCase() === p.color.toLowerCase() ? "is-active" : ""}`}
                    style={{ background: c }}
                    aria-label={COLOR_NAMES[c] ?? `Color ${c}`}
                    aria-pressed={c.toLowerCase() === p.color.toLowerCase()}
                    onClick={() => {
                      p.onColor(c);
                      closePop();
                    }}
                  />
                ))}
                <label className="cap-color cap-color--custom" aria-label="Otro color" data-tip="Otro color" data-tip-side={p.popSide}>
                  <input type="color" value={p.color} onChange={(e) => p.onColor(e.target.value)} />
                </label>
              </div>
            )}
          </div>
          <div className="cap-pop-anchor">
            <Btn label="Grosor" tipSide={s} expanded={pop === "stroke"} onClick={() => toggle("stroke")}>
              <span className="cap-stroke-dot" style={{ width: 4 + p.stroke, height: 4 + p.stroke }} />
            </Btn>
            {shown === "stroke" && (
              <div className={`cap-pop cap-pop--${p.popSide}${popCls}`} role="group" aria-hidden={leaving || undefined} aria-label="Grosor">
                {STROKES.map((st) => (
                  <Btn
                    key={st.value}
                    label={st.label}
                    tipSide={p.popSide}
                    active={p.stroke === st.value}
                    onClick={() => {
                      p.onStroke(st.value);
                      closePop();
                    }}
                  >
                    <span className="cap-stroke-dot" style={{ width: 4 + st.value, height: 4 + st.value }} />
                  </Btn>
                ))}
              </div>
            )}
          </div>

          <span className="cap-sep" />

          <Btn label="Deshacer" hint="Ctrl+Z" tipSide={s} disabled={!p.canUndo} onClick={p.onUndo}>
            <Undo2 size={18} />
          </Btn>
          <Btn label="Rehacer" hint="Ctrl+Y" tipSide={s} disabled={!p.canRedo} onClick={p.onRedo}>
            <Redo2 size={18} />
          </Btn>
          <Btn label="Borrar lo seleccionado" hint="Supr" tipSide={s} disabled={!p.canDelete} onClick={p.onDelete}>
            <Trash size={18} />
          </Btn>
          <Btn label="Borrar todo" tipSide={s} danger disabled={!p.canClear} onClick={p.onClear}>
            <Eraser size={18} />
          </Btn>
        </>
      )}

      <span className="cap-sep" />
      {!p.collapsed && (
        <Btn label={vertical ? "Poner en horizontal" : "Poner en vertical"} tipSide={s} onClick={p.onToggleOrientation}>
          {vertical ? <ArrowLeftRight size={16} /> : <ArrowUpDown size={16} />}
        </Btn>
      )}
      {p.moved && (
        <Btn label="Devolver a su lugar" tipSide={s} onClick={p.onReturn}>
          <LocateFixed size={16} />
        </Btn>
      )}
      <Btn label={p.collapsed ? "Expandir" : "Contraer"} tipSide={s} onClick={p.onToggleCollapse}>
        {p.collapsed !== vertical ? <ChevronsUp size={16} /> : <ChevronsDown size={16} />}
      </Btn>
    </div>
  );
});

export interface ActionsBarProps {
  moved: boolean;
  busy: boolean;
  tipSide: TipSide;
  /** Near a screen edge, the outer tooltips anchor to it. */
  tipAlign?: TipAlign;
  onCopy: () => void;
  onSave: () => void;
  onPrint: () => void;
  /** Optional "Copiar texto" (S5): shown only when given. */
  onReadText?: () => void;
  onReselect: () => void;
  onClose: () => void;
  onGripDown: (e: ReactPointerEvent) => void;
  onReturn: () => void;
}

export const ActionsBar = memo(function ActionsBar(p: ActionsBarProps) {
  const s = p.tipSide;
  const tips = useWarmTips();
  return (
    <div
      className="cap-bar cap-actions is-horizontal"
      role="toolbar"
      aria-label="Acciones"
      aria-busy={p.busy || undefined}
      data-tip-align={p.tipAlign}
      {...tips}
    >
      <div className="cap-grip" onPointerDown={p.onGripDown} data-tip="Arrastrá para mover" data-tip-side={s}>
        <GripVertical size={14} />
      </div>
      {p.moved && (
        <Btn label="Devolver a su lugar" tipSide={s} onClick={p.onReturn}>
          <LocateFixed size={16} />
        </Btn>
      )}
      <Btn label="Volver a seleccionar" tipSide={s} onClick={p.onReselect}>
        <SquareDashed size={18} />
      </Btn>
      <Btn label="Imprimir" hint="Ctrl+P" tipSide={s} onClick={p.onPrint}>
        <Printer size={18} />
      </Btn>
      <Btn label="Guardar" hint="Ctrl+S" tipSide={s} onClick={p.onSave}>
        <Save size={18} />
      </Btn>
      {p.onReadText && (
        // While it reads (the bar is busy), its icon turns into a spinner.
        <Btn label="Copiar texto y cerrar" tipSide={s} className="cap-btn--read" onClick={p.onReadText}>
          <span className="cap-swap">
            <ScanText size={18} />
            <LoaderCircle size={18} className="cap-spin" aria-hidden />
          </span>
        </Btn>
      )}
      <Btn label="Copiar y cerrar" hint="Ctrl+C" tipSide={s} className="cap-btn--primary" onClick={p.onCopy}>
        <Copy size={18} />
      </Btn>
      <span className="cap-sep" />
      <Btn label="Cerrar" hint="Esc" tipSide={s} className="cap-btn--close" onClick={p.onClose}>
        <X size={18} />
      </Btn>
    </div>
  );
});
