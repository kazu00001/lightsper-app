// Answers "¿dónde está?" inside a section: a link that opens the section
// where something is turned on.

import type { ReactNode } from "react";

import { goToSection } from "./nav";
import type { SectionId } from "./sections";

export function SectionLink({ to, children }: { to: SectionId; children: ReactNode }) {
  return (
    <button type="button" className="section-link" onClick={() => goToSection(to)}>
      {children}
    </button>
  );
}
