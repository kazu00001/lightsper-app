// Text that is only saved when you leave its editor (a transcript, a file's
// text). Leaving unmounts it; closing the window does not: it destroys the
// page. So while something is unsaved, the close waits for the save.

import { useCallback, useEffect, useRef } from "react";
import { getCurrentWindow } from "@tauri-apps/api/window";

/** The longest a close waits for a save; then the window closes anyway. */
export const CLOSE_WAIT_MS = 1500;

type Save = () => Promise<unknown>;
const pending = new Set<Save>();
let listening: Promise<() => void> | null = null;
let closing: Promise<unknown> | null = null;

function saveAll(): Promise<unknown> {
  closing ??= Promise.race([
    Promise.allSettled([...pending].map((save) => save())),
    new Promise((done) => setTimeout(done, CLOSE_WAIT_MS)),
  ]).finally(() => (closing = null));
  return closing;
}

/** Make the next close wait for `save`. Listening only while something is
 *  pending leaves every other close exactly as fast as it was. Tauri closes the
 *  window itself once the handler resolves (needs core:window:allow-destroy). */
function holdClose(save: Save): () => void {
  pending.add(save);
  listening ??= Promise.resolve()
    .then(() => getCurrentWindow().onCloseRequested(async () => void (await saveAll())))
    .catch(() => () => {});
  return () => {
    pending.delete(save);
    if (pending.size || !listening) return;
    void listening.then((unlisten) => unlisten());
    listening = null;
  };
}

/** Keeps `draft` when the editor unmounts or the window closes. Returns
 *  `commit` (save now, if it changed) and `drop` (the text is gone on purpose). */
export function useKeptDraft(draft: string, saved: string, save: (value: string) => Promise<boolean>, onLost: () => void) {
  // Refs: the close and the unmount must see the latest values.
  const latest = useRef({ draft, saved, save, onLost });
  latest.current = { draft, saved, save, onLost };
  const sending = useRef<{ value: string; done: Promise<boolean> } | null>(null);
  const dropped = useRef(false);

  // A value already on its way is not sent again: blur, unmount and close can
  // land together, and every save feeds the dictionary's learning.
  const commit = useCallback((): Promise<boolean> => {
    const { draft, saved, save } = latest.current;
    if (dropped.current || draft === saved) return Promise.resolve(true);
    if (sending.current?.value === draft) return sending.current.done;
    const done: Promise<boolean> = save(draft).finally(() => {
      if (sending.current?.done === done) sending.current = null;
    });
    sending.current = { value: draft, done };
    return done;
  }, []);
  const drop = useCallback(() => void (dropped.current = true), []);

  const dirty = draft !== saved;
  useEffect(() => (dirty ? holdClose(commit) : undefined), [dirty, commit]);
  useEffect(
    () => () =>
      void commit().then((ok) => {
        if (!ok) latest.current.onLost();
      }),
    [commit],
  );
  return { commit, drop };
}
