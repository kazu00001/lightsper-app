import { memo, useRef, useState, type DragEvent, type MouseEvent, type PointerEvent } from "react";
import { IconButton } from "../shared/ui";
import { cssColor, kindLabel, linkParts, metaLine, previewText } from "./display";
import { markLoaded, markLoading } from "./thumb";
import {
  IconCode,
  IconCopy,
  IconExternal,
  IconFile,
  IconFolder,
  IconImage,
  IconLink,
  IconPencil,
  IconPin,
  IconPlay,
  IconScissors,
  IconText,
  IconTrash,
  IconVideo,
} from "./icons";
import type { ClipRow } from "./types";

export type RowAction = "paste" | "copy" | "pin" | "delete" | "edit" | "trim" | "reveal" | "open" | "drag";

export const ROW_H = 56;

interface Props {
  item: ClipRow;
  index: number;
  /** Rows in the whole list; only a screenful of them is rendered. */
  total: number;
  selected: boolean;
  armed: boolean;
  /** Full text for HTML5 drag of long texts (prefetched on hover). */
  fullText: string | undefined;
  /** Clock for "hace 3 min" (changes when the panel opens). */
  now: number;
  onHover: (index: number, x: number, y: number) => void;
  onAction: (action: RowAction, item: ClipRow) => void;
  /** 1..9 when quick paste with numbers is on and Ctrl+N pastes this row. */
  quickKey?: number;
  /** True on every row while quick paste is on, so rows past the ninth keep
   *  an empty key slot and the right-hand column does not shift. */
  quickSlot?: boolean;
}

function Tile({ item }: { item: ClipRow }) {
  // A thumbnail that cannot be shown (its cached file is gone) falls back
  // to the kind's icon instead of an empty well.
  const [broken, setBroken] = useState(false);
  if (item.thumbUrl && !broken) {
    return (
      <span className="cb-tile cb-tile--thumb">
        <img
          ref={markLoading}
          src={item.thumbUrl}
          alt=""
          loading="lazy"
          decoding="async"
          draggable={false}
          onLoad={markLoaded}
          onError={() => setBroken(true)}
        />
        {item.kind === "video" && (
          <span className="cb-tile__badge">
            <IconPlay />
          </span>
        )}
        {item.kind === "file" && item.paths.length > 1 && <span className="cb-tile__count">{item.paths.length}</span>}
      </span>
    );
  }
  if (item.kind === "text" && item.textKind === "color") {
    const c = cssColor(item.text);
    if (c) return <span className="cb-tile cb-tile--swatch" style={{ background: c }} />;
  }
  const icon =
    item.kind === "link" ? (
      <IconLink />
    ) : item.kind === "image" ? (
      <IconImage />
    ) : item.kind === "video" ? (
      <IconVideo />
    ) : item.kind === "file" ? (
      <IconFile />
    ) : item.textKind === "code" ? (
      <IconCode />
    ) : (
      <IconText />
    );
  return (
    <span className={`cb-tile cb-tile--${item.kind}`}>
      {icon}
      {item.kind === "file" && item.paths.length > 1 && <span className="cb-tile__count">{item.paths.length}</span>}
    </span>
  );
}

function Preview({ item }: { item: ClipRow }) {
  if (item.kind === "link" && item.text) {
    const { host, rest } = linkParts(item.text);
    return (
      <span className="cb-row__text">
        <b>{host}</b>
        <span className="cb-dim">{rest}</span>
      </span>
    );
  }
  if (item.kind === "image" && !item.text) return <span className="cb-row__text">Imagen</span>;
  const text = previewText(item);
  const mono = item.kind === "text" && (item.textKind === "code" || item.textKind === "color");
  // Code copied from inside a block: start at the content, not the indent
  // (the row's title keeps the original text).
  const shown = mono ? (text.split("\n").find((l) => l.trim()) ?? text).trimStart() : text;
  return <span className={`cb-row__text ${mono ? "is-mono" : ""}`}>{shown || " "}</span>;
}

function stop(e: MouseEvent) {
  e.stopPropagation();
}

function RowImpl({ item, index, total, selected, armed, fullText, now, onHover, onAction, quickKey, quickSlot }: Props) {
  const down = useRef<{ x: number; y: number } | null>(null);
  const dragged = useRef(false);
  const isText = item.kind === "text" || item.kind === "link";
  const fileLike = item.kind === "image" || item.kind === "video" || item.kind === "file";

  const onPointerDown = (e: PointerEvent) => {
    dragged.current = false;
    down.current = e.button === 0 ? { x: e.clientX, y: e.clientY } : null;
  };
  const onPointerMove = (e: PointerEvent) => {
    if (!fileLike || !down.current || e.buttons !== 1) return;
    if (Math.hypot(e.clientX - down.current.x, e.clientY - down.current.y) > 6) {
      down.current = null;
      dragged.current = true;
      onAction("drag", item);
    }
  };
  const onDragStart = (e: DragEvent) => {
    const text = item.truncated ? fullText : (item.text ?? "");
    if (!isText || text === undefined) {
      e.preventDefault();
      return;
    }
    e.dataTransfer.effectAllowed = "copy";
    e.dataTransfer.setData("text/plain", text);
    if (item.kind === "link") e.dataTransfer.setData("text/uri-list", text.trim());
  };

  const meta = `${kindLabel(item)}${item.kind === "video" && item.transcript ? " · con voz" : ""} · ${metaLine(item, now)}`;
  const title = item.kind === "video" && item.transcript ? `${previewText(item)}\n\n“${item.transcript}”` : (item.text ?? "");

  return (
    <div
      role="option"
      id={`cb-row-${item.id}`}
      aria-selected={selected}
      aria-setsize={total}
      aria-posinset={index + 1}
      aria-keyshortcuts={quickKey ? `Control+${quickKey}` : undefined}
      className={`cb-row ${selected ? "is-selected" : ""} ${item.pinned ? "is-pinned" : ""}`}
      style={{ transform: `translateY(${index * ROW_H}px)` }}
      title={title.length > 1200 ? `${title.slice(0, 1200)}…` : title}
      draggable={isText}
      onDragStart={onDragStart}
      onPointerDown={onPointerDown}
      onPointerMove={onPointerMove}
      onMouseMove={(e) => !selected && onHover(index, e.clientX, e.clientY)}
      onClick={() => {
        if (dragged.current) return;
        onAction("paste", item);
      }}
    >
      {/* Keyed by the thumbnail so a new one gets a fresh load/fallback. */}
      <Tile key={item.thumbUrl ?? ""} item={item} />
      <span className="cb-row__body">
        <Preview item={item} />
        <span className="cb-row__meta">{meta}</span>
      </span>
      {item.pinned && !selected && (
        // role="img": a bare span's aria-label is not announced.
        <span className="cb-row__pin" role="img" aria-label="Fijado">
          <IconPin filled />
        </span>
      )}
      {selected && (
        <span
          className="cb-row__actions"
          onClick={stop}
          onPointerDown={(e) => e.stopPropagation()}
          // Keep focus in the search field so the keyboard keeps working.
          onMouseDown={(e) => e.preventDefault()}
        >
          <IconButton size="s" label="Copiar (Ctrl+C)" onClick={() => onAction("copy", item)}>
            <IconCopy />
          </IconButton>
          <IconButton size="s" label={item.pinned ? "Desfijar (Ctrl+P)" : "Fijar (Ctrl+P)"} active={item.pinned} onClick={() => onAction("pin", item)}>
            <IconPin filled={item.pinned} />
          </IconButton>
          {item.kind === "image" && (
            <IconButton size="s" label="Editar en el editor de capturas (Ctrl+E)" onClick={() => onAction("edit", item)}>
              <IconPencil />
            </IconButton>
          )}
          {item.kind === "video" && (
            <IconButton size="s" label="Recortar video (Ctrl+T)" onClick={() => onAction("trim", item)}>
              <IconScissors />
            </IconButton>
          )}
          {item.kind === "link" && (
            <IconButton size="s" label="Abrir enlace (Ctrl+O)" onClick={() => onAction("open", item)}>
              <IconExternal />
            </IconButton>
          )}
          {fileLike && (
            <IconButton size="s" label="Abrir ubicación (Ctrl+Mayús+O)" onClick={() => onAction("reveal", item)}>
              <IconFolder />
            </IconButton>
          )}
          {armed ? (
            // The confirm takes the trash key's slot, so the second click of a
            // double-click on the trash lands here. Only a fresh click (detail 1)
            // or Enter/Space (detail 0) confirms the delete.
            <button
              type="button"
              className="cb-confirm"
              onClick={(e) => {
                if (e.detail > 1) return;
                onAction("delete", item);
              }}
            >
              ¿Eliminar?
            </button>
          ) : (
            <IconButton size="s" tone="danger" label="Eliminar (Supr)" onClick={() => onAction("delete", item)}>
              <IconTrash />
            </IconButton>
          )}
        </span>
      )}
      {/* Last, so the numbers stay in one column while hover moves the
          selection (the action keys open to their left). */}
      {(quickSlot || quickKey !== undefined) && (
        <span className="cb-row__key" aria-hidden>
          {quickKey !== undefined && <kbd>{quickKey}</kbd>}
        </span>
      )}
    </div>
  );
}

export const Row = memo(RowImpl);
