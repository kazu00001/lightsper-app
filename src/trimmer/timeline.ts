// Pure timeline math for the trimmer.

/** Shortest clip (s) — matches `MIN_SECS` in Rust. */
export const MIN_CLIP = 0.5;

export interface Range {
  start: number;
  end: number;
}

/** Move one handle to `t` seconds, keeping start < end - min inside [0, duration]. */
export function setHandle(r: Range, which: "start" | "end", t: number, duration: number, min = MIN_CLIP): Range {
  if (!Number.isFinite(t) || !(duration > 0)) return r;
  const m = Math.min(min, duration);
  if (which === "start") {
    return { start: Math.min(Math.max(t, 0), r.end - m), end: r.end };
  }
  return { start: r.start, end: Math.max(Math.min(t, duration), r.start + m) };
}

/** Pointer x (px) on a track of `width` px → seconds. */
export function xToTime(x: number, width: number, duration: number): number {
  if (!(width > 0)) return 0;
  return Math.min(Math.max(x / width, 0), 1) * duration;
}

/** 0:07.4 / 12:04.0 / 1:02:03.5 */
export function formatTime(secs: number): string {
  const tenths = Math.max(0, Math.round(secs * 10));
  const total = Math.floor(tenths / 10);
  const h = Math.floor(total / 3600);
  const m = Math.floor((total % 3600) / 60);
  const s = String(total % 60).padStart(2, "0");
  const t = tenths % 10;
  return h > 0 ? `${h}:${String(m).padStart(2, "0")}:${s}.${t}` : `${m}:${s}.${t}`;
}
