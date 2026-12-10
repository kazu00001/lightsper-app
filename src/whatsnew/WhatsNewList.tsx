// Settings › Updates › Novedades: every version's card, newest first, and the
// welcome card. "Ver" opens the card over Settings.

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

export function WhatsNewList() {
  const [open, setOpen] = useState<string | null>(null);

  return (
    <Group title="Novedades">
      {RELEASES.map((r) => (
        <Field key={r.version} label={`Versión ${r.version}`} hint={formatReleaseDate(r.date)}>
          <Button size="s" onClick={() => setOpen(r.version)}>
            Ver
          </Button>
        </Field>
      ))}
      <Field label="Bienvenida" hint="La presentación de Lightsper: lo que hace, sección por sección.">
        <Button size="s" onClick={() => setOpen("welcome")}>
          Ver
        </Button>
      </Field>
      {open && <WhatsNewOverlay key={open} target={open} onClose={() => setOpen(null)} />}
    </Group>
  );
}
