// "Acerca de" (S10): version and build date, repository, license, and the
// notices for the main third-party components Lightsper is built on.

import { ExternalLink } from "lucide-react";
import { useEffect, useState } from "react";
import { app, type AppInfo } from "../../shared/api";
import { Button, Field, Group } from "../../shared/ui";
import { openExternal } from "../parts";

export const REPO_URL = "https://github.com/kazu00001/lightsper";

/** What ships with or is downloaded by Lightsper, with its license. Checked against package.json, Cargo.toml and the engine code. */
const NOTICES: { name: string; what: string; license: string }[] = [
  { name: "Tauri", what: "Marco de la aplicación de escritorio", license: "MIT / Apache-2.0" },
  { name: "React", what: "Interfaz de las ventanas", license: "MIT" },
  { name: "Lucide", what: "Íconos", license: "ISC" },
  { name: "whisper.cpp", what: "Motor de transcripción local, se descarga al elegirlo", license: "MIT" },
  { name: "FFmpeg", what: "Grabación y conversión de video, se descarga aparte (compilación de Gyan)", license: "GPL v3" },
  { name: "Big Shoulders Display", what: "Tipografía de títulos", license: "SIL OFL 1.1" },
  { name: "Schibsted Grotesk", what: "Tipografía de la interfaz", license: "SIL OFL 1.1" },
];

export function AboutGroup() {
  const [info, setInfo] = useState<AppInfo | null>(null);
  useEffect(() => {
    let live = true;
    void app
      .info()
      .then((i) => live && setInfo(i))
      .catch(() => {});
    return () => {
      live = false;
    };
  }, []);

  const version = info ? `${info.version}${info.buildDate ? ` · compilada el ${info.buildDate}` : ""}` : "…";
  return (
    <>
      <Group title="Acerca de">
        <Field label="Lightsper" hint={`Versión ${version}`}>
          <Button size="s" icon={<ExternalLink size={14} />} onClick={() => void openExternal(REPO_URL).catch(() => {})}>
            Ver el repositorio
          </Button>
        </Field>
        <Field label="Licencia" hint="© 2026 kazu00001. Podés usar, copiar y modificar Lightsper libremente.">
          <span>MIT</span>
        </Field>
      </Group>
      <Group title="Componentes de terceros">
        {NOTICES.map((n) => (
          <Field key={n.name} label={n.name} hint={n.what}>
            <span>{n.license}</span>
          </Field>
        ))}
      </Group>
    </>
  );
}
