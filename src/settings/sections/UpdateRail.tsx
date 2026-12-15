// Actualizaciones: while a version installs, one rail of light runs from
// the current version to the new one. The download fills most of it (it is
// the long part); verifying and installing take the last stretch.

import { Check } from "lucide-react";
import type { UpdateState } from "../../shared/types";

const STAGES = [
  { phase: "downloading", label: "Descargar" },
  { phase: "verifying", label: "Verificar" },
  { phase: "installing", label: "Instalar" },
] as const;

/** How far along the rail (0-1) the light is for a state. */
export function railValue(st: UpdateState): number {
  switch (st.phase) {
    case "downloading":
      return 0.04 + (st.progress ?? 0) * 0.66;
    case "verifying":
      return 0.82;
    case "installing":
      return 0.94;
    default:
      return 0;
  }
}

function nowText(st: UpdateState): string {
  if (st.phase === "downloading") return st.progress !== null ? `Descargando · ${Math.round(st.progress * 100)} %` : "Descargando";
  if (st.phase === "verifying") return "Verificando la firma";
  return "Instalando · Lightsper se reinicia sola";
}

export function UpdateRail({ st }: { st: UpdateState }) {
  const at = STAGES.findIndex((s) => s.phase === st.phase);
  const value = railValue(st);
  return (
    <div className="upd-rail" data-phase={st.phase}>
      <div className="upd-rail__ends">
        <span className="upd-rail__from">v{st.currentVersion}</span>
        <span className="upd-rail__now" aria-live="polite">
          {nowText(st)}
        </span>
        <span className="upd-rail__to">v{st.version}</span>
      </div>
      <div
        className="upd-rail__track"
        role="progressbar"
        aria-label="Instalación de la actualización"
        aria-valuemin={0}
        aria-valuemax={100}
        aria-valuenow={Math.round(value * 100)}
      >
        {/* One object: the head is the light's own end (::after), so the two
            can never drift apart, and growing keeps that end round. */}
        <span className="upd-rail__fill" style={{ width: `${Number((value * 100).toFixed(2))}%` }} />
      </div>
      <ol className="upd-rail__stages">
        {STAGES.map((s, i) => (
          <li key={s.phase} className={`upd-rail__stage ${i < at ? "is-done" : i === at ? "is-current" : ""}`.trim()}>
            {i < at && <Check size={11} aria-hidden />}
            {s.label}
          </li>
        ))}
      </ol>
    </div>
  );
}
