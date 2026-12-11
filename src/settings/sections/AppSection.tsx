import { Compass, Download, RotateCcw, Upload } from "lucide-react";
import { useEffect, useState } from "react";
import { app, settingsApi } from "../../shared/api";
import { orTell } from "../../shared/tell";
import { Button, ConfirmButton, Field, Group, Toggle } from "../../shared/ui";
import { Notice, SectionHeader } from "../parts";
import { errorText, useSectionSave } from "../useSectionSave";
import { AboutGroup } from "./About";
import { exportSettings, importSettings } from "./backup";

export function AppSection() {
  const sv = useSectionSave();
  const s = sv.settings;
  const [autostart, setAutostart] = useState(s.app.autostart);
  useEffect(() => setAutostart(s.app.autostart), [s.app.autostart]);

  const toggleAutostart = async (on: boolean) => {
    setAutostart(on); // optimistic; reverted if the OS refuses
    const ok = await sv.track(app.setAutostart(on));
    if (!ok) setAutostart(!on);
  };

  // Outcome of the last backup action, shown under the group.
  const [backup, setBackup] = useState<{ tone: "success" | "error"; text: string } | null>(null);
  const run = async (action: () => Promise<"done" | "cancelled">, ok: string, fail: string) => {
    try {
      if ((await action()) === "done") setBackup({ tone: "success", text: ok });
    } catch (e) {
      setBackup({ tone: "error", text: errorText(e, fail) });
    }
  };

  return (
    <>
      <SectionHeader id="app" save={sv} />

      <Group title="Arranque">
        <Field label="Iniciar con la computadora" hint="Lightsper arranca oculta en la bandeja, lista para usar.">
          <Toggle label="Iniciar con la computadora" checked={autostart} onChange={(on) => void toggleAutostart(on)} />
        </Field>
      </Group>

      <Group title="Guía de inicio">
        <Field label="Guía de inicio" hint="Volvé a recorrer la configuración guiada.">
          <Button icon={<Compass size={16} />} onClick={() => orTell(app.openOnboarding(), "No se pudo abrir la guía de inicio.")}>
            Abrir la guía
          </Button>
        </Field>
      </Group>

      <Group title="Copia de la configuración">
        <Field label="Exportar configuración" hint="Guarda tus ajustes en un archivo. No incluye tu clave de Groq ni tu historial.">
          <Button icon={<Download size={16} />} onClick={() => void run(exportSettings, "Configuración exportada.", "No se pudo exportar la configuración.")}>
            Exportar configuración…
          </Button>
        </Field>
        <Field label="Importar configuración" hint="Aplica los ajustes de un archivo exportado. Reemplaza los actuales.">
          <Button icon={<Upload size={16} />} onClick={() => void run(importSettings, "Configuración importada.", "No se pudo importar la configuración.")}>
            Importar configuración…
          </Button>
        </Field>
        <Field label="Restablecer configuración" hint="Vuelve a los valores de fábrica. Se conservan tu historial de dictados y tu clave de Groq.">
          <ConfirmButton
            size="m"
            icon={<RotateCcw size={16} />}
            label="Restablecer configuración"
            confirmLabel="¿Restablecer todo?"
            onConfirm={() => void run(() => settingsApi.reset().then(() => "done" as const), "Configuración restablecida.", "No se pudo restablecer la configuración.")}
          />
        </Field>
        {backup && <Notice tone={backup.tone}>{backup.text}</Notice>}
      </Group>

      <AboutGroup />
    </>
  );
}
