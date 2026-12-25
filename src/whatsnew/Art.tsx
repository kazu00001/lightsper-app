// Small drawings of Lightsper's own screens for the "what's new" card. Drawn
// with the theme tokens, so they stay sharp and follow every theme.

import { Check, Circle, FileText, Highlighter, Image, Lock, Mic, MoveUpRight, Pause, Pencil, Sparkles, Square, Type, Volume2, Wifi, Zap } from "lucide-react";
import { Logo } from "../shared/ui";
import type { ArtId } from "./changelog";

const Line = ({ w }: { w: number }) => <span className="wn-line" style={{ width: `${w}%` }} />;

const Bars = ({ n = 9, lit = n }: { n?: number; lit?: number }) => (
  <span className="wn-bars">
    {Array.from({ length: n }, (_, i) => (
      <span key={i} data-on={i < lit} style={{ height: `${30 + ((i * 37) % 70)}%` }} />
    ))}
  </span>
);

const Switch = ({ on }: { on: boolean }) => <span className="wn-switch" data-on={on} />;

export function Art({ id }: { id?: ArtId }) {
  switch (id) {
    case "dictation":
      return (
        <div className="wn-stack">
          <div className="wn-mock wn-mock--doc">
            <Line w={70} />
            <Line w={52} />
            <p className="wn-typed">
              Mañana a las diez reviso el informe<span className="wn-caret" />
            </p>
          </div>
          <div className="wn-pill">
            <Mic size={14} />
            <Bars n={11} />
            <b>0:04</b>
          </div>
        </div>
      );
    case "mic":
      return (
        <div className="wn-mock">
          <div className="wn-row">
            <Mic size={15} />
            <span className="wn-strong">Tu micrófono</span>
            <Check size={14} className="wn-ok" />
          </div>
          <div className="wn-meter">
            <Bars n={16} lit={10} />
          </div>
          <div className="wn-row wn-dim">
            <Line w={60} />
          </div>
        </div>
      );
    case "speed":
      return (
        <div className="wn-mock wn-mock--center">
          <Zap size={22} className="wn-accent" />
          <span className="wn-big">0,8 s</span>
          <span className="wn-progress" style={{ ["--p" as string]: "100%" }} />
          <span className="wn-dim">Texto listo</span>
        </div>
      );
    case "draw":
      return (
        <div className="wn-stack">
          <div className="wn-mock wn-mock--screen">
            <Line w={64} />
            <Line w={40} />
            <Line w={55} />
            <svg className="wn-ink" viewBox="0 0 240 110" aria-hidden="true">
              <ellipse cx="168" cy="44" rx="46" ry="24" />
              <path d="M30 92 C 60 80, 90 66, 116 54" />
              <path d="M104 50 L 118 53 L 110 65" />
            </svg>
          </div>
          <div className="wn-tools">
            <span data-on="true"><Pencil size={13} /></span>
            <span><Highlighter size={13} /></span>
            <span><MoveUpRight size={13} /></span>
            <span><Square size={13} /></span>
            <span><Circle size={13} /></span>
          </div>
        </div>
      );
    case "record":
      return (
        <div className="wn-stack">
          <div className="wn-mock wn-mock--screen wn-framed">
            <Line w={58} />
            <Line w={72} />
            <Line w={34} />
          </div>
          <div className="wn-pill wn-pill--rec">
            <Mic size={13} className="wn-rec-mic" />
            <b>00:12</b>
            <Pause size={13} />
            <Square size={12} />
          </div>
        </div>
      );
    case "capture":
      return (
        <div className="wn-stack">
          <div className="wn-select">
            <i /><i /><i /><i />
            <span className="wn-chip">640 × 360</span>
          </div>
          <div className="wn-pill">
            <Check size={14} className="wn-ok" />
            <b>Captura copiada</b>
          </div>
        </div>
      );
    case "clipboard":
      return (
        <div className="wn-mock wn-list">
          <div className="wn-row"><Type size={14} /><span>Reunión a las 15 h</span></div>
          <div className="wn-row"><Image size={14} /><span>Captura 14:32</span></div>
          <div className="wn-row wn-hidden"><Lock size={14} /><span>Contraseña: no se guarda</span></div>
        </div>
      );
    case "shelf":
      return (
        <div className="wn-mock wn-shelf">
          <span className="wn-strong">Estante</span>
          <div className="wn-tiles">
            <span><FileText size={16} />informe.pdf</span>
            <span><Image size={16} />logo.png</span>
            <span><Type size={16} />Texto</span>
            <span className="wn-drop">Soltá acá</span>
          </div>
        </div>
      );
    case "update":
      return (
        <div className="wn-mock wn-mock--center">
          <Logo size={34} />
          <span className="wn-strong">Lightsper</span>
          <span className="wn-progress" style={{ ["--p" as string]: "100%" }} />
          <span className="wn-row wn-dim"><Check size={13} className="wn-ok" />Versión nueva instalada</span>
        </div>
      );
    case "whatsnew":
      return (
        <div className="wn-deck">
          <span />
          <span />
          <div className="wn-mock wn-mock--center">
            <Sparkles size={20} className="wn-accent" />
            <Line w={70} />
            <Line w={50} />
            <span className="wn-mini-dots"><i data-on="true" /><i /><i /></span>
          </div>
        </div>
      );
    case "startup":
      return (
        <div className="wn-stack wn-stack--end">
          <div className="wn-pill"><Check size={14} className="wn-ok" /><b>Lightsper está listo</b></div>
          <div className="wn-taskbar">
            <Wifi size={13} />
            <Volume2 size={13} />
            <span className="wn-tray-logo"><Logo size={18} /></span>
            <b>9:41</b>
          </div>
        </div>
      );
    case "settings":
      return (
        <div className="wn-mock wn-list">
          <div className="wn-row"><Line w={55} /><Switch on /></div>
          <div className="wn-row"><Line w={42} /><Switch on={false} /></div>
          <div className="wn-row"><Line w={48} /><span className="wn-chip">Groq</span></div>
        </div>
      );
    case "logo":
      return (
        <div className="wn-logo">
          <Logo size={84} />
        </div>
      );
    default:
      return (
        <div className="wn-logo">
          <Sparkles size={54} className="wn-accent" />
        </div>
      );
  }
}
