import { Compass } from "lucide-react";
import { useEffect, useState } from "react";
import { app } from "../../shared/api";
import { Button, Field, Group, Toggle } from "../../shared/ui";
import { SectionHeader } from "../parts";
import { useSectionSave } from "../useSectionSave";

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
          <Button icon={<Compass size={16} />} onClick={() => void app.openOnboarding().catch(() => {})}>
            Abrir la guía
          </Button>
        </Field>
      </Group>

    </>
  );
}
