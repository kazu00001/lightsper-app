import { lessMotion } from "../shared/motion";
import { useCallback, useEffect, useLayoutEffect, useMemo, useRef, useState, type CSSProperties } from "react";
import { getCurrentWebviewWindow } from "@tauri-apps/api/webviewWindow";
import { app as appApi, clipboard } from "../shared/api";
import { orTell } from "../shared/tell";
import { useSettings } from "../shared/bootstrap";
import { on } from "../shared/rpc";
import { Button, IconButton } from "../shared/ui";
import { popupClass, usePopupMotion } from "../shared/ui/popupMotion";
import { clipInternal, EV_CHANGED, listRows } from "./api";
import { inkFor } from "./display";
import { IconClose, IconEyeOff, IconGear, IconSearch, IconShelf } from "./icons";
import {
  boundedPut,
  createHoverGate,
  mergeFirstPage,
  QUICK_PASTE_ROWS,
  quickPasteSlot,
  rowShortcut,
  SEARCH_DEBOUNCE_MS,
  selectionAfterRefresh,
} from "./listLogic";
import { FILTERS, moveSelection, nextFilter } from "./nav";
import { Row, ROW_H, type RowAction } from "./Row";
import type { ClipRow, Filter } from "./types";
import { revealScrollTop, rowAlignedScrollTop, visibleRange } from "./virtual";
import "./panel.css";

const PAGE = 120;
/** Full texts kept for dragging long items: only the latest few. */
const FULL_TEXT_CACHE = 3;
/** The selection rests this long before a long text is fetched: a held arrow
 *  would otherwise ship every full text it passes. */
const FULL_TEXT_DELAY_MS = 150;
const LIST_ID = "cb-list";

/** `value`, delayed while it is being typed; an empty value applies at once. */
function useDebounced(value: string, ms: number): string {
  const [v, setV] = useState(value);
  useEffect(() => {
    if (value === "") {
      setV("");
      return;
    }
    const t = window.setTimeout(() => setV(value), ms);
    return () => window.clearTimeout(t);
  }, [value, ms]);
  return v;
}

interface View {
  filter: Filter;
  query: string;
  items: ClipRow[];
  total: number;
}

function errorText(e: unknown): string {
  return e instanceof Error && e.message ? e.message : "Algo salió mal. Probá de nuevo.";
}

const EASE_OUT = "cubic-bezier(0.22, 1, 0.36, 1)";

/** The rows that are on screen (at most 6) follow the chrome's entrance
 *  (usePopupMotion + panel.css) with a short stagger. Rows animate the
 *  individual `translate` property so their inline virtualization
 *  transform is untouched. Reduced motion: no stagger at all. */
function playEntrance(list: HTMLElement | null) {
  if (!list || typeof list.animate !== "function") return;
  if (lessMotion()) return;
  // Opening resets the list to the top, so the rendered rows (in index
  // order, overscan starts at 0) begin with the ones on screen.
  const rows = Array.from(list.querySelectorAll<HTMLElement>(".cb-row, .cb-empty")).slice(0, 6);
  rows.forEach((r, i) =>
    r.animate([{ opacity: 0.35, translate: "0 6px" }, { opacity: 1, translate: "0 0" }], {
      duration: 100,
      delay: i * 12,
      easing: EASE_OUT,
      fill: "backwards",
    }),
  );
}

export function Panel() {
  const [settings, update] = useSettings();
  const [filter, setFilter] = useState<Filter>("all");
  const [typed, setQuery] = useState("");
  // The input stays instant; the search runs once typing pauses.
  const query = useDebounced(typed, SEARCH_DEBOUNCE_MS);
  const [view, setView] = useState<View | null>(null);
  // Only shown while there is no list at all (the first load failed).
  const [loadFailed, setLoadFailed] = useState(false);
  const [selected, setSelected] = useState(0);
  const [armed, setArmed] = useState<string | null>(null);
  // Row-aligned (see rowAlignedScrollTop): scrolling re-renders per row.
  const [scrollTop, setScrollTop] = useState(0);
  const [viewport, setViewport] = useState(420);
  const [now, setNow] = useState(() => Date.now());
  const [error, setError] = useState<string | null>(null);
  const [fullTexts, setFullTexts] = useState<Record<string, string>>({});

  const motion = usePopupMotion();
  const panelRef = useRef<HTMLDivElement>(null);
  const listRef = useRef<HTMLDivElement>(null);
  const inputRef = useRef<HTMLInputElement>(null);
  const filtersRef = useRef<HTMLDivElement>(null);

  // If the filter strip ever has to scroll (narrow window, wide font), keep
  // the active filter in view when Tab changes it.
  useEffect(() => {
    const track = filtersRef.current;
    const on = track?.querySelector<HTMLElement>(".is-on");
    if (!track || !on || track.scrollWidth <= track.clientWidth) return;
    // The track is positioned, so offsetLeft is relative to it.
    const left = on.offsetLeft;
    if (left < track.scrollLeft || left + on.offsetWidth > track.scrollLeft + track.clientWidth) {
      track.scrollLeft = left - (track.clientWidth - on.offsetWidth) / 2;
    }
  }, [filter]);
  const reqId = useRef(0);
  const defaultView = useRef<View | null>(null);
  const loadingMore = useRef(false);
  // Bumped whenever rows may have gone or the list was cut: a next page asked
  // for before that is stale, and `pageRetry` asks for it again.
  const stale = useRef(0);
  const [pageRetry, setPageRetry] = useState(0);
  // Latest background refresh wins.
  const refreshId = useRef(0);
  const armTimer = useRef(0);
  const errTimer = useRef(0);
  const current = useRef({ filter, query });
  current.current = { filter, query };
  const hoverGate = useRef(createHoverGate());
  // Latest list and selection, for refreshes that run outside a render.
  const live = useRef<{ view: View | null; selected: number }>({ view: null, selected: 0 });
  live.current = { view, selected };
  // Bumped by every reset (open and hide). A hidden window runs no animation
  // frames, so a scroll queued by a copy made while hidden would only run
  // right after the next open and pull the list away from its newest row.
  const showing = useRef(0);

  /** Selection index after `next` replaced the shown rows: follow the item. */
  const followSelection = useCallback((next: ClipRow[]) => {
    const { view: v, selected: s } = live.current;
    const id = v?.items[s]?.id ?? null;
    const idx = selectionAfterRefresh(id, s, next);
    const epoch = showing.current;
    if (idx !== s) requestAnimationFrame(() => epoch === showing.current && reveal(idx));
    return idx;
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, []);

  const flashError = useCallback((msg: string) => {
    setError(msg);
    window.clearTimeout(errTimer.current);
    errTimer.current = window.setTimeout(() => setError(null), 4000);
  }, []);

  /** Fetch the first page of a view; the latest request wins. */
  const load = useCallback(
    async (f: Filter, q: string, limit = PAGE) => {
      const id = ++reqId.current;
      try {
        const res = await listRows(f, q, 0, limit);
        if (id !== reqId.current) return;
        const prev = live.current.view;
        const same = prev !== null && prev.filter === f && prev.query === q;
        const v: View = { filter: f, query: q, ...res, items: same ? mergeFirstPage(prev.items, res.items, res.total, limit) : res.items };
        if (f === "all" && q === "") defaultView.current = v;
        setView(v);
        setSelected(same ? followSelection(v.items) : (s) => Math.min(s, Math.max(0, v.items.length - 1)));
      } catch (e) {
        if (id !== reqId.current) return;
        setLoadFailed(true);
        flashError(errorText(e));
      }
    },
    [flashError, followSelection],
  );

  // Keep the default view ("Todos", no search) fresh even while hidden, so
  // opening the panel never waits for data.
  const refreshDefault = useCallback(async () => {
    const id = ++refreshId.current;
    try {
      const limit = Math.min(500, Math.max(PAGE, defaultView.current?.items.length ?? 0));
      const res = await listRows("all", "", 0, limit);
      if (id !== refreshId.current) return;
      // Rows loaded beyond the refreshed window stay.
      const items = mergeFirstPage(defaultView.current?.items ?? [], res.items, res.total, limit);
      defaultView.current = { filter: "all", query: "", ...res, items };
      const c = current.current;
      if (c.filter === "all" && c.query === "") {
        setView(defaultView.current);
        setSelected(followSelection(items));
      }
    } catch {
      /* next change retries */
    }
  }, [followSelection]);

  useEffect(() => {
    if (filter === "all" && query === "" && defaultView.current) {
      // The cached view shows at once: a filter or search load still in
      // flight must not land on top of it.
      reqId.current++;
      setView(defaultView.current);
      return;
    }
    void load(filter, query);
  }, [filter, query, load]);

  const shownCount = useRef(0);
  shownCount.current = view?.items.length ?? 0;
  useEffect(
    () =>
      on(EV_CHANGED, () => {
        stale.current++;
        void refreshDefault();
        const c = current.current;
        if (!(c.filter === "all" && c.query === "")) void load(c.filter, c.query, Math.min(500, Math.max(PAGE, shownCount.current)));
      }),
    [refreshDefault, load],
  );

  const reset = useCallback(() => {
    setFilter("all");
    setQuery("");
    setSelected(0);
    setArmed(null);
    setError(null);
    setFullTexts({});
    hoverGate.current.reset();
    showing.current++;
    if (listRef.current) listRef.current.scrollTop = 0;
    setScrollTop(0);
    stale.current++;
    const kept = defaultView.current;
    if (kept) {
      // One page is enough to open with, and keeps later refreshes small.
      if (kept.items.length > PAGE) defaultView.current = { ...kept, items: kept.items.slice(0, PAGE) };
      reqId.current++; // as in the filter/search effect: drop loads in flight
      setView(defaultView.current);
    }
  }, []);

  // Opened by the hotkey/tray: focus search, report the first painted frame.
  // Scoped to this window: other popups (tray menu) emit the same event name.
  useEffect(() => {
    let un: (() => void) | null = null;
    let dead = false;
    getCurrentWebviewWindow()
      .listen("popup:opened", () => {
        reset();
        // The first load failed: opening tries again.
        if (!defaultView.current) void load("all", "");
        setNow(Date.now());
        motion.open();
        inputRef.current?.focus();
        // React has committed the reset by the next frame; start the
        // entrance there so it lands on that same frame's paint.
        requestAnimationFrame(() => {
          playEntrance(listRef.current);
          requestAnimationFrame(() => void clipInternal.panelPainted().catch(() => {}));
        });
      })
      .then((u) => (dead ? u() : (un = u)))
      .catch(() => {});
    return () => {
      dead = true;
      un?.();
    };
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [reset, load]);

  // The panel hides on blur: leave it ready for the next open.
  useEffect(() => {
    const onBlur = () => reset();
    window.addEventListener("blur", onBlur);
    return () => window.removeEventListener("blur", onBlur);
  }, [reset]);

  useEffect(() => {
    const t = window.setInterval(() => document.hasFocus() && setNow(Date.now()), 30_000);
    return () => window.clearInterval(t);
  }, []);

  useLayoutEffect(() => {
    const el = listRef.current;
    if (!el) return;
    const ro = new ResizeObserver(() => setViewport(el.clientHeight));
    ro.observe(el);
    setViewport(el.clientHeight);
    return () => ro.disconnect();
  }, []);

  const items = view?.items ?? [];
  const total = view?.total ?? 0;
  // Optional, off by default: Ctrl+1..9 paste the first nine rows.
  const quickPaste = settings.clipboard.quickPasteNumbers === true;
  const range = visibleRange({ scrollTop, viewport: viewport + ROW_H, rowHeight: ROW_H, count: items.length, overscan: 4 });
  const sel = items[selected] as ClipRow | undefined;

  // Infinite scroll: fetch the next page before the user reaches the end.
  useEffect(() => {
    if (!view || loadingMore.current || items.length >= total || range.end < items.length - 10) return;
    loadingMore.current = true;
    const { filter: f, query: q } = view;
    const asked = stale.current;
    listRows(f, q, items.length, PAGE)
      .then((res) => {
        if (asked !== stale.current) return;
        setView((v) => {
          if (!v || v.filter !== f || v.query !== q) return v;
          const known = new Set(v.items.map((i) => i.id));
          const next = { ...v, items: [...v.items, ...res.items.filter((n) => !known.has(n.id))], total: res.total };
          // Background refreshes keep this many rows of the default view.
          if (f === "all" && q === "") defaultView.current = next;
          return next;
        });
      })
      .catch(() => {})
      .finally(() => {
        loadingMore.current = false;
        if (asked !== stale.current) setPageRetry((n) => n + 1);
      });
  }, [range.end, items.length, total, view, pageRetry]);

  // Long texts: fetch the full text on hover so dragging never drops data.
  useEffect(() => {
    if (!sel || !sel.truncated || fullTexts[sel.id] !== undefined) return;
    const id = sel.id;
    const t = window.setTimeout(() => {
      clipInternal
        .get(id)
        .then((r) => setFullTexts((m) => boundedPut(m, id, r.text ?? "", FULL_TEXT_CACHE)))
        .catch(() => {});
    }, FULL_TEXT_DELAY_MS);
    return () => window.clearTimeout(t);
  }, [sel, fullTexts]);

  const reveal = useCallback(
    (index: number) => {
      const el = listRef.current;
      if (!el) return;
      const top = revealScrollTop({ index, scrollTop: el.scrollTop, viewport: el.clientHeight, rowHeight: ROW_H });
      if (top !== el.scrollTop) el.scrollTop = top;
    },
    [],
  );

  const select = useCallback(
    (i: number) => {
      setSelected(i);
      setArmed(null);
      reveal(i);
    },
    [reveal],
  );

  /** New search text (typed, or cleared with Esc or ✕): the list starts over at its first row. */
  const setSearch = useCallback((text: string) => {
    setQuery(text);
    setSelected(0);
    if (listRef.current) listRef.current.scrollTop = 0;
  }, []);

  const onHover = useCallback((i: number, x: number, y: number) => {
    if (hoverGate.current.accept(x, y)) setSelected(i);
  }, []);

  const act = useCallback(
    async (action: RowAction, item: ClipRow) => {
      try {
        switch (action) {
          case "paste":
            await clipboard.paste(item.id);
            break;
          case "copy":
            await clipboard.copy(item.id);
            break;
          case "pin":
            setView((v) => (v ? { ...v, items: v.items.map((i) => (i.id === item.id ? { ...i, pinned: !item.pinned } : i)) } : v));
            await clipboard.pin(item.id, !item.pinned);
            break;
          case "delete":
            window.clearTimeout(armTimer.current);
            if (armed !== item.id) {
              setArmed(item.id);
              armTimer.current = window.setTimeout(() => setArmed(null), 3000);
              break;
            }
            setArmed(null);
            // Gone from the shown and the kept list now, and from any answer
            // that was asked for before this.
            const without = (v: View) =>
              v.items.some((i) => i.id === item.id) ? { ...v, items: v.items.filter((i) => i.id !== item.id), total: Math.max(0, v.total - 1) } : v;
            stale.current++;
            refreshId.current++;
            if (defaultView.current) defaultView.current = without(defaultView.current);
            setView((v) => (v ? without(v) : v));
            setSelected((s) => Math.max(0, Math.min(s, items.length - 2)));
            await clipboard.remove(item.id);
            break;
          case "edit":
            await clipboard.editImage(item.id);
            break;
          case "trim":
            await clipboard.trimVideo(item.id);
            break;
          case "reveal":
            await clipboard.reveal(item.id);
            break;
          case "open":
            await clipInternal.open(item.id);
            break;
          case "drag":
            await clipboard.startDrag(item.id);
            break;
        }
      } catch (e) {
        flashError(errorText(e));
      }
    },
    [armed, flashError, items.length],
  );

  // Keyboard: the search field keeps focus; keys drive the list.
  const onKey = useRef<(e: KeyboardEvent) => void>(() => {});
  onKey.current = (e: KeyboardEvent) => {
    const input = inputRef.current;
    const caretAtEnd = !input || (input.selectionStart === input.value.length && input.selectionEnd === input.value.length);
    const noSelection = !input || input.selectionStart === input.selectionEnd;
    const ctrl = e.ctrlKey || e.metaKey;
    const pageRows = Math.max(1, Math.floor(viewport / ROW_H) - 1);
    const slot = quickPasteSlot(e, quickPaste);
    switch (true) {
      case slot !== null: {
        e.preventDefault();
        const it = items[slot as number];
        if (it) void act("paste", it);
        break;
      }
      case e.key === "ArrowDown" || e.key === "ArrowUp": {
        e.preventDefault();
        select(moveSelection(selected, e.key === "ArrowDown" ? 1 : -1, items.length));
        break;
      }
      case e.key === "PageDown" || e.key === "PageUp": {
        e.preventDefault();
        select(moveSelection(selected, e.key === "PageDown" ? pageRows : -pageRows, items.length));
        break;
      }
      case e.key === "Enter": {
        e.preventDefault();
        const how: RowAction = e.shiftKey ? "copy" : "paste";
        if (view && view.filter === filter && view.query === typed) {
          if (sel) void act(how, sel);
          break;
        }
        // Typed faster than the search runs: act on the first match of what
        // is in the field, not on a row of the list still on screen.
        listRows(filter, typed, 0, 1)
          .then((res) => {
            const first = res.items[0];
            if (first) void act(how, first);
          })
          .catch((err: unknown) => flashError(errorText(err)));
        break;
      }
      case ctrl && e.key.toLowerCase() === "c" && noSelection: {
        e.preventDefault();
        if (sel) void act("copy", sel);
        break;
      }
      case ctrl && e.key.toLowerCase() === "p": {
        e.preventDefault();
        // A held key toggles once, not at the auto-repeat rate.
        if (sel && !e.repeat) void act("pin", sel);
        break;
      }
      case rowShortcut(e, sel) !== null: {
        e.preventDefault();
        void act(rowShortcut(e, sel) as RowAction, sel as ClipRow);
        break;
      }
      case e.key === "Delete" && caretAtEnd && !ctrl: {
        e.preventDefault();
        // Only a fresh press confirms: a held Supr's auto-repeat would confirm
        // the armed row, then arm and delete the next ones down the list.
        if (sel && !e.repeat) void act("delete", sel);
        break;
      }
      case e.key === "Tab": {
        e.preventDefault();
        setFilter((f) => nextFilter(f, e.shiftKey ? -1 : 1));
        setSelected(0);
        if (listRef.current) listRef.current.scrollTop = 0;
        break;
      }
      case e.key === "Escape": {
        e.preventDefault();
        if (armed) setArmed(null);
        else if (typed) setSearch("");
        else motion.leave(() => void clipboard.hidePanel());
        break;
      }
    }
  };
  useEffect(() => {
    const h = (e: KeyboardEvent) => onKey.current(e);
    window.addEventListener("keydown", h);
    return () => window.removeEventListener("keydown", h);
  }, []);

  const panelColor = settings.clipboard.panelColor;
  const style = useMemo<CSSProperties | undefined>(() => (panelColor ? { background: panelColor } : undefined), [panelColor]);
  const ink = panelColor ? inkFor(panelColor) : null;
  const incognito = settings.clipboard.incognito;
  const filterMeta = FILTERS.find((f) => f.value === filter)!;
  const countAll = defaultView.current?.total ?? total;

  const rows = [];
  for (let i = range.start; i < range.end; i++) {
    const it = items[i];
    rows.push(
      <Row
        key={it.id}
        item={it}
        index={i}
        total={total}
        selected={i === selected}
        armed={armed === it.id}
        fullText={fullTexts[it.id]}
        now={now}
        onHover={onHover}
        onAction={act}
        quickKey={quickPaste && i < QUICK_PASTE_ROWS ? i + 1 : undefined}
        quickSlot={quickPaste}
      />,
    );
  }

  let empty: { title: string; hint: string } | null = null;
  if (view && items.length === 0) {
    if (view.query) empty = { title: `Sin resultados para “${view.query}”`, hint: "Probá con otra palabra o cambiá el filtro." };
    else if (filter !== "all") empty = { title: filterMeta.empty, hint: "Cambiá el filtro con Tab para ver el resto." };
    else if (incognito) empty = { title: "Modo incógnito activo", hint: "No se guarda nada de lo que copies hasta que lo desactives." };
    else empty = { title: "Todavía no copiaste nada", hint: "Copiá un texto, una imagen o un archivo en cualquier app y va a aparecer acá." };
  }

  return (
    <div ref={panelRef} className={`cb-panel ${ink ? `ink-${ink}` : ""} ${popupClass(motion.phase)}`.trim()} style={style}>
      <header className="cb-head">
        <label className="cb-search">
          <IconSearch />
          <input
            ref={inputRef}
            value={typed}
            role="combobox"
            aria-expanded="true"
            aria-controls={LIST_ID}
            aria-autocomplete="list"
            // Only rows near the screen exist: never point at one that does not.
            aria-activedescendant={sel && selected >= range.start && selected < range.end ? `cb-row-${sel.id}` : undefined}
            autoFocus
            spellCheck={false}
            placeholder={countAll > 0 ? `Buscar en ${countAll} ${countAll === 1 ? "elemento" : "elementos"}` : "Buscar"}
            aria-label="Buscar en el portapapeles"
            onChange={(e) => setSearch(e.target.value)}
          />
          {typed && (
            <button
              type="button"
              className="cb-search__clear"
              aria-label="Borrar búsqueda"
              // Keep focus in the search field so typing can resume at once.
              onMouseDown={(e) => e.preventDefault()}
              onClick={() => setSearch("")}
            >
              <IconClose />
            </button>
          )}
        </label>
        <IconButton label="Configurar el portapapeles" onClick={() => orTell(appApi.openSettings("clipboard"), "No se pudo abrir Configuración.")}>
          <IconGear />
        </IconButton>
      </header>

      <nav className="cb-filters" role="tablist" aria-label="Filtros">
        <div className="cb-filters__track" role="presentation" ref={filtersRef}>
          {FILTERS.map((f) => (
            <button
              key={f.value}
              type="button"
              role="tab"
              aria-selected={filter === f.value}
              className={filter === f.value ? "is-on" : ""}
              tabIndex={-1}
              onMouseDown={(e) => e.preventDefault()}
              onClick={() => {
                setFilter(f.value);
                setSelected(0);
                if (listRef.current) listRef.current.scrollTop = 0;
              }}
            >
              {f.label}
            </button>
          ))}
        </div>
      </nav>

      {incognito && items.length > 0 && (
        <div className="cb-banner">
          <IconEyeOff />
          <span>Modo incógnito: no se guarda nada nuevo.</span>
          <Button size="s" variant="ghost" onMouseDown={(e) => e.preventDefault()} onClick={() => void update({ clipboard: { incognito: false } })}>
            Desactivar
          </Button>
        </div>
      )}

      <div className="cb-list" id={LIST_ID} ref={listRef} role="listbox" aria-label="Historial" onScroll={(e) => setScrollTop(rowAlignedScrollTop(e.currentTarget.scrollTop, ROW_H))}>
        {/* Keyed by the view being shown: a new filter or search mounts
            fresh rows instead of sliding shared ones across the list (rows
            only slide when the same view's data changes). */}
        <div key={view ? `${view.filter}\u0000${view.query}` : ""} className="cb-list__inner" style={{ height: range.total }}>
          {rows}
        </div>
        {!view && loadFailed && (
          <div className="cb-empty">
            <strong>No se pudo cargar. Probá de nuevo.</strong>
            <Button size="s" variant="secondary" onMouseDown={(e) => e.preventDefault()} onClick={() => void load(filter, query)}>
              Reintentar
            </Button>
          </div>
        )}
        {empty && (
          <div className="cb-empty">
            <strong>{empty.title}</strong>
            <span>{empty.hint}</span>
            {incognito && !query && filter === "all" && (
              <Button size="s" variant="secondary" onMouseDown={(e) => e.preventDefault()} onClick={() => void update({ clipboard: { incognito: false } })}>
                Desactivar incógnito
              </Button>
            )}
          </div>
        )}
      </div>

      <footer className="cb-foot">
        {error ? (
          <span className="cb-error" role="alert" title={error}>
            {error}
          </span>
        ) : (
          <span className="cb-hints" aria-hidden>
            {/* Each hint is a unit: when the row is too narrow, whole hints
                drop off the end instead of one being cut mid-word. */}
            <span className="cb-hint">
              <kbd>Enter</kbd> pegar
            </span>
            <span className="cb-hint">
              <kbd>Ctrl C</kbd> copiar
            </span>
            <span className="cb-hint">
              <kbd>Ctrl P</kbd> fijar
            </span>
            {quickPaste && (
              <span className="cb-hint">
                <kbd>Ctrl 1–9</kbd> pegar
              </span>
            )}
            <span className="cb-hint">
              <kbd>Supr</kbd> eliminar
            </span>
          </span>
        )}
        <Button size="s" variant="secondary" icon={<IconShelf />} onClick={() => void clipboard.shelfOpen().catch((e) => flashError(errorText(e)))}>
          Estante
        </Button>
      </footer>
    </div>
  );
}
