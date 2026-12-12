// Settings sidebar, the "Riel de luz": section names beside a hairline rail,
// a tick per item and one turquoise light that rides the rail to the current
// section (it slides to a nearby item and fades in place for far jumps, see
// marker.ts). Search, update notice and the collapse button (Ctrl+B) sit
// around it; collapse/expand runs a FLIP animation in App (transform only).

import { lessMotion } from "../shared/motion";
import {
  Activity,
  AppWindow,
  BookA,
  Camera,
  ClipboardList,
  Download,
  Gauge,
  History,
  Keyboard,
  Mic,
  Palette,
  PanelLeftClose,
  PanelLeftOpen,
  Search,
  Sparkles,
  ToggleRight,
  Volume2,
  X,
  type LucideIcon,
  FileAudio,
} from "lucide-react";
import { forwardRef, useLayoutEffect, useRef, useState, type KeyboardEvent } from "react";
import { createPortal } from "react-dom";
import type { UpdateState } from "../shared/types";
import { markerMove, markerSlideFrames } from "./marker";
import { sameTip, type Tip } from "./tip";
import { LIST_GROUPS, SECTIONS, searchSections, type SectionId } from "./sections";

const EASE_OUT = "cubic-bezier(0.22, 1, 0.36, 1)";
const reducedMotion = () => lessMotion();

const ICONS: Record<SectionId, LucideIcon> = {
  transcription: Mic,
  appearance: Palette,
  hotkeys: Keyboard,
  capture: Camera,
  sounds: Volume2,
  extras: ToggleRight,
  dictionary: BookA,
  history: History,
  clipboard: ClipboardList,
  "transcribe-file": FileAudio,
  app: AppWindow,
  power: Gauge,
  updates: Download,
  diagnostics: Activity,
};

export interface SidebarProps {
  active: SectionId;
  collapsed: boolean;
  update: UpdateState | null;
  onSelect: (id: SectionId) => void;
  onToggle: () => void;
  bgRef: React.Ref<HTMLDivElement>;
  searchRef: React.Ref<HTMLInputElement>;
}

export const Sidebar = forwardRef<HTMLElement, SidebarProps>(function Sidebar({ active, collapsed, update, onSelect, onToggle, bgRef, searchRef }, ref) {
  const [query, setQuery] = useState("");
  const results = searchSections(collapsed ? "" : query);
  const visible = new Set(results);
  const navRef = useRef<HTMLElement>(null);
  const markerRef = useRef<HTMLSpanElement>(null);
  const available = update?.phase === "available";
  const groups = LIST_GROUPS;
  const last = useRef<{ active: SectionId; top: number | null } | null>(null);

  // Move the active plate. Only a change of section animates; layout changes
  // (collapse, search) just re-place it.
  useLayoutEffect(() => {
    const nav = navRef.current;
    const marker = markerRef.current;
    if (!nav || !marker) return;
    const btn = nav.querySelector<HTMLElement>(`[data-section="${active}"]`);
    const to = btn ? btn.offsetTop : null;
    const prev = last.current;
    last.current = { active, top: to };
    if (!btn || to === null) {
      marker.style.opacity = "0";
      return;
    }
    marker.style.opacity = "1";
    marker.style.transform = `translateY(${to}px)`;
    marker.style.height = `${btn.offsetHeight}px`;
    if (!prev || prev.active === active || reducedMotion()) return;
    const move = markerMove(prev.top, to, btn.offsetHeight);
    if (move === "slide" && prev.top !== null) {
      marker.animate(markerSlideFrames(prev.top, to, btn.offsetHeight), { duration: 220, easing: EASE_OUT });
    } else if (move === "fade" || move === "appear") {
      marker.animate([{ opacity: 0, transform: `translateY(${to}px) scale(0.97)` }, { opacity: 1, transform: `translateY(${to}px)` }], {
        duration: 170,
        easing: EASE_OUT,
      });
    }
  });

  const onNavKey = (e: KeyboardEvent) => {
    if (e.key !== "ArrowDown" && e.key !== "ArrowUp") return;
    const items = Array.from(navRef.current?.querySelectorAll<HTMLButtonElement>("[data-section]") ?? []);
    const i = items.indexOf(document.activeElement as HTMLButtonElement);
    if (i < 0) return;
    e.preventDefault();
    const next = items[(i + (e.key === "ArrowDown" ? 1 : -1) + items.length) % items.length];
    next.focus();
  };

  // Styled hover/focus labels instead of the native Windows tooltip. Fixed
  // positioning keeps them clear of the scrolling list's clipping.
  const [tip, setTip] = useState<Tip | null>(null);
  const showTip = (target: EventTarget | null) => {
    const el = target instanceof Element ? target.closest<HTMLElement>("[data-tip]") : null;
    if (!el?.dataset.tip) return setTip(null);
    const r = el.getBoundingClientRect();
    const side = el.dataset.tipSide === "right" ? "right" : "top";
    const next: Tip = side === "right" ? { text: el.dataset.tip, x: r.right + 8, y: r.top + r.height / 2, side } : { text: el.dataset.tip, x: r.left + r.width / 2, y: r.top - 8, side };
    // pointerover fires for every child the pointer crosses (the icon's
    // paths too): keep the same tip so the sidebar does not re-render.
    setTip((prev) => (sameTip(prev, next) ? prev : next));
  };

  // Expanding or collapsing (Ctrl+B fires no pointer or focus event) moves
  // everything the bubble was measured against: drop it before paint rather
  // than leave it over the wrong spot. The next hover or focus places a new one.
  useLayoutEffect(() => {
    setTip(null);
  }, [collapsed]);

  // Keep the tooltip inside the window: near an edge it shifts inward.
  const tipRef = useRef<HTMLDivElement>(null);
  const [tipShift, setTipShift] = useState(0);
  useLayoutEffect(() => {
    const el = tipRef.current;
    if (!el) return setTipShift(0);
    const r = el.getBoundingClientRect();
    const left = r.left - tipShift;
    const right = r.right - tipShift;
    const margin = 8;
    setTipShift(left < margin ? margin - left : right > window.innerWidth - margin ? window.innerWidth - margin - right : 0);
  }, [tip]); // eslint-disable-line react-hooks/exhaustive-deps

  return (
    <aside
      ref={ref}
      className={`sidebar ${collapsed ? "is-collapsed" : ""}`}
      aria-label="Secciones"
      onPointerOver={(e) => showTip(e.target)}
      onPointerLeave={() => setTip(null)}
      onFocus={(e) => showTip(e.target)}
      onBlur={() => setTip(null)}
      onClick={() => setTip(null)}
    >
      <div ref={bgRef} className="sidebar__bg" aria-hidden />
      <div className="sidebar__search">
        {!collapsed && (
          <label className="side-search">
            <Search size={14} aria-hidden />
            <input
              ref={searchRef}
              type="search"
              placeholder="Buscar ajustes"
              aria-label="Buscar ajustes"
              value={query}
              onChange={(e) => setQuery(e.target.value)}
              onKeyDown={(e) => {
                if (e.key === "Enter" && results[0]) onSelect(results[0]);
                if (e.key === "Escape") setQuery("");
                if (e.key === "ArrowDown") {
                  e.preventDefault();
                  navRef.current?.querySelector<HTMLButtonElement>("[data-section]")?.focus();
                }
              }}
            />
            {query ? (
              <button
                type="button"
                aria-label="Limpiar búsqueda"
                onClick={(e) => {
                  setQuery("");
                  // This button leaves with the text; keep focus in the box so typing goes on.
                  e.currentTarget.closest(".side-search")?.querySelector("input")?.focus();
                }}
              >
                <X size={13} />
              </button>
            ) : (
              <span className="side-search__keys" aria-hidden>
                <kbd>Ctrl</kbd>
                <kbd>F</kbd>
              </span>
            )}
          </label>
        )}
      </div>

      <nav ref={navRef} className="sidebar__nav" onKeyDown={onNavKey}>
        <span ref={markerRef} className="sidebar__marker" aria-hidden />
        {groups.map((g) => {
          const items = SECTIONS.filter((s) => s.group === g.id && visible.has(s.id));
          if (!items.length) return null;
          return (
            <div key={g.id} className="nav-group" role="group" aria-label={g.title}>
              <span className="nav-group__title">{collapsed ? "" : g.title}</span>
              {items.map((s) => {
                const Icon = ICONS[s.id];
                const badge = s.id === "updates" && available;
                return (
                  <button
                    key={s.id}
                    type="button"
                    data-section={s.id}
                    className={`nav-item ${active === s.id ? "is-active" : ""}`}
                    aria-current={active === s.id ? "page" : undefined}
                    aria-label={collapsed ? (badge ? `${s.title}: hay una versión nueva` : s.title) : undefined}
                    data-tip={collapsed ? (badge ? `${s.title}: hay una versión nueva` : s.title) : undefined}
                    data-tip-side="right"
                    onClick={() => onSelect(s.id)}
                  >
                    <span className="nav-item__icon">
                      <Icon size={16} />
                    </span>
                    <span className="nav-item__label">{s.title}</span>
                    {badge && !collapsed && <span className="nav-badge">Nueva</span>}
                  </button>
                );
              })}
            </div>
          );
        })}
        {!results.length && <p className="sidebar__empty">Nada coincide con «{query}».</p>}
      </nav>

      <div className="sidebar__foot">
        {available && !collapsed && (
          <button type="button" className="update-notice" onClick={() => onSelect("updates")}>
            <Sparkles size={15} />
            <span>
              <strong>Nueva versión{update?.version ? ` v${update.version}` : ""}</strong>
              <small>Vos elegís cuándo instalarla</small>
            </span>
          </button>
        )}
        <button type="button" className="collapse-btn" aria-label={collapsed ? "Expandir la barra lateral" : "Contraer la barra lateral"} data-tip={collapsed ? "Expandir (Ctrl+B)" : "Contraer (Ctrl+B)"}
          data-tip-side={collapsed ? "right" : undefined} onClick={onToggle}>
          {collapsed ? <PanelLeftOpen size={16} /> : <PanelLeftClose size={16} />}
        </button>
      </div>
      {/* Portaled: inside the sidebar its layout rules would pull it into the flow. */}
      {tip &&
        createPortal(
          <div ref={tipRef} className={`side-tip side-tip--${tip.side}`} role="tooltip" style={{ left: tip.x + tipShift, top: tip.y }}>
            {tip.text}
          </div>,
          document.body,
        )}
    </aside>
  );
});
