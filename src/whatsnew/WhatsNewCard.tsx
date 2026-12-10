// The "what's new" card: one feature at a time, with a drawing on top. Shown
// centered over Settings (see WhatsNewOverlay).

import { X } from "lucide-react";
import { useEffect, useRef, useState } from "react";
import { Button, IconButton } from "../shared/ui";
import { Art } from "./Art";
import type { Card } from "./changelog";
import "./whatsnew.css";

export function WhatsNewCard({ card, onClose }: { card: Card; onClose: () => void }) {
  const [index, setIndex] = useState(0);
  // Which way the last move went, for the slide direction.
  const [dir, setDir] = useState<1 | -1>(1);
  const actions = useRef<HTMLElement>(null);
  const self = useRef<HTMLElement>(null);
  const items = card.items;
  // Clamped: a shorter card can arrive before the reset below runs.
  const at = Math.min(index, items.length - 1);
  const last = at === items.length - 1;
  const item = items[at];

  const go = (next: number) => {
    if (next < 0 || next >= items.length || next === at) return;
    setDir(next > at ? 1 : -1);
    setIndex(next);
  };

  // A new card starts at its first item.
  useEffect(() => {
    setIndex(0);
    setDir(1);
  }, [card]);

  useEffect(() => {
    actions.current?.querySelector<HTMLButtonElement>(".wn-next")?.focus({ preventScroll: true });
  }, [card]);

  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      if (e.key === "Escape") onClose();
      else if (e.key === "ArrowRight") go(at + 1);
      else if (e.key === "ArrowLeft") go(at - 1);
      else if (e.key === "Tab") return keepFocusInside(e, self.current);
      else return;
      e.preventDefault();
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  });

  const label = card.kind === "welcome" ? "Bienvenida a Lightsper" : `Novedades de Lightsper ${card.version}`;

  return (
    <section ref={self} className="wn-card" role="dialog" aria-modal="true" aria-label={label}>
      <IconButton label="Cerrar" size="s" className="wn-close" onClick={onClose}>
        <X size={16} />
      </IconButton>

      <div className="wn-art" aria-hidden="true">
        <div key={at} className="wn-art__inner" data-dir={dir}>
          <Art id={item.art} />
        </div>
      </div>

      <div className="wn-meta">
        <span className="wn-label">{label}</span>
        {items.length > 1 && (
          <div className="wn-dots" role="group" aria-label="Novedades">
            {items.map((it, i) => (
              <button
                key={i}
                type="button"
                className="wn-dot"
                aria-label={`${i + 1} de ${items.length}: ${it.title}`}
                aria-current={i === at ? "step" : undefined}
                onClick={() => go(i)}
              />
            ))}
          </div>
        )}
      </div>

      <div key={at} className="wn-text" data-dir={dir} aria-live="polite">
        <h2 className="wn-title">{item.title}</h2>
        <p className="wn-body">{item.body}</p>
      </div>

      <footer ref={actions} className="wn-actions">
        <Button variant="ghost" onClick={onClose}>
          Ahora no
        </Button>
        <Button variant="primary" className="wn-next" onClick={() => (last ? onClose() : go(at + 1))}>
          {last ? "Listo" : "Siguiente"}
        </Button>
      </footer>
    </section>
  );
}

/** The card is modal: Tab and Shift+Tab cycle through its own buttons and
 *  never reach the Settings page behind it. */
function keepFocusInside(e: KeyboardEvent, card: HTMLElement | null) {
  if (!card) return;
  const stops = [...card.querySelectorAll<HTMLElement>("button:not(:disabled)")];
  if (!stops.length) return;
  const first = stops[0];
  const last = stops[stops.length - 1];
  const at = document.activeElement;
  const inside = !!at && card.contains(at);
  const wrap = e.shiftKey ? !inside || at === first : !inside || at === last;
  if (!wrap) return;
  e.preventDefault();
  (e.shiftKey ? last : first).focus({ preventScroll: true });
}
