// Consumo: how much of the app stays loaded. Every feature works in every
// level; each card says what that level takes away before it is chosen.

import { useRef, type KeyboardEvent } from "react";
import type { PowerLevel } from "../../shared/types";
import { Group } from "../../shared/ui";
import { SectionHeader } from "../parts";
import { useSectionSave } from "../useSectionSave";

interface LevelInfo {
  value: PowerLevel;
  name: string;
  summary: string;
  /** What this level takes away; empty for Completo. */
  takes: string[];
  keeps: string;
}

const LEVELS: LevelInfo[] = [
  {
    value: "normal",
    name: "Completo",
    summary: "Todo cargado y animado.",
    takes: [],
    keeps: "No quita nada: cada ventana se abre al instante.",
  },
  {
    value: "light",
    name: "Liviano",
    summary: "Menos trabajo mientras no usás la app.",
    takes: [
      "Las animaciones y las luces en movimiento.",
      "El medidor de voz en vivo del indicador y de la barra de grabación.",
    ],
    keeps: "Además, las ventanas que cerrás liberan memoria a los 5 segundos en vez de 20; el dictado y la captura siguen listos al instante. Los colores, el diseño y todas las funciones no cambian.",
  },
  {
    value: "saver",
    name: "Ultra ahorro",
    summary: "La menor memoria posible.",
    takes: [
      "Todo lo de Liviano.",
      "Dejan de quedar cargados el portapapeles, los avisos y la barra de grabación: tardan un poco más en abrirse si no los usaste hace rato.",
    ],
    keeps: "El dictado y la captura siguen listos al instante.",
  },
];

const ORDER = LEVELS.map((l) => l.value);

export function PowerSection() {
  const sv = useSectionSave();
  const raw = sv.settings.appearance.power;
  const power: PowerLevel = raw === "light" || raw === "saver" ? raw : "normal";
  const buttons = useRef<(HTMLButtonElement | null)[]>([]);
  const choose = (value: PowerLevel) => {
    if (value !== power) sv.save({ appearance: { power: value } });
  };
  const onKey = (e: KeyboardEvent, i: number) => {
    const step = e.key === "ArrowDown" || e.key === "ArrowRight" ? 1 : e.key === "ArrowUp" || e.key === "ArrowLeft" ? -1 : 0;
    if (!step) return;
    e.preventDefault();
    const next = Math.min(ORDER.length - 1, Math.max(0, i + step));
    choose(ORDER[next]);
    buttons.current[next]?.focus();
  };

  return (
    <>
      <SectionHeader id="power" save={sv} />
      <Group title="Nivel de consumo">
        <p className="power-lead">Todas las funciones andan en los tres niveles. Lo que cambia es cuánto de la app queda listo en memoria.</p>
        <div className="power-list" role="radiogroup" aria-label="Nivel de consumo">
          {LEVELS.map((l, i) => {
            const on = l.value === power;
            return (
              <div key={l.value} className={`power-card${on ? " is-on" : ""}`}>
                <button
                  ref={(el) => {
                    buttons.current[i] = el;
                  }}
                  type="button"
                  role="radio"
                  aria-checked={on}
                  tabIndex={on ? 0 : -1}
                  className="power-card__pick"
                  onClick={() => choose(l.value)}
                  onKeyDown={(e) => onKey(e, i)}
                >
                  <strong>{l.name}</strong>
                  <span className="power-card__summary">{l.summary}</span>
                  {l.takes.length > 0 && (
                    <span className="power-card__detail">
                      <span className="power-card__label">Quita</span>
                      <ul>
                        {l.takes.map((t) => (
                          <li key={t}>{t}</li>
                        ))}
                      </ul>
                    </span>
                  )}
                  <span className="power-card__keeps">{l.keeps}</span>
                </button>
              </div>
            );
          })}
        </div>
      </Group>
    </>
  );
}
