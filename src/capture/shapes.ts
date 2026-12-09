// Annotation model, hit-testing and Canvas 2D drawing. Coordinates are CSS px
// of the overlay; the same draw code renders the on-screen layer and the
// flattened output (through a canvas transform).

import { toImagePx, type Point, type Rect } from "./geometry";

export type ShapeKind = "rect" | "ellipse" | "triangle" | "rhombus" | "hexagon" | "star";
export type PolygonKind = "triangle" | "rhombus" | "hexagon" | "star";

export type Ann =
  | { id: string; kind: "pen" | "highlighter"; color: string; stroke: number; points: Point[] }
  | { id: string; kind: "line" | "arrow"; color: string; stroke: number; a: Point; b: Point }
  | { id: string; kind: ShapeKind; color: string; stroke: number; box: Rect }
  | { id: string; kind: "text"; color: string; size: number; at: Point; text: string; w: number; h: number }
  | { id: string; kind: "blur"; box: Rect }
  /** Numbered step (S7): a filled circle of radius `r` centered on `at`. Its
   *  number is its place among the steps (see stepNumbers), not stored. */
  | { id: string; kind: "step"; color: string; r: number; at: Point };

export const SHAPE_KINDS: ShapeKind[] = ["rect", "ellipse", "triangle", "rhombus", "hexagon", "star"];

export function isShape(kind: string): kind is ShapeKind {
  return (SHAPE_KINDS as string[]).includes(kind);
}

/** Polygon vertices fitted to `box` (every side of the box is touched). */
export function polygonPoints(kind: PolygonKind, box: Rect): Point[] {
  const { x, y, w, h } = box;
  const R = x + w;
  const B = y + h;
  switch (kind) {
    case "triangle":
      return [
        { x: x + w / 2, y },
        { x: R, y: B },
        { x, y: B },
      ];
    case "rhombus":
      return [
        { x: x + w / 2, y },
        { x: R, y: y + h / 2 },
        { x: x + w / 2, y: B },
        { x, y: y + h / 2 },
      ];
    case "hexagon":
      return [
        { x: x + w / 4, y },
        { x: x + (3 * w) / 4, y },
        { x: R, y: y + h / 2 },
        { x: x + (3 * w) / 4, y: B },
        { x: x + w / 4, y: B },
        { x, y: y + h / 2 },
      ];
    case "star": {
      const unit: Point[] = [];
      for (let i = 0; i < 10; i++) {
        const r = i % 2 === 0 ? 1 : 0.4;
        const t = -Math.PI / 2 + (i * Math.PI) / 5;
        unit.push({ x: Math.cos(t) * r, y: Math.sin(t) * r });
      }
      const minX = Math.min(...unit.map((p) => p.x));
      const maxX = Math.max(...unit.map((p) => p.x));
      const minY = Math.min(...unit.map((p) => p.y));
      const maxY = Math.max(...unit.map((p) => p.y));
      return unit.map((p) => ({ x: x + ((p.x - minX) / (maxX - minX)) * w, y: y + ((p.y - minY) / (maxY - minY)) * h }));
    }
  }
}

/** Arrow head triangle: [left, tip, right]. */
export function arrowHead(a: Point, b: Point, stroke: number): [Point, Point, Point] {
  const len = Math.max(10, stroke * 3.5);
  const ang = Math.atan2(b.y - a.y, b.x - a.x);
  const spread = (28 * Math.PI) / 180;
  const l = { x: b.x - len * Math.cos(ang - spread), y: b.y - len * Math.sin(ang - spread) };
  const r = { x: b.x - len * Math.cos(ang + spread), y: b.y - len * Math.sin(ang + spread) };
  return [l, { x: b.x, y: b.y }, r];
}

function distToSegment(p: Point, a: Point, b: Point): number {
  const dx = b.x - a.x;
  const dy = b.y - a.y;
  const l2 = dx * dx + dy * dy;
  const t = l2 === 0 ? 0 : Math.max(0, Math.min(1, ((p.x - a.x) * dx + (p.y - a.y) * dy) / l2));
  return Math.hypot(p.x - (a.x + t * dx), p.y - (a.y + t * dy));
}

function polyDist(p: Point, pts: Point[], closed: boolean): number {
  let d = Infinity;
  for (let i = 0; i < pts.length - 1; i++) d = Math.min(d, distToSegment(p, pts[i], pts[i + 1]));
  if (closed && pts.length > 2) d = Math.min(d, distToSegment(p, pts[pts.length - 1], pts[0]));
  if (pts.length === 1) d = Math.hypot(p.x - pts[0].x, p.y - pts[0].y);
  return d;
}

function inBox(p: Point, r: Rect): boolean {
  return p.x >= r.x && p.y >= r.y && p.x <= r.x + r.w && p.y <= r.y + r.h;
}

function rectPoints(r: Rect): Point[] {
  return [
    { x: r.x, y: r.y },
    { x: r.x + r.w, y: r.y },
    { x: r.x + r.w, y: r.y + r.h },
    { x: r.x, y: r.y + r.h },
  ];
}

/** Is `p` on the annotation (within `tol` px of its stroke)? */
export function hitAnn(ann: Ann, p: Point, tol: number): boolean {
  switch (ann.kind) {
    case "pen":
    case "highlighter":
      return polyDist(p, ann.points, false) <= tol + strokeWidth(ann) / 2;
    case "line":
    case "arrow":
      return distToSegment(p, ann.a, ann.b) <= tol + ann.stroke / 2;
    case "rect":
      return polyDist(p, rectPoints(ann.box), true) <= tol + ann.stroke / 2;
    case "ellipse": {
      const rx = ann.box.w / 2;
      const ry = ann.box.h / 2;
      if (rx < 1 || ry < 1) return inBox(p, ann.box);
      const nx = (p.x - (ann.box.x + rx)) / rx;
      const ny = (p.y - (ann.box.y + ry)) / ry;
      return Math.abs(Math.hypot(nx, ny) - 1) * Math.min(rx, ry) <= tol + ann.stroke / 2;
    }
    case "triangle":
    case "rhombus":
    case "hexagon":
    case "star":
      return polyDist(p, polygonPoints(ann.kind, ann.box), true) <= tol + ann.stroke / 2;
    case "text":
      return inBox(p, { x: ann.at.x - tol, y: ann.at.y - tol, w: ann.w + 2 * tol, h: ann.h + 2 * tol });
    case "blur":
      return inBox(p, ann.box);
    case "step":
      return Math.hypot(p.x - ann.at.x, p.y - ann.at.y) <= ann.r + tol;
  }
}

export function translateAnn(ann: Ann, dx: number, dy: number): Ann {
  const mv = (p: Point) => ({ x: p.x + dx, y: p.y + dy });
  switch (ann.kind) {
    case "pen":
    case "highlighter":
      return { ...ann, points: ann.points.map(mv) };
    case "line":
    case "arrow":
      return { ...ann, a: mv(ann.a), b: mv(ann.b) };
    case "text":
    case "step":
      return { ...ann, at: mv(ann.at) };
    default:
      return { ...ann, box: { ...ann.box, x: ann.box.x + dx, y: ann.box.y + dy } };
  }
}

export function annBounds(ann: Ann): Rect {
  const fromPts = (pts: Point[], pad: number): Rect => {
    const xs = pts.map((p) => p.x);
    const ys = pts.map((p) => p.y);
    const x = Math.min(...xs) - pad;
    const y = Math.min(...ys) - pad;
    return { x, y, w: Math.max(...xs) + pad - x, h: Math.max(...ys) + pad - y };
  };
  switch (ann.kind) {
    case "pen":
    case "highlighter":
      return fromPts(ann.points, strokeWidth(ann) / 2);
    case "line":
    case "arrow":
      return fromPts([ann.a, ann.b], ann.stroke * 2);
    case "text":
      return { x: ann.at.x, y: ann.at.y, w: ann.w, h: ann.h };
    case "step":
      return { x: ann.at.x - ann.r, y: ann.at.y - ann.r, w: ann.r * 2, h: ann.r * 2 };
    default:
      return ann.box;
  }
}

/** Highlighter strokes are wider than the chosen width. */
export function strokeWidth(ann: { kind: string; stroke: number }): number {
  return ann.kind === "highlighter" ? ann.stroke * 3 + 8 : ann.stroke;
}

export const TEXT_FONT = `600 {size}px "Onest Variable", "Segoe UI", sans-serif`;
const STEP_FONT = `700 {size}px "Onest Variable", "Segoe UI", sans-serif`;
export const textFont = (size: number) => TEXT_FONT.replace("{size}", String(size));
export const textSizeFor = (stroke: number) => Math.round(14 + stroke * 2.5);
export const TEXT_LINE = 1.25;

/** Step circle radius (CSS px) for a stroke width: 13, 16, 19, 25. */
export const stepRadiusFor = (stroke: number) => Math.round(10 + stroke * 1.5);

/** Number of every step, 1-based, in the order the steps were placed.
 *  Deleting one renumbers the rest. */
export function stepNumbers(anns: readonly Ann[]): Map<string, number> {
  const out = new Map<string, number>();
  for (const a of anns) if (a.kind === "step") out.set(a.id, out.size + 1);
  return out;
}

/** Dark digits on light fills (white, yellow, green), white on the rest. */
function stepInk(color: string): string {
  const m = /^#?([\da-f]{2})([\da-f]{2})([\da-f]{2})/i.exec(color);
  if (!m) return "#ffffff";
  const [r, g, b] = m.slice(1).map((h) => parseInt(h, 16) / 255);
  return 0.2126 * r + 0.7152 * g + 0.0722 * b > 0.6 ? "#1c1c1e" : "#ffffff";
}

// -------------------------------------------------------------- drawing ----

/** Where the frozen image is drawn, for blur sampling. */
export interface ImageSource {
  img: CanvasImageSource | null;
  frame: Rect;
  /** Image px per CSS px. */
  scale: number;
}

let scratch: HTMLCanvasElement | null = null;

function pixelate(ctx: CanvasRenderingContext2D, box: Rect, src: ImageSource) {
  if (!src.img || box.w < 1 || box.h < 1) return;
  const s = toImagePx(box, src.frame, src.scale);
  if (s.w < 1 || s.h < 1) return;
  const block = blurBlockSize(src.scale);
  const tw = Math.max(1, Math.round(s.w / block));
  const th = Math.max(1, Math.round(s.h / block));
  scratch ??= document.createElement("canvas");
  scratch.width = tw;
  scratch.height = th;
  const g = scratch.getContext("2d");
  if (!g) return;
  g.imageSmoothingEnabled = true;
  g.drawImage(src.img, s.x, s.y, s.w, s.h, 0, 0, tw, th);
  ctx.save();
  ctx.imageSmoothingEnabled = false;
  ctx.drawImage(scratch, 0, 0, tw, th, box.x, box.y, box.w, box.h);
  // Deterministic per-block brightness noise so the block averages cannot be
  // matched back to glyph shapes. Runs on every redraw: the color is set
  // (and parsed) only when the sign flips; the strength goes in globalAlpha.
  const bw = box.w / tw;
  const bh = box.h / th;
  const base = ctx.globalAlpha;
  let white: boolean | null = null;
  for (let iy = 0; iy < th; iy++) {
    for (let ix = 0; ix < tw; ix++) {
      const j = blockJitter(ix, iy);
      const up = j >= 0;
      if (up !== white) {
        white = up;
        ctx.fillStyle = up ? "#fff" : "#000";
      }
      ctx.globalAlpha = base * Math.abs(j) * 0.16;
      ctx.fillRect(box.x + ix * bw, box.y + iy * bh, bw + 0.5, bh + 0.5);
    }
  }
  ctx.restore();
}

/** Pixelation block (image px). Large enough that text is not recoverable. */
export function blurBlockSize(scale: number): number {
  return Math.max(16, Math.round(18 * scale));
}

/** Deterministic noise in [-1, 1] for block (ix, iy). */
export function blockJitter(ix: number, iy: number): number {
  let h = Math.imul(ix + 1, 374761393) ^ Math.imul(iy + 1, 668265263);
  h = Math.imul(h ^ (h >>> 13), 1274126177);
  h ^= h >>> 16;
  return ((h >>> 0) % 2001) / 1000 - 1;
}

function pathPoints(ctx: CanvasRenderingContext2D, pts: Point[], closed: boolean) {
  ctx.beginPath();
  pts.forEach((p, i) => (i === 0 ? ctx.moveTo(p.x, p.y) : ctx.lineTo(p.x, p.y)));
  if (closed) ctx.closePath();
}

function smoothPath(ctx: CanvasRenderingContext2D, pts: Point[]) {
  ctx.beginPath();
  if (pts.length === 1) {
    ctx.moveTo(pts[0].x, pts[0].y);
    ctx.lineTo(pts[0].x + 0.01, pts[0].y);
    return;
  }
  ctx.moveTo(pts[0].x, pts[0].y);
  for (let i = 1; i < pts.length - 1; i++) {
    const mx = (pts[i].x + pts[i + 1].x) / 2;
    const my = (pts[i].y + pts[i + 1].y) / 2;
    ctx.quadraticCurveTo(pts[i].x, pts[i].y, mx, my);
  }
  const last = pts[pts.length - 1];
  ctx.lineTo(last.x, last.y);
}

/** `num`: the number a step shows (see stepNumbers); other kinds ignore it. */
export function drawAnn(ctx: CanvasRenderingContext2D, ann: Ann, src: ImageSource, num = 1) {
  ctx.save();
  ctx.lineCap = "round";
  ctx.lineJoin = "round";
  switch (ann.kind) {
    case "blur":
      pixelate(ctx, ann.box, src);
      break;
    case "pen":
    case "highlighter":
      ctx.strokeStyle = ann.color;
      ctx.lineWidth = strokeWidth(ann);
      if (ann.kind === "highlighter") {
        ctx.globalAlpha = 0.38;
        ctx.lineCap = "square";
      }
      smoothPath(ctx, ann.points);
      ctx.stroke();
      break;
    case "line":
      ctx.strokeStyle = ann.color;
      ctx.lineWidth = ann.stroke;
      pathPoints(ctx, [ann.a, ann.b], false);
      ctx.stroke();
      break;
    case "arrow": {
      const [l, tip, r] = arrowHead(ann.a, ann.b, ann.stroke);
      const base = { x: (l.x + r.x) / 2, y: (l.y + r.y) / 2 };
      ctx.strokeStyle = ann.color;
      ctx.fillStyle = ann.color;
      ctx.lineWidth = ann.stroke;
      pathPoints(ctx, [ann.a, base], false);
      ctx.stroke();
      ctx.lineWidth = Math.max(1, ann.stroke / 2);
      pathPoints(ctx, [l, tip, r], true);
      ctx.fill();
      ctx.stroke();
      break;
    }
    case "rect":
      ctx.strokeStyle = ann.color;
      ctx.lineWidth = ann.stroke;
      ctx.lineJoin = "miter";
      ctx.strokeRect(ann.box.x, ann.box.y, ann.box.w, ann.box.h);
      break;
    case "ellipse":
      ctx.strokeStyle = ann.color;
      ctx.lineWidth = ann.stroke;
      ctx.beginPath();
      ctx.ellipse(ann.box.x + ann.box.w / 2, ann.box.y + ann.box.h / 2, ann.box.w / 2, ann.box.h / 2, 0, 0, Math.PI * 2);
      ctx.stroke();
      break;
    case "triangle":
    case "rhombus":
    case "hexagon":
    case "star":
      ctx.strokeStyle = ann.color;
      ctx.lineWidth = ann.stroke;
      pathPoints(ctx, polygonPoints(ann.kind, ann.box), true);
      ctx.stroke();
      break;
    case "text": {
      ctx.fillStyle = ann.color;
      ctx.font = textFont(ann.size);
      ctx.textBaseline = "top";
      const lh = ann.size * TEXT_LINE;
      ann.text.split("\n").forEach((line, i) => ctx.fillText(line, ann.at.x, ann.at.y + i * lh + (lh - ann.size) / 2));
      break;
    }
    case "step": {
      const { at, r } = ann;
      ctx.fillStyle = ann.color;
      ctx.beginPath();
      ctx.arc(at.x, at.y, r, 0, Math.PI * 2);
      ctx.fill();
      // A thin dark rim keeps light circles visible on light screenshots.
      ctx.strokeStyle = "rgba(0,0,0,0.35)";
      ctx.lineWidth = 1;
      ctx.stroke();
      const label = String(num);
      ctx.fillStyle = stepInk(ann.color);
      // One digit size for every number (9 and 10 match); only a label wider
      // than the circle's room shrinks, and just enough to fit.
      const base = Math.round(r * 1.15);
      ctx.font = STEP_FONT.replace("{size}", String(base));
      let m = ctx.measureText(label);
      const room = r * 1.5;
      if (m.width > room) {
        ctx.font = STEP_FONT.replace("{size}", String(Math.floor((base * room) / m.width)));
        m = ctx.measureText(label);
      }
      ctx.textAlign = "center";
      ctx.textBaseline = "alphabetic";
      // Center the digits' ink on the circle, not the font's em box.
      ctx.fillText(label, at.x, at.y + (m.actualBoundingBoxAscent - m.actualBoundingBoxDescent) / 2);
      break;
    }
  }
  ctx.restore();
}

/** Measure a text annotation's box (CSS px). */
export function measureText(ctx: CanvasRenderingContext2D, text: string, size: number): { w: number; h: number } {
  ctx.save();
  ctx.font = textFont(size);
  const lines = text.split("\n");
  const w = Math.max(...lines.map((l) => ctx.measureText(l).width), size / 2);
  ctx.restore();
  return { w: Math.ceil(w), h: Math.ceil(lines.length * size * TEXT_LINE) };
}
