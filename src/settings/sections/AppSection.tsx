import { Compass, Lock } from "lucide-react";
import { useEffect, useState } from "react";
import { app } from "../../shared/api";
import { Button, Field, Group, Logo, Select, Toggle } from "../../shared/ui";
import { Notice, SectionHeader } from "../parts";
import { useSectionSave } from "../useSectionSave";

export function AppSection() {
  const sv = useSectionSave();
  const s = sv.settings;
  const [info, setInfo] = useState<{ version: string; platform: string } | null>(null);
  const [autostart, setAutostart] = useState(s.app.autostart);
  useEffect(() => setAutostart(s.app.autostart), [s.app.autostart]);
  useEffect(() => {
    void app.info().then(setInfo).catch(() => {});
  }, []);

  const toggleAutostart = async (on: boolean) => {
    setAutostart(on); // optimistic; reverted if the OS refuses
    const ok = await sv.track(app.setAutostart(on));
    if (!ok) setAutostart(!on);
  };

  return (
    <>
      <SectionHeader id="app" save={sv} />

      <Group title="Arranque">
        <Field label="Iniciar con la computadora" hint="CaptionTool arranca oculta en la bandeja, lista para usar.">
          <Toggle label="Iniciar con la computadora" checked={autostart} onChange={(on) => void toggleAutostart(on)} />
        </Field>
      </Group>

      <Group title="Idioma">
        <Field label="Idioma de la guía de inicio" hint="La guía está en español e inglés. El resto de la app, por ahora, en español.">
          <Select
            label="Idioma"
            value={s.uiLanguage}
            onChange={(uiLanguage) => sv.save({ uiLanguage })}
            options={[
              { value: "es", label: "Español" },
              { value: "en", label: "English" },
            ]}
          />
        </Field>
        <Field label="Guía de inicio" hint="Volvé a recorrer la configuración guiada.">
          <Button icon={<Compass size={15} />} onClick={() => void app.openOnboarding().catch(() => {})}>
            Abrir la guía
          </Button>
        </Field>
      </Group>

      <Group title="Privacidad">
        <div className="group-pad">
          <Notice tone="info">
            <Lock size={13} className="inline-icon" /> Las capturas y los videos se procesan en tu PC. Si usás Groq, a la nube solo va el audio. No hace falta
            una cuenta de CaptionTool.
          </Notice>
        </div>
      </Group>

      <div className="about">
        <Logo size={36} />
        <div>
          <strong>CaptionTool</strong>
          <span className="muted small">{info ? `Versión ${info.version}` : " "}</span>
        </div>
      </div>
    </>
  );
}
