// Settings › Updates › Novedades: the three newest versions, the older ones
// behind one control, and the welcome card. "Ver" opens the card over
// Settings.

import { ChevronDown } from "lucide-react";
import { useState } from "react";
import { Button, Field, Group } from "../shared/ui";
import { RELEASES } from "./changelog";
import { WhatsNewOverlay } from "./WhatsNewOverlay";

const dateParts = new Intl.DateTimeFormat("es-AR", { day: "numeric", month: "short", year: "numeric" });

/** "2026-12-08" -> "8 dic 2026", read as a calendar day (no time zone). */
export function formatReleaseDate(iso: string): string {
  const [y, m, d] = iso.split("-").map(Number);
  const parts = dateParts.formatToParts(new Date(y, m - 1, d));
  const part = (t: string) => parts.find((p) => p.type === t)?.value ?? "";
  return `${part("day")} ${part("month").replace(".", "")} ${part("year")}`;
}

/** Versions shown before the "older versions" control. */
export const RECENT = 3;

export function WhatsNewList() {
  const [open, setOpen] = useState<string | null>(null);
  const [older, setOlder] = useState(false);
  const hidden = RELEASES.length - RECENT;
  // Field's label is not tied to its control, so every "Ver" names its card
  // itself, starting with the visible word, or a screen reader hears "Ver"
  // once per row.
  const row = (r: (typeof RELEASES)[number]) => (
    <Field key={r.version} label={`Versión ${r.version}`} hint={formatReleaseDate(r.date)}>
      <Button size="s" aria-label={`Ver novedades de la versión ${r.version}`} onClick={() => setOpen(r.version)}>
        Ver
      </Button>
    </Field>
  );

  return (
    <Group title="Novedades">
      {RELEASES.slice(0, RECENT).map((r) => row(r))}
      {older && (
        <div className="wn-older" id="wn-older">
          {RELEASES.slice(RECENT).map((r, i) => (
            <div key={r.version} className="wn-older__row" style={{ animationDelay: `${Math.min(i, 8) * 22}ms` }}>
              {row(r)}
            </div>
          ))}
        </div>
      )}
      {hidden > 0 && (
        <div className="wn-more">
          <button type="button" className="wn-more__btn" aria-expanded={older} aria-controls="wn-older" onClick={() => setOlder((v) => !v)}>
            {older ? "Mostrar menos" : `Ver ${hidden} versiones anteriores`}
            <ChevronDown size={14} aria-hidden className={older ? "is-up" : undefined} />
          </button>
        </div>
      )}
      <Field label="Bienvenida" hint="La presentación de Lightsper: lo que hace, sección por sección.">
        <Button size="s" aria-label="Ver la bienvenida" onClick={() => setOpen("welcome")}>
          Ver
        </Button>
      </Field>
      {open && <WhatsNewOverlay key={open} target={open} onClose={() => setOpen(null)} />}
    </Group>
  );
}
