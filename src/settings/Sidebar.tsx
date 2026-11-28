// Settings sidebar: grouped sections, search, the "Tu espacio" dock, update
// notice and the "Abrir grabadora" button. Collapse/expand runs a FLIP
// "liquid" animation in App (transform only). The active plate slides to a
// nearby item and fades in place for far jumps (see marker.ts).

import {
  Activity,
  AppWindow,
  BookA,
  Camera,
  ClipboardList,
  Download,
  History,
  Keyboard,
  Mic,
  Palette,
  PanelLeftClose,
  PanelLeftOpen,
  Search,
  Sparkles,
  Volume2,
  X,
  type LucideIcon,
} from "lucide-react";
import { forwardRef, useLayoutEffect, useRef, useState, type KeyboardEvent } from "react";
import { dictation } from "../shared/api";
import type { UpdateState } from "../shared/types";
import { markerMove } from "./marker";
import { GROUPS, LIST_GROUPS, SECTIONS, searchSections, type SectionId } from "./sections";

const EASE_OUT = "cubic-bezier(0.22, 1, 0.36, 1)";
const reducedMotion = () => window.matchMedia("(prefers-reduced-motion: reduce)").matches;
const DOCK = SECTIONS.filter((s) => GROUPS.find((g) => g.id === s.group)?.dock);

const ICONS: Record<SectionId, LucideIcon> = {
  transcription: Mic,
  appearance: Palette,
  hotkeys: Keyboard,
  capture: Camera,
  sounds: Volume2,
  dictionary: BookA,
  history: History,
  clipboard: ClipboardList,
  app: AppWindow,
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
  const [recorderError, setRecorderError] = useState(false);
  const available = update?.phase === "available";
  const searching = !collapsed && query.trim() !== "";
  const groups = searching ? GROUPS : LIST_GROUPS;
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
      marker.animate([{ transform: `translateY(${prev.top}px)` }, { transform: `translateY(${to}px)` }], { duration: 190, easing: EASE_OUT });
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

  const openRecorder = () => {
    setRecorderError(false);
    dictation.openRecorder().catch(() => setRecorderError(true));
  };

  return (
    <aside ref={ref} className={`sidebar ${collapsed ? "is-collapsed" : ""}`} aria-label="Secciones">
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
            {query && (
              <button type="button" aria-label="Limpiar búsqueda" onClick={() => setQuery("")}>
                <X size={13} />
              </button>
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
                    title={collapsed ? s.title : undefined}
                    onClick={() => onSelect(s.id)}
                  >
                    <span className="nav-item__icon">
                      <Icon size={17} />
                      {badge && <i className="nav-dot" aria-label="Hay una actualización" />}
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
        {!searching && (
          <div className={`space-dock ${DOCK.some((s) => s.id === active) ? "is-active" : ""}`} role="group" aria-label="Tu espacio">
            {!collapsed && <span className="space-dock__title">Tu espacio</span>}
            <div className="space-dock__keys">
              {DOCK.map((s) => {
                const Icon = ICONS[s.id];
                const on = active === s.id;
                return (
                  <button
                    key={s.id}
                    type="button"
                    data-dock={s.id}
                    className={`dock-key ${on ? "is-active" : ""}`}
                    aria-label={s.title}
                    aria-current={on ? "page" : undefined}
                    title={s.title}
                    onClick={() => onSelect(s.id)}
                  >
                    <Icon size={16} />
                  </button>
                );
              })}
            </div>
          </div>
        )}
        {available && !collapsed && (
          <button type="button" className="update-notice" onClick={() => onSelect("updates")}>
            <Sparkles size={15} />
            <span>
              <strong>Nueva versión{update?.version ? ` v${update.version}` : ""}</strong>
              <small>Vos elegís cuándo instalarla</small>
            </span>
          </button>
        )}
        <button type="button" className={`recorder-btn ${recorderError ? "is-error" : ""}`} title={collapsed ? "Abrir grabadora" : recorderError ? "No se pudo abrir. Probá de nuevo." : undefined} onClick={openRecorder}>
          <Mic size={16} />
          <span className="nav-item__label">{recorderError ? "No se pudo abrir" : "Abrir grabadora"}</span>
        </button>
        <button type="button" className="collapse-btn" aria-label={collapsed ? "Expandir la barra lateral" : "Contraer la barra lateral"} title={collapsed ? "Expandir (Ctrl+B)" : "Contraer (Ctrl+B)"} onClick={onToggle}>
          {collapsed ? <PanelLeftOpen size={16} /> : <PanelLeftClose size={16} />}
        </button>
      </div>
    </aside>
  );
});
