// Answers "¿qué atajo? ¿dónde está?" inside a section: a chip with what a
// shortcut does and the user's real keys (it leads to Atajos to change it),
// and a link that opens the section where something is turned on.

import type { ReactNode } from "react";

import { accelKeys } from "../shared/hotkeyFormat";
import { Keycaps } from "../shared/ui";
import { goToSection } from "./nav";
import type { SectionId } from "./sections";

export function ShortcutChip({ label, accel }: { label: string; accel: string }) {
  const keys = accelKeys(accel).join(" + ") || "sin atajo";
  return (
    <button type="button" className="shortcut-chip" aria-label={`${label}: ${keys}. Cambialo en Atajos`} title="Cambialo en Atajos" onClick={() => goToSection("hotkeys")}>
      <span>{label}</span>
      <Keycaps accel={accel} size="s" />
    </button>
  );
}

export function SectionLink({ to, children }: { to: SectionId; children: ReactNode }) {
  return (
    <button type="button" className="section-link" onClick={() => goToSection(to)}>
      {children}
    </button>
  );
}
