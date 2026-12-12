// Paged history lists.

/** Merge a fetched page into the list. Rows can shift between pages when new
 *  items arrive, so a later page skips ids already shown. */
export function appendPage<T extends { id: string }>(prev: T[] | null, page: T[], offset: number): T[] {
  if (offset === 0 || !prev) return page;
  const seen = new Set(prev.map((t) => t.id));
  return [...prev, ...page.filter((t) => !seen.has(t.id))];
}

const WEEKDAYS = ["Domingo", "Lunes", "Martes", "Miércoles", "Jueves", "Viernes", "Sábado"];
const MONTHS = ["enero", "febrero", "marzo", "abril", "mayo", "junio", "julio", "agosto", "septiembre", "octubre", "noviembre", "diciembre"];
const startOfDay = (ts: number) => new Date(new Date(ts).toDateString()).getTime();

/** "Hoy", "Ayer", the weekday within the last week, else the date (with the
 *  year when it is not this year's). */
export function dayLabel(ts: number, now = Date.now()): string {
  const days = Math.round((startOfDay(now) - startOfDay(ts)) / 86_400_000);
  const d = new Date(ts);
  if (days <= 0) return "Hoy";
  if (days === 1) return "Ayer";
  if (days < 7) return WEEKDAYS[d.getDay()];
  const date = `${d.getDate()} de ${MONTHS[d.getMonth()]}`;
  return d.getFullYear() === new Date(now).getFullYear() ? date : `${date} de ${d.getFullYear()}`;
}

/** Consecutive items of the same day under one label, order kept. */
export function groupByDay<T extends { createdAt: number }>(items: T[], now = Date.now()): { label: string; items: T[] }[] {
  const out: { label: string; items: T[] }[] = [];
  for (const it of items) {
    const label = dayLabel(it.createdAt, now);
    const last = out[out.length - 1];
    if (last?.label === label) last.items.push(it);
    else out.push({ label, items: [it] });
  }
  return out;
}
