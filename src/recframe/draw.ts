// Annotation shapes drawn over a recording, and how to paint them.

export type Tool = "pen" | "highlighter" | "arrow" | "rect" | "ellipse";
export type Point = { x: number; y: number };
export type Shape = { tool: Tool; color: string; points: Point[] };

export const TOOLS: readonly Tool[] = ["pen", "highlighter", "arrow", "rect", "ellipse"];

/** Free-hand tools keep every point; the others only the drag's start and end. */
const freeHand = (tool: Tool) => tool === "pen" || tool === "highlighter";

export function startShape(tool: Tool, color: string, at: Point): Shape {
  return { tool, color, points: [at] };
}

export function addPoint(s: Shape, p: Point): Shape {
  if (freeHand(s.tool)) return { ...s, points: [...s.points, p] };
  return { ...s, points: [s.points[0], p] };
}

export function undo(shapes: Shape[]): Shape[] {
  return shapes.slice(0, -1);
}

/** The two outer corners of an arrow head of `size` at `to`. */
export function arrowHead(from: Point, to: Point, size: number): [Point, Point] {
  const angle = Math.atan2(to.y - from.y, to.x - from.x);
  const spread = Math.PI / 7;
  const corner = (a: number): Point => ({ x: to.x - size * Math.cos(a), y: to.y - size * Math.sin(a) });
  return [corner(angle - spread), corner(angle + spread)];
}

/** Paints one shape. `scale` is the device pixel ratio. */
export function paint(ctx: CanvasRenderingContext2D, s: Shape, scale: number): void {
  const pts = s.points;
  if (pts.length === 0) return;
  ctx.save();
  ctx.lineCap = "round";
  ctx.lineJoin = "round";
  ctx.strokeStyle = s.color;
  ctx.lineWidth = (s.tool === "highlighter" ? 18 : 4) * scale;
  if (s.tool === "highlighter") ctx.globalAlpha = 0.35;
  const [a, b = a] = [pts[0], pts[pts.length - 1]];
  ctx.beginPath();
  switch (s.tool) {
    case "pen":
    case "highlighter":
      ctx.moveTo(a.x, a.y);
      if (pts.length === 1) ctx.lineTo(a.x + 0.01, a.y);
      for (const p of pts.slice(1)) ctx.lineTo(p.x, p.y);
      break;
    case "arrow": {
      ctx.moveTo(a.x, a.y);
      ctx.lineTo(b.x, b.y);
      if (Math.hypot(b.x - a.x, b.y - a.y) > 4 * scale) {
        const [l, r] = arrowHead(a, b, 18 * scale);
        ctx.moveTo(l.x, l.y);
        ctx.lineTo(b.x, b.y);
        ctx.lineTo(r.x, r.y);
      }
      break;
    }
    case "rect":
      ctx.rect(Math.min(a.x, b.x), Math.min(a.y, b.y), Math.abs(b.x - a.x), Math.abs(b.y - a.y));
      break;
    case "ellipse":
      ctx.ellipse((a.x + b.x) / 2, (a.y + b.y) / 2, Math.abs(b.x - a.x) / 2, Math.abs(b.y - a.y) / 2, 0, 0, Math.PI * 2);
      break;
  }
  ctx.stroke();
  ctx.restore();
}
