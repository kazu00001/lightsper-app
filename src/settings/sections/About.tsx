// "Acerca de" (S10): version and build date, repository and license.

import { ExternalLink } from "lucide-react";
import { useEffect, useState } from "react";
import { app, type AppInfo } from "../../shared/api";
import { orTell } from "../../shared/tell";
import { Button, Field, Group } from "../../shared/ui";
import { openExternal } from "../parts";

export const REPO_URL = "https://github.com/kazu00001/lightsper";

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
          <Button size="s" icon={<ExternalLink size={14} />} onClick={() => orTell(openExternal(REPO_URL), "No se pudo abrir el enlace.")}>
            Ver el repositorio
          </Button>
        </Field>
        <Field label="Licencia" hint="© 2026 kazu00001. Podés usar, copiar y modificar Lightsper libremente.">
          <span>MIT</span>
        </Field>
      </Group>
    </>
  );
}
