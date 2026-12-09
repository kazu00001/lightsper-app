// Settings › Funciones opcionales: every feature that is not part of the
// base app. All of them start turned off.

import { Field, Group, Select, Toggle } from "../../shared/ui";
import { SectionHeader } from "../parts";
import { useSectionSave } from "../useSectionSave";

const RETENTION = [
  { value: "48h", label: "48 horas" },
  { value: "7d", label: "7 días" },
  { value: "30d", label: "30 días" },
  { value: "never", label: "Siempre" },
] as const;

const DELAYS = [
  { value: "3", label: "3 segundos" },
  { value: "5", label: "5 segundos" },
  { value: "10", label: "10 segundos" },
] as const;

export function ExtrasSection() {
  const sv = useSectionSave();
  const { transcription: t, capture: c, clipboard: cb, app: a, hotkeys: hk } = sv.settings;
  const delay = String(c.delaySecs) as (typeof DELAYS)[number]["value"];

  return (
    <>
      <SectionHeader id="extras" save={sv} />

      <Group title="Dictado">
        <Field label="Mantener apretado para hablar" hint="Dejá apretado el atajo mientras hablás; al soltarlo, se escribe el texto. Un toque corto sigue funcionando como siempre.">
          <Toggle label="Mantener apretado para hablar" checked={t.holdToTalk} onChange={(holdToTalk) => sv.save({ transcription: { holdToTalk } })} />
        </Field>
        <Field label="Comandos de voz" hint="Decí «nueva línea» o «punto y aparte» para saltar de línea, y «borrar eso» para quitar la última frase.">
          <Toggle label="Comandos de voz" checked={t.voiceCommands} onChange={(voiceCommands) => sv.save({ transcription: { voiceCommands } })} />
        </Field>
        <Field label="Dictar y enviar" hint={`Un atajo aparte (${hk.dictateSend.replace(/Key/g, "").replace(/\+/g, " + ")}) que pega el texto y aprieta Enter. Lo cambiás en Atajos.`}>
          <Toggle label="Dictar y enviar" checked={t.dictateAndSend} onChange={(dictateAndSend) => sv.save({ transcription: { dictateAndSend } })} />
        </Field>
        <Field label="Guardar transcripciones" hint="Cuánto tiempo quedan tus transcripciones en el Historial. Los audios se borran siempre a las 48 horas.">
          <Select
            label="Guardar transcripciones"
            value={t.transcriptRetention}
            options={[...RETENTION]}
            onChange={(transcriptRetention) => sv.save({ transcription: { transcriptRetention } })}
          />
        </Field>
      </Group>

      <Group title="Capturas">
        <Field label="Elegir una ventana con un clic" hint="Al abrir la captura se marca la ventana que está debajo del mouse; con un clic la tomás entera.">
          <Toggle label="Elegir una ventana con un clic" checked={c.windowDetect} onChange={(windowDetect) => sv.save({ capture: { windowDetect } })} />
        </Field>
        <Field label="Copiar el texto de la captura" hint="Suma el botón «Copiar texto», que lee el texto del recuadro sin usar internet.">
          <Toggle label="Copiar el texto de la captura" checked={c.ocr} onChange={(ocr) => sv.save({ capture: { ocr } })} />
        </Field>
        <Field label="Numerar pasos" hint="Suma al editor una herramienta que pone 1, 2, 3 en cada clic para armar un paso a paso.">
          <Toggle label="Numerar pasos" checked={c.stepTool} onChange={(stepTool) => sv.save({ capture: { stepTool } })} />
        </Field>
        <Field label="Captura con espera" hint="Suma «Captura con espera» al menú de la bandeja, para llegar a abrir un menú antes de la foto.">
          <Toggle label="Captura con espera" checked={c.delayedCapture} onChange={(delayedCapture) => sv.save({ capture: { delayedCapture } })} />
        </Field>
        {c.delayedCapture && (
          <Field label="Espera">
            <Select label="Espera" value={delay} options={[...DELAYS]} onChange={(v) => sv.save({ capture: { delaySecs: Number(v) } })} />
          </Field>
        )}
      </Group>

      <Group title="Videos">
        <Field label="Copiar como GIF" hint="Suma al recortador un botón que convierte el tramo elegido en un GIF listo para pegar.">
          <Toggle label="Copiar como GIF" checked={c.videoGifExport} onChange={(videoGifExport) => sv.save({ capture: { videoGifExport } })} />
        </Field>
        <Field label="Resaltar los clics" hint="En tus grabaciones, cada clic aparece como un círculo que se desvanece.">
          <Toggle label="Resaltar los clics" checked={c.videoClickHighlight} onChange={(videoClickHighlight) => sv.save({ capture: { videoClickHighlight } })} />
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
