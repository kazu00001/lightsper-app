// Links between sections ("Ir a Transcripción", "Cambiar el atajo"): a
// section asks for another one and the settings window switches to it.

import type { SectionId } from "./sections";

const EVENT = "ct:settings-go";

export function goToSection(id: SectionId): void {
  window.dispatchEvent(new CustomEvent<SectionId>(EVENT, { detail: id }));
}

/** Calls `fn` with every section asked for; returns the function that stops listening. */
export function onGoToSection(fn: (id: SectionId) => void): () => void {
  const handler = (e: Event) => fn((e as CustomEvent<SectionId>).detail);
  window.addEventListener(EVENT, handler);
  return () => window.removeEventListener(EVENT, handler);
}
