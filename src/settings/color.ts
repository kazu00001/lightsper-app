// HEX ⇄ HSV helpers for the color pickers (hue + brightness sliders, HEX field).

export function normalizeHex(input: string): string | null {
  let s = input.trim().toLowerCase();
  if (!s.startsWith("#")) s = `#${s}`;
  if (/^#[0-9a-f]{3}$/.test(s)) s = `#${s[1]}${s[1]}${s[2]}${s[2]}${s[3]}${s[3]}`;
  return /^#[0-9a-f]{6}$/.test(s) ? s : null;
}

export function hexToHsv(hex: string): { h: number; s: number; v: number } {
  const n = normalizeHex(hex) ?? "#000000";
  const r = parseInt(n.slice(1, 3), 16) / 255;
  const g = parseInt(n.slice(3, 5), 16) / 255;
  const b = parseInt(n.slice(5, 7), 16) / 255;
  const max = Math.max(r, g, b);
  const d = max - Math.min(r, g, b);
  let h = 0;
  if (d) {
    if (max === r) h = ((g - b) / d) % 6;
    else if (max === g) h = (b - r) / d + 2;
    else h = (r - g) / d + 4;
    h *= 60;
    if (h < 0) h += 360;
  }
  return { h, s: max ? d / max : 0, v: max };
}

export function hsvToHex(h: number, s: number, v: number): string {
  const c = v * s;
  const x = c * (1 - Math.abs(((h / 60) % 2) - 1));
  const m = v - c;
  const [r, g, b] =
    h < 60 ? [c, x, 0] : h < 120 ? [x, c, 0] : h < 180 ? [0, c, x] : h < 240 ? [0, x, c] : h < 300 ? [x, 0, c] : [c, 0, x];
  const to = (n: number) =>
    Math.round((n + m) * 255)
      .toString(16)
      .padStart(2, "0");
  return `#${to(r)}${to(g)}${to(b)}`;
}

/** Colour wheel: a point (dx, dy) from the centre of a wheel of radius r,
 *  screen axes (y down). Hue from the angle (0° to the right, clockwise),
 *  intensity from the distance: white at the centre, full colour on the rim. */
export function wheelToHs(dx: number, dy: number, r: number): { h: number; s: number } {
  const dist = Math.hypot(dx, dy);
  if (dist === 0 || r <= 0) return { h: 0, s: 0 };
  const h = Math.round(((Math.atan2(dy, dx) * 180) / Math.PI + 360) % 360);
  return { h, s: Math.round(Math.min(1, dist / r) * 100) / 100 };
}

/** Where a hue and intensity sit on the wheel, from its centre. */
export function hsToWheel(h: number, s: number, r: number): { x: number; y: number } {
  const a = (h * Math.PI) / 180;
  return { x: Math.cos(a) * s * r, y: Math.sin(a) * s * r };
}
