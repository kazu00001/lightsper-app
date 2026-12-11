import { useEffect, useState } from "react";
import { hotkeys, settingsApi } from "../../shared/api";
import type { HotkeyAction, Settings } from "../../shared/types";
import { Field, Group, Toggle } from "../../shared/ui";
import { HotkeyField } from "../HotkeyField";
import { Notice, SectionHeader, isBusy, useAppStatus } from "../parts";
import { SectionLink } from "../ShortcutChip";
import { useSectionSave } from "../useSectionSave";

export const HOTKEY_ROWS: { action: HotkeyAction; label: string; hint: string }[] = [
  { action: "dictation", label: "Dictado", hint: "Una vez para empezar, otra para terminar." },
  { action: "capture", label: "Captura de imagen", hint: "Congela la pantalla para elegir un área." },
  { action: "record", label: "Grabación de pantalla", hint: "Empieza la grabación; pulsalo de nuevo para terminar." },
  { action: "clipboard", label: "Portapapeles", hint: "Abre el panel con tu historial." },
];

/** The dictation row with "Mantener apretado para hablar" on. */
const HOLD_HINT = "Una vez para empezar y otra para terminar, o mantenelo apretado mientras hablás. Doble Escape descarta.";

/** Default accelerators, read once (for the "restore" buttons). */
export function useDefaultHotkeys(): Settings["hotkeys"] | null {
  const [d, setD] = useState<Settings["hotkeys"] | null>(null);
  useEffect(() => {
    void settingsApi.defaults().then((s) => setD(s.hotkeys)).catch(() => {});
  }, []);
  return d;
}

/** Whether the hotkeys are paused from the tray; re-read when the window regains focus. */
function useHotkeysPaused(): boolean {
  const [paused, setPaused] = useState(false);
  useEffect(() => {
    let alive = true;
    const read = () =>
      void hotkeys
        .status()
        .then((s) => alive && setPaused(!!s.paused))
        .catch(() => {});
    read();
    window.addEventListener("focus", read);
    return () => {
      alive = false;
      window.removeEventListener("focus", read);
    };
  }, []);
  return paused;
}

export function HotkeysSection() {
  const sv = useSectionSave();
  const hk = sv.settings.hotkeys;
  const status = useAppStatus();
  const locked = isBusy(status);
  const defaults = useDefaultHotkeys();
  const paused = useHotkeysPaused();

  return (
    <>
      <SectionHeader id="hotkeys" save={sv} />
      {locked && <Notice tone="warn">Terminá la grabación para cambiar los atajos.</Notice>}
      {paused && !locked && <Notice tone="info">Los atajos están en pausa. Reanudalos desde el menú de la bandeja.</Notice>}

      <Group title="Tus atajos">
        {HOTKEY_ROWS.map((r) => (
          <Field key={r.action} label={r.label} hint={r.action === "dictation" && sv.settings.transcription.holdToTalk ? HOLD_HINT : r.hint}>
            <HotkeyField action={r.action} label={r.label} value={hk[r.action]} defaultAccel={defaults?.[r.action]} locked={locked} track={sv.track} />
          </Field>
        ))}
        <Field
          label="Grabación hacia atrás"
          hint={
            <>
              Guarda lo que acaba de pasar. Se activa en <SectionLink to="capture">Capturas y video</SectionLink>.
            </>
          }
        >
          <HotkeyField action="replay" label="Grabación hacia atrás" value={hk.replay} defaultAccel={defaults?.replay} locked={locked} track={sv.track} />
        </Field>
        {sv.settings.transcription.dictateAndSend && (
          <Field label="Dictar y enviar" hint="Como el dictado, y al pegar aprieta Enter. Se activa en Funciones opcionales.">
            <HotkeyField action="dictateSend" label="Dictar y enviar" value={hk.dictateSend} defaultAccel={defaults?.dictateSend} locked={locked} track={sv.track} />
          </Field>
        )}
        {sv.settings.transcription.voiceEdit && (
          <Field
            label="Editar con la voz"
            hint={
              <>
                Reemplaza el texto seleccionado según lo que le dictes. Se activa en <SectionLink to="extras">Funciones opcionales</SectionLink>.
              </>
            }
          >
            <HotkeyField action="voiceEdit" label="Editar con la voz" value={hk.voiceEdit} defaultAccel={defaults?.voiceEdit} locked={locked} track={sv.track} />
          </Field>
        )}
      </Group>

      <Group title="Tecla Imprimir Pantalla">
        <Field
          label="Impr Pant para Lightsper"
          hint="La tecla Imprimir Pantalla abre la captura de Lightsper. La captura de Windows sigue disponible con Win + Shift + S."
        >
          <Toggle
            label="Impr Pant para Lightsper"
            checked={hk.printScreenTakeover}
            disabled={locked}
            onChange={(on) => void sv.track(hotkeys.setPrintScreen(on))}
          />
        </Field>
      </Group>

      <Notice tone="info">
        Hacé clic en un campo y presioná la combinación. Mientras editás, Lightsper suelta sus atajos para que puedas escribirlos. Cada atajo
        tiene que ser distinto, y Escape queda reservado para salir.
      </Notice>
    </>
  );
}
