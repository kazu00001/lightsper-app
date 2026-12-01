import { Check, CircleAlert, Download, RefreshCw, Sparkles } from "lucide-react";
import { useEffect, useState } from "react";
import { updates } from "../../shared/api";
import type { UpdateState } from "../../shared/types";
import { Button, Field, Group, Spinner, Toggle, formatWhen } from "../../shared/ui";
import { Notice, ProgressBar, SectionHeader, useEvent } from "../parts";
import { errorText, useSectionSave } from "../useSectionSave";

const STEPS: { phase: UpdateState["phase"]; label: string }[] = [
  { phase: "checking", label: "Buscando" },
  { phase: "available", label: "Nueva versión" },
  { phase: "downloading", label: "Descargando" },
  { phase: "verifying", label: "Verificando la firma" },
  { phase: "installing", label: "Instalando" },
];

export function useUpdateState(): UpdateState | null {
  const [s, setS] = useState<UpdateState | null>(null);
  useEffect(() => {
    void updates.state().then(setS).catch(() => {});
  }, []);
  useEvent<UpdateState>("update:state", setS);
  return s;
}

export function UpdatesSection() {
  const sv = useSectionSave();
  const st = useUpdateState();
  const [error, setError] = useState<string | null>(null);
  const [confirm, setConfirm] = useState(false);

  const check = () => {
    setError(null);
    updates.check().catch((e) => setError(errorText(e, "No se pudo buscar. Revisá tu conexión.")));
  };
  const install = () => {
    setError(null);
    setConfirm(false);
    updates.install().catch((e) => setError(errorText(e, "No se pudo instalar la actualización.")));
  };

  const phase = st?.phase ?? "idle";
  const stepIndex = STEPS.findIndex((s) => s.phase === phase);
  const working = phase === "checking" || phase === "downloading" || phase === "verifying" || phase === "installing";

  return (
    <>
      <SectionHeader id="updates" save={sv} />

      <Group title={st ? `Lightsper v${st.currentVersion}` : "Lightsper"}>
        <div className="update-card">
          <UpdateBody st={st} />
          {/* Only while installing: a quick check just says it is looking. */}
          {(phase === "downloading" || phase === "verifying" || phase === "installing") && (
            <ol className="stepper" aria-label="Pasos de la actualización">
              {STEPS.map((s, i) => (
                <li key={s.phase} className={i < stepIndex ? "is-done" : i === stepIndex ? "is-current" : ""}>
                  <span>{i < stepIndex ? <Check size={11} /> : i + 1}</span>
                  {s.label}
                </li>
              ))}
            </ol>
          )}
          {phase === "downloading" && <ProgressBar value={st?.progress ?? null} label="Descarga de la actualización" />}
          <div className="update-card__actions">
            {phase === "available" ? (
              confirm ? (
                <>
                  <Button variant="primary" icon={<Download size={16} />} onClick={install}>
                    Sí, actualizar y reiniciar
                  </Button>
                  <Button variant="ghost" onClick={() => setConfirm(false)}>
                    Ahora no
                  </Button>
                </>
              ) : (
                <Button variant="primary" icon={<Download size={16} />} onClick={() => setConfirm(true)}>
                  Actualizar y reiniciar
                </Button>
              )
            ) : (
              <Button icon={<RefreshCw size={16} />} loading={phase === "checking"} disabled={working || phase === "unconfigured"} onClick={check}>
                Buscar actualizaciones
              </Button>
            )}
            {st?.checkedAt && phase !== "checking" && <span className="muted small">Última búsqueda: {formatWhen(st.checkedAt)}</span>}
          </div>
          {confirm && (
            <p className="muted small">La app se cierra y vuelve a abrirse sola. No perdés la configuración ni el historial.</p>
          )}
        </div>
        {error && (
          <div className="group-pad-b">
            <Notice tone="error">{error}</Notice>
          </div>
        )}
      </Group>

      {st?.notes && (phase === "available" || phase === "downloading" || phase === "verifying" || phase === "installing") && (
        <Group title={`Novedades de la versión ${st.version ?? ""}`}>
          <div className="notes">{st.notes}</div>
        </Group>
      )}

      <Group title="Búsqueda automática">
        <Field label="Buscar al abrir la app y cada 5 minutos" hint="Te avisa cuando hay una versión nueva. Vos elegís cuándo instalarla.">
          <Toggle label="Buscar actualizaciones automáticamente" checked={sv.settings.updates.autoCheck} onChange={(autoCheck) => {
              sv.save({ updates: { autoCheck } });
              // Turning it on looks right away instead of in 5 minutes.
              if (autoCheck && !working && phase !== "unconfigured") check();
            }} />
        </Field>
      </Group>
    </>
  );
}

function UpdateBody({ st }: { st: UpdateState | null }) {
  if (!st)
    return (
      <p className="row-gap muted">
        <Spinner size={16} /> Leyendo el estado…
      </p>
    );
  switch (st.phase) {
    case "idle":
      return <p>Todavía no se buscaron actualizaciones en esta sesión.</p>;
    case "unconfigured":
      return <Notice tone="info">Las actualizaciones todavía no están configuradas en esta versión.</Notice>;
    case "checking":
      return (
        <p className="row-gap">
          <Spinner size={16} /> Buscando actualizaciones…
        </p>
      );
    case "upToDate":
      return (
        <p className="row-gap ok-text">
          <Check size={16} /> Estás al día.
        </p>
      );
    case "available":
      return (
        <p className="row-gap accent-text">
          <Sparkles size={16} /> Hay una versión nueva: v{st.version}
          {st.date ? ` · ${new Date(st.date).toLocaleDateString("es", { day: "numeric", month: "long" })}` : ""}
        </p>
      );
    case "downloading":
      return (
        <p className="row-gap">
          <Spinner size={16} /> Descargando v{st.version}… {st.progress !== null ? `${Math.round(st.progress * 100)} %` : ""} — podés seguir usando la app.
        </p>
      );
    case "verifying":
      return (
        <p className="row-gap">
          <Spinner size={16} /> Verificando la firma…
        </p>
      );
    case "installing":
      return (
        <p className="row-gap">
          <Spinner size={16} /> Instalando… Lightsper se va a reiniciar sola.
        </p>
      );
    case "error":
      return (
        <p className="row-gap danger-text">
          <CircleAlert size={16} /> {st.error ?? "No se pudo completar la actualización."} Probá de nuevo en un rato.
        </p>
      );
  }
}
