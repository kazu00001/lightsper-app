import { ClipboardList, PanelTop, Trash2 } from "lucide-react";
import { useCallback, useEffect, useState } from "react";
import { app, clipboard, settingsApi } from "../../shared/api";
import type { DeepPartial, Settings } from "../../shared/types";
import { Button, ConfirmButton, Field, Group, Select, Slider, TextField, Toggle, formatBytes } from "../../shared/ui";
import { useFocusNeighbour } from "../focus";
import { ColorField, Notice, SectionHeader, themeHex, useEvent } from "../parts";
import { pruneWarning } from "../prune";
import { errorText, useSectionSave } from "../useSectionSave";

type CB = Settings["clipboard"];
type Limits = Partial<Pick<CB, "retention" | "maxItems">>;

// Neutral grays first; the tinted ones stay dark and cool. No browns or creams.
const PANEL_PALETTE = ["#191a1d", "#222226", "#0e1627", "#121e18", "#1d141f", "#f8f8f9", "#e4e6eb"];

export function ClipboardSection() {
  const sv = useSectionSave();
  const c = sv.settings.clipboard;
  const set = (p: DeepPartial<CB>) => {
    setError(null);
    return sv.save({ clipboard: p });
  };
  const [max, setMax] = useState(c.maxItems);
  const [stats, setStats] = useState<{ count: number; pinned: number; sizeBytes: number } | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [pending, setPending] = useState<{ patch: Limits; count: number } | null>(null);
  useEffect(() => setMax(c.maxItems), [c.maxItems]);

  // A lower limit deletes history at once: count it first and ask.
  const setLimits = async (patch: Limits) => {
    setPending(null);
    setError(null);
    // A pending capacity change that this replaces was never saved.
    if (patch.maxItems === undefined) setMax(c.maxItems);
    try {
      const count = await clipboard.pruneCount(patch.retention ?? c.retention, patch.maxItems ?? c.maxItems);
      if (count > 0) setPending({ patch, count });
      else set(patch);
    } catch (e) {
      setMax(c.maxItems);
      setError(errorText(e, "No se pudo revisar el historial. El cambio no se guardó."));
    }
  };
  const cancelLimits = () => {
    setPending(null);
    setMax(c.maxItems);
  };

  const loadStats = useCallback(() => void clipboard.stats().then(setStats).catch(() => {}), []);
  useEffect(loadStats, [loadStats]);
  useEvent("clipboard:changed", loadStats);

  const clearAll = async () => {
    try {
      setError(null);
      const n = await clipboard.clearAll();
      void app.toast(n === 1 ? "Se borró 1 elemento" : `Se borraron ${n} elementos`).catch(() => {});
      loadStats();
    } catch (e) {
      setError(errorText(e, "No se pudo vaciar el historial."));
    }
  };
  // A later success clears the notice of an earlier failure.
  const run = (fn: () => Promise<unknown>) => () =>
    void fn()
      .then(() => setError(null))
      .catch((e) => setError(errorText(e)));

  const [newApp, setNewApp] = useState("");
  const focusNext = useFocusNeighbour("[data-excluded]", c.excludedApps.length);
  const addApp = () => {
    const name = newApp.trim().toLowerCase();
    if (!name) return;
    if (!c.excludedApps.includes(name)) set({ excludedApps: [...c.excludedApps, name] });
    setNewApp("");
  };
  const restoreApps = () =>
    void settingsApi
      .defaults()
      .then((d) => set({ excludedApps: d.clipboard.excludedApps }))
      .catch((e) => setError(errorText(e)));

  return (
    <>
      <SectionHeader
        id="clipboard"
        save={sv}
        aside={
          <>
            <Button size="s" icon={<ClipboardList size={14} />} onClick={run(() => clipboard.togglePanel())}>
              Abrir el panel
            </Button>
          </>
        }
      />
      <p className="sec-intro">
        Guarda lo que copiás en cualquier app: textos, enlaces, imágenes y archivos. Todo queda en tu PC.
        {stats && (
          <span className="muted">
            {" "}
            Ahora: {stats.count} {stats.count === 1 ? "elemento" : "elementos"}, {stats.pinned} {stats.pinned === 1 ? "fijado" : "fijados"} · {formatBytes(stats.sizeBytes)}.
          </span>
        )}
      </p>
      {error && <Notice tone="error">{error}</Notice>}

      <Group title="Historial">
        <Field label="Modo incógnito" hint="Pausa el historial: no se guarda nada nuevo hasta que lo apagues.">
          <Toggle label="Modo incógnito" checked={c.incognito} onChange={(incognito) => set({ incognito })} />
        </Field>
        <Field label="Borrado automático" hint="Lo fijado nunca se borra.">
          <Select
            label="Borrado automático"
            value={c.retention}
            onChange={(retention) => void setLimits({ retention })}
            options={[
              { value: "never", label: "Nunca" },
              { value: "24h", label: "A las 24 horas" },
              { value: "48h", label: "A las 48 horas" },
              { value: "7d", label: "A los 7 días" },
              { value: "30d", label: "A los 30 días" },
            ]}
          />
        </Field>
        <Field label="Limpiar al reiniciar" hint="Al iniciar Lightsper queda solo lo fijado.">
          <Toggle label="Limpiar al reiniciar" checked={c.clearOnRestart} onChange={(clearOnRestart) => set({ clearOnRestart })} />
        </Field>
        <Field label="Capacidad máxima" hint="Cuántos elementos guarda como máximo, sin contar lo fijado.">
          <span className="slider-wide">
            <Slider
              label="Capacidad máxima"
              min={50}
              max={5000}
              step={50}
              value={max}
              format={(v) => `${v.toLocaleString("es")} elementos`}
              onChange={setMax}
              onCommit={(maxItems) => void setLimits({ maxItems })}
            />
          </span>
        </Field>
        {pending && (
          <Notice tone="warn">
            {pruneWarning(pending.count)}
            <span className="row-gap">
              <Button size="s" variant="danger" onClick={() => (set(pending.patch), setPending(null))}>
                Borrar y guardar
              </Button>
              <Button size="s" variant="ghost" onClick={cancelLimits}>
                Cancelar
              </Button>
            </span>
          </Notice>
        )}
        <Field label="Vaciar el historial" hint="Borra todo menos lo fijado. No se puede deshacer.">
          <ConfirmButton size="m" icon={<Trash2 size={16} />} label="Vaciar" confirmLabel="¿Vaciar el historial?" onConfirm={() => void clearAll()} />
        </Field>
      </Group>

      <Group title="Apps excluidas">
        <p className="group-text">
          Lo que copiás desde estas apps no se guarda en el historial. Se reconocen por el nombre del programa (por ejemplo{" "}
          <code>1password.exe</code>). Las extensiones del navegador copian desde el navegador, así que no se pueden distinguir de él.
        </p>
        {c.excludedApps.length === 0 && <p className="group-text">No hay apps excluidas.</p>}
        {c.excludedApps.map((name, i) => (
          <Field key={name} label={name}>
            <Button size="s" variant="ghost" data-excluded onClick={() => (focusNext(i), set({ excludedApps: c.excludedApps.filter((n) => n !== name) }))}>
              Quitar
            </Button>
          </Field>
        ))}
        <Field label="Agregar app" hint="Nombre del programa, como aparece en el Administrador de tareas.">
          <span className="row-gap">
            <TextField
              aria-label="Nombre del programa a excluir"
              placeholder="miapp.exe"
              value={newApp}
              onChange={(e) => setNewApp(e.target.value)}
              onKeyDown={(e) => e.key === "Enter" && addApp()}
            />
            <Button size="s" onClick={addApp} disabled={!newApp.trim()}>
              Agregar
            </Button>
          </span>
        </Field>
        <Field label="Restaurar la lista" hint="Vuelve a los gestores de contraseñas que vienen de fábrica.">
          <Button size="s" variant="ghost" onClick={restoreApps}>
            Restaurar
          </Button>
        </Field>
      </Group>

      <Group title="Panel">
        <Field stacked label="Color de fondo del panel" hint="Sin elegir, usa el color del tema.">
          <ColorField value={c.panelColor} original={themeHex("--surface", themeHex("--bg", "#141416"))} palette={PANEL_PALETTE} resetLabel="Usar el del tema" onCommit={(panelColor) => set({ panelColor })} />
        </Field>
        <Field label="Estante" hint="Dejá archivos y textos a mano para arrastrarlos después.">
          <Button icon={<PanelTop size={16} />} onClick={run(() => clipboard.shelfOpen())}>
            Abrir el estante
          </Button>
        </Field>
      </Group>

    </>
  );
}
