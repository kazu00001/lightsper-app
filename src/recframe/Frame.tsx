// Recording frame: a border just OUTSIDE the recorded area (never in the
// video), grips to move/resize it while recording, and a drawing layer INSIDE
// the area (recorded). The window is click-through except while drawing or
// with the pointer on the border (Rust polls the cursor).

import { useEffect, useRef, useState, type PointerEvent as RPointerEvent } from "react";
import { recording } from "../shared/api";
import { on } from "../shared/rpc";
import type { Rect } from "../shared/types";
import { EVENT_FRAME, EVENT_PEN, recInternal, type FrameInfo, type PenEvent } from "../recbar/recApi";
import { Digits } from "../recbar/Digits";
import { addPoint, paint, startShape, undo, type Shape, type Tool } from "./draw";
import { dragRect, MIN_AREA, toCss, toPhysical, type Handle } from "./geometry";

const HANDLES: Exclude<Handle, "move">[] = ["n", "s", "e", "w", "ne", "nw", "se", "sw"];
/** CSS px the size readout needs above the area (20 px gap + its height). */
const SIZE_ROOM = 46;
const CORNERS = ["tl", "tr", "bl", "br"] as const;

interface Drag {
  handle: Handle;
  startX: number;
  startY: number;
  start: Rect;
}

export function Frame() {
  const [info, setInfo] = useState<FrameInfo | null>(null);
  const [local, setLocal] = useState<Rect | null>(null);
  const drag = useRef<Drag | null>(null);
  const canvas = useRef<HTMLCanvasElement>(null);
  const pen = useRef<{ tool: Tool; color: string }>({ tool: "pen", color: "#ff4d3d" });
  const shapes = useRef<Shape[]>([]);
  const drawing = useRef<Shape | null>(null);

  useEffect(() => {
    void recInternal
      .frameInfo()
      .then((i) => i && setInfo(i))
      .catch(() => {});
    const offFrame = on<FrameInfo | null>(EVENT_FRAME, (i) => {
      // Hiding the frame (the recording ended) unmounts a held grip, so its
      // pointerup never comes. Drop the drag, or the reused page shows the next
      // recording at the dragged area. Rust clears its dragging flag on hide.
      if (!i?.visible) drag.current = null;
      setInfo(i);
      if (!drag.current) setLocal(null);
    });
    const offPen = on<PenEvent>(EVENT_PEN, (p) => {
      pen.current = { tool: p.tool, color: p.color };
      if (p.action === "clear") shapes.current = [];
      if (p.action === "undo") shapes.current = undo(shapes.current);
      if (p.action) redraw();
    });
    return () => {
      offFrame();
      offPen();
    };
  }, []);

  const redraw = () => {
    const c = canvas.current;
    const ctx = c?.getContext("2d");
    if (!c || !ctx) return;
    ctx.clearRect(0, 0, c.width, c.height);
    const dpr = window.devicePixelRatio || 1;
    for (const shape of shapes.current) paint(ctx, shape, dpr);
    if (drawing.current) paint(ctx, drawing.current, dpr);
  };

  // Leaving draw mode wipes the drawings.
  useEffect(() => {
    if (info?.drawMode) return;
    shapes.current = [];
    drawing.current = null;
    redraw();
  }, [info?.drawMode]); // eslint-disable-line react-hooks/exhaustive-deps

  const area = info ? (local ?? toCss(info.rect, info.monitor, window.devicePixelRatio || info.scale)) : null;

  // Keep the canvas backing store in device pixels. The canvas unmounts while
  // the frame is hidden, so every show sizes the fresh one, even when the area
  // is the same as last time. A grip drag only changes the CSS size; the store
  // is sized once when the drag settles (no drawing happens while dragging).
  useEffect(() => {
    const c = canvas.current;
    if (!c || !area || local) return;
    const dpr = window.devicePixelRatio || 1;
    const w = Math.round(area.w * dpr);
    const h = Math.round(area.h * dpr);
    if (c.width !== w || c.height !== h) {
      c.width = w;
      c.height = h;
      redraw();
    }
  }, [area?.w, area?.h, info?.visible, local === null]); // eslint-disable-line react-hooks/exhaustive-deps

  if (!info || !info.visible || !area) return null;

  const px = window.devicePixelRatio || info.scale;

  const bounds: Rect = { x: 0, y: 0, w: info.monitor.w / px, h: info.monitor.h / px };
  const minCss = MIN_AREA / px;

  const onGripDown = (handle: Handle) => (e: RPointerEvent) => {
    if (info.drawMode) return;
    e.preventDefault();
    (e.currentTarget as HTMLElement).setPointerCapture(e.pointerId);
    drag.current = { handle, startX: e.clientX, startY: e.clientY, start: area };
    void recInternal.frameInteract(true).catch(() => {});
  };

  const onGripMove = (e: RPointerEvent) => {
    const d = drag.current;
    if (!d) return;
    setLocal(dragRect(d.start, d.handle, e.clientX - d.startX, e.clientY - d.startY, bounds, minCss));
  };

  const onGripUp = (e: RPointerEvent) => {
    const d = drag.current;
    if (!d) return;
    drag.current = null;
    const next = dragRect(d.start, d.handle, e.clientX - d.startX, e.clientY - d.startY, bounds, minCss);
    void recInternal.frameInteract(false).catch(() => {});
    void recording.moveArea(toPhysical(next, info.monitor, px)).catch(() => setLocal(null));
  };

  const grip = (h: Handle) => ({
    onPointerDown: onGripDown(h),
    onPointerMove: onGripMove,
    onPointerUp: onGripUp,
    onPointerCancel: onGripUp,
  });

  // ------------------------------------------------------------ drawing --
  const point = (e: RPointerEvent) => {
    const r = (e.currentTarget as HTMLElement).getBoundingClientRect();
    const dpr = window.devicePixelRatio || 1;
    return { x: (e.clientX - r.left) * dpr, y: (e.clientY - r.top) * dpr };
  };
  const onDrawDown = (e: RPointerEvent) => {
    if (!info.drawMode || e.button !== 0) return;
    (e.currentTarget as HTMLElement).setPointerCapture(e.pointerId);
    drawing.current = startShape(pen.current.tool, pen.current.color, point(e));
    redraw();
  };
  const onDrawMove = (e: RPointerEvent) => {
    if (!drawing.current) return;
    drawing.current = addPoint(drawing.current, point(e));
    redraw();
  };
  const onDrawUp = () => {
    if (!drawing.current) return;
    shapes.current = [...shapes.current, drawing.current];
    drawing.current = null;
    redraw();
  };

  const style = { left: area.x, top: area.y, width: area.w, height: area.h };

  return (
    <>
      {/* Turning a tool on or off changes the window region, which leaves
          WebView2 white until the page paints a new frame. A fresh layer over
          the whole window makes that frame cover everything, then fades. */}
      <div key={info.drawMode ? "draw" : "idle"} className="rf-flush" aria-hidden />
      <canvas
        ref={canvas}
        className={`rf-draw ${info.drawMode ? "is-on" : ""}`}
        style={style}
        onPointerDown={onDrawDown}
        onPointerMove={onDrawMove}
        onPointerUp={onDrawUp}
        onPointerCancel={onDrawUp}
      />
      {!info.fullScreen && (
        <div className={`rf-frame ${local ? "is-dragging" : ""} ${info.drawMode ? "is-drawing" : ""}`} style={style}>
          <div className="rf-border" />
          {CORNERS.map((c) => (
            <span key={c} className={`rf-corner rf-corner--${c}`} aria-hidden />
          ))}
          {/* A tab hanging from the top edge, inside the clickable band (Rust
              BAND_OUT). Gone while drawing: the grips do nothing then. */}
          {!info.drawMode && (
          <button type="button" className="rf-move" title="Mover el área" aria-label="Mover el área" {...grip("move")}>
            <svg viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="2" strokeLinecap="round" strokeLinejoin="round" aria-hidden>
              <path d="M12 3v18M3 12h18M12 3 9.5 5.5M12 3l2.5 2.5M12 21l-2.5-2.5M12 21l2.5-2.5M3 12l2.5-2.5M3 12l2.5 2.5M21 12l-2.5-2.5M21 12l-2.5 2.5" />
            </svg>
            Mover
            <span className="rf-move__size">{`${Math.round((local ?? area).w * px)} × ${Math.round((local ?? area).h * px)}`}</span>
          </button>
          )}
          {!info.drawMode && HANDLES.map((h) => <span key={h} className={`rf-grip rf-grip--${h}`} {...grip(h)} />)}
          {/* Above the area: the recording bar sits below it, where the frame
              leaves a hole. Below only at the top of the screen. */}
          {local && (
            <span className={`rf-size ${area.y < SIZE_ROOM ? "rf-size--below" : ""}`}>
              <Digits text={`${Math.round(local.w * px)} × ${Math.round(local.h * px)}`} />
            </span>
          )}
        </div>
      )}
    </>
  );
}
