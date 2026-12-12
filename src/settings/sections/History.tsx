import { Clock, MessageSquareText, Search, X } from "lucide-react";
import { useCallback, useEffect, useRef, useState } from "react";
import { app, dictation } from "../../shared/api";
import { retentionEmptyHint, retentionNotice, type TranscriptRetention } from "../../dictation/logic";
import type { DictationState, TranscriptItem } from "../../shared/types";
import { Button, ConfirmButton, Group, IconButton, Segmented, Spinner, TextField, formatDuration, formatWhen } from "../../shared/ui";
import { focusByData } from "../focus";
import { appendPage, groupByDay } from "../historyList";
import { PendingVideos } from "../PendingVideos";
import { CopyButton, EmptyState, LoadingRow, MediaGrid, Notice, SectionHeader, copyToClipboard, useEvent } from "../parts";
import { errorText, useSectionSave } from "../useSectionSave";

const PAGE = 50;
const timeOf = (ts: number) => new Date(ts).toLocaleTimeString("es", { hour: "2-digit", minute: "2-digit" });

export function HistorySection() {
  const sv = useSectionSave();
  const [tab, setTab] = useState<"transcripts" | "media">("transcripts");
  return (
    <>
      <SectionHeader id="history" save={sv} />
      <div className="tabs-row">
        <Segmented
          label="Historial"
          value={tab}
          onChange={setTab}
          options={[
            { value: "transcripts", label: "Transcripciones" },
            { value: "media", label: "Capturas y videos" },
          ]}
        />
      </div>
      {tab === "transcripts" ? (
        <Transcripts track={sv.track} retention={sv.settings.transcription.transcriptRetention} />
      ) : (
        <MediaTab searchable={sv.settings.capture.searchText} />
      )}
    </>
  );
}

/** Capturas y videos. With "Buscar dentro de las capturas" on, a box filters
 *  them by the text read in a capture and by what was said in a video. */
function MediaTab({ searchable }: { searchable: boolean }) {
  const [text, setText] = useState("");
  const [query, setQuery] = useState("");
  useEffect(() => {
    const t = window.setTimeout(() => setQuery(text.trim()), 220);
    return () => window.clearTimeout(t);
  }, [text]);
  // Clearing does not wait like typing does.
  const clear = () => {
    setText("");
    setQuery("");
  };
  return (
    <>
      <PendingVideos />
      <Group
        title={searchable ? "Capturas y videos" : undefined}
        aside={
          searchable ? (
            <TextField
              lead={<Search size={14} />}
              placeholder="Buscar en capturas y videos"
              aria-label="Buscar en capturas y videos"
              value={text}
              onChange={(e) => setText(e.target.value)}
              suffix={
                text ? (
                  <button type="button" className="field-eye" aria-label="Limpiar búsqueda" onClick={clear}>
                    <X size={14} />
                  </button>
                ) : undefined
              }
              style={{ width: 300 }}
            />
          ) : undefined
        }
      >
        <div className="group-pad">
          <MediaGrid pageSize={24} pageable query={searchable ? query : ""} onClearQuery={clear} />
        </div>
      </Group>
    </>
  );
}

function Transcripts({ track, retention }: { track: <T>(p: Promise<T>) => Promise<T | undefined>; retention: TranscriptRetention }) {
  const [query, setQuery] = useState("");
  const [items, setItems] = useState<TranscriptItem[] | null>(null);
  const [total, setTotal] = useState(0);
  const [loading, setLoading] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [open, setOpen] = useState<string | null>(null);
  const reqId = useRef(0);
  // Closing an editor puts focus back on its row, not on the page.
  const listRef = useRef<HTMLDivElement>(null);
  const refocus = useRef<string | null>(null);
  useEffect(() => {
    const id = refocus.current;
    if (open !== null || id === null) return;
    refocus.current = null;
    focusByData(listRef.current, "id", id);
  }, [open]);

  const load = useCallback(async (q: string, offset: number) => {
    const id = ++reqId.current;
    setLoading(true);
    try {
      const r = await dictation.history(q, offset, PAGE);
      if (id !== reqId.current) return; // a newer search won
      setItems((prev) => appendPage(prev, r.items, offset));
      setTotal(r.total);
      setError(null);
    } catch (e) {
      if (id === reqId.current) setError(errorText(e, "No se pudo leer el historial."));
    } finally {
      if (id === reqId.current) setLoading(false);
    }
  }, []);

  // Debounced search; the first load is immediate.
  const first = useRef(true);
  useEffect(() => {
    const delay = first.current ? 0 : 220;
    first.current = false;
    const t = window.setTimeout(() => void load(query.trim(), 0), delay);
    return () => window.clearTimeout(t);
  }, [query, load]);

  // A dictation that just finished shows up without reopening the page,
  // unless that would drop an open editor or pages loaded below.
  useEvent<DictationState>("dictation:state", (st) => {
    if (st.phase === "done" && open === null && (items?.length ?? 0) <= PAGE) void load(query.trim(), 0);
  });

  // The next page loads by itself when the end of the list comes near.
  const more = items !== null && items.length < total;
  const sentinel = useRef<HTMLDivElement>(null);
  const next = useRef(() => {});
  next.current = () => {
    if (more && !loading && !error) void load(query.trim(), items.length);
  };
  useEffect(() => {
    const el = sentinel.current;
    if (!el || typeof IntersectionObserver !== "function") return;
    const io = new IntersectionObserver((e) => e.some((x) => x.isIntersecting) && next.current(), { rootMargin: "0px 0px 400px 0px" });
    io.observe(el);
    return () => io.disconnect();
  }, [more]);

  const patch = (id: string, fn: (t: TranscriptItem) => TranscriptItem | null) =>
    setItems((list) => list?.flatMap((t) => (t.id === id ? (fn(t) ? [fn(t)!] : []) : [t])) ?? null);

  return (
    <>
      <Notice tone="info" icon={<Clock size={16} />}>
        {retentionNotice(retention)}
      </Notice>
      <Group
        aside={
          <TextField
            lead={<Search size={14} />}
            placeholder="Buscar en las transcripciones"
            aria-label="Buscar en las transcripciones"
            value={query}
            onChange={(e) => setQuery(e.target.value)}
            suffix={
              query ? (
                <button type="button" className="field-eye" aria-label="Limpiar búsqueda" onClick={() => setQuery("")}>
                  <X size={14} />
                </button>
              ) : loading ? (
                <Spinner size={13} />
              ) : undefined
            }
            style={{ width: 300 }}
          />
        }
        title={items ? `${total} ${total === 1 ? "transcripción" : "transcripciones"}` : "Transcripciones"}
      >
        {error && !items ? (
          <div className="group-pad">
            <Notice tone="error" action={<Button size="s" onClick={() => void load(query.trim(), 0)}>Reintentar</Button>}>
              {error}
            </Notice>
          </div>
        ) : !items ? (
          <LoadingRow>Cargando…</LoadingRow>
        ) : !items.length ? (
          query.trim() ? (
            <EmptyState icon={<Search size={22} />} title={`Nada coincide con «${query.trim()}»`} action={<Button size="s" onClick={() => setQuery("")}>Limpiar búsqueda</Button>} />
          ) : (
            <EmptyState icon={<MessageSquareText size={22} />} title="Todavía no hay transcripciones" hint={retentionEmptyHint(retention)} />
          )
        ) : (
          <div className="list" ref={listRef}>
            {groupByDay(items).map((g) => (
              <div key={g.label} className="day" role="group" aria-label={g.label}>
                <div className="day-head">{g.label}</div>
            {g.items.map((t) =>
              open === t.id ? (
                <TranscriptEditor
                  key={t.id}
                  item={t}
                  track={track}
                  onClose={() => {
                    refocus.current = t.id;
                    setOpen(null);
                  }}
                  onSaved={(text) => patch(t.id, (x) => ({ ...x, text }))}
                  onDeleted={() => {
                    // Focus moves to the next transcript (or the one before), not to the page.
                    const at = items.findIndex((x) => x.id === t.id);
                    refocus.current = (items[at + 1] ?? items[at - 1])?.id ?? null;
                    patch(t.id, () => null);
                    setTotal((n) => Math.max(0, n - 1));
                    setOpen(null);
                  }}
                />
              ) : (
                <button key={t.id} type="button" data-id={t.id} className="list-row transcript-row" onClick={() => setOpen(t.id)}>
                  <span className="transcript-row__text">{t.text || <em className="muted">Sin texto</em>}</span>
                  <span className="transcript-row__meta">
                    {timeOf(t.createdAt)} · {formatDuration(t.durationMs)}
                  </span>
                </button>
              ),
            )}
              </div>
            ))}
          </div>
        )}
        {more && (
          <div ref={sentinel} className="load-more">
            {typeof IntersectionObserver === "function" ? (
              <LoadingRow>Cargando más…</LoadingRow>
            ) : (
              <Button loading={loading} onClick={() => next.current()}>
                Ver más
              </Button>
            )}
          </div>
        )}
        {items && items.length > PAGE && !more && <p className="list-end">No hay más transcripciones.</p>}
      </Group>
    </>
  );
}

export function TranscriptEditor({
  item,
  track,
  onClose,
  onSaved,
  onDeleted,
}: {
  item: TranscriptItem;
  track: <T>(p: Promise<T>) => Promise<T | undefined>;
  onClose: () => void;
  onSaved: (text: string) => void;
  onDeleted: () => void;
}) {
  const [text, setText] = useState(item.text);
  const [error, setError] = useState<string | null>(null);
  const dirty = text !== item.text;
  const save = async (value = text) => {
    const ok = await track(dictation.historyUpdate(item.id, value));
    if (ok) {
      onSaved(value);
      setError(null);
    } else setError("No se pudieron guardar los cambios. Probá de nuevo.");
    return !!ok;
  };
  // Closing (or opening another transcript) keeps what was typed, like every
  // other setting here. Refs: the cleanup must see the latest values.
  const deleted = useRef(false);
  const latest = useRef({ text, item, save });
  latest.current = { text, item, save };
  useEffect(
    () => () => {
      const l = latest.current;
      // The editor is gone by now, so a failure is told with a toast.
      if (!deleted.current && l.text !== l.item.text)
        void l.save(l.text).then((ok) => {
          if (!ok) void app.toast("No se pudieron guardar los cambios de la transcripción.", "error").catch(() => {});
        });
    },
    [],
  );
  const remove = async () => {
    const ok = await track(dictation.historyDelete(item.id));
    if (ok) {
      deleted.current = true;
      onDeleted();
    }
    else setError("No se pudo borrar. Probá de nuevo.");
  };
  return (
    <div className="transcript-editor" onKeyDown={(e) => e.key === "Escape" && onClose()}>
      <div className="transcript-editor__head">
        <span className="muted small">
          {formatWhen(item.createdAt)} · {formatDuration(item.durationMs)} · {item.engine === "local" ? "Local" : "Groq"}
        </span>
        <IconButton size="s" label="Cerrar" onClick={onClose}>
          <X size={16} />
        </IconButton>
      </div>
      <textarea
        className="textarea"
        value={text}
        autoFocus
        rows={Math.min(12, Math.max(3, Math.ceil(text.length / 80)))}
        onChange={(e) => setText(e.target.value)}
        onKeyDown={(e) => {
          if ((e.ctrlKey || e.metaKey) && e.key === "s") {
            e.preventDefault();
            if (dirty) void save();
          }
        }}
      />
      {error && <span className="field-error">{error}</span>}
      <div className="transcript-editor__actions">
        <CopyButton onCopy={() => copyToClipboard(text)} />
        <Button size="s" variant="primary" disabled={!dirty} onClick={() => void save()}>
          Guardar cambios
        </Button>
        {dirty && (
          <Button size="s" variant="ghost" onClick={() => setText(item.text)}>
            Descartar cambios
          </Button>
        )}
        <span className="grow" />
        <ConfirmButton label="Borrar" confirmLabel="¿Borrar la transcripción?" onConfirm={() => void remove()} />
      </div>
    </div>
  );
}
