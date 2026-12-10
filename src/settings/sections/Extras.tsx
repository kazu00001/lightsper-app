// Settings › Funciones opcionales: every feature that is not part of the
// base app. All of them start turned off. A row shows up only once its
// feature is wired; the rest stay stored but out of sight until then.

import { useEffect, useState } from "react";

import { secrets } from "../../shared/api";
import { Field, Group, Select, Toggle } from "../../shared/ui";
import { SectionHeader } from "../parts";
import { useSectionSave } from "../useSectionSave";

const DELAYS = [3, 5, 10] as const;

/** The countdown choices, plus the stored one when it is not among them
 *  (Rust accepts 1 to 10), so the picker never shows a wrong delay. */
export function delayOptions(secs: number): { value: string; label: string }[] {
  const all = (DELAYS as readonly number[]).includes(secs) ? [...DELAYS] : [...DELAYS, secs].sort((a, b) => a - b);
  return all.map((n) => ({ value: String(n), label: `${n} ${n === 1 ? "segundo" : "segundos"}` }));
}

const AUTO_STOPS = [
  { value: "0", label: "No" },
  { value: "1.5", label: "1,5 segundos" },
  { value: "2", label: "2 segundos" },
  { value: "3", label: "3 segundos" },
  { value: "5", label: "5 segundos" },
] as const;

/** The "Cortar solo al dejar de hablar" choices; the value is the stored number of seconds. */
export function autoStopOptions(): { value: string; label: string }[] {
  return AUTO_STOPS.map((o) => ({ ...o }));
}

/** The choice that shows a stored number of seconds; anything that is not one of the five shows as "No". */
export function autoStopValue(secs: number): string {
  return AUTO_STOPS.find((o) => Number(o.value) === secs)?.value ?? "0";
}

const POLISH_STYLES = [
  { value: "clean", label: "Limpio" },
  { value: "message", label: "Mensaje" },
  { value: "mail", label: "Mail" },
] as const;

/** The "Estilo" choices of the AI polish. */
export function polishStyleOptions(): { value: string; label: string }[] {
  return POLISH_STYLES.map((o) => ({ ...o }));
}

/** The choice that shows a stored style; anything unknown shows as "Limpio", which is what Rust applies. */
export function polishStyleValue(style: string): string {
  return POLISH_STYLES.find((o) => o.value === style)?.value ?? "clean";
}

/** Whether a Groq key is saved; `null` until it is known, and when it cannot be checked. */
function useGroqKey(): boolean | null {
  const [present, setPresent] = useState<boolean | null>(null);
  useEffect(() => {
    let alive = true;
    secrets
      .groqStatus()
      .then((s) => alive && setPresent(s.present))
      .catch(() => {});
    return () => {
      alive = false;
    };
  }, []);
  return present;
}

export function ExtrasSection() {
  const sv = useSectionSave();
  const { capture: c, clipboard: cb, app: a, transcription: t } = sv.settings;
  const noKey = useGroqKey() === false;

  return (
    <>
      <SectionHeader id="extras" save={sv} />

      <Group title="Dictado">
        <Field label="Cortar solo al dejar de hablar" hint="Termina el dictado y pega cuando dejás de hablar. Con música u otras voces de fondo puede no cortar.">
          <Select label="Cortar solo al dejar de hablar" value={autoStopValue(t.autoStopSecs)} options={autoStopOptions()} onChange={(v) => sv.save({ transcription: { autoStopSecs: Number(v) } })} />
        </Field>
        <Field label="Pulido con IA" hint={noKey ? "Necesita una clave de Groq. Guardala en Transcripción." : "Saca muletillas y arranques en falso antes de pegar. Manda el texto dictado a Groq."}>
          <Toggle label="Pulido con IA" checked={t.aiPolish} disabled={noKey && !t.aiPolish} onChange={(aiPolish) => sv.save({ transcription: { aiPolish } })} />
        </Field>
        {t.aiPolish && (
          <Field label="Estilo">
            <Select label="Estilo" value={polishStyleValue(t.aiPolishStyle)} options={polishStyleOptions()} onChange={(v) => sv.save({ transcription: { aiPolishStyle: v as typeof t.aiPolishStyle } })} />
          </Field>
        )}
        <Field
          label="Editar con la voz"
          hint={
            noKey
              ? "Necesita una clave de Groq. Guardala en Transcripción."
              : "Seleccioná un texto, apretá el atajo y decí el cambio, como «hacelo más corto». Manda el texto seleccionado y lo que dictás a Groq. El atajo se elige en Atajos."
          }
        >
          <Toggle label="Editar con la voz" checked={t.voiceEdit} disabled={noKey && !t.voiceEdit} onChange={(voiceEdit) => sv.save({ transcription: { voiceEdit } })} />
        </Field>
      </Group>

      <Group title="Capturas">
        <Field label="Captura con espera" hint="Suma «Captura con espera» al menú de la bandeja, para llegar a abrir un menú antes de la foto.">
          <Toggle label="Captura con espera" checked={c.delayedCapture} onChange={(delayedCapture) => sv.save({ capture: { delayedCapture } })} />
        </Field>
        {c.delayedCapture && (
          <Field label="Espera">
            <Select label="Espera" value={String(c.delaySecs)} options={delayOptions(c.delaySecs)} onChange={(v) => sv.save({ capture: { delaySecs: Number(v) } })} />
          </Field>
        )}
        <Field label="Buscar dentro de las capturas" hint="Lee el texto de tus capturas para encontrarlas en Historial. Un video se encuentra solo por lo que se dijo, si tiene transcripción. Todo queda en esta PC.">
          <Toggle label="Buscar dentro de las capturas" checked={c.searchText} onChange={(searchText) => sv.save({ capture: { searchText } })} />
        </Field>
      </Group>

      <Group title="Portapapeles">
        <Field label="Pegado rápido con números" hint="En el panel, Ctrl + 1 a Ctrl + 9 pegan directo las primeras nueve filas.">
          <Toggle label="Pegado rápido con números" checked={cb.quickPasteNumbers} onChange={(quickPasteNumbers) => sv.save({ clipboard: { quickPasteNumbers } })} />
        </Field>
      </Group>

      <Group title="Bandeja">
        <Field label="Pausar los atajos" hint="Suma «Pausar atajos» al menú de la bandeja, para apagarlos un rato, por ejemplo mientras jugás.">
          <Toggle label="Pausar los atajos" checked={a.pauseHotkeysMenu} onChange={(pauseHotkeysMenu) => sv.save({ app: { pauseHotkeysMenu } })} />
        </Field>
      </Group>
    </>
  );
}
