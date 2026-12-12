// Tu espacio › Transcribir un archivo: drop an audio or a video in the box,
// or pick one, and get its text here. The text also lands in the history.

import { getCurrentWebview } from "@tauri-apps/api/webview";
import { open as openDialog } from "@tauri-apps/plugin-dialog";
import { Copy, FileAudio, Upload } from "lucide-react";
import { useCallback, useEffect, useRef, useState } from "react";
import { dictation } from "../../shared/api";
import { orTell } from "../../shared/tell";
import { Button, Group, Spinner } from "../../shared/ui";
import { fileName, isMediaPath, MEDIA_EXTS } from "../../recorder/logic";
import { SectionHeader } from "../parts";
import { SectionLink } from "../ShortcutChip";

const errorOf = (e: unknown) =>
  typeof e === "object" && e !== null && typeof (e as { message?: unknown }).message === "string"
    ? (e as { message: string }).message
    : "No se pudo transcribir el archivo. Probá de nuevo.";

export function TranscribeFileSection() {
  const [hover, setHover] = useState(false);
  const [working, setWorking] = useState<string | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [text, setText] = useState<string | null>(null);
  const busy = useRef(false);

  const run = useCallback(async (path: string) => {
    if (busy.current) return;
    if (!isMediaPath(path)) {
      setError("Ese archivo no es un audio o un video. Probá con mp3, wav, m4a, mp4 o mov.");
      return;
    }
    busy.current = true;
    setWorking(fileName(path));
    setError(null);
    setText(null);
    try {
      const r = await dictation.transcribeFile(path);
      setText(r.text);
    } catch (e) {
      setError(errorOf(e));
    } finally {
      busy.current = false;
      setWorking(null);
    }
  }, []);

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

  return (
    <>
      <SectionHeader id="transcribe-file" />
      <Group>
        <div className={`tf-drop${hover ? " is-hover" : ""}${working ? " is-busy" : ""}`}>
          {working ? (
            <>
              <Spinner size={24} />
              <p className="tf-drop__title">Transcribiendo «{working}»…</p>
              <span className="tf-drop__hint">Los archivos largos se procesan por partes.</span>
            </>
          ) : (
            <>
              <span className="tf-drop__icon">
                <FileAudio size={26} strokeWidth={1.6} />
              </span>
              <p className="tf-drop__title">Arrastrá un audio o un video acá</p>
              <span className="tf-drop__hint">mp3, wav, m4a, mp4, mov y otros. Usa el motor que elegiste en Transcripción.</span>
              <Button variant="leak" icon={<Upload size={15} />} onClick={() => void pick()}>
                Elegir archivo
              </Button>
            </>
          )}
        </div>
        {error && (
          <p className="field-error tf-error" role="alert">
            {error}
          </p>
        )}
      </Group>
      {text !== null && (
        <Group title="Texto">
          <textarea className="textarea tf-text" value={text} onChange={(e) => setText(e.target.value)} aria-label="Texto del archivo" spellCheck />
          <div className="tf-bar">
            <Button variant="primary" icon={<Copy size={15} />} disabled={!text.trim()} onClick={() => orTell(dictation.copyText(text), "No se pudo copiar el texto.")}>
              Copiar
            </Button>
            <span className="muted small">
              Quedó guardado en el Historial. <SectionLink to="history">Abrir Historial</SectionLink>
            </span>
          </div>
        </Group>
      )}
    </>
  );
}
