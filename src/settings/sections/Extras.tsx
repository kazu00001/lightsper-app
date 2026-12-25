// Settings › Funciones opcionales: every feature that is not part of the
// base app, one row each. All of them start turned off. A row says, before
// anything is turned on, which shortcut it uses (the user's real one), where
// it shows up and whether something leaves the PC; "Cómo se usa" opens the
// steps next to a short animated example.

import { lessMotion } from "../../shared/motion";
import { useEffect, useRef, useState, type CSSProperties, type ReactNode } from "react";

import { secrets } from "../../shared/api";
import { accelKeys } from "../../shared/hotkeyFormat";
import { Keycaps, Toggle } from "../../shared/ui";
import type { Settings } from "../../shared/types";
import { goToSection } from "../nav";
import { CostNote, GROQ_COST } from "../CostNote";
import { SectionHeader } from "../parts";
import { Segmented } from "../Segmented";
import { useSectionSave } from "../useSectionSave";

const DELAYS = [3, 5, 10] as const;

/** Seconds as the choices show them: "1,5 s", "3 s". */
const secs = (n: number) => `${String(n).replace(".", ",")} s`;

/** The countdown choices, plus the stored one when it is not among them
 *  (Rust accepts 1 to 10), so the picker never shows a wrong delay. */
export function delayOptions(stored: number): { value: string; label: string }[] {
  const all = (DELAYS as readonly number[]).includes(stored) ? [...DELAYS] : [...DELAYS, stored].sort((a, b) => a - b);
  return all.map((n) => ({ value: String(n), label: secs(n) }));
}

const AUTO_STOPS = [1.5, 2, 3, 5] as const;
/** What turning "Cortar solo al dejar de hablar" on stores. */
const AUTO_STOP_DEFAULT = 2;

/** The "Cortar después de" choices; the value is the stored number of seconds. */
export function autoStopOptions(): { value: string; label: string }[] {
  return AUTO_STOPS.map((n) => ({ value: String(n), label: secs(n) }));
}

/** The choice that shows a stored number of seconds; anything that is not one of them shows as off ("0"). */
export function autoStopValue(stored: number): string {
  return AUTO_STOPS.find((n) => n === stored)?.toString() ?? "0";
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

// ------------------------------------------------------------------ icons --

const svg = (size: number, body: ReactNode, box = 20) => (
  <svg width={size} height={size} viewBox={`0 0 ${box} ${box}`} fill="none" stroke="currentColor" strokeLinecap="round" strokeLinejoin="round" aria-hidden>
    {body}
  </svg>
);
const FIND_PATHS = (
  <>
    <rect x="2.5" y="3.5" width="11" height="9" rx="2" strokeWidth="1.5" />
    <path d="M5 7h6M5 9.5h3.5" strokeWidth="1.4" />
    <circle cx="14" cy="13.5" r="2.8" strokeWidth="1.5" />
    <path d="m16 15.5 2 2" strokeWidth="1.5" />
  </>
);
const G = {
  wave: svg(18, <path d="M3 10h1.5M6.5 6.5v7M10 3.5v13M13.5 6.5v7M16.5 10H17" strokeWidth="1.7" />),
  spark: svg(
    18,
    <>
      <path d="M10 2.5c.6 3.6 1.9 4.9 5.5 5.5-3.6.6-4.9 1.9-5.5 5.5-.6-3.6-1.9-4.9-5.5-5.5 3.6-.6 4.9-1.9 5.5-5.5z" strokeWidth="1.5" />
      <path d="M15.5 13.5c.2 1.2.8 1.8 2 2-1.2.2-1.8.8-2 2-.2-1.2-.8-1.8-2-2 1.2-.2 1.8-.8 2-2z" fill="currentColor" stroke="none" />
    </>,
  ),
  edit: svg(
    18,
    <>
      <path d="M3.5 5h7M3.5 9h5M3.5 13h4" strokeWidth="1.6" />
      <rect x="12" y="7" width="4.5" height="7" rx="2.25" strokeWidth="1.5" />
      <path d="M10.5 12a3.75 3.75 0 0 0 7.5 0M14.25 15.8v1.7" strokeWidth="1.5" />
    </>,
  ),
  timer: svg(
    18,
    <>
      <circle cx="10" cy="11" r="6.5" strokeWidth="1.6" />
      <path d="M10 7.5V11l2.3 1.6M8 2.5h4" strokeWidth="1.6" />
    </>,
  ),
  find: svg(18, FIND_PATHS),
  nums: svg(
    18,
    <>
      <rect x="3" y="3" width="14" height="14" rx="3" strokeWidth="1.5" />
      <path d="M7 8l1.5-1.2V13M11.5 7.5h3l-2 2.3c1.3 0 2 .6 2 1.6s-.8 1.6-1.8 1.6c-.6 0-1-.2-1.3-.5" strokeWidth="1.4" />
    </>,
  ),
  click: svg(
    18,
    <>
      <path d="M8 7.5v9l2.4-2.3 1.7 3.6 1.6-.8-1.7-3.5h3.2z" strokeWidth="1.4" strokeLinejoin="round" />
      <path d="M4.2 4.2 5.6 5.6M8 2.5v2M2.5 8h2M11.8 4.2l-1.4 1.4" strokeWidth="1.5" />
    </>,
  ),
  pause: svg(
    18,
    <>
      <rect x="2.5" y="5" width="15" height="10" rx="2.2" strokeWidth="1.5" />
      <path d="M8.5 8v4M11.5 8v4" strokeWidth="1.7" />
    </>,
  ),
  hold: svg(
    18,
    <>
      <rect x="3" y="8.5" width="14" height="8.5" rx="2.2" strokeWidth="1.5" />
      <path d="M10 2.5v4M8 4.8 10 6.8l2-2" strokeWidth="1.5" />
    </>,
  ),
  send: svg(18, <path d="M3 9.6 16.5 3.5l-4.6 13-2.6-5.3zM9.3 11.2l7.2-7.7" strokeWidth="1.5" />),
  sound: svg(
    18,
    <>
      <path d="M3 7.5h3l4-3.5v12l-4-3.5H3z" strokeWidth="1.5" strokeLinejoin="round" />
      <path d="M13 7.2a4 4 0 0 1 0 5.6M15.2 5a7 7 0 0 1 0 10" strokeWidth="1.5" />
    </>,
  ),
};
const Ico = {
  cloud: svg(13, <path d="M4.5 12.5a3 3 0 0 1-.4-6A4 4 0 0 1 11.8 6a3.25 3.25 0 0 1-.3 6.5z" strokeWidth="1.4" />, 16),
  local: svg(
    13,
    <>
      <rect x="2" y="3" width="12" height="8" rx="1.5" strokeWidth="1.4" />
      <path d="M6 13.5h4M8 11v2.5" strokeWidth="1.4" />
    </>,
    16,
  ),
  pin: svg(
    13,
    <>
      <path d="M8 14s4.5-4 4.5-7.5a4.5 4.5 0 0 0-9 0C3.5 10 8 14 8 14z" strokeWidth="1.4" />
      <circle cx="8" cy="6.5" r="1.6" strokeWidth="1.4" />
    </>,
    16,
  ),
  key: svg(
    13,
    <>
      <circle cx="5.5" cy="8" r="3" strokeWidth="1.4" />
      <path d="M8.5 8h6M12.5 8v2.3M14.5 8v1.6" strokeWidth="1.4" />
    </>,
    16,
  ),
  chev: svg(12, <path d="m4.5 2.5 3.5 3.5-3.5 3.5" strokeWidth="1.5" />, 12),
  replay: svg(11, <path d="M2.2 6.5A3.8 3.8 0 1 0 3.3 3.3M2.3 1.5v2.2h2.2" strokeWidth="1.4" />, 12),
  arrow: svg(12, <path d="M2.5 6h7m0 0L6.5 3m3 3-3 3" strokeWidth="1.4" />, 12),
  check: svg(
    16,
    <>
      <circle cx="9" cy="9" r="7.5" strokeWidth="1.5" />
      <path d="m5.8 9.2 2.2 2.1 4.2-4.4" strokeWidth="1.6" />
    </>,
    18,
  ),
  info: svg(
    14,
    <>
      <circle cx="8" cy="8" r="6.3" strokeWidth="1.3" />
      <path d="M8 7.3v3.7M8 5h.01" strokeWidth="1.5" />
    </>,
    16,
  ),
  logo: (
    <svg width="12" height="12" viewBox="0 0 16 16" fill="none" aria-hidden>
      <path d="M5 2.5v11h7" stroke="var(--accent)" strokeWidth="2.4" strokeLinecap="round" strokeLinejoin="round" />
    </svg>
  ),
};

/** Fixed keys (Ctrl, Z, the digits) in the same caps as the user's shortcuts. */
function Keys({ k, lg }: { k: string[]; lg?: boolean }) {
  return (
    <span className={`ct-keycaps${lg ? " is-lg" : ""}`} aria-label={k.join(" + ")}>
      {k.map((x, i) => (
        <kbd key={i}>{x}</kbd>
      ))}
    </span>
  );
}

/** A voice level: a smooth, staggered wave that moves only while someone speaks. */
function Wave({ n, max = 26 }: { n: number; max?: number }) {
  return (
    <span className="wave" aria-hidden>
      {Array.from({ length: n }, (_, i) => (
        <i key={i} style={{ "--h": `${Math.round(max * (0.45 + 0.55 * Math.abs(Math.sin(i * 0.9 + 0.6))))}px`, animationDelay: `${(i * 0.07).toFixed(2)}s` } as CSSProperties} />
      ))}
    </span>
  );
}

// ------------------------------------------------------------------ demos --

/** One moment of an example: after `wait` ms the scene takes `cls`, the
 *  caption reads `cap` and step `lit` of the list lights. */
interface Beat {
  wait: number;
  cls: string;
  cap: string;
  lit: number;
  press?: boolean;
  count?: number;
  type?: string;
}
interface DemoState {
  cls: string;
  cap: string;
  lit: number;
  pressing: boolean;
  count: number | null;
  typed: string;
}
const IDLE: DemoState = { cls: "", cap: "", lit: -1, pressing: false, count: null, typed: "" };
const reducedMotion = () => lessMotion();

/** Plays the beats each time `run` changes (0 = not playing). */
function useDemo(beats: Beat[], run: number): DemoState {
  const [st, setSt] = useState<DemoState>(IDLE);
  useEffect(() => {
    if (!run) {
      setSt(IDLE);
      return;
    }
    const at = (b: Beat): DemoState => ({ cls: b.cls, cap: b.cap, lit: b.lit, pressing: false, count: b.count ?? null, typed: "" });
    if (reducedMotion()) {
      const last = beats[beats.length - 1];
      setSt({ ...at(last), typed: beats.find((b) => b.type)?.type ?? "" });
      return;
    }
    const timers: number[] = [];
    let t = 0;
    setSt(IDLE);
    for (const b of beats) {
      t += b.wait;
      timers.push(
        window.setTimeout(() => {
          setSt((prev) => ({ ...at(b), typed: b.type ? "" : prev.typed, pressing: !!b.press }));
          if (b.press) timers.push(window.setTimeout(() => setSt((prev) => ({ ...prev, pressing: false })), 520));
          const word = b.type;
          if (word) [...word].forEach((_, i) => timers.push(window.setTimeout(() => setSt((prev) => ({ ...prev, typed: word.slice(0, i + 1) })), 90 * (i + 1))));
        }, t),
      );
    }
    return () => timers.forEach(clearTimeout);
  }, [run]); // eslint-disable-line react-hooks/exhaustive-deps
  return st;
}

/** What the sound effects example pastes: the mark sits where the sound was. */
const SOUND_TEXT = "Así suena la alarma: [sonido 1]";

const POLISH_OUT: Record<string, string> = {
  clean: "Mañana te mando el informe y lo vemos el lunes.",
  message: "Mañana te paso el informe y el lunes lo vemos.",
  mail: "Mañana te envío el informe. Lo revisamos el lunes.",
};

const trayKeys = (accel: string) => accelKeys(accel).join(" ");

function Tray({ items }: { items: [string, string, boolean?][] }) {
  return (
    <>
      <div className="menu">
        {items.map(([t, s, hl]) => (
          <div key={t} className={hl ? "hl" : undefined}>
            <span>{t}</span>
            {s && <small>{s}</small>}
          </div>
        ))}
      </div>
      <div className="taskbar">
        <span>ESP</span>
        <span className="tray-ico">{Ico.logo}</span>
        <span>18:42</span>
      </div>
    </>
  );
}

type FeatureId = "auto" | "hold" | "send" | "polish" | "edit" | "sound" | "delay" | "find" | "clicks" | "quick" | "pause";

interface Scene {
  cls: string;
  beats: Beat[];
  render: (st: DemoState) => ReactNode;
}

function scenes(s: Settings): Record<FeatureId, Scene> {
  const h = s.hotkeys;
  const silence = Number(autoStopValue(s.transcription.autoStopSecs)) || AUTO_STOP_DEFAULT;
  return {
    auto: {
      cls: "d-auto",
      beats: [
        { wait: 0, cls: "speaking", cap: "Hablando…", lit: 0 },
        { wait: 2200, cls: "s2", cap: `Silencio: ${secs(silence)}`, lit: 1 },
        { wait: 2300, cls: "s3", cap: "Cortó y pegó solo", lit: 2 },
      ],
      render: () => (
        <div className="scene">
          <div className="pillrec">
            <Wave n={16} />
            <svg className="ring" viewBox="0 0 26 26" aria-hidden>
              <circle className="bg" cx="13" cy="13" r="10" />
              <circle className="fg" cx="13" cy="13" r="10" />
            </svg>
          </div>
          <div className="done">{Ico.check}Pegado en Notas</div>
        </div>
      ),
    },
    hold: {
      cls: "d-hold",
      beats: [
        { wait: 0, cls: "", cap: "Tu atajo de dictar", lit: -1 },
        { wait: 500, cls: "held speaking", cap: "Apretado mientras hablás", lit: 0 },
        { wait: 2400, cls: "s3", cap: "Soltaste: se pega", lit: 1 },
      ],
      render: () => (
        <div className="scene">
          <div className="hold">
            <Keys k={accelKeys(h.dictation)} lg />
            <Wave n={12} max={20} />
          </div>
          <div className="done">{Ico.check}Pegado en Notas</div>
        </div>
      ),
    },
    sound: {
      cls: "d-sound",
      beats: [
        { wait: 0, cls: "speaking", cap: "Dictás como siempre", lit: 0 },
        { wait: 1800, cls: "held", cap: "Mantenés el atajo y hacés el sonido", lit: 1, press: true },
        { wait: 2400, cls: "s3", cap: "Se pega el texto y el sonido adjunto", lit: 2, type: SOUND_TEXT },
      ],
      render: (st) => {
        const at = st.typed.indexOf("[");
        return (
          <div className="scene">
            <span className="chord">
              <Keys k={h.soundEffect ? accelKeys(h.soundEffect) : ["Tu atajo"]} lg />
            </span>
            <div className="sfx">
              <div className="sfx__live">
                <span className="sfx__voice">
                  <Wave n={9} max={14} />
                  Voz
                </span>
                <span className="sfx__rec">
                  {G.sound}
                  Grabando sonido
                </span>
              </div>
              <div className="sfx__out">
                <p>
                  {at < 0 ? st.typed : st.typed.slice(0, at)}
                  {at >= 0 && <b>{st.typed.slice(at)}</b>}
                </p>
                <span className="sfx__clip">
                  {G.sound}
                  sonido-1.wav
                </span>
              </div>
            </div>
          </div>
        );
      },
    },
    send: {
      cls: "d-send",
      beats: [
        { wait: 0, cls: "speaking", cap: "Hablás", lit: 1 },
        { wait: 1700, cls: "", cap: "Se pega", lit: 2, type: "Llego en 10 minutos" },
        { wait: 2100, cls: "s3", cap: "Y aprieta Enter", lit: 2, press: true },
      ],
      render: (st) => (
        <div className="scene">
          <span className="chord">
            <Keys k={["Enter"]} lg />
          </span>
          <div className="chat">
            <div className="bubble">Llego en 10 minutos</div>
            <div className="input">
              <Wave n={8} max={12} />
              <span>{st.typed}</span>
            </div>
          </div>
        </div>
      ),
    },
    polish: {
      cls: "d-polish",
      beats: [
        { wait: 0, cls: "", cap: "Lo que dijiste", lit: 0 },
        { wait: 700, cls: "s1", cap: "Encuentra lo que sobra", lit: 1 },
        { wait: 900, cls: "s2", cap: "Lo saca", lit: 1 },
        { wait: 700, cls: "s2 s3", cap: "Lo que se pega", lit: 2 },
      ],
      render: () => (
        <div className="scene">
          <div className="lines">
            <div className="said">
              <em>eh… </em>mañana te, <em>mañana te </em>mando el informe <em>este… </em>y lo vemos el lunes
            </div>
            <div className="out">{POLISH_OUT[polishStyleValue(s.transcription.aiPolishStyle)]}</div>
          </div>
        </div>
      ),
    },
    edit: {
      cls: "d-edit",
      beats: [
        { wait: 0, cls: "", cap: "Tu texto", lit: -1 },
        { wait: 500, cls: "s1", cap: "Lo seleccionás", lit: 0 },
        { wait: 1100, cls: "s1 s2 speaking", cap: `Apretás ${trayKeys(h.voiceEdit)}`, lit: 1, press: true },
        { wait: 1100, cls: "s1 s3 speaking", cap: "Decís el cambio", lit: 2 },
        { wait: 1500, cls: "s4", cap: "Se reemplaza", lit: 3 },
        { wait: 400, cls: "s4 s5", cap: "", lit: 3 },
      ],
      render: () => (
        <div className="scene">
          <div className="hud">
            <Wave n={10} max={14} />
            <span>Escuchando</span>
            <span className="say">«hacelo más corto»</span>
          </div>
          <div className="doc">
            <div className="long">
              <mark>La reunión del jueves se pasa al viernes a las diez, porque varios del equipo no llegan y preferimos hacerla todos juntos.</mark>
            </div>
            <div className="short">Pasamos la reunión al viernes a las 10 para estar todos.</div>
          </div>
          <div className="toast">
            {Ico.check}Texto reemplazado. <Keys k={["Ctrl", "Z"]} /> lo deshace
          </div>
        </div>
      ),
    },
    delay: {
      cls: "d-delay",
      beats: [
        { wait: 0, cls: "", cap: "Clic en el ícono de la bandeja", lit: 0 },
        { wait: 500, cls: "s1", cap: "Elegís «Captura con espera»", lit: 1 },
        { wait: 1300, cls: "s2", cap: "Abrís lo que querés mostrar", lit: 2, count: 3 },
        { wait: 900, cls: "s3", cap: "Abrís lo que querés mostrar", lit: 2, count: 2 },
        { wait: 900, cls: "s4", cap: "Abrís lo que querés mostrar", lit: 2, count: 1 },
        { wait: 900, cls: "s6", cap: "Se sacó la foto", lit: 2 },
      ],
      render: (st) => (
        <div className="scene">
          {st.count !== null && (
            <div key={st.count} className="count">
              {st.count}
            </div>
          )}
          <Tray items={[["Capturar", trayKeys(h.capture)], ["Captura con espera", "3 s", true], ["Grabar video", trayKeys(h.record)]]} />
          <div className="fx-flash" />
          <div className="shot" />
        </div>
      ),
    },
    find: {
      cls: "d-find",
      beats: [
        { wait: 0, cls: "", cap: "Historial, en Capturas y videos", lit: 0 },
        { wait: 600, cls: "", cap: "Escribís «factura»", lit: 1, type: "factura" },
        { wait: 1300, cls: "s2", cap: "Aparece la que la mostraba", lit: 2 },
      ],
      render: (st) => (
        <div className="scene">
          <div className="find">
            {svg(13, FIND_PATHS)}
            <span>{st.typed}</span>
            <span className="fx-caret" />
          </div>
          <div className="grid">
            {Array.from({ length: 8 }, (_, i) => (
              <i key={i} className={i === 2 ? "hit" : undefined} />
            ))}
          </div>
        </div>
      ),
    },
    quick: {
      cls: "d-quick",
      beats: [
        { wait: 0, cls: "", cap: "El panel abierto", lit: 0 },
        { wait: 700, cls: "s2", cap: "Ctrl + 2", lit: 1, press: true },
        { wait: 900, cls: "s2 s3", cap: "Se pegó la fila 2", lit: 2 },
      ],
      render: () => (
        <div className="scene">
          <span className="chord">
            <Keys k={["Ctrl", "2"]} lg />
          </span>
          <div className="panel">
            <div className="row">
              <b>1</b>Av. Corrientes 1234, piso 3
            </div>
            <div className="row two">
              <b>2</b>Pedido n.º 48213
            </div>
            <div className="row">
              <b>3</b>meet.lightsper.app/equipo
            </div>
          </div>
          <div className="pasted">{Ico.check}Pegado</div>
        </div>
      ),
    },
    clicks: {
      cls: "d-clicks",
      beats: [
        { wait: 0, cls: "", cap: "Grabando la pantalla", lit: 0 },
        { wait: 900, cls: "s2", cap: "Hacés clic", lit: 1 },
        { wait: 1300, cls: "s2 s3", cap: "En el video se ve dónde", lit: 2 },
      ],
      render: () => (
        <div className="scene">
          <div className="win">
            <i />
            <i />
            <b>Enviar</b>
          </div>
          <span className="ring" />
          <span className="arrow">{G.click}</span>
          <span className="rec">REC</span>
        </div>
      ),
    },
    pause: {
      cls: "d-pause",
      beats: [
        { wait: 0, cls: "", cap: "Clic en el ícono de la bandeja", lit: 0 },
        { wait: 500, cls: "s1", cap: "Elegís «Pausar atajos»", lit: 1 },
        { wait: 1400, cls: "s3", cap: "Los atajos no responden", lit: 1 },
      ],
      render: () => (
        <div className="scene">
          <div className="paused">
            {G.pause}
            <Keys k={accelKeys(h.dictation)} lg />
          </div>
          <Tray items={[["Capturar", trayKeys(h.capture)], ["Grabar video", trayKeys(h.record)], ["Pausar atajos", "", true]]} />
          <div className="toast">{Ico.check}Atajos en pausa. Reanudalos desde el mismo menú</div>
        </div>
      ),
    },
  };
}

// ---------------------------------------------------------------- feature --

type Fact = { kind: "key" | "cloud" | "local" | "pin"; content: ReactNode };

interface Feature {
  id: FeatureId;
  title: string;
  glyph: ReactNode;
  text: ReactNode;
  facts: Fact[];
  steps: ReactNode[];
  note?: string;
  groq?: boolean;
  /** How much more of the Groq account the feature spends. */
  cost?: string;
  on: boolean;
  set: (on: boolean) => void;
  options?: ReactNode;
}

const NO_KEY = "Necesita tu clave de Groq. Es gratis y se guarda en esta PC.";

function FeatureRow({ f, scene, noKey, open, onOpen, onToggle }: { f: Feature; scene: Scene; noKey: boolean; open: boolean; onOpen: (open: boolean) => void; onToggle: (on: boolean) => void }) {
  const [run, setRun] = useState(0);
  // Each opening plays the example once more, after the panel has unfolded.
  useEffect(() => {
    if (!open) {
      setRun(0);
      return;
    }
    const t = window.setTimeout(() => setRun((n) => n + 1), 260);
    return () => clearTimeout(t);
  }, [open]);
  const st = useDemo(scene.beats, run);
  const blocked = !!f.groq && noKey;

  return (
    <article className={`feat${f.on ? " on" : ""}${open ? " open" : ""}${st.pressing ? " pressing" : ""}`}>
      <div className="feat-top">
        <span className="glyph">{f.glyph}</span>
        <div className="feat-text">
          <h3>{f.title}</h3>
          <p>{f.text}</p>
          <div className="facts">
            {f.facts.map((x, i) => (
              <span key={i} className={`fact ${x.kind}`}>
                {Ico[x.kind]}
                {x.content}
              </span>
            ))}
          </div>
          {f.cost && <CostNote>{f.cost}</CostNote>}
          {blocked && (
            <div className="needkey">
              {Ico.key}
              <span>{NO_KEY}</span>
              <button type="button" className="btn" onClick={() => goToSection("transcription")}>
                Ir a Transcripción {Ico.arrow}
              </button>
            </div>
          )}
          {f.on && f.options && <div className="opts">{f.options}</div>}
          <button type="button" className="more" aria-expanded={open} aria-controls={`feat-${f.id}-how`} onClick={() => onOpen(!open)}>
            {Ico.chev}Cómo se usa
          </button>
        </div>
        <Toggle label={f.title} checked={f.on} disabled={blocked && !f.on} onChange={onToggle} />
      </div>
      <div className="detail" id={`feat-${f.id}-how`} inert={!open}>
        <div>
          <div className="detail-in">
            <div className="how">
              <ol className="steps">
                {f.steps.map((s, i) => (
                  <li key={i} className={st.lit === i ? "lit" : undefined}>
                    <span>{s}</span>
                  </li>
                ))}
              </ol>
              <div className="stage">
                <div className={`demo ${scene.cls} ${st.cls}`} aria-hidden>
                  {scene.render(st)}
                  <span className="cap">{st.cap}</span>
                </div>
                <button type="button" className="replay" onClick={() => setRun((n) => n + 1)}>
                  {Ico.replay}Ver de nuevo
                </button>
              </div>
            </div>
            {f.note && (
              <div className="note">
                {Ico.info}
                <span>{f.note}</span>
              </div>
            )}
          </div>
        </div>
      </div>
    </article>
  );
}

// ---------------------------------------------------------------- section --

export function ExtrasSection() {
  const sv = useSectionSave();
  const s = sv.settings;
  const { capture: c, clipboard: cb, app: a, transcription: t, hotkeys: h } = s;
  const noKey = useGroqKey() === false;
  const [open, setOpen] = useState<Set<FeatureId>>(() => new Set());
  const [seen, setSeen] = useState<Set<FeatureId>>(() => new Set());
  // The groups index: jumps to a group and follows the one in view.
  const [here, setHere] = useState<string | null>(null);
  const sections = useRef(new Map<string, HTMLElement>());
  const jumping = useRef(0);
  const jump = (title: string) => {
    setHere(title);
    jumping.current = performance.now();
    sections.current.get(title)?.scrollIntoView({ behavior: reducedMotion() ? "auto" : "smooth", block: "start" });
  };
  useEffect(() => {
    if (typeof IntersectionObserver !== "function") return;
    const io = new IntersectionObserver(
      (entries) => {
        // A click scrolls past other groups: keep its choice until it lands.
        if (performance.now() - jumping.current < 900) return;
        const top = entries.filter((e) => e.isIntersecting).sort((a, b) => a.boundingClientRect.top - b.boundingClientRect.top)[0];
        const title = top?.target.getAttribute("data-group");
        if (title) setHere(title);
      },
      { rootMargin: "-56px 0px -60% 0px" },
    );
    sections.current.forEach((el) => io.observe(el));
    return () => io.disconnect();
  }, []);
  const autoOn = autoStopValue(t.autoStopSecs) !== "0";

  const setOpenOf = (id: FeatureId, on: boolean) => {
    setSeen((prev) => new Set(prev).add(id));
    setOpen((prev) => {
      const next = new Set(prev);
      if (on) next.add(id);
      else next.delete(id);
      return next;
    });
  };

  const groups: { title: string; items: Feature[] }[] = [
    {
      title: "Dictado",
      items: [
        {
          id: "auto",
          title: "Cortar solo al dejar de hablar",
          glyph: G.wave,
          text: "Cuando hacés silencio, Lightsper termina el dictado y pega el texto. No hace falta volver a apretar el atajo.",
          facts: [{ kind: "key", content: <>Dictar <Keycaps accel={h.dictation} size="s" /></> }],
          steps: [<>Apretá <Keycaps accel={h.dictation} size="s" /> y hablá.</>, "Quedate callado el tiempo que elegiste en «Cortar después de».", "Se corta solo y el texto se pega donde estabas."],
          note: "Con música o voces de fondo puede no darse cuenta del silencio. En ese caso, apretá el atajo para terminar como siempre.",
          on: autoOn,
          set: (on) => sv.save({ transcription: { autoStopSecs: on ? AUTO_STOP_DEFAULT : 0 } }),
          options: (
            <>
              <span className="opts__label">Cortar después de</span>
              <Segmented label="Cortar después de" value={autoStopValue(t.autoStopSecs)} options={autoStopOptions()} onChange={(v) => sv.save({ transcription: { autoStopSecs: Number(v) } })} />
            </>
          ),
        },
        {
          id: "hold",
          title: "Mantener apretado para hablar",
          glyph: G.hold,
          text: "Mantené apretado el atajo de dictar mientras hablás y soltalo para terminar. Un toque corto sigue funcionando como siempre.",
          facts: [{ kind: "key", content: <>Dictar <Keycaps accel={h.dictation} size="s" /></> }],
          steps: [<>Mantené apretado <Keycaps accel={h.dictation} size="s" /> y hablá.</>, "Soltá las teclas: el texto se pega donde estabas."],
          note: "Mientras hablás, apretá Escape dos veces para descartar lo que dijiste.",
          on: t.holdToTalk,
          set: (holdToTalk) => sv.save({ transcription: { holdToTalk } }),
        },
        {
          id: "send",
          title: "Dictar y enviar",
          glyph: G.send,
          text: "Un segundo atajo que dicta, pega y aprieta Enter por vos. Sirve para chats como WhatsApp o Teams.",
          facts: [{ kind: "key", content: <>Atajo <Keycaps accel={h.dictateSend} size="s" /></> }],
          steps: [
            "Hacé clic en el cuadro donde escribís el mensaje.",
            <>Apretá <Keycaps accel={h.dictateSend} size="s" />, hablá y apretalo otra vez.</>,
            "El texto se pega y se envía solo.",
          ],
          note: "El atajo de dictar de siempre sigue pegando sin enviar.",
          on: t.dictateAndSend,
          set: (dictateAndSend) => sv.save({ transcription: { dictateAndSend } }),
          options: (
            <button type="button" className="btn" onClick={() => goToSection("hotkeys")}>
              {Ico.key}Cambiar el atajo
            </button>
          ),
        },
        {
          id: "polish",
          title: "Pulido con IA",
          glyph: G.spark,
          groq: true,
          cost: GROQ_COST.polish,
          text: "Antes de pegar, saca muletillas como «eh» o «este» y las frases que empezaste dos veces.",
          facts: [{ kind: "cloud", content: "Manda el texto dictado a Groq" }],
          steps: [<>Dictá como siempre, con <Keycaps accel={h.dictation} size="s" />.</>, "Groq limpia el texto en menos de un segundo.", "Se pega la versión prolija. Si algo falla, se pega lo que dijiste, tal cual."],
          on: t.aiPolish,
          set: (aiPolish) => sv.save({ transcription: { aiPolish } }),
          options: (
            <>
              <span className="opts__label">Estilo</span>
              <Segmented label="Estilo" value={polishStyleValue(t.aiPolishStyle)} options={polishStyleOptions()} onChange={(v) => sv.save({ transcription: { aiPolishStyle: v as typeof t.aiPolishStyle } })} />
            </>
          ),
        },
        {
          id: "edit",
          title: "Editar con la voz",
          glyph: G.edit,
          groq: true,
          cost: GROQ_COST.voiceEdit,
          text: "Cambiá un texto que ya escribiste diciendo qué querés: «hacelo más corto», «pasalo a inglés», «más formal».",
          facts: [
            { kind: "key", content: <>Atajo <Keycaps accel={h.voiceEdit} size="s" /></> },
            { kind: "cloud", content: "Manda el texto seleccionado y lo que decís a Groq" },
          ],
          steps: [
            "Seleccioná el texto en cualquier app.",
            <>Apretá <Keycaps accel={h.voiceEdit} size="s" />.</>,
            <>Decí el cambio, por ejemplo «hacelo más corto», y apretá <Keycaps accel={h.voiceEdit} size="s" /> otra vez.</>,
            <>El texto se reemplaza. <Keys k={["Ctrl", "Z"]} /> lo deshace.</>,
          ],
          note: "No funciona en terminales ni en ventanas abiertas como administrador.",
          on: t.voiceEdit,
          set: (voiceEdit) => sv.save({ transcription: { voiceEdit } }),
          options: (
            <button type="button" className="btn" onClick={() => goToSection("hotkeys")}>
              {Ico.key}Cambiar el atajo
            </button>
          ),
        },
        {
          id: "sound",
          title: "Sonidos en el dictado",
          glyph: G.sound,
          text: "Sirve para mandar un sonido junto con lo que decís: una alarma, un ruido, un instrumento. Mientras dictás, mantenés apretado un atajo, y lo que suena en ese momento no se escribe: se guarda como un audio aparte.",
          facts: [
            {
              kind: "key",
              content: h.soundEffect ? <>Atajo <Keycaps accel={h.soundEffect} size="s" /></> : "Todavía sin atajo: elegilo en Atajos",
            },
          ],
          steps: [
            <>Empezá a dictar como siempre, con <Keycaps accel={h.dictation} size="s" />.</>,
            h.soundEffect ? (
              <>Cuando suene lo que querés mandar, mantené apretado <Keycaps accel={h.soundEffect} size="s" />. Soltalo y seguí hablando.</>
            ) : (
              "Cuando suene lo que querés mandar, mantené apretado el atajo de sonido. Soltalo y seguí hablando."
            ),
            "Terminá el dictado: se pega el audio y después el texto, con [sonido 1] en el lugar del sonido.",
          ],
          note: "El audio se pega solo en apps que aceptan archivos, como WhatsApp, Discord o el correo. En un editor de texto queda solo el texto. Necesita «Pegarlo en el campo exacto donde estabas» prendido en Transcripción. Cada sonido dura hasta 30 segundos.",
          on: t.soundEffects,
          set: (soundEffects) => sv.save({ transcription: { soundEffects } }),
          options: (
            <button type="button" className="btn" onClick={() => goToSection("hotkeys")}>
              {Ico.key}
              {h.soundEffect ? "Cambiar el atajo" : "Elegir el atajo"}
            </button>
          ),
        },
      ],
    },
    {
      title: "Capturas",
      items: [
        {
          id: "delay",
          title: "Captura con espera",
          glyph: G.timer,
          text: "Te da unos segundos antes de sacar la foto, para abrir un menú o dejar el mouse donde querés.",
          facts: [{ kind: "pin", content: "Aparece en el menú de la bandeja" }],
          steps: ["Hacé clic en el ícono de Lightsper, abajo a la derecha, al lado del reloj.", "Elegí «Captura con espera».", "Abrí lo que quieras mostrar: la foto se saca al terminar la cuenta."],
          on: c.delayedCapture,
          set: (delayedCapture) => sv.save({ capture: { delayedCapture } }),
          options: (
            <>
              <span className="opts__label">Esperar</span>
              <Segmented label="Esperar" value={String(c.delaySecs)} options={delayOptions(c.delaySecs)} onChange={(v) => sv.save({ capture: { delaySecs: Number(v) } })} />
            </>
          ),
        },
        {
          id: "find",
          title: "Buscar dentro de las capturas",
          glyph: G.find,
          text: "Escribí una palabra en Historial y aparece la captura donde se veía. Los videos se encuentran por lo que se dijo, si tienen transcripción.",
          facts: [
            { kind: "pin", content: "Se usa en Historial, arriba" },
            { kind: "local", content: "Lo lee Windows: nada sale de tu PC" },
          ],
          steps: ["Abrí Historial y elegí «Capturas y videos».", "Escribí una palabra que se veía en la captura.", "Quedan solo las que la contienen."],
          note: "Las capturas que ya tenías se leen de a poco, en segundo plano, sin frenar la PC.",
          on: c.searchText,
          set: (searchText) => sv.save({ capture: { searchText } }),
        },
      ],
    },
    {
      title: "Grabación",
      items: [
        {
          id: "clicks",
          title: "Resaltar los clics",
          glyph: G.click,
          text: "Cada clic que hacés mientras grabás aparece como un círculo que se desvanece, así el que mira el video ve dónde tocaste.",
          facts: [{ kind: "pin", content: "Se ve en tus grabaciones de video" }],
          steps: ["Prendé esta función.", "Grabá un video como siempre.", "Cada clic deja un círculo en la grabación, justo donde tocaste."],
          on: c.videoClickHighlight,
          set: (videoClickHighlight) => sv.save({ capture: { videoClickHighlight } }),
        },
      ],
    },
    {
      title: "Portapapeles",
      items: [
        {
          id: "quick",
          title: "Pegado rápido con números",
          glyph: G.nums,
          text: "En el panel del portapapeles, cada fila tiene un número: apretás Ctrl y ese número, y se pega directo.",
          facts: [{ kind: "key", content: <>Panel <Keycaps accel={h.clipboard} size="s" /></> }],
          steps: [
            <>Abrí el portapapeles con <Keycaps accel={h.clipboard} size="s" />.</>,
            <>Apretá <Keys k={["Ctrl"]} /> y el número de la fila, del <Keys k={["1"]} /> al <Keys k={["9"]} />.</>,
            "Se pega donde estabas, sin usar el mouse.",
          ],
          on: cb.quickPasteNumbers,
          set: (quickPasteNumbers) => sv.save({ clipboard: { quickPasteNumbers } }),
        },
      ],
    },
    {
      title: "Bandeja",
      items: [
        {
          id: "pause",
          title: "Pausar atajos",
          glyph: G.pause,
          text: "Agrega «Pausar atajos» al menú de la bandeja, para apagarlos un rato, por ejemplo mientras jugás, y que no choquen con las teclas del juego.",
          facts: [{ kind: "pin", content: "Aparece en el menú de la bandeja" }],
          steps: ["Hacé clic en el ícono de Lightsper, abajo a la derecha, al lado del reloj.", "Elegí «Pausar atajos». Ninguna combinación de Lightsper responde.", "Para volver, elegí «Reanudar atajos» en el mismo menú."],
          on: a.pauseHotkeysMenu,
          set: (pauseHotkeysMenu) => sv.save({ app: { pauseHotkeysMenu } }),
        },
      ],
    },
  ];

  const all = groups.flatMap((g) => g.items);
  const count = all.filter((f) => f.on).length;
  const sc = scenes(s);

  return (
    <>
      <SectionHeader
        id="extras"
        save={sv}
        aside={
          // A sunken chip with one segment per feature; the ones that are on light up.
          <span className="tally" aria-label={`${count} de ${all.length} prendidas`}>
            <span className="tally__meter" aria-hidden>
              {all.map((f, i) => (
                <i key={f.id} className={i < count ? "is-on" : ""} style={{ "--i": i } as CSSProperties} />
              ))}
            </span>
            <span className="tally__text" aria-hidden>
              <b key={count}>{count}</b> de {all.length} prendidas
            </span>
          </span>
        }
      />

      <nav className="feat-index" aria-label="Grupos de funciones">
        {groups.map((g) => (
          <button key={g.title} type="button" aria-current={here === g.title ? "true" : undefined} onClick={() => jump(g.title)}>
            {g.title}
            <span>
              {g.items.filter((f) => f.on).length} de {g.items.length}
            </span>
          </button>
        ))}
      </nav>

      {groups.map((g) => (
        <section
          key={g.title}
          className="feat-group"
          data-group={g.title}
          ref={(el) => {
            if (el) sections.current.set(g.title, el);
            else sections.current.delete(g.title);
          }}
        >
          <h2>{g.title}</h2>
          <div className="feat-sheet">
            {g.items.map((f) => (
              <FeatureRow
                key={f.id}
                f={f}
                scene={sc[f.id]}
                noKey={noKey}
                open={open.has(f.id)}
                onOpen={(o) => setOpenOf(f.id, o)}
                onToggle={(on) => {
                  f.set(on);
                  // Turning a feature on shows how to use it, the first time.
                  if (on && !seen.has(f.id)) setOpenOf(f.id, true);
                }}
              />
            ))}
          </div>
        </section>
      ))}
    </>
  );
}
