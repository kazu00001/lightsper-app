import { lessMotion } from "../shared/motion";
import { useCallback, useEffect, useLayoutEffect, useRef, useState, type DragEvent, type PointerEvent } from "react";
import { app as appApi, clipboard } from "../shared/api";
import { on, ctUrl } from "../shared/rpc";
import type { ShelfItem } from "../shared/types";
import { Button, ConfirmButton, IconButton } from "../shared/ui";
import { clipInternal, EV_SHELF_CHANGED } from "../clipboard/api";
import { IconClose, IconCopy, IconFile, IconImage, IconPaste, IconShelf, IconText, IconTrash } from "../clipboard/icons";
import { markLoaded, markLoading } from "../clipboard/thumb";
import { dropPlan, postFiles } from "./drop";
import { flipShifts, measureTops } from "./flip";
import "./shelf.css";

/** Length of the leave animation (--dur-exit): the item is removed after it,
 *  so the reload never cuts the animation short. */
export const LEAVE_MS = 130;
/** Siblings slide into place over --dur with the shared ease-out. */
const SLIDE_MS = 180;
const EASE_OUT = "cubic-bezier(0.22, 1, 0.36, 1)";

function errorText(e: unknown): string {
  return e instanceof Error && e.message ? e.message : "Algo salió mal. Probá de nuevo.";
}

function Item({ item, onError, onOwnDrag }: { item: ShelfItem; onError: (m: string) => void; onOwnDrag: (dragging: boolean) => void }) {
  const down = useRef<{ x: number; y: number } | null>(null);
  // Removing plays a short leave, then removes the item; a failed remove
  // brings it back.
  const [leaving, setLeaving] = useState(false);
  // Formats the webview cannot show (TIFF, HEIC) or a moved file: show the
  // image icon instead of an empty well.
  const [broken, setBroken] = useState(false);
  const isText = item.kind === "text";

  const onPointerDown = (e: PointerEvent) => {
    down.current = e.button === 0 ? { x: e.clientX, y: e.clientY } : null;
  };
  const onPointerMove = (e: PointerEvent) => {
    if (isText || !down.current || e.buttons !== 1) return;
    if (Math.hypot(e.clientX - down.current.x, e.clientY - down.current.y) > 6) {
      down.current = null;
      // The OS drag starts over the shelf itself: mark it as its own first.
      onOwnDrag(true);
      clipboard.shelfDrag(item.id).then(
        (started) => {
          if (!started) onOwnDrag(false);
        },
        (err) => {
          onOwnDrag(false);
          onError(errorText(err));
        },
      );
    }
  };
  const onDragStart = (e: DragEvent) => {
    if (!isText) {
      e.preventDefault();
      return;
    }
    e.dataTransfer.effectAllowed = "copy";
    e.dataTransfer.setData("text/plain", item.text ?? "");
    onOwnDrag(true);
  };

  return (
    <li
      data-id={item.id}
      className={`sh-item sh-item--${item.kind}${leaving ? " is-leaving" : ""}`}
      draggable={isText}
      onDragStart={onDragStart}
      onDragEnd={() => onOwnDrag(false)}
      onPointerDown={onPointerDown}
      onPointerMove={onPointerMove}
      title={isText ? (item.text ?? "").slice(0, 1200) : (item.path ?? item.name)}
    >
      <span className="sh-tile">
        {item.kind === "image" ? (
          broken ? (
            <IconImage />
          ) : (
            <img
              ref={markLoading}
              src={ctUrl(`clipboard/shelf/${item.id}`)}
              alt=""
              loading="lazy"
              decoding="async"
              draggable={false}
              onLoad={markLoaded}
              onError={() => setBroken(true)}
            />
          )
        ) : isText ? (
          <IconText />
        ) : (
          <IconFile />
        )}
      </span>
      <span className="sh-name">{item.name || "Sin nombre"}</span>
      <span className="sh-actions" onPointerDown={(e) => e.stopPropagation()}>
        <IconButton size="s" label="Copiar" onClick={() => clipboard.shelfCopy(item.id).catch((err) => onError(errorText(err)))}>
          <IconCopy />
        </IconButton>
        <IconButton
          size="s"
          tone="danger"
          label="Quitar del estante"
          onClick={() => {
            setLeaving(true);
            window.setTimeout(() => {
              clipboard
                .shelfRemove(item.id)
                // The reload normally unmounts it first; never leave it hidden.
                .then(() => window.setTimeout(() => setLeaving(false), 1000))
                .catch((err) => {
                  setLeaving(false);
                  onError(errorText(err));
                });
            }, LEAVE_MS);
          }}
        >
          <IconTrash />
        </IconButton>
      </span>
    </li>
  );
}

export function Shelf() {
  const [items, setItems] = useState<ShelfItem[] | null>(null);
  // The list never arrived: offer to load it again.
  const [failed, setFailed] = useState(false);
  const [over, setOver] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const errTimer = useRef(0);
  const listRef = useRef<HTMLUListElement>(null);
  const tops = useRef<Map<string, number>>(new Map());
  // Set while one of the shelf's own items is dragged out. That drag starts
  // over the shelf, which must not offer to keep what it already holds.
  const ownDrag = useRef(false);
  const setOwnDrag = useCallback((dragging: boolean) => {
    ownDrag.current = dragging;
  }, []);

  // Items that moved (one left, or new ones arrived on top) slide from
  // their old place. Runs before paint, so nothing jumps first.
  useLayoutEffect(() => {
    const next = measureTops(listRef.current);
    const reduced = lessMotion();
    const list = listRef.current;
    const shifts = list && !reduced ? flipShifts(tops.current, next) : [];
    if (list && shifts.length > 0) {
      const byId = new Map((Array.from(list.children) as HTMLElement[]).map((el) => [el.dataset.id, el]));
      for (const [id, dy] of shifts) {
        const el = byId.get(id);
        if (el && typeof el.animate === "function") {
          // The individual `translate` property, like the CSS keyframes.
          el.animate([{ translate: `0 ${dy}px` }, { translate: "0 0" }], { duration: SLIDE_MS, easing: EASE_OUT });
        }
      }
    }
    tops.current = next;
  }, [items]);

  const flashError = useCallback((msg: string) => {
    setError(msg);
    window.clearTimeout(errTimer.current);
    errTimer.current = window.setTimeout(() => setError(null), 4000);
  }, []);

  const reload = useCallback(() => {
    clipboard
      .shelfList()
      .then(setItems)
      .catch((e) => {
        setFailed(true);
        flashError(errorText(e));
      });
  }, [flashError]);

  useEffect(() => {
    reload();
    return on(EV_SHELF_CHANGED, reload);
  }, [reload]);

  // Opening the shelf again focuses its window: retry a failed first load.
  const missing = failed && items === null;
  useEffect(() => {
    if (!missing) return;
    window.addEventListener("focus", reload);
    return () => window.removeEventListener("focus", reload);
  }, [missing, reload]);

  // Any drag but the shelf's own is welcome: the window has no Tauri drop
  // handler (it refused everything but files with paths), so the page takes
  // the drop itself. Files go to the app with their paths; links and text
  // are kept as text.
  const onDragOver = (e: DragEvent) => {
    if (ownDrag.current) return;
    e.preventDefault();
    if (e.dataTransfer) e.dataTransfer.dropEffect = "copy";
    setOver(true);
  };
  const onDragLeave = (e: DragEvent) => {
    if (e.currentTarget.contains(e.relatedTarget as Node | null)) return;
    // Out of the window. An OS drag of the shelf's own file tells the page
    // nothing more, so as far as the shelf can tell that drag ends here.
    ownDrag.current = false;
    setOver(false);
  };
  const onDrop = (e: DragEvent) => {
    e.preventDefault();
    setOver(false);
    const own = ownDrag.current;
    ownDrag.current = false;
    // Its own item is already here; keeping it again only moves it to the top.
    if (own) return;
    const dt = e.dataTransfer;
    const plan = dt ? dropPlan(dt) : null;
    if (!plan) return;
    if (plan.kind === "text") {
      clipboard.shelfAddText(plan.text).catch((err) => flashError(errorText(err)));
    } else if (!postFiles(dt.files)) {
      flashError("No se pudieron recibir esos archivos. Probá con Ctrl+V.");
    }
  };

  const paste = useCallback(() => {
    clipInternal.shelfPaste().catch((e) => flashError(errorText(e)));
  }, [flashError]);

  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      const target = e.target as HTMLElement | null;
      if (target?.closest("input, textarea")) return;
      if ((e.ctrlKey || e.metaKey) && e.key.toLowerCase() === "v") {
        e.preventDefault();
        paste();
      } else if (e.key === "Escape") {
        void appApi.hideWindow();
      }
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [paste]);

  const count = items?.length ?? 0;

  return (
    <div className={`sh ${over ? "is-over" : ""}`} onDragEnter={onDragOver} onDragOver={onDragOver} onDragLeave={onDragLeave} onDrop={onDrop}>
      <header className="sh-head" data-tauri-drag-region>
        <span className="sh-title" data-tauri-drag-region>
          <IconShelf />
          Estante
          {count > 0 && <span className="sh-count">{count}</span>}
        </span>
        <IconButton size="s" label="Pegar del portapapeles (Ctrl+V)" onClick={paste}>
          <IconPaste />
        </IconButton>
        <IconButton size="s" label="Cerrar (Esc)" onClick={() => void appApi.hideWindow()}>
          <IconClose />
        </IconButton>
      </header>

      {missing ? (
        <div className="sh-empty">
          <strong>No se pudo cargar. Probá de nuevo.</strong>
          <Button size="s" variant="secondary" onClick={reload}>
            Reintentar
          </Button>
        </div>
      ) : items && count === 0 ? (
        <div className="sh-empty">
          <span className="sh-drop">
            <IconShelf />
          </span>
          <strong>Soltá lo que quieras acá</strong>
          <span>Archivos, imágenes, links o texto, vengan de donde vengan. Quedan a mano para arrastrarlos después a otra app. También podés pegar con Ctrl+V.</span>
        </div>
      ) : (
        <ul className="sh-list" ref={listRef}>
          {items?.map((it) => (
            <Item key={it.id} item={it} onError={flashError} onOwnDrag={setOwnDrag} />
          ))}
        </ul>
      )}

      <footer className="sh-foot">
        {error ? (
          <span className="sh-error" role="alert" title={error}>
            {error}
          </span>
        ) : (
          <span className="sh-hint">{count > 0 ? "Arrastrá un elemento para soltarlo en otra app" : " "}</span>
        )}
        {count > 0 && <ConfirmButton label="Vaciar" confirmLabel="¿Vaciar?" onConfirm={() => clipboard.shelfClear().catch((e) => flashError(errorText(e)))} />}
      </footer>
      {/* Always mounted so it can fade out as well as in. */}
      <div className="sh-overlay" aria-hidden={!over}>
        Soltá para guardar en el estante
      </div>
    </div>
  );
}
