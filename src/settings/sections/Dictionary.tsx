import { ArrowRight, BookA, Pencil, Plus, Search, Sparkles, Trash2, X } from "lucide-react";
import { useCallback, useEffect, useMemo, useRef, useState, type RefObject } from "react";
import { dictation } from "../../shared/api";
import type { DictRule, LearnSuggestions } from "../../shared/types";
import { Button, Group, IconButton, TextField, Toggle } from "../../shared/ui";
import { ConfirmIconButton, EmptyState, LoadingRow, Notice, SectionHeader } from "../parts";
import { findDuplicate } from "../dictRules";
import { focusByData } from "../focus";
import { fold } from "../sections";
import { errorText, useSectionSave } from "../useSectionSave";

/** A rule as its row's keys name it: the same name on every key, whatever its state. */
const ruleName = (r: DictRule) => (r.from === r.to ? `«${r.to}»` : `«${r.from} → ${r.to}»`);

// A suggestion is a fix you repeat or a word you keep saying.
const fixKey = (from: string, to: string) => `c:${from}:${to}`;
const wordKey = (word: string) => `w:${word}`;

/** The rest of a list, nearest first: the items after `i`, then the ones before it. */
function around<T>(items: T[], i: number): T[] {
  return [...items.slice(i + 1), ...items.slice(0, Math.max(i, 0)).reverse()];
}

export function DictionarySection() {
  const sv = useSectionSave();
  const [rules, setRules] = useState<DictRule[] | null>(null);
  const [loadError, setLoadError] = useState<string | null>(null);
  const [query, setQuery] = useState("");
  const [from, setFrom] = useState("");
  const [to, setTo] = useState("");
  const [addError, setAddError] = useState<string | null>(null);
  const [adding, setAdding] = useState(false);
  const [editing, setEditing] = useState<string | null>(null);
  // Focus never falls to the page. When the focused key leaves (the editor
  // closes, a rule is deleted, a suggestion is settled), focus goes to the
  // row that takes its place, or to the add field when no row is left. Set
  // right before the change, it runs after that render, and only when focus
  // fell to the page: a slow save never pulls focus back from where you went.
  const listRef = useRef<HTMLDivElement>(null);
  const learnRef = useRef<HTMLDivElement>(null);
  const refocus = useRef<(() => void) | null>(null);
  useEffect(() => {
    const move = refocus.current;
    if (!move) return;
    refocus.current = null;
    const at = document.activeElement;
    if (!at || at === document.body || !at.isConnected) move();
  });
  /** After the next render, focus the first of `order` still under `root` as `data-<key>`, else the add field. */
  const refocusFirst = (root: RefObject<HTMLElement | null>, key: string, order: string[]) => {
    refocus.current = () => order.some((v) => focusByData(root.current, key, v)) || document.getElementById("dict-from")?.focus();
  };
  const closeEditor = (id: string) => {
    refocusFirst(listRef, "edit", [id]);
    setEditing(null);
  };

  const load = useCallback(() => {
    dictation
      .dictList("")
      .then((r) => (setRules(r), setLoadError(null)))
      .catch((e) => setLoadError(errorText(e, "No se pudo leer el diccionario.")));
  }, []);
  useEffect(load, [load]);

  // What Lightsper learned from your transcripts. Quiet when it fails: the
  // suggestions are a bonus, the rules below still work.
  const [learned, setLearned] = useState<LearnSuggestions | null>(null);
  useEffect(() => {
    dictation
      .learnSuggestions()
      .then(setLearned)
      .catch(() => setLearned(null));
  }, []);
  const forget = (from: string, to: string) =>
    setLearned((l) =>
      l && {
        corrections: l.corrections.filter((c) => !(c.from === from && c.to === to)),
        words: l.words.filter((w) => !(to === "" && w.word === from) && w.word.toLowerCase() !== to.toLowerCase()),
      },
    );
  // A settled suggestion leaves the list: focus goes to the next one.
  const settle = (key: string, from: string, to: string) => {
    const keys = learned ? [...learned.corrections.map((c) => fixKey(c.from, c.to)), ...learned.words.map((w) => wordKey(w.word))] : [];
    refocusFirst(learnRef, "suggest", around(keys, keys.indexOf(key)));
    forget(from, to);
  };
  // One rule per detected word, as in the form: a word that already has a
  // rule gets no second one, and neither does a click while it is saving.
  // State, not a ref: the word clears in the same render that lists its
  // rule, so no click lands in between.
  const [accepting, setAccepting] = useState<string[]>([]);
  const accept = async (key: string, from: string, to: string) => {
    if (findDuplicate(rules ?? [], from)) {
      settle(key, from, to);
      return;
    }
    const word = fold(from);
    if (accepting.includes(word)) return;
    setAccepting((a) => [...a, word]);
    try {
      const rule = await sv.track(dictation.dictAdd(from, to));
      if (!rule) return;
      setRules((rs) => [rule, ...(rs ?? [])]);
      settle(key, from, to);
    } finally {
      setAccepting((a) => a.filter((w) => w !== word));
    }
  };
  const ignore = async (key: string, from: string, to = "") => {
    settle(key, from, to);
    await sv.track(dictation.learnDismiss(from, to));
  };
  const suggested = learned ? learned.corrections.length + learned.words.length : 0;

  // Client-side filter: instant while typing.
  const shown = useMemo(() => {
    const q = fold(query);
    if (!rules || !q) return rules;
    return rules.filter((r) => fold(r.from).includes(q) || fold(r.to).includes(q));
  }, [rules, query]);

  const add = async () => {
    if (adding) return;
    const f = from.trim();
    const t = to.trim();
    if (!f || !t) {
      setAddError("Completá la palabra detectada y la corrección.");
      return;
    }
    if (findDuplicate(rules ?? [], f)) {
      setAddError(`Ya hay una regla para «${f}». Editala en la lista.`);
      return;
    }
    setAddError(null);
    // Busy until the rule lands: a second Enter or click adds nothing twice.
    setAdding(true);
    const rule = await sv.track(dictation.dictAdd(f, t));
    setAdding(false);
    if (!rule) {
      setAddError("No se pudo agregar la regla. Probá de nuevo.");
      return;
    }
    setRules((rs) => [rule, ...(rs ?? [])]);
    setFrom("");
    setTo("");
    document.getElementById("dict-from")?.focus();
  };

  const updateRule = async (rule: DictRule) => {
    const prev = rules;
    setRules((rs) => rs?.map((r) => (r.id === rule.id ? rule : r)) ?? null);
    const ok = await sv.track(dictation.dictUpdate(rule));
    if (!ok) setRules(prev);
    return !!ok;
  };

  const remove = async (id: string) => {
    const prev = rules;
    const ids = (shown ?? []).map((r) => r.id);
    refocusFirst(listRef, "edit", around(ids, ids.indexOf(id)));
    setRules((rs) => rs?.filter((r) => r.id !== id) ?? null);
    const ok = await sv.track(dictation.dictDelete(id));
    if (!ok) setRules(prev);
  };

  return (
    <>
      <SectionHeader id="dictionary" save={sv} />
      <p className="sec-intro">Cada regla dice «palabra detectada → corrección» y se aplica en cada transcripción.</p>

      <Group title="Nueva regla">
        <form
          className="dict-add"
          onSubmit={(e) => {
            e.preventDefault();
            void add();
          }}
        >
          <TextField id="dict-from" aria-label="Palabra detectada" placeholder="Palabra detectada, por ejemplo «lait esper»" value={from} onChange={(e) => (setFrom(e.target.value), setAddError(null))} />
          <ArrowRight size={16} className="dict-arrow" aria-hidden />
          <TextField aria-label="Corrección" placeholder="Corrección, por ejemplo «Lightsper»" value={to} onChange={(e) => (setTo(e.target.value), setAddError(null))} />
          <Button type="submit" variant="primary" icon={<Plus size={16} />} loading={adding}>
            Agregar
          </Button>
        </form>
        {addError && (
          <p className="field-error group-pad-b" role="alert">
            {addError}
          </p>
        )}
      </Group>

      {learned && suggested > 0 && (
        <Group title="Sugerencias">
          <p className="dict-learn__intro">Salen de tus transcripciones. No se agrega nada sin que lo aceptes.</p>
          <div className="list" ref={learnRef}>
            {learned.corrections.map((c) => {
              const key = fixKey(c.from, c.to);
              return (
                <div key={key} className="list-row dict-row dict-learn">
                  <Sparkles size={15} className="dict-learn__mark" aria-hidden />
                  <span className="dict-row__from">{c.from}</span>
                  <ArrowRight size={14} className="dict-arrow" aria-hidden />
                  <span className="dict-row__to">{c.to}</span>
                  <small className="dict-learn__why">La corregiste {c.seen} veces</small>
                  <span className="grow" />
                  <Button size="s" data-suggest={key} aria-label={`Agregar «${c.from} → ${c.to}»`} onClick={() => void accept(key, c.from, c.to)}>
                    Agregar
                  </Button>
                  <IconButton size="s" label={`Ignorar «${c.from} → ${c.to}»`} onClick={() => void ignore(key, c.from, c.to)}>
                    <X size={16} />
                  </IconButton>
                </div>
              );
            })}
            {learned.words.map((w) => {
              const key = wordKey(w.word);
              return (
                <div key={key} className="list-row dict-row dict-learn">
                  <Sparkles size={15} className="dict-learn__mark" aria-hidden />
                  <span className="dict-row__to">{w.word}</span>
                  <small className="dict-learn__why">La dijiste {w.seen} veces</small>
                  <span className="grow" />
                  <Button size="s" data-suggest={key} aria-label={`Agregar «${w.word}»`} onClick={() => void accept(key, w.word, w.word)}>
                    Agregar
                  </Button>
                  <IconButton size="s" label={`Ignorar «${w.word}»`} onClick={() => void ignore(key, w.word)}>
                    <X size={16} />
                  </IconButton>
                </div>
              );
            })}
          </div>
        </Group>
      )}

      <Group
        title={rules ? `Tus reglas (${rules.length})` : "Tus reglas"}
        aside={
          rules && rules.length > 0 ? (
            <TextField lead={<Search size={14} />} placeholder="Buscar reglas" aria-label="Buscar reglas" value={query} onChange={(e) => setQuery(e.target.value)} style={{ width: 220 }} />
          ) : undefined
        }
      >
        {loadError ? (
          <div className="group-pad">
            <Notice tone="error" action={<Button size="s" onClick={load}>Reintentar</Button>}>
              {loadError}
            </Notice>
          </div>
        ) : !shown ? (
          <LoadingRow>Cargando…</LoadingRow>
        ) : !rules!.length ? (
          <EmptyState icon={<BookA size={22} />} title="Todavía no hay reglas" hint="Agregá una arriba: por ejemplo «lait esper» → «Lightsper»." />
        ) : !shown.length ? (
          <EmptyState icon={<Search size={22} />} title={`Ninguna regla coincide con «${query}»`} action={<Button size="s" onClick={() => setQuery("")}>Limpiar búsqueda</Button>} />
        ) : (
          <div className="list" ref={listRef}>
            {shown.map((r) =>
              editing === r.id ? (
                <RuleEditor
                  key={r.id}
                  rule={r}
                  onCancel={() => closeEditor(r.id)}
                  onSave={async (next) => {
                    if (findDuplicate(rules ?? [], next.from, next.id)) return `Ya hay otra regla para «${next.from}».`;
                    if (!(await updateRule(next))) return "No se pudo guardar la regla. Probá de nuevo.";
                    closeEditor(r.id);
                    return null;
                  }}
                />
              ) : (
                <div key={r.id} className={`list-row dict-row ${r.enabled ? "" : "is-off"}`}>
                  <Toggle label={`Regla ${ruleName(r)}`} checked={r.enabled} onChange={(enabled) => void updateRule({ ...r, enabled })} />
                  {r.from === r.to ? (
                    <span className="dict-row__to dict-row__to--alone">{r.to}</span>
                  ) : (
                    <>
                      <span className="dict-row__from">{r.from}</span>
                      <ArrowRight size={14} className="dict-arrow" aria-hidden />
                      <span className="dict-row__to">{r.to}</span>
                    </>
                  )}
                  <span className="grow" />
                  <IconButton size="s" label={`Editar ${ruleName(r)}`} data-edit={r.id} onClick={() => setEditing(r.id)}>
                    <Pencil size={16} />
                  </IconButton>
                  <ConfirmIconButton label={`Borrar ${ruleName(r)}`} confirmLabel={`Confirmar: borrar ${ruleName(r)}`} onConfirm={() => void remove(r.id)}>
                    <Trash2 size={16} />
                  </ConfirmIconButton>
                </div>
              ),
            )}
          </div>
        )}
      </Group>
    </>
  );
}

function RuleEditor({ rule, onSave, onCancel }: { rule: DictRule; onSave: (r: DictRule) => Promise<string | null>; onCancel: () => void }) {
  const [from, setFrom] = useState(rule.from);
  const [to, setTo] = useState(rule.to);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const valid = from.trim() && to.trim();
  const submit = async () => {
    if (!valid) return;
    setBusy(true);
    setError(await onSave({ ...rule, from: from.trim(), to: to.trim() }));
    setBusy(false);
  };
  return (
    <form
      className="list-row dict-row is-editing"
      onSubmit={(e) => {
        e.preventDefault();
        void submit();
      }}
      onKeyDown={(e) => e.key === "Escape" && onCancel()}
    >
      <TextField autoFocus aria-label="Palabra detectada" value={from} onChange={(e) => setFrom(e.target.value)} />
      <ArrowRight size={14} className="dict-arrow" aria-hidden />
      <TextField aria-label="Corrección" value={to} onChange={(e) => setTo(e.target.value)} />
      <Button size="s" type="submit" variant="primary" loading={busy} disabled={!valid}>
        Guardar
      </Button>
      <Button size="s" variant="ghost" onClick={onCancel}>
        Cancelar
      </Button>
      {error && (
        <p className="field-error dict-row__error" role="alert">
          {error}
        </p>
      )}
    </form>
  );
}
