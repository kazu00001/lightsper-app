// Recording frame: a border just OUTSIDE the recorded area (never in the
// video), grips to move/resize it while recording, and a drawing layer INSIDE
// the area (recorded). The window is click-through except while drawing or
// with the pointer on the border (Rust polls the cursor).

import { useEffect, useRef, useState, type PointerEvent as RPointerEvent } from "react";
import { recording } from "../shared/api";
import { on } from "../shared/rpc";
import type { Rect } from "../shared/types";
import { EVENT_FRAME, EVENT_PEN, recInternal, type FrameInfo } from "../recbar/recApi";
import { dragRect, MIN_AREA, toCss, toPhysical, type Handle } from "./geometry";

const HANDLES: Exclude<Handle, "move">[] = ["n", "s", "e", "w", "ne", "nw", "se", "sw"];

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
  const penColor = useRef<string>("currentColor");
  const drawing = useRef<{ x: number; y: number } | null>(null);

  useEffect(() => {
    void recInternal
      .frameInfo()
      .then((i) => i && setInfo(i))
      .catch(() => {});
    const offFrame = on<FrameInfo | null>(EVENT_FRAME, (i) => {
      setInfo(i);
      if (!drag.current) setLocal(null);
    });
    const offPen = on<{ color: string; clear: boolean }>(EVENT_PEN, (p) => {
      penColor.current = p.color;
      if (p.clear) clearCanvas();
    });
    return () => {
      offFrame();
      offPen();
    };
  }, []);

  const clearCanvas = () => {
    const c = canvas.current;
    c?.getContext("2d")?.clearRect(0, 0, c.width, c.height);
  };

  // Leaving draw mode wipes the drawings.
  useEffect(() => {
    if (!info?.drawMode) clearCanvas();
  }, [info?.drawMode]);

  const area = info ? (local ?? toCss(info.rect, info.monitor, window.devicePixelRatio || info.scale)) : null;

  // Keep the canvas backing store in device pixels.
  useEffect(() => {
    const c = canvas.current;
    if (!c || !area) return;
    const dpr = window.devicePixelRatio || 1;
    const w = Math.round(area.w * dpr);
    const h = Math.round(area.h * dpr);
    if (c.width !== w || c.height !== h) {
      c.width = w;
      c.height = h;
    }
  }, [area?.w, area?.h]); // eslint-disable-line react-hooks/exhaustive-deps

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
    if (!info.drawMode) return;
    (e.currentTarget as HTMLElement).setPointerCapture(e.pointerId);
    drawing.current = point(e);
  };
  const onDrawMove = (e: RPointerEvent) => {
    const from = drawing.current;
    const ctx = canvas.current?.getContext("2d");
    if (!from || !ctx) return;
    const to = point(e);
    const dpr = window.devicePixelRatio || 1;
    ctx.strokeStyle = penColor.current;
    ctx.lineWidth = 4 * dpr;
    ctx.lineCap = "round";
    ctx.lineJoin = "round";
    ctx.beginPath();
    ctx.moveTo(from.x, from.y);
    ctx.lineTo(to.x, to.y);
    ctx.stroke();
    drawing.current = to;
  };
  const onDrawUp = () => {
    drawing.current = null;
  };

  const style = { left: area.x, top: area.y, width: area.w, height: area.h };

  return (
    <>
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
        <div className={`rf-frame ${local ? "is-dragging" : ""}`} style={style}>
          <div className="rf-border" />
          <button type="button" className="rf-move" title="Mover el área" aria-label="Mover el área" {...grip("move")}>
            <span />
          </button>
          {HANDLES.map((h) => (
            <span key={h} className={`rf-grip rf-grip--${h}`} {...grip(h)} />
          ))}
          {local && (
            <span className="rf-size">
              {Math.round(local.w * px)} × {Math.round(local.h * px)}
            </span>
          )}
        </div>
      )}
    </>
  );
}
