import { Clock, MessageSquareText, Search, X } from "lucide-react";
import { memo, useCallback, useEffect, useMemo, useRef, useState } from "react";
import { app, dictation } from "../../shared/api";
import { retentionEmptyHint, retentionNotice, type TranscriptRetention } from "../../dictation/logic";
import type { DictationState, TranscriptItem } from "../../shared/types";
import { Button, ConfirmButton, Group, IconButton, Segmented, Spinner, TextField, formatDuration, formatTime, formatWhen } from "../../shared/ui";
import { focusByData } from "../focus";
import { appendPage, groupByDay } from "../historyList";
import { useKeptDraft } from "../keptDraft";
import { PendingVideos } from "../PendingVideos";
import { CopyButton, EmptyState, LoadingRow, MediaGrid, Notice, SectionHeader, copyToClipboard, useEvent } from "../parts";
import { errorText, useSectionSave } from "../useSectionSave";

const PAGE = 50;
// The database is local: this only holds back a query per keystroke while
// typing fast, so it stays short.
const SEARCH_WAIT = 120;

// Memoised: a long history must not be drawn again to open one row or to load a page.
const TranscriptRow = memo(function TranscriptRow({ t, onOpen }: { t: TranscriptItem; onOpen: (id: string) => void }) {
  return (
    <button type="button" data-id={t.id} className="list-row transcript-row" onClick={() => onOpen(t.id)}>
      <span className="transcript-row__text">{t.text || <em className="muted">Sin texto</em>}</span>
      <span className="transcript-row__meta">
        {formatTime(t.createdAt)} · {formatDuration(t.durationMs)}
      </span>
    </button>
  );
});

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
    const t = window.setTimeout(() => setQuery(text.trim()), SEARCH_WAIT);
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
  // The request that failed, so "Reintentar" repeats that one (a page or a search).
  const [failed, setFailed] = useState<{ message: string; q: string; offset: number } | null>(null);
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
      setFailed(null);
    } catch (e) {
      if (id === reqId.current) setFailed({ message: errorText(e, "No se pudo leer el historial."), q, offset });
    } finally {
      if (id === reqId.current) setLoading(false);
    }
  }, []);

  // Debounced search; the first load and a cleared box are immediate.
  const first = useRef(true);
  useEffect(() => {
    const delay = first.current || !query.trim() ? 0 : SEARCH_WAIT;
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
    if (more && !loading && !failed) void load(query.trim(), items.length);
  };
  useEffect(() => {
    const el = sentinel.current;
    if (!el || typeof IntersectionObserver !== "function") return;
    // The margin only reaches past the edge of the root: with the window as
    // root, the scrolling page would clip the sentinel and nothing loaded early.
    const io = new IntersectionObserver((e) => e.some((x) => x.isIntersecting) && next.current(), { root: el.closest(".settings__scroll"), rootMargin: "0px 0px 400px 0px" });
    io.observe(el);
    return () => io.disconnect();
  }, [more, !failed]);

  const patch = (id: string, fn: (t: TranscriptItem) => TranscriptItem | null) =>
    setItems((list) => list?.flatMap((t) => (t.id === id ? (fn(t) ? [fn(t)!] : []) : [t])) ?? null);

  // Built only when the rows or the open editor change, not on every letter
  // typed in the search box. Everything it closes over is stable or a setter.
  const days = useMemo(() => groupByDay(items ?? []), [items]);
  const list = useMemo(
    () =>
      days.map((g) => (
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
                  const at = items!.findIndex((x) => x.id === t.id);
                  refocus.current = (items![at + 1] ?? items![at - 1])?.id ?? null;
                  patch(t.id, () => null);
                  setTotal((n) => Math.max(0, n - 1));
                  setOpen(null);
                }}
              />
            ) : (
              <TranscriptRow key={t.id} t={t} onOpen={setOpen} />
            ),
          )}
        </div>
      )),
    [days, open, track],
  );

  const retry = failed && (
    <div className="group-pad">
      <Notice
        tone="error"
        action={
          <Button size="s" loading={loading} onClick={() => void load(failed.q, failed.offset)}>
            Reintentar
          </Button>
        }
      >
        {failed.message}
      </Notice>
    </div>
  );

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
        {/* A failed search is told above the old results; a failed next page, where it was due. */}
        {failed && (!items || failed.offset === 0) && retry}
        {!items ? (
          !failed && <LoadingRow>Cargando…</LoadingRow>
        ) : !items.length ? (
          query.trim() ? (
            <EmptyState icon={<Search size={22} />} title={`Nada coincide con «${query.trim()}»`} action={<Button size="s" onClick={() => setQuery("")}>Limpiar búsqueda</Button>} />
          ) : (
            <EmptyState icon={<MessageSquareText size={22} />} title="Todavía no hay transcripciones" hint={retentionEmptyHint(retention)} />
          )
        ) : (
          <div className="list" ref={listRef}>
            {list}
          </div>
        )}
        {items && failed && failed.offset > 0 && retry}
        {more && !failed && (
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
  const persist = async (value: string) => {
    const ok = await track(dictation.historyUpdate(item.id, value));
    if (ok) {
      onSaved(value);
      setError(null);
    } else setError("No se pudieron guardar los cambios. Probá de nuevo.");
    return !!ok;
  };
  // Closing (the editor or the window) keeps what was typed, like every other
  // setting here. The editor is gone by then, so a failure is told with a toast.
  const kept = useKeptDraft(text, item.text, persist, () => {
    void app.toast("No se pudieron guardar los cambios de la transcripción.", "error").catch(() => {});
  });
  const remove = async () => {
    const ok = await track(dictation.historyDelete(item.id));
    if (ok) {
      kept.drop();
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
            void kept.commit();
          }
        }}
      />
      {error && <span className="field-error">{error}</span>}
      <div className="transcript-editor__actions">
        <CopyButton onCopy={() => copyToClipboard(text)} />
        <Button size="s" variant="primary" disabled={!dirty} onClick={() => void kept.commit()}>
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
