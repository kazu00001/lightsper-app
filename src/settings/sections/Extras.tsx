// Settings › Funciones opcionales: every feature that is not part of the
// base app. All of them start turned off. A row shows up only once its
// feature is wired; the rest stay stored but out of sight until then.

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

export function ExtrasSection() {
  const sv = useSectionSave();
  const { capture: c, clipboard: cb, app: a } = sv.settings;

  return (
    <>
      <SectionHeader id="extras" save={sv} />

      <Group title="Capturas">
        <Field label="Captura con espera" hint="Suma «Captura con espera» al menú de la bandeja, para llegar a abrir un menú antes de la foto.">
          <Toggle label="Captura con espera" checked={c.delayedCapture} onChange={(delayedCapture) => sv.save({ capture: { delayedCapture } })} />
        </Field>
        {c.delayedCapture && (
          <Field label="Espera">
            <Select label="Espera" value={String(c.delaySecs)} options={delayOptions(c.delaySecs)} onChange={(v) => sv.save({ capture: { delaySecs: Number(v) } })} />
          </Field>
        )}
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
