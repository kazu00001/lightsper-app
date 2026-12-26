import { useEffect, useState } from "react";
import { hotkeys, settingsApi } from "../../shared/api";
import type { HotkeyAction, Settings } from "../../shared/types";
import { Field, Group, Toggle } from "../../shared/ui";
import { HotkeyField } from "../HotkeyField";
import { KeyboardMap, type KeyTone, type MapShortcut } from "../KeyboardMap";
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

/** The colour each shortcut lights the keyboard map in. */
const TONE: Record<HotkeyAction, KeyTone> = {
  dictation: "light",
  capture: "capture",
  record: "record",
  replay: "record",
  clipboard: "light",
  dictateSend: "light",
  voiceEdit: "light",
  soundEffect: "light",
};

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

/** How to change a hotkey, read before the list: the steps along a thin
 *  rail of light, like the sidebar's, and one plain rule under them. */
function HowToChange() {
  return (
    <div className="hk-guide">
      <ol className="hk-guide__steps">
        <li className="hk-guide__step">
          <span className="hk-guide__num">1</span>
          Hacé clic en un atajo
        </li>
        <li className="hk-guide__step">
          <span className="hk-guide__num">2</span>
          Presioná la tecla o combinación
        </li>
        <li className="hk-guide__step">
          <kbd className="hk-guide__esc">Esc</kbd>
          Cancela
        </li>
      </ol>
      <p className="hk-guide__note">Cada acción tiene su propio atajo: si elegís uno ocupado, te avisa.</p>
    </div>
  );
}

export function HotkeysSection() {
  const sv = useSectionSave();
  const hk = sv.settings.hotkeys;
  const status = useAppStatus();
  const locked = isBusy(status);
  const defaults = useDefaultHotkeys();
  const paused = useHotkeysPaused();
  const [active, setActive] = useState<HotkeyAction>("dictation");
  const shown: HotkeyAction[] = [
    ...HOTKEY_ROWS.map((r) => r.action),
    "replay",
    ...(sv.settings.transcription.dictateAndSend ? (["dictateSend"] as const) : []),
    ...(sv.settings.transcription.voiceEdit ? (["voiceEdit"] as const) : []),
    ...(sv.settings.transcription.soundEffects ? (["soundEffect"] as const) : []),
  ];
  const map: MapShortcut[] = shown.filter((a) => hk[a]).map((a) => ({ id: a, accel: hk[a] as string, tone: TONE[a] }));
  // Pointing at or focusing a row plays its shortcut on the keyboard.
  const pick = (a: HotkeyAction) => ({ onMouseEnter: () => setActive(a), onFocusCapture: () => setActive(a), "data-active": active === a || undefined });

  return (
    <>
      <SectionHeader id="hotkeys" save={sv} />
      {locked && <Notice tone="warn">Terminá la grabación para cambiar los atajos.</Notice>}
      {paused && !locked && <Notice tone="info">Los atajos están en pausa. Reanudalos desde el menú de la bandeja.</Notice>}

      <Group title="Tus atajos">
        <div className="kbmap-wrap">
          <KeyboardMap shortcuts={map} active={active} />
        </div>
        <HowToChange />
        <p className="hk-list-hint">Pasá el mouse por un atajo y se enciende en el teclado.</p>
        {HOTKEY_ROWS.map((r) => (
          <div key={r.action} className="hk-row" {...pick(r.action)}>
          <Field label={r.label} hint={r.action === "dictation" && sv.settings.transcription.holdToTalk ? HOLD_HINT : r.hint}>
            <HotkeyField action={r.action} label={r.label} value={hk[r.action]} defaultAccel={defaults?.[r.action]} locked={locked} track={sv.track} />
          </Field>
          </div>
        ))}
        <div className="hk-row" {...pick("replay")}>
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
        </div>
        {sv.settings.transcription.dictateAndSend && (
          <div className="hk-row" {...pick("dictateSend")}>
          <Field label="Dictar y enviar" hint="Como el dictado, y al pegar aprieta Enter. Se activa en Funciones opcionales.">
            <HotkeyField action="dictateSend" label="Dictar y enviar" value={hk.dictateSend} defaultAccel={defaults?.dictateSend} locked={locked} track={sv.track} />
          </Field>
          </div>
        )}
        {sv.settings.transcription.voiceEdit && (
          <div className="hk-row" {...pick("voiceEdit")}>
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
          </div>
        )}
        {/* No default combination: it stays off until the person picks one. */}
        {sv.settings.transcription.soundEffects && (
          <div className="hk-row" {...pick("soundEffect")}>
          <Field
            label="Sonidos en el dictado"
            hint={
              <>
                Mantenelo apretado mientras dictás para grabar un sonido. Se activa en <SectionLink to="extras">Funciones opcionales</SectionLink>.
              </>
            }
          >
            <HotkeyField action="soundEffect" label="Sonidos en el dictado" value={hk.soundEffect} locked={locked} track={sv.track} />
          </Field>
          </div>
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
    </>
  );
}
