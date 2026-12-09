// Compose the frozen image + annotations of the selection into RGBA pixels
// at the image's native resolution (what gets copied, saved or printed).

import { intersectRect, toImagePx, type Rect } from "./geometry";
import { drawAnn, stepNumbers, type Ann } from "./shapes";

export interface Flattened {
  data: Uint8Array;
  w: number;
  h: number;
}

export function flatten(img: HTMLImageElement, anns: Ann[], sel: Rect, frame: Rect, scale: number): Flattened | null {
  const clip = intersectRect(sel, frame);
  if (!clip) return null;
  const px = toImagePx(clip, frame, scale);
  if (px.w < 1 || px.h < 1) return null;
  const c = document.createElement("canvas");
  c.width = px.w;
  c.height = px.h;
  const g = c.getContext("2d", { willReadFrequently: true });
  if (!g) return null;
  g.drawImage(img, px.x, px.y, px.w, px.h, 0, 0, px.w, px.h);
  // CSS px of the overlay → output px.
  g.setTransform(scale, 0, 0, scale, -frame.x * scale - px.x, -frame.y * scale - px.y);
  const src = { img, frame, scale };
  const nums = stepNumbers(anns);
  for (const a of anns) drawAnn(g, a, src, nums.get(a.id));
  const d = g.getImageData(0, 0, px.w, px.h).data;
  return { data: new Uint8Array(d.buffer, d.byteOffset, d.byteLength), w: px.w, h: px.h };
}
