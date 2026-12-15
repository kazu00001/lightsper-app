// Tu espacio › Transcribir un archivo: drop an audio or a video on the tape,
// or pick one from the title line. A light runs along the tape while it
// transcribes; the panel under it lists the last files and turns into the
// text of the one you open. The text also lands in the history.

import { getCurrentWebview } from "@tauri-apps/api/webview";
import { open as openDialog } from "@tauri-apps/plugin-dialog";
import { ArrowDownToLine, ArrowLeft, Copy, FileAudio, FileVideo, Upload } from "lucide-react";
import { useCallback, useEffect, useRef, useState, type CSSProperties } from "react";
import { dictation } from "../../shared/api";
import { orTell } from "../../shared/tell";
import type { TranscriptItem } from "../../shared/types";
import { Button } from "../../shared/ui";
import { fileName, isMediaPath, MEDIA_EXTS } from "../../recorder/logic";
import { dayLabel } from "../historyList";
import { SectionHeader } from "../parts";
import { SectionLink } from "../ShortcutChip";

const errorOf = (e: unknown) =>
  typeof e === "object" && e !== null && typeof (e as { message?: unknown }).message === "string"
    ? (e as { message: string }).message
    : "No se pudo transcribir el archivo. Probá de nuevo.";

/** How long a file plays: "1:01", "51:30", "1:01:40". */
export function clock(ms: number): string {
  const s = Math.round(ms / 1000);
  const two = (n: number) => String(n).padStart(2, "0");
  const h = Math.floor(s / 3600);
  const m = Math.floor((s % 3600) / 60);
  return h > 0 ? `${h}:${two(m)}:${two(s % 60)}` : `${m}:${two(s % 60)}`;
}

const VIDEO = /\.(mp4|mov|mkv|webm|avi|m4v)$/i;
const FileIcon = ({ name }: { name: string }) =>
  VIDEO.test(name) ? <FileVideo size={18} strokeWidth={1.5} aria-hidden /> : <FileAudio size={18} strokeWidth={1.5} aria-hidden />;

/** The tape's bars: a fixed, voice-like outline (heights in px). */
const BARS = Array.from({ length: 90 }, (_, i) => 10 + Math.round(70 * Math.abs(Math.sin(i * 0.37) * Math.cos(i * 0.11 + 1))));

type Open = { name: string; text: string; durationMs: number };
type TapeState = "idle" | "drag" | "work" | "done";

export function TranscribeFileSection() {
  const [hover, setHover] = useState(false);
  const [working, setWorking] = useState<string | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [open, setOpen] = useState<Open | null>(null);
  const [recent, setRecent] = useState<TranscriptItem[]>([]);
  const busy = useRef(false);

  const reload = useCallback(() => {
    dictation.recentFiles().then(setRecent, () => {});
  }, []);
  useEffect(reload, [reload]);

  const run = useCallback(
    async (path: string) => {
      if (busy.current) return;
      if (!isMediaPath(path)) {
        setError("Ese archivo no es un audio o un video. Probá con mp3, wav, m4a, mp4 o mov.");
        return;
      }
      busy.current = true;
      setWorking(fileName(path));
      setError(null);
      setOpen(null);
      try {
        const r = await dictation.transcribeFile(path);
        setOpen({ name: r.name || fileName(path), text: r.text, durationMs: r.durationMs });
        reload();
      } catch (e) {
        setError(errorOf(e));
      } finally {
        busy.current = false;
        setWorking(null);
      }
    },
    [reload],
  );

  useEffect(() => {
    let un: (() => void) | null = null;
    let dead = false;
    void getCurrentWebview()
      .onDragDropEvent((e) => {
        const p = e.payload;
        if (p.type === "enter" || p.type === "over") setHover(true);
        else if (p.type === "leave") setHover(false);
        else if (p.type === "drop") {
          setHover(false);
          if (p.paths[0]) void run(p.paths[0]);
        }
      })
      .then((u) => (dead ? u() : (un = u)));
    return () => {
      dead = true;
      un?.();
    };
  }, [run]);

  const pick = async () => {
    const p = await openDialog({ multiple: false, directory: false, filters: [{ name: "Audio y video", extensions: MEDIA_EXTS }] });
    if (typeof p === "string") void run(p);
  };

  const state: TapeState = working ? "work" : hover ? "drag" : open ? "done" : "idle";
  const tapeName = working ?? open?.name;

  return (
    <>
      <SectionHeader
        id="transcribe-file"
        aside={
          <Button variant="leak" icon={<Upload size={15} />} disabled={!!working} onClick={() => void pick()}>
            Elegir archivo
          </Button>
        }
      />
      <div className="tf-tape" data-state={state}>
        <div className="tf-tape__rail">
          <div className="tf-tape__bars" aria-hidden>
            {BARS.map((h, i) => (
              <i key={i} style={{ "--h": `${h}px` } as CSSProperties} />
            ))}
          </div>
          <div className="tf-tape__sweep" aria-hidden />
          {tapeName && state !== "drag" && (
            <div className="tf-tape__file">
              <b>{tapeName}</b>
              <span>{working ? "Transcribiendo…" : open && open.durationMs > 0 ? `${clock(open.durationMs)} · listo` : "Listo"}</span>
            </div>
          )}
          <div className="tf-tape__drop">
            <ArrowDownToLine size={16} strokeWidth={1.6} aria-hidden />
            {state === "drag" ? "Soltalo para transcribir" : "Soltá un audio o un video"}
          </div>
        </div>
        <div className="tf-tape__meta">
          <span>mp3, wav, m4a, mp4, mov y otros</span>
          <span>Usa el motor que elegiste en Transcripción</span>
        </div>
      </div>
      {error && (
        <p className="field-error tf-error" role="alert">
          {error}
        </p>
      )}
      <div className={`tf-panel${open ? " is-text" : ""}`}>
        <div className="tf-panel__head">
          {open ? (
            <>
              <button type="button" className="tf-panel__back" onClick={() => setOpen(null)}>
                <ArrowLeft size={14} aria-hidden />
                Últimos archivos
              </button>
              <h3>Texto de {open.name}</h3>
              <Button
                variant="primary"
                size="s"
                icon={<Copy size={14} />}
                disabled={!open.text.trim()}
                onClick={() => orTell(dictation.copyText(open.text), "No se pudo copiar el texto.")}
              >
                Copiar texto
              </Button>
            </>
          ) : (
            <h3>Últimos archivos</h3>
          )}
        </div>
        {open ? (
          <div className="tf-panel__text">
            <textarea
              className="textarea tf-text"
              value={open.text}
              onChange={(e) => setOpen({ ...open, text: e.target.value })}
              aria-label={`Texto de ${open.name}`}
              spellCheck
            />
            <span className="muted small">
              Quedó guardado en el Historial. <SectionLink to="history">Abrir Historial</SectionLink>
            </span>
          </div>
        ) : (
          <div className="tf-panel__list">
            {working && (
              <div className="tf-row is-new">
                <FileIcon name={working} />
                <span className="tf-row__main">
                  <b>{working}</b>
                  <span>Transcribiendo…</span>
                  <span className="tf-row__bar" aria-hidden />
                </span>
              </div>
            )}
            {recent.map((f) => {
              const name = f.sourceName || "Archivo";
              return (
                <button
                  type="button"
                  key={f.id}
                  className="tf-row"
                  onClick={() => setOpen({ name, text: f.text, durationMs: f.durationMs })}
                >
                  <FileIcon name={name} />
                  <span className="tf-row__main">
                    <b>{name}</b>
                    <span>{f.durationMs > 0 ? `${dayLabel(f.createdAt)} · ${clock(f.durationMs)}` : dayLabel(f.createdAt)}</span>
                  </span>
                </button>
              );
            })}
            {!working && recent.length === 0 && <p className="tf-panel__empty">Acá aparecen los archivos que transcribas.</p>}
          </div>
        )}
      </div>
    </>
  );
}
